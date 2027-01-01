//! The drives of this computer, and what kind of drive a path is on.

#[cfg(any(test, not(windows)))]
use std::path::Path;
use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
    /// In bytes. 0 when the drive did not say it.
    pub total: u64,
    pub free: u64,
    /// What is deleted here can be taken back.
    pub has_bin: bool,
}

#[derive(Debug, PartialEq, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Disk,
    Removable,
    Network,
}

#[tauri::command]
pub async fn drives() -> Result<Vec<Drive>, String> {
    crate::beside(all).await
}

#[cfg(windows)]
pub use system::{all, has_bin, kind_of, known};

#[cfg(windows)]
mod system {
    use std::collections::BTreeMap;
    use std::io;
    use std::path::{Component, Path, PathBuf, Prefix};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::ERROR_NOT_READY;
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    use windows_sys::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};
    use windows_sys::Win32::System::WindowsProgramming::{
        DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOTE, DRIVE_REMOVABLE, DRIVE_UNKNOWN,
    };

    use super::{Drive, Kind};

    /// The list does not wait longer for a drive that does not answer.
    const PATIENCE: Duration = Duration::from_millis(1500);

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// As `GetDriveTypeW` says, which knows it without asking the drive.
    fn type_of(path: &Path) -> u32 {
        let Some(Component::Prefix(prefix)) = path.components().next() else { return DRIVE_UNKNOWN };
        match prefix.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => DRIVE_REMOTE,
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                let root = wide(&format!("{}:\\", char::from(letter)));
                unsafe { GetDriveTypeW(root.as_ptr()) }
            }
            _ => DRIVE_UNKNOWN,
        }
    }

    pub fn kind_of(path: &Path) -> Kind {
        match type_of(path) {
            DRIVE_REMOTE => Kind::Network,
            DRIVE_REMOVABLE | DRIVE_CDROM => Kind::Removable,
            _ => Kind::Disk,
        }
    }

    /// Only fixed disks have a Recycle Bin.
    pub fn has_bin(path: &Path) -> bool {
        type_of(path) == DRIVE_FIXED
    }

    /// Such as `Data (D:)`.
    fn named(name: &str, path: &Path) -> String {
        format!("{name} ({})", path.to_string_lossy().trim_end_matches('\\'))
    }

    /// The drives with what is known without asking them, so without any waiting.
    pub fn known() -> Vec<Drive> {
        let there = unsafe { GetLogicalDrives() };
        let letters = (0..26u8).filter(|i| there & (1 << i) != 0).map(|i| char::from(b'A' + i));
        let drive = |letter: char| {
            let path = PathBuf::from(format!("{letter}:\\"));
            let name = match type_of(&path) {
                DRIVE_FIXED | DRIVE_RAMDISK => "Local disk".to_string(),
                DRIVE_REMOVABLE => "Removable drive".to_string(),
                DRIVE_CDROM => "Disc drive".to_string(),
                DRIVE_REMOTE => {
                    let share = crate::parts::share_of(letter).unwrap_or_default();
                    share.rsplit('\\').next().filter(|name| !name.is_empty()).unwrap_or("Network drive").to_string()
                }
                _ => return None,
            };
            Some(Drive { name: named(&name, &path), kind: kind_of(&path), total: 0, free: 0, has_bin: has_bin(&path), path })
        };
        letters.filter_map(drive).collect()
    }

    /// What a drive says of itself.
    pub struct About {
        pub label: String,
        pub total: u64,
        pub free: u64,
        /// False for a card reader or disc drive with nothing in it.
        pub is_ready: bool,
    }

    /// Each drive is asked on a thread of its own, as one that is away can take a minute to fail.
    pub fn all() -> Vec<Drive> {
        let asked: Vec<_> = known().into_iter().map(|drive| (ask(&drive.path), drive)).collect();
        let end = Instant::now() + PATIENCE;
        let with_answer = |(answer, mut drive): (Option<mpsc::Receiver<About>>, Drive)| {
            let about = answer.and_then(|answer| answer.recv_timeout(end.saturating_duration_since(Instant::now())).ok());
            if let Some(about) = about {
                if !about.is_ready && drive.kind == Kind::Removable {
                    return None;
                }
                if !about.label.is_empty() {
                    drive.name = named(&about.label, &drive.path);
                }
                drive.total = about.total;
                drive.free = about.free;
            }
            Some(drive)
        };
        asked.into_iter().filter_map(with_answer).collect()
    }

    /// When a drive was asked, and whether it has answered.
    type Asked = (Instant, Arc<AtomicBool>);

    /// Nothing for a drive that still owes the last answer: threads that wait for it would pile up.
    fn ask(path: &Path) -> Option<mpsc::Receiver<About>> {
        static ASKED: Mutex<BTreeMap<PathBuf, Asked>> = Mutex::new(BTreeMap::new());
        let mut asked = ASKED.lock().unwrap();
        if asked.get(path).is_some_and(|(at, has_answered)| at.elapsed() > PATIENCE && !has_answered.load(Ordering::Relaxed)) {
            return None;
        }
        let has_answered = Arc::new(AtomicBool::new(false));
        asked.insert(path.to_path_buf(), (Instant::now(), has_answered.clone()));
        let (send, answer) = mpsc::channel();
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            let about = look_at(&path);
            has_answered.store(true, Ordering::Relaxed);
            let _ = send.send(about);
        });
        Some(answer)
    }

    pub fn look_at(path: &Path) -> About {
        let root = wide(&path.to_string_lossy());
        let mut about = About { label: String::new(), total: 0, free: 0, is_ready: true };
        // Else Windows itself asks the user to put a disc into an empty drive.
        unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, null_mut()) };
        // A network drive is known by the name of its share.
        if kind_of(path) != Kind::Network {
            let mut label = [0u16; 261];
            let has_label = unsafe {
                GetVolumeInformationW(root.as_ptr(), label.as_mut_ptr(), label.len() as u32, null_mut(), null_mut(), null_mut(), null_mut(), 0)
            } != 0;
            if has_label {
                let end = label.iter().position(|letter| *letter == 0).unwrap_or(0);
                about.label = String::from_utf16_lossy(&label[..end]);
            } else {
                about.is_ready = io::Error::last_os_error().raw_os_error() != Some(ERROR_NOT_READY as i32);
            }
        }
        if about.is_ready {
            unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut about.free, &mut about.total, null_mut()) };
        }
        about
    }
}

/// The system keeps these numbers: no drive has to be asked.
#[cfg(not(windows))]
pub fn all() -> Vec<Drive> {
    known()
}

/// The Trash is there on all drives but those of other computers.
#[cfg(not(windows))]
pub fn has_bin(path: &Path) -> bool {
    kind_of(path) != Kind::Network
}

#[cfg(target_os = "macos")]
struct Mount {
    path: PathBuf,
    kind: Kind,
    is_shown: bool,
    total: u64,
    free: u64,
}

/// All that is mounted, as the system last knew it: a server that is away does not hold this up.
#[cfg(target_os = "macos")]
fn mounts() -> Vec<Mount> {
    use std::ffi::CStr;
    /// `MNT_REMOVABLE` of sys/mount.h.
    const REMOVABLE: u32 = 0x200;
    const LOCAL: u32 = libc::MNT_LOCAL as u32;
    const NOT_SHOWN: u32 = libc::MNT_DONTBROWSE as u32;
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    // Some more, for what is mounted between the two calls.
    let mut found: Vec<libc::statfs> = Vec::with_capacity(count.max(0) as usize + 4);
    let size = found.capacity() * std::mem::size_of::<libc::statfs>();
    let filled = unsafe { libc::getfsstat(found.as_mut_ptr(), size as libc::c_int, libc::MNT_NOWAIT) };
    unsafe { found.set_len((filled.max(0) as usize).min(found.capacity())) };
    let mount = |about: &libc::statfs| {
        let path = unsafe { CStr::from_ptr(about.f_mntonname.as_ptr()) };
        let kind = if about.f_flags & LOCAL == 0 {
            Kind::Network
        } else if about.f_flags & REMOVABLE != 0 {
            Kind::Removable
        } else {
            Kind::Disk
        };
        Mount {
            path: PathBuf::from(path.to_string_lossy().into_owned()),
            kind,
            is_shown: about.f_flags & NOT_SHOWN == 0,
            total: about.f_blocks * u64::from(about.f_bsize),
            free: about.f_bavail * u64::from(about.f_bsize),
        }
    };
    found.iter().map(mount).collect()
}

#[cfg(target_os = "macos")]
pub fn known() -> Vec<Drive> {
    let root = Path::new("/");
    // The disk of the system is a link there, with its name.
    let mut links = std::fs::read_dir("/Volumes").into_iter().flatten().flatten();
    let own = links.find(|link| std::fs::read_link(link.path()).is_ok_and(|to| to.as_path() == root));
    let own = own.map_or_else(|| "Computer".to_string(), |link| link.file_name().to_string_lossy().into_owned());
    let is_drive = |mount: &Mount| mount.path.as_path() == root || (mount.is_shown && mount.path.starts_with("/Volumes"));
    let drive = |mount: Mount| Drive {
        name: mount.path.file_name().map_or_else(|| own.clone(), |name| name.to_string_lossy().into_owned()),
        kind: mount.kind,
        total: mount.total,
        free: mount.free,
        has_bin: mount.kind != Kind::Network,
        path: mount.path,
    };
    mounts().into_iter().filter(is_drive).map(drive).collect()
}

#[cfg(target_os = "macos")]
pub fn kind_of(path: &Path) -> Kind {
    let above = mounts().into_iter().filter(|mount| path.starts_with(&mount.path));
    above.max_by_key(|mount| mount.path.as_os_str().len()).map_or(Kind::Disk, |mount| mount.kind)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn known() -> Vec<Drive> {
    let drive = |name: String, path: PathBuf| Drive { name, path, kind: Kind::Disk, total: 0, free: 0, has_bin: true };
    let media = std::fs::read_dir("/media").into_iter().flatten().flatten();
    let others = media.map(|item| drive(item.file_name().to_string_lossy().into_owned(), item.path()));
    std::iter::once(drive("Computer".into(), "/".into())).chain(others).collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn kind_of(_path: &Path) -> Kind {
    Kind::Disk
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `known` and not `all`, which would ask every drive of the computer that tests.
    #[test]
    fn knows_the_drives() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().ancestors().last().unwrap();
        let drives = known();
        assert!(drives.iter().any(|drive| drive.path.as_path() == root && !drive.name.is_empty()), "{drives:?}");
        assert!(kind_of(folder.path()) != Kind::Network);
    }

    #[cfg(windows)]
    #[test]
    fn a_share_is_a_network_drive_without_a_bin() {
        for path in [r"\\server\share\a.stp", r"\\?\UNC\server\share", "//server/share/a.stp"] {
            assert_eq!(kind_of(Path::new(path)), Kind::Network, "{path}");
            assert!(!has_bin(Path::new(path)));
        }
        assert!(!has_bin(Path::new("a.stp")));
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_tells_its_size() {
        let folder = tempfile::tempdir().unwrap();
        let about = system::look_at(folder.path().ancestors().last().unwrap());
        assert!(about.is_ready && about.total > 0 && about.free <= about.total);
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let drive = Drive { name: "Data".into(), path: "D".into(), kind: Kind::Removable, total: 2, free: 1, has_bin: false };
        let text = serde_json::to_string(&drive).unwrap();
        assert_eq!(text, r#"{"name":"Data","path":"D","kind":"removable","total":2,"free":1,"hasBin":false}"#);
    }
}
