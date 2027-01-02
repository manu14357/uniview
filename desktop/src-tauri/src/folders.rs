//! What a file or folder is, and where to start. Looking never changes a file: all that does is in `ops`.

use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::index::Root;
use crate::item::{self, Item};
use crate::{archive, drives, remote};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_folder: bool,
    pub size: u64,
    /// In milliseconds since 1970, as in JavaScript.
    pub modified: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<u64>,
    pub is_hidden: bool,
    pub is_link: bool,
    pub is_read_only: bool,
    /// Its content is only in the cloud.
    pub is_online: bool,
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
    /// What is on the desktop of everybody who uses this computer.
    SharedDesktop,
    Documents,
    Downloads,
    Pictures,
    Cloud,
}

/// The name of a file or folder, or the whole path for a drive.
pub(crate) fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

pub(crate) fn in_words(error: &io::Error, path: &Path) -> String {
    let name = name_of(path);
    match error.kind() {
        io::ErrorKind::NotFound => format!("“{name}” is not there any more, or its drive is not connected."),
        io::ErrorKind::PermissionDenied => format!("You may not look into “{name}”."),
        _ => format!("“{name}” could not be read: {error}"),
    }
}

pub(crate) fn milliseconds(time: io::Result<SystemTime>) -> u64 {
    time.ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_millis() as u64)
}

pub(crate) fn described(name: String, about: &Metadata) -> Item {
    let is_folder = about.is_dir();
    let flags = [
        (is_folder, item::FOLDER),
        (about.is_symlink(), item::LINK),
        (is_hidden(&name, about), item::HIDDEN),
        // On a folder it only says that the folder has an icon of its own.
        (!is_folder && about.permissions().readonly(), item::READ_ONLY),
        (!is_folder && is_online(about), item::ONLINE),
    ];
    Item {
        name,
        size: if is_folder { 0 } else { about.len() },
        modified: milliseconds(about.modified()),
        created: milliseconds(about.created()),
        flags: flags.iter().filter(|(is_so, _)| *is_so).fold(0, |all, (_, flag)| all | flag),
    }
}

fn of(item: Item, path: PathBuf) -> Entry {
    let flags = item.flags;
    let has = |flag: u8| flags & flag != 0;
    Entry {
        name: item.name,
        path,
        is_folder: has(item::FOLDER),
        size: item.size,
        modified: item.modified,
        created: (item.created > 0).then_some(item.created),
        is_hidden: has(item::HIDDEN),
        is_link: has(item::LINK),
        is_read_only: has(item::READ_ONLY),
        is_online: has(item::ONLINE),
    }
}

pub fn entry(path: &Path) -> Result<Entry, String> {
    if remote::is_remote(path) {
        return remote::entry(path).map(|(item, path)| of(item, path));
    }
    if let Some((archive, inside)) = archive::split(path).filter(|(_, inside)| !inside.is_empty()) {
        return entry_in(&archive, &inside, path);
    }
    let about = fs::symlink_metadata(path).map_err(|error| in_words(&error, path))?;
    let is_link = about.is_symlink();
    let about = if is_link { fs::metadata(path).map_err(|error| in_words(&error, path))? } else { about };
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut item = described(name_of(&path), &about);
    if is_link {
        item.flags |= item::LINK;
    }
    if path.file_name().is_none() {
        // Windows marks the root of each drive as hidden.
        item.flags &= !item::HIDDEN;
    }
    Ok(of(item, path))
}

/// A file or folder inside of an archive.
fn entry_in(archive: &Path, inside: &str, path: &Path) -> Result<Entry, String> {
    let (folder, name) = inside.rsplit_once('/').unwrap_or(("", inside));
    let found = archive::list(archive, folder)?.into_iter().find(|item| item.name == name);
    let item = found.ok_or_else(|| format!("“{name}” is not in “{}” any more.", name_of(archive)))?;
    Ok(of(item, path.to_path_buf()))
}

/// Files of programs and of the system, as the Explorer and the Finder leave them out.
fn is_hidden(name: &str, about: &Metadata) -> bool {
    #[cfg(windows)]
    let is_marked = {
        use std::os::windows::fs::MetadataExt;
        has_hidden_attribute(about.file_attributes())
    };
    #[cfg(target_os = "macos")]
    let is_marked = {
        use std::os::macos::fs::MetadataExt;
        /// `UF_HIDDEN`, as the Library of a user has it.
        const HIDDEN: u32 = 0x8000;
        about.st_flags() & HIDDEN != 0
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let is_marked = {
        let _ = about;
        false
    };
    is_marked || has_hidden_name(name)
}

/// A file of OneDrive or iCloud that is not on this computer. To look at it is free, but to read it downloads it.
pub(crate) fn is_online(about: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        has_online_attribute(about.file_attributes())
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        /// `SF_DATALESS`
        const DATALESS: u32 = 0x4000_0000;
        about.st_flags() & DATALESS != 0
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = about;
        false
    }
}

/// For tests: the mark of a file that is not on this computer.
#[cfg(all(test, windows))]
pub(crate) fn mark_online(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_OFFLINE};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_OFFLINE) }, 0);
}

#[cfg(windows)]
pub(crate) fn has_online_attribute(attributes: u32) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN};
    attributes & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN) != 0
}

#[cfg(windows)]
pub(crate) fn has_hidden_attribute(attributes: u32) -> bool {
    const HIDDEN: u32 = 2;
    const SYSTEM: u32 = 4;
    attributes & (HIDDEN | SYSTEM) != 0
}

/// CAD programs mark the file of an opened document with `~$`. A dot in front hides a file everywhere but on Windows.
pub(crate) fn has_hidden_name(name: &str) -> bool {
    // Also what is only half copied yet.
    name.starts_with("~$") || name.ends_with(".uniview-part") || (cfg!(not(windows)) && name.starts_with('.'))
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
    let mut disks: Vec<drives::Drive> = drives::known().into_iter().filter(|drive| drive.kind != drives::Kind::Removable).collect();
    disks.sort_by_key(|drive| drive.kind == drives::Kind::Network);
    disks.into_iter().map(|drive| Root { is_shared: drive.kind == drives::Kind::Network, path: drive.path }).collect()
}

/// Where the system keeps a folder of the user. People and OneDrive move them, so that a guess can be wrong: an empty
/// folder of the same name may have stayed in the other place.
#[cfg(windows)]
fn known(kind: Kind) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_PublicDesktop, SHGetKnownFolderPath,
    };
    let id = match kind {
        Kind::Desktop => FOLDERID_Desktop,
        Kind::SharedDesktop => FOLDERID_PublicDesktop,
        Kind::Documents => FOLDERID_Documents,
        Kind::Downloads => FOLDERID_Downloads,
        Kind::Pictures => FOLDERID_Pictures,
        Kind::Home | Kind::Cloud => return None,
    };
    let mut text = std::ptr::null_mut();
    let is_known = unsafe { SHGetKnownFolderPath(&id, 0, std::ptr::null_mut(), &mut text) } >= 0;
    let path = (is_known && !text.is_null()).then(|| {
        let length = (0..).take_while(|at| unsafe { *text.add(*at) } != 0).count();
        PathBuf::from(std::ffi::OsString::from_wide(unsafe { std::slice::from_raw_parts(text, length) }))
    });
    unsafe { CoTaskMemFree(text.cast()) };
    path
}

#[cfg(not(windows))]
fn known(_: Kind) -> Option<PathBuf> {
    None
}

/// The folder that the system names, or else the one with the usual name.
fn place_of(known: Option<PathBuf>, home: &Path, name: &str) -> Option<PathBuf> {
    known.into_iter().chain([home.join(name)]).find(|path| path.is_dir())
}

/// What OneDrive keeps, for each account.
fn clouds() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for name in ["OneDriveConsumer", "OneDriveCommercial", "OneDrive"] {
        let path = std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute() && path.is_dir());
        found.extend(path.filter(|path| !found.contains(path)));
    }
    found
}

fn has_visible(folder: &Path) -> bool {
    fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| entry.metadata().is_ok_and(|about| !is_hidden(&entry.file_name().to_string_lossy(), &about)))
}

/// The folders of the user. The drives have a list of their own, in `drives`.
pub fn places() -> Vec<Place> {
    let mut places = Vec::new();
    let Some(home) = std::env::home_dir() else { return places };
    let folders = [("Desktop", Kind::Desktop), ("Documents", Kind::Documents), ("Downloads", Kind::Downloads), ("Pictures", Kind::Pictures)];
    for (name, kind) in folders {
        if let Some(path) = place_of(known(kind), &home, name) {
            places.push(Place { name: name.into(), path, kind });
        }
        // The screen shows both as one. Most programs put their icons there for all users of the computer.
        if kind == Kind::Desktop {
            if let Some(path) = known(Kind::SharedDesktop).filter(|path| has_visible(path)) {
                places.push(Place { name: "Desktop of all users".into(), path, kind: Kind::SharedDesktop });
            }
        }
    }
    places.extend(clouds().into_iter().map(|path| Place { name: name_of(&path), path, kind: Kind::Cloud }));
    // By the name of the user, as the system has it: the first page is called Home already.
    places.push(Place { name: name_of(&home), path: home, kind: Kind::Home });
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_a_file_is() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("~$part.sldprt");
        fs::write(&path, "12345").unwrap();
        let found = entry(&path).unwrap();
        assert_eq!((found.name.as_str(), found.size, found.is_folder), ("~$part.sldprt", 5, false));
        assert!(found.is_hidden && !found.is_link && !found.is_read_only && found.modified > 1_600_000_000_000);
        assert!(entry(folder.path()).unwrap().is_folder);
        assert!(entry(&folder.path().join("gone")).unwrap_err().contains("not there any more"));
    }

    #[test]
    fn a_drive_is_not_hidden() {
        let folder = tempfile::tempdir().unwrap();
        let root = entry(folder.path().ancestors().last().unwrap()).unwrap();
        assert!(root.is_folder && !root.is_hidden && !root.name.is_empty());
    }

    #[test]
    fn takes_the_folders_that_the_system_names() {
        let home = tempfile::tempdir().unwrap();
        // An empty one that OneDrive left behind is not the desktop.
        fs::create_dir_all(home.path().join("OneDrive/Desktop")).unwrap();
        fs::create_dir(home.path().join("Desktop")).unwrap();
        fs::create_dir(home.path().join("Moved")).unwrap();
        assert_eq!(place_of(Some(home.path().join("Moved")), home.path(), "Desktop"), Some(home.path().join("Moved")));
        assert_eq!(place_of(Some(home.path().join("gone")), home.path(), "Desktop"), Some(home.path().join("Desktop")));
        assert_eq!(place_of(None, home.path(), "Desktop"), Some(home.path().join("Desktop")));
        assert_eq!(place_of(None, home.path(), "Pictures"), None);
    }

    #[test]
    #[cfg(windows)]
    fn asks_windows_for_them() {
        for kind in [Kind::Desktop, Kind::Documents, Kind::Downloads, Kind::Pictures] {
            let Some(path) = known(kind) else { continue };
            assert!(path.is_absolute());
            if path.is_dir() {
                assert!(places().iter().any(|place| place.kind == kind && place.path == path), "{path:?}");
            }
        }
        assert_eq!(known(Kind::Home), None);
    }

    #[test]
    fn sees_whether_there_is_something_to_see() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!has_visible(folder.path()) && !has_visible(&folder.path().join("gone")));
        fs::write(folder.path().join("~$a.docx"), "").unwrap();
        assert!(!has_visible(folder.path()));
        fs::write(folder.path().join("a.lnk"), "").unwrap();
        assert!(has_visible(folder.path()));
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
        assert!(places().iter().any(|place| place.kind == Kind::Home));
    }
}
