//! What is in folders, and where to start. The app only looks: it never changes a file.

use std::collections::VecDeque;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::Serialize;

use crate::index::Root;

/// A folder with more entries is cut off, so that the window stays quick.
const MOST: usize = 20_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_folder: bool,
    pub size: u64,
    /// In milliseconds since 1970, as in JavaScript.
    pub modified: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub path: PathBuf,
    pub parent: Option<PathBuf>,
    pub entries: Vec<Entry>,
    /// There are more entries than these.
    pub is_cut: bool,
}

#[derive(Debug, Serialize)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Disk,
    Removable,
    Network,
}

fn in_words(error: &std::io::Error, path: &Path) -> String {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
    match error.kind() {
        std::io::ErrorKind::NotFound => format!("“{name}” is not there any more, or its drive is not connected."),
        std::io::ErrorKind::PermissionDenied => format!("You may not look into “{name}”."),
        _ => format!("“{name}” could not be read: {error}"),
    }
}

fn of(name: String, path: PathBuf, about: &Metadata) -> Entry {
    let modified = about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_millis() as u64);
    Entry { name, path, is_folder: about.is_dir(), size: if about.is_dir() { 0 } else { about.len() }, modified }
}

pub fn entry(path: &Path) -> Result<Entry, String> {
    let about = fs::metadata(path).map_err(|error| in_words(&error, path))?;
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
    Ok(of(name, path, &about))
}

pub fn list(path: &Path) -> Result<Folder, String> {
    // `C:` alone means the folder the app was started in, and not the drive.
    let path = if path.as_os_str().to_string_lossy().ends_with(':') { path.join(std::path::MAIN_SEPARATOR_STR) } else { path.to_path_buf() };
    if !path.is_absolute() {
        return Err("Type a whole path, from the drive on.".into());
    }
    let mut found = fs::read_dir(&path).map_err(|error| in_words(&error, &path))?;
    let mut entries = Vec::new();
    let mut is_cut = false;
    for item in found.by_ref().flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let Ok(mut about) = item.metadata() else { continue };
        if is_hidden(&name, &about) {
            continue;
        }
        if about.is_symlink() {
            let Ok(target) = fs::metadata(item.path()) else { continue };
            about = target;
        }
        if entries.len() == MOST {
            is_cut = true;
            break;
        }
        entries.push(of(name, item.path(), &about));
    }
    Ok(Folder { parent: path.parent().map(Path::to_path_buf), path, entries, is_cut })
}

/// A search gives no more than this, and ends after this time.
const MOST_FOUND: usize = 2_000;
const LONGEST_SEARCH: Duration = Duration::from_secs(60);

/// What is below a folder and has all the words in its name. The nearest come first.
/// `is_wanted` is asked on the way: it ends when nobody waits for it any more.
pub fn search(path: &Path, words: &str, is_wanted: impl Fn() -> bool) -> Result<Folder, String> {
    let words: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
    let mut found = Folder { path: path.to_path_buf(), parent: path.parent().map(Path::to_path_buf), entries: Vec::new(), is_cut: false };
    let mut waiting = VecDeque::from([path.to_path_buf()]);
    let started = Instant::now();
    fs::read_dir(path).map_err(|error| in_words(&error, path))?;
    while let Some(folder) = waiting.pop_front() {
        for item in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            // A link is not followed: it can lead back to a folder above it.
            let Ok(about) = item.metadata() else { continue };
            if is_hidden(&name, &about) {
                continue;
            }
            if about.is_dir() {
                waiting.push_back(item.path());
            }
            let small = name.to_lowercase();
            if words.iter().all(|word| small.contains(word.as_str())) {
                found.entries.push(of(name, item.path(), &about));
            }
            if found.entries.len() >= MOST_FOUND || started.elapsed() > LONGEST_SEARCH || !is_wanted() {
                found.is_cut = true;
                return Ok(found);
            }
        }
    }
    Ok(found)
}

/// Files of programs and of the system, as the Explorer and the Finder leave them out.
/// CAD programs mark the file of an opened document with `~$`.
fn is_hidden(name: &str, about: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 2;
        const SYSTEM: u32 = 4;
        if about.file_attributes() & (HIDDEN | SYSTEM) != 0 {
            return true;
        }
    }
    let _ = about;
    name.starts_with('.') || name.starts_with("~$")
}

/// A path in `folder` for a new file that does not take the place of another one.
pub fn free_path(folder: &Path, name: &Path) -> PathBuf {
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name.extension().map_or_else(String::new, |extension| format!(".{}", extension.to_string_lossy()));
    let names = std::iter::once(format!("{stem}{extension}")).chain((1..).map(|n| format!("{stem} ({n}){extension}")));
    names.map(|name| folder.join(name)).find(|path| !path.exists()).unwrap_or_else(|| folder.join(name))
}

/// The drives to look for parts on: those of this computer first.
pub fn roots() -> Vec<Root> {
    let mut disks: Vec<Place> = disks().into_iter().filter(|disk| disk.kind != Kind::Removable).collect();
    disks.sort_by_key(|disk| disk.kind == Kind::Network);
    disks.into_iter().map(|disk| Root { is_shared: disk.kind == Kind::Network, path: disk.path }).collect()
}

pub fn places() -> Vec<Place> {
    let mut places = Vec::new();
    if let Some(home) = std::env::home_dir() {
        let folders = [("Desktop", Kind::Desktop), ("Documents", Kind::Documents), ("Downloads", Kind::Downloads), ("Pictures", Kind::Pictures)];
        for (name, kind) in folders {
            // OneDrive takes some of them to a folder of its own.
            let found = [home.join("OneDrive").join(name), home.join(name)].into_iter().find(|path| path.is_dir());
            if let Some(path) = found {
                places.push(Place { name: name.into(), path, kind });
            }
        }
        places.push(Place { name: "Home".into(), path: home, kind: Kind::Home });
    }
    places.extend(disks());
    places
}

#[cfg(windows)]
fn disks() -> Vec<Place> {
    use std::iter::once;
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    /// As `GetDriveTypeW` says.
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const REMOTE: u32 = 4;
    let there = unsafe { GetLogicalDrives() };
    let letters = (0..26u8).filter(|i| there & (1 << i) != 0).map(|i| char::from(b'A' + i));
    let place = |letter: char| {
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(once(0)).collect();
        let (kind, usual) = match unsafe { GetDriveTypeW(wide.as_ptr()) } {
            REMOVABLE => (Kind::Removable, "Removable drive".to_string()),
            FIXED => (Kind::Disk, "Local disk".to_string()),
            REMOTE => {
                let share = crate::parts::share_of(letter).unwrap_or_default();
                let name = share.rsplit('\\').next().filter(|name| !name.is_empty()).unwrap_or("Network drive").to_string();
                (Kind::Network, name)
            }
            _ => return None,
        };
        let mut label = [0u16; 64];
        // Not for a network drive: one that does not answer would hold up the list.
        let has_label = kind == Kind::Disk
            && unsafe {
                let nothing = std::ptr::null_mut();
                GetVolumeInformationW(wide.as_ptr(), label.as_mut_ptr(), label.len() as u32, nothing, nothing, nothing, std::ptr::null_mut(), 0)
            } != 0;
        let end = label.iter().position(|letter| *letter == 0).unwrap_or(0);
        let own = if has_label { String::from_utf16_lossy(&label[..end]) } else { String::new() };
        Some(Place { name: format!("{} ({letter}:)", if own.is_empty() { usual } else { own }), path: root.into(), kind })
    };
    letters.filter_map(place).collect()
}

#[cfg(not(windows))]
fn disks() -> Vec<Place> {
    let folder = if cfg!(target_os = "macos") { "/Volumes" } else { "/media" };
    let mut found: Vec<Place> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|item| Place { name: item.file_name().to_string_lossy().into_owned(), path: item.path(), kind: Kind::Disk })
        .filter(|place| !place.name.starts_with('.'))
        .collect();
    if found.is_empty() {
        found.push(Place { name: "Computer".into(), path: "/".into(), kind: Kind::Disk });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_a_folder_without_hidden_files() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("sub")).unwrap();
        for name in ["part.ipt", ".hidden", "~$part.sldprt"] {
            fs::write(folder.path().join(name), "12345").unwrap();
        }
        let mut found = list(folder.path()).unwrap();
        found.entries.sort_by(|a, b| a.name.cmp(&b.name));
        let seen: Vec<_> = found.entries.iter().map(|entry| (entry.name.as_str(), entry.is_folder, entry.size)).collect();
        assert_eq!(seen, [("part.ipt", false, 5), ("sub", true, 0)]);
        assert_eq!(found.parent.as_deref(), folder.path().parent());
        assert!(!found.is_cut && found.entries[0].modified > 1_600_000_000_000);
    }

    #[test]
    fn searches_the_folders_below() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("a/b")).unwrap();
        for name in ["Pump housing.ipt", "a/pump.stp", "a/b/HOUSING of pump.pdf", "a/b/other.txt"] {
            fs::write(folder.path().join(name), "").unwrap();
        }
        let names = |words: &str| -> Vec<String> { search(folder.path(), words, || true).unwrap().entries.into_iter().map(|entry| entry.name).collect() };
        assert_eq!(names("pump housing"), ["Pump housing.ipt", "HOUSING of pump.pdf"]);
        assert_eq!(names("b"), ["b"]);
        assert!(search(folder.path(), "pump", || false).unwrap().is_cut);
    }

    #[test]
    fn says_what_is_wrong_with_a_path() {
        let gone = std::env::temp_dir().join("not there 7f3a");
        assert!(list(&gone).unwrap_err().contains("not there any more"));
        assert!(list(Path::new("a/b")).unwrap_err().contains("whole path"));
        assert!(entry(&gone).is_err());
    }

    #[test]
    fn never_takes_the_place_of_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let name = Path::new("plan.pdf");
        assert_eq!(free_path(folder.path(), name), folder.path().join("plan.pdf"));
        fs::write(folder.path().join("plan.pdf"), "").unwrap();
        fs::write(folder.path().join("plan (1).pdf"), "").unwrap();
        assert_eq!(free_path(folder.path(), name), folder.path().join("plan (2).pdf"));
    }

    #[test]
    fn has_places_to_start() {
        let places = places();
        assert!(places.iter().any(|place| place.kind == Kind::Home));
        assert!(places.iter().any(|place| place.kind == Kind::Disk));
    }
}
