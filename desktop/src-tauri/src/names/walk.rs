//! Reads the disks beside everything else: with few threads, and behind all other work of the computer.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::UNIX_EPOCH;

use super::table::Names;
use crate::item::{FOLDER, HIDDEN, LINK};
use crate::{folders, scan};

/// Does some work so that the processor first does what others want of it.
/// Never while the names are locked: a search would wait for it.
#[cfg(windows)]
fn quietly<T>(work: impl FnOnce() -> T) -> T {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST, THREAD_PRIORITY_NORMAL};
    // Not the background mode of Windows: with that the disk answers a hundred times slower, even when nobody else needs it.
    let is_quiet = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) } != 0;
    let done = work();
    if is_quiet {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL) };
    }
    done
}

#[cfg(target_os = "macos")]
fn quietly<T>(work: impl FnOnce() -> T) -> T {
    // It stays so for the thread, which does nothing else.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
    work()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn quietly<T>(work: impl FnOnce() -> T) -> T {
    work()
}

/// At most half of the processor, so that nobody notices.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |count| count.get() / 2).clamp(1, 4)
}

/// When something in a folder came, went or got another name, in nanoseconds since 1970. None if it is not there.
pub fn modified_of(folder: &Path) -> Option<u64> {
    let about = fs::symlink_metadata(folder).ok()?;
    let time = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    // 0 stands for a folder that was not read.
    Some(u64::try_from(time.as_nanos()).unwrap_or(u64::MAX).max(1))
}

/// What is at a path now, with the same flags that `scan` gives. None if nothing is.
pub fn flags_of(path: &Path) -> Option<u8> {
    let about = fs::symlink_metadata(path).ok()?;
    let flags = folders::described(folders::name_of(path), &about).flags & (FOLDER | HIDDEN | LINK);
    Some(if leads_to_a_folder(&about) { flags | FOLDER } else { flags })
}

/// Windows marks links to folders by itself: nothing has to be asked of where they lead.
#[cfg(windows)]
fn leads_to_a_folder(about: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const DIRECTORY: u32 = 0x10;
    about.file_attributes() & DIRECTORY != 0
}

#[cfg(not(windows))]
fn leads_to_a_folder(_: &fs::Metadata) -> bool {
    false
}

/// What is in a folder, and its time right before. None if it is not there or may not be read.
/// `known`: with this time nothing has changed in it, and it is not read.
pub fn read(folder: &Path, known: u64) -> Option<(u64, Option<Vec<(String, u8)>>)> {
    quietly(|| {
        let modified = modified_of(folder)?;
        if modified == known {
            return Some((modified, None));
        }
        let mut items = Vec::new();
        scan::each_in(folder, |item| {
            items.push((item.name, item.flags));
            true
        })
        .ok()?;
        Some((modified, Some(items)))
    })
}

/// Goes through these folders and all below them, and reads those whose time is not the one that is known.
/// `tell` is called after each. False if it was ended before it was through.
pub fn walk(names: &RwLock<Names>, first: Vec<u32>, goes_on: &(dyn Fn() -> bool + Sync), tell: &(dyn Fn() + Sync)) -> bool {
    let first: Vec<(u32, PathBuf)> = {
        let names = names.read().unwrap();
        first.into_iter().filter(|folder| !names.folder(*folder).is_closed).map(|folder| (folder, names.folder_path(folder).into())).collect()
    };
    let look = |(folder, path): (u32, PathBuf)| -> Vec<(u32, PathBuf)> {
        let known = names.read().unwrap().folder(folder).modified;
        let Some((modified, items)) = read(&path, known) else { return Vec::new() };
        let below = if let Some(items) = items {
            // Only this is done while the names are locked, folder by folder.
            let mut names = names.write().unwrap();
            let change = names.fill(folder, modified, &items);
            change.gone.into_iter().for_each(|gone| names.strike(gone));
            names.folders_in(folder)
        } else {
            names.read().unwrap().folders_in(folder)
        };
        tell();
        below.into_iter().map(|(below, name)| (below, path.join(name))).collect()
    };
    // The newest first: so only few folders wait at a time.
    scan::work_off(first, threads(), true, goes_on, &look);
    goes_on()
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::paths;
    use super::*;

    fn walked(names: &RwLock<Names>) {
        let roots = names.read().unwrap().roots().to_vec();
        assert!(walk(names, roots, &|| true, &|| ()));
    }

    #[test]
    fn finds_all_and_later_only_what_changed() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_path_buf();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/one.txt"), "1").unwrap();
        fs::write(root.join("two.txt"), "2").unwrap();
        let names = RwLock::new(Names::default());
        names.write().unwrap().set_roots(&[root.to_string_lossy().into_owned()]);
        walked(&names);
        let text = |path: PathBuf| path.components().collect::<PathBuf>().to_string_lossy().into_owned();
        assert_eq!(paths(&names.read().unwrap()), [text(root.clone()), text(root.join("a")), text(root.join("a/b")), text(root.join("a/b/one.txt")), text(root.join("two.txt"))]);
        let before = names.read().unwrap().changes;
        walked(&names);
        assert_eq!(names.read().unwrap().changes, before);

        fs::remove_dir_all(root.join("a")).unwrap();
        fs::write(root.join("three.txt"), "3").unwrap();
        walked(&names);
        assert_eq!(paths(&names.read().unwrap()), [text(root.clone()), text(root.join("three.txt")), text(root.join("two.txt"))]);
    }

    #[test]
    fn says_what_is_at_a_path_as_a_folder_does() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("sub")).unwrap();
        fs::write(folder.path().join("~$a.sldprt"), "").unwrap();
        let (_, items) = read(folder.path(), 0).unwrap();
        for (name, flags) in items.unwrap() {
            assert_eq!(flags_of(&folder.path().join(&name)), Some(flags & (FOLDER | HIDDEN | LINK)), "{name}");
        }
        assert_eq!(flags_of(&folder.path().join("gone")), None);
        assert!(read(&folder.path().join("gone"), 0).is_none());
        let modified = modified_of(folder.path()).unwrap();
        assert_eq!(read(folder.path(), modified), Some((modified, None)));
    }
}
