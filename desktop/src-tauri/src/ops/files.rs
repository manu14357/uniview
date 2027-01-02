//! What the system can do to a single file. Nothing in here takes the place of a file that is there.
//!
//! Inside of `ops` all paths are in the form that `exact` gives; `shown` turns them back for the page.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read};
#[cfg(windows)]
use std::path::Component;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::Host;
use crate::item::Progress;

/// The ending of files that are not complete yet.
pub const PART: &str = "uniview-part";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Folder,
    File,
    Link,
    /// Something that only looks like a file, such as a pipe.
    Other,
}

pub fn kind_of(about: &Metadata) -> Kind {
    if about.is_symlink() {
        Kind::Link
    } else if about.is_dir() {
        Kind::Folder
    } else if about.is_file() {
        Kind::File
    } else {
        Kind::Other
    }
}

/// The bytes that copying it takes.
pub fn size_of(about: &Metadata) -> u64 {
    if kind_of(about) == Kind::File {
        about.len()
    } else {
        0
    }
}

/// A file or folder that was looked at. Links are not followed.
pub struct Found {
    pub path: PathBuf,
    pub about: Metadata,
}

impl Found {
    pub fn at(path: &Path) -> io::Result<Found> {
        Ok(Found { path: path.to_path_buf(), about: fs::symlink_metadata(path)? })
    }
}

/// Everything in a folder, and the first thing that went wrong with a piece of it.
pub fn read(folder: &Path) -> io::Result<(Vec<Found>, Option<io::Error>)> {
    let mut found = Vec::new();
    let mut problem = None;
    for entry in fs::read_dir(folder)? {
        match entry.and_then(|entry| Ok(Found { about: entry.metadata()?, path: entry.path() })) {
            Ok(item) => found.push(item),
            Err(error) => problem = problem.or(Some(error)),
        }
    }
    Ok((found, problem))
}

pub fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| shown(path).to_string_lossy().into_owned(), |name| name.to_string_lossy().into_owned())
}

/// The folder that something is in. A drive is in itself.
pub fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// Whether something has this path, be it a link that leads nowhere. If in doubt, yes.
pub fn is_there(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory))
}

/// The path in the form that Windows takes as it is. From the usual form it drops dots and spaces at the end of a name,
/// and would take another file than the one that was meant. This one can also be longer.
#[cfg(windows)]
pub fn exact(path: &Path) -> PathBuf {
    use std::ffi::OsString;
    use std::path::Prefix;
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else { return path.to_path_buf() };
    let start = match prefix.kind() {
        Prefix::Disk(letter) => OsString::from(format!("\\\\?\\{}:", char::from(letter))),
        Prefix::UNC(server, share) => {
            let mut start = OsString::from("\\\\?\\UNC\\");
            start.push(server);
            start.push("\\");
            start.push(share);
            start
        }
        _ => return path.to_path_buf(),
    };
    joined(start, components)
}

#[cfg(not(windows))]
pub fn exact(path: &Path) -> PathBuf {
    path.to_path_buf()
}

/// The path as the user knows it.
#[cfg(windows)]
pub fn shown(path: &Path) -> PathBuf {
    use std::ffi::OsString;
    use std::path::Prefix;
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else { return path.to_path_buf() };
    let start = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => OsString::from(format!("{}:", char::from(letter))),
        Prefix::VerbatimUNC(server, share) => {
            let mut start = OsString::from("\\\\");
            start.push(server);
            start.push("\\");
            start.push(share);
            start
        }
        _ => return path.to_path_buf(),
    };
    joined(start, components)
}

#[cfg(not(windows))]
pub fn shown(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(windows)]
fn joined(mut path: std::ffi::OsString, components: std::path::Components) -> PathBuf {
    let mut names = Vec::new();
    for component in components {
        match component {
            Component::Normal(name) => names.push(name),
            Component::ParentDir => {
                names.pop();
            }
            _ => {}
        }
    }
    if names.is_empty() {
        path.push("\\");
    }
    for name in names {
        path.push("\\");
        path.push(name);
    }
    path.into()
}

pub fn in_text(path: &Path) -> String {
    shown(path).to_string_lossy().into_owned()
}

/// The same for two paths that only differ in large and small letters.
pub fn key(path: &Path) -> String {
    in_text(path).to_lowercase()
}

/// The pieces of a path, without regard to large and small letters.
fn pieces(path: &Path) -> Vec<String> {
    shown(path).components().map(|piece| piece.as_os_str().to_string_lossy().to_lowercase()).collect()
}

/// Whether the path is the folder itself or below it, as far as their names tell.
pub fn is_within(path: &Path, folder: &Path) -> bool {
    pieces(path).starts_with(&pieces(folder))
}

/// The paths that are not below another one of them, each once. What is done to a folder is done to all in it.
pub fn outermost(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let keys: HashSet<String> = paths.iter().map(|path| key(path)).collect();
    let mut seen = HashSet::new();
    let is_outer = |path: &PathBuf| !path.ancestors().skip(1).any(|above| keys.contains(&key(above)));
    paths.into_iter().filter(|path| seen.insert(key(path)) && is_outer(path)).collect()
}

/// The drive, and the number that the file has on it.
#[cfg(windows)]
pub(super) fn identity(path: &Path, follows: bool) -> Option<(u64, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    let flags = if follows { FILE_FLAG_BACKUP_SEMANTICS } else { FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT };
    let file = fs::OpenOptions::new().access_mode(0).custom_flags(flags).open(path).ok()?;
    let mut about: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut about) } == 0 {
        return None;
    }
    let number = (u64::from(about.nFileIndexHigh) << 32) | u64::from(about.nFileIndexLow);
    Some((u64::from(about.dwVolumeSerialNumber), number))
}

#[cfg(not(windows))]
pub(super) fn identity(path: &Path, follows: bool) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let about = if follows { fs::metadata(path) } else { fs::symlink_metadata(path) }.ok()?;
    Some((about.dev(), about.ino()))
}

/// Some servers do not number their files: then nothing can be said.
fn is_same(a: Option<(u64, u64)>, b: Option<(u64, u64)>) -> bool {
    a.is_some_and(|(_, number)| number != 0) && a == b
}

/// Whether two paths lead to one and the same file, for example by the letter of a network drive and by its server.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    a == b || (cfg!(windows) && key(a) == key(b)) || is_same(identity(a, false), identity(b, false))
}

pub fn is_same_folder(a: &Path, b: &Path) -> bool {
    a == b || is_same(identity(a, true), identity(b, true))
}

/// Whether two folders are on the same drive, if that can be told.
pub fn is_same_drive(a: &Path, b: &Path) -> Option<bool> {
    Some(identity(a, true)?.0 == identity(b, true)?.0)
}

/// A folder that files go to, with all that it is in.
pub struct Target {
    pieces: Vec<String>,
    above: Vec<Option<(u64, u64)>>,
}

impl Target {
    pub fn new(path: &Path) -> Target {
        Target { pieces: pieces(path), above: path.ancestors().map(|above| identity(above, true)).collect() }
    }

    /// Whether it is the folder itself or somewhere below it, also by way of links and other names of its drive.
    pub fn is_in(&self, folder: &Path) -> bool {
        let own = identity(folder, false);
        self.pieces.starts_with(&pieces(folder)) || self.above.iter().any(|above| is_same(own, *above))
    }
}

#[cfg(windows)]
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "macos")]
fn c_path(path: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

/// Gives something another path on the same drive. Fails with `AlreadyExists` if that one is taken.
#[cfg(windows)]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let (from, to) = (wide(from), wide(to));
    // Without flags it neither replaces anything nor copies to another drive.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (old, new) = (c_path(from)?, c_path(to)?);
    if unsafe { libc::renamex_np(old.as_ptr(), new.as_ptr(), libc::RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        // Not every drive can do that, for example one of another computer.
        Some(libc::ENOTSUP | libc::EINVAL | libc::ENOSYS) => rename_checked(from, to),
        _ => Err(error),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    rename_checked(from, to)
}

#[cfg(not(windows))]
fn rename_checked(from: &Path, to: &Path) -> io::Result<()> {
    if is_there(to) {
        return Err(ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

/// Another program, often one that looks for viruses, can hold a new file for a moment.
pub fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    for wait in [10, 40, 150, 400] {
        match rename_any(from, to) {
            Err(error) if is_in_use(&error) => std::thread::sleep(Duration::from_millis(wait)),
            result => return result,
        }
    }
    rename_any(from, to)
}

/// As `rename_new`, but the new name can also be the old one with other large and small letters.
pub fn rename_any(from: &Path, to: &Path) -> io::Result<()> {
    match rename_new(from, to) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists && from != to && key(from) == key(to) && is_same_file(from, to) => {
            let between = part_path(folder_of(from), &name_of(from));
            rename_new(from, &between)?;
            rename_new(&between, to).inspect_err(|_| drop(rename_new(&between, from)))
        }
        result => result,
    }
}

/// Denied, used by another program, or locked by one.
fn is_in_use(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// Whether a rename failed because the new path is on another drive.
pub fn crosses_drives(error: &io::Error, from: &Path, to: &Path) -> bool {
    let is_elsewhere = || is_same_drive(folder_of(from), folder_of(to)) == Some(false);
    error.kind() == ErrorKind::CrossesDevices || (error.kind() == ErrorKind::PermissionDenied && is_elsewhere())
}

/// A path for something that is not complete yet. No other one is the same: it has the number of this program and a count.
pub fn part_path(folder: &Path, name: &str) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let start: String = name.chars().take(40).collect();
    folder.join(format!("~{start}-{:x}-{:x}.{PART}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)))
}

/// Something of our own under a temporary name. It is removed unless it was given its real one.
pub struct Part {
    pub path: PathBuf,
    pub is_settled: bool,
}

impl Part {
    pub fn new(path: PathBuf) -> Part {
        Part { path, is_settled: false }
    }

    /// An empty folder.
    pub fn folder(folder: &Path, name: &str) -> io::Result<Part> {
        let path = part_path(folder, name);
        fs::create_dir(&path)?;
        Ok(Part::new(path))
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.is_settled {
            let _ = remove_all(&self.path);
        }
    }
}

/// Copies a file to a path that is free, with its times and attributes. False if it was ended before its end.
#[cfg(windows)]
pub fn copy_file(from: &Path, to: &Path, size: u64, progress: &dyn Progress) -> io::Result<bool> {
    use std::cell::Cell;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{CopyFileExW, COPY_FILE_FAIL_IF_EXISTS, PROGRESS_CANCEL, PROGRESS_CONTINUE};

    struct Watch<'a> {
        progress: &'a dyn Progress,
        size: u64,
        told: Cell<u64>,
        is_ended: Cell<bool>,
    }

    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn hears(_: i64, done: i64, _: i64, _: i64, _: u32, _: u32, _: HANDLE, _: HANDLE, watch: *const c_void) -> u32 {
        let watch = unsafe { &*(watch as *const Watch<'_>) };
        // What a file has beside its contents counts here too.
        let done = (done.max(0) as u64).min(watch.size);
        let before = watch.told.get();
        if done > before {
            watch.told.set(done);
            watch.progress.bytes(done - before);
        }
        if watch.progress.goes_on() {
            return PROGRESS_CONTINUE;
        }
        watch.is_ended.set(true);
        PROGRESS_CANCEL
    }

    let watch = Watch { progress, size, told: Cell::new(0), is_ended: Cell::new(false) };
    let about = &watch as *const Watch<'_> as *const c_void;
    let (from, to) = (wide(from), wide(to));
    if unsafe { CopyFileExW(from.as_ptr(), to.as_ptr(), Some(hears), about, std::ptr::null_mut(), COPY_FILE_FAIL_IF_EXISTS) } == 0 {
        let error = io::Error::last_os_error();
        return if watch.is_ended.get() { Ok(false) } else { Err(error) };
    }
    if size > watch.told.get() {
        progress.bytes(size - watch.told.get());
    }
    Ok(true)
}

#[cfg(not(windows))]
pub fn copy_file(from: &Path, to: &Path, _size: u64, progress: &dyn Progress) -> io::Result<bool> {
    use std::io::Write;
    #[cfg(target_os = "macos")]
    {
        /// The link itself and not what it leads to.
        const CLONE_NOFOLLOW: u32 = 1;
        let (source, copy) = (c_path(from)?, c_path(to)?);
        // On the same drive both can share their contents until one is changed, which takes no time.
        if unsafe { libc::clonefile(source.as_ptr(), copy.as_ptr(), CLONE_NOFOLLOW) } == 0 {
            progress.bytes(_size);
            return Ok(true);
        }
    }
    let mut source = File::open(from)?;
    let about = source.metadata()?;
    let mut copy = fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let mut buffer = vec![0; 1 << 20];
    loop {
        if !progress.goes_on() {
            return Ok(false);
        }
        let count = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        copy.write_all(&buffer[..count])?;
        progress.bytes(count as u64);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // Tags and comments of the Finder. Not every drive can keep them.
        unsafe { libc::fcopyfile(source.as_raw_fd(), copy.as_raw_fd(), std::ptr::null_mut(), libc::COPYFILE_METADATA) };
    }
    let _ = copy.set_permissions(about.permissions());
    if let Ok(modified) = about.modified() {
        let _ = copy.set_times(fs::FileTimes::new().set_modified(modified));
    }
    Ok(true)
}

/// Copies a link as a link, with the path that it leads to as it is.
#[cfg(windows)]
pub fn copy_link(from: &Path, about: &Metadata, to: &Path) -> io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file, FileTypeExt};
    let leads_to = fs::read_link(from)?;
    if about.file_type().is_symlink_dir() {
        symlink_dir(leads_to, to)
    } else {
        symlink_file(leads_to, to)
    }
}

#[cfg(not(windows))]
pub fn copy_link(from: &Path, _: &Metadata, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

/// What was moved to another drive keeps the time when it was made. A copy is new.
#[cfg(windows)]
pub fn keep_created(about: &Metadata, path: &Path) {
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_WRITE_ATTRIBUTES};
    let Ok(created) = about.created() else { return };
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    if let Ok(file) = fs::OpenOptions::new().access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(flags).open(path) {
        let _ = file.set_times(fs::FileTimes::new().set_created(created));
    }
}

#[cfg(not(windows))]
pub fn keep_created(_: &Metadata, _: &Path) {}

/// Gives a folder the time and attributes of the one it was copied from. Done last, since each file in it changes its time.
#[cfg(windows)]
pub fn finish_folder(about: &Metadata, path: &Path) {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES};
    /// Read-only, hidden, and of the system. Folders with a picture of their own need them.
    const KEPT: u32 = 1 | 2 | 4;
    if let Ok(modified) = about.modified() {
        if let Ok(folder) = fs::OpenOptions::new().access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path) {
            let _ = folder.set_times(fs::FileTimes::new().set_modified(modified));
        }
    }
    let attributes = about.file_attributes() & KEPT;
    if attributes != 0 {
        unsafe { SetFileAttributesW(wide(path).as_ptr(), attributes) };
    }
}

#[cfg(not(windows))]
pub fn finish_folder(about: &Metadata, path: &Path) {
    let Ok(folder) = File::open(path) else { return };
    if let Ok(modified) = about.modified() {
        let _ = folder.set_times(fs::FileTimes::new().set_modified(modified));
    }
    let _ = folder.set_permissions(about.permissions());
}

/// Removes a file, an empty folder, or a link and not what it leads to. Also one that is read-only.
pub fn remove_one(path: &Path, about: &Metadata) -> io::Result<()> {
    let remove = || if is_folder_to_system(about) { fs::remove_dir(path) } else { fs::remove_file(path) };
    match remove() {
        #[cfg(windows)]
        Err(error) if error.kind() == ErrorKind::PermissionDenied && about.permissions().readonly() => {
            let kept = about.permissions();
            let mut changed = kept.clone();
            #[allow(clippy::permissions_set_readonly_false)]
            changed.set_readonly(false);
            fs::set_permissions(path, changed)?;
            remove().inspect_err(|_| drop(fs::set_permissions(path, kept)))
        }
        result => result,
    }
}

/// On Windows a link to a folder is removed as a folder is.
#[cfg(windows)]
fn is_folder_to_system(about: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
    about.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0
}

#[cfg(not(windows))]
fn is_folder_to_system(about: &Metadata) -> bool {
    about.is_dir()
}

/// Removes something temporary of our own with all that is in it. Links are not followed.
pub fn remove_all(path: &Path) -> io::Result<()> {
    let item = match Found::at(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        item => item?,
    };
    if kind_of(&item.about) == Kind::Folder {
        for child in read(path)?.0 {
            remove_all(&child.path)?;
        }
    }
    remove_one(path, &item.about)
}

/// Counts what is below a folder.
pub fn count(folder: &Path, host: &dyn Host) {
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        if host.is_ended() {
            return;
        }
        let (mut files, mut bytes) = (0, 0);
        for item in read(&folder).map(|(found, _)| found).unwrap_or_default() {
            if kind_of(&item.about) == Kind::Folder {
                waiting.push(item.path);
            } else {
                files += 1;
                bytes += size_of(&item.about);
            }
        }
        host.adds(files, bytes);
    }
}

const BLOCK: usize = 1 << 20;
const SECTOR: usize = 4096;

/// Memory that begins where a drive can write to it without a detour.
struct Block {
    bytes: Vec<u8>,
    start: usize,
    is_at_end: bool,
}

impl Block {
    fn new() -> Block {
        let bytes = vec![0; BLOCK + SECTOR];
        let start = bytes.as_ptr().align_offset(SECTOR).min(SECTOR);
        Block { bytes, start, is_at_end: false }
    }

    /// The next piece of a file, empty after its end.
    fn fill(&mut self, file: &mut File) -> io::Result<&[u8]> {
        let room = &mut self.bytes[self.start..self.start + BLOCK];
        let mut filled = 0;
        while filled < BLOCK && !self.is_at_end {
            match file.read(&mut room[filled..]) {
                Ok(0) => self.is_at_end = true,
                Ok(count) => filled += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                // Read from the drive itself, only the last piece of a file is not a whole one, and Windows reads nothing after it.
                Err(error) if cfg!(windows) && filled % SECTOR != 0 && error.raw_os_error() == Some(87) => self.is_at_end = true,
                Err(error) => return Err(error),
            }
        }
        Ok(&room[..filled])
    }
}

/// Opens a file so that it comes from the drive, and not from what the system still remembers of it.
#[cfg(windows)]
fn open_from_drive(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_NO_BUFFERING;
    fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_NO_BUFFERING).open(path).or_else(|_| File::open(path))
}

#[cfg(not(windows))]
fn open_from_drive(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1) };
    }
    Ok(file)
}

/// Whether two files have the same contents; `None` if it was ended before.
pub fn is_same_content(source: &Path, copy: &Path, progress: &dyn Progress) -> io::Result<Option<bool>> {
    let (mut source, mut copy) = (File::open(source)?, open_from_drive(copy)?);
    let (mut first, mut second) = (Block::new(), Block::new());
    loop {
        if !progress.goes_on() {
            return Ok(None);
        }
        let (a, b) = (first.fill(&mut source)?, second.fill(&mut copy)?);
        if a != b {
            return Ok(Some(false));
        }
        if a.is_empty() {
            return Ok(Some(true));
        }
    }
}

pub fn in_words(error: &io::Error, path: &Path) -> String {
    let name = name_of(path);
    #[cfg(windows)]
    match error.raw_os_error() {
        Some(32 | 33) => return format!("“{name}” is open in another program. Close it there and try again."),
        Some(1314) => return format!("“{name}” is a link, and Windows lets only administrators make links."),
        Some(223) => return format!("“{name}” is too large for this drive."),
        Some(19) => return "The drive is write-protected.".into(),
        _ => {}
    }
    match error.kind() {
        ErrorKind::NotFound => format!("“{name}” is not there any more, or its drive is not connected."),
        ErrorKind::PermissionDenied => format!("You may not change “{name}”, or another program uses it."),
        ErrorKind::AlreadyExists => format!("There is already something named “{name}”."),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "The drive is full. Make some room on it and try again.".into(),
        ErrorKind::FileTooLarge => format!("“{name}” is too large for this drive."),
        ErrorKind::ReadOnlyFilesystem => "The drive is write-protected.".into(),
        ErrorKind::DirectoryNotEmpty => format!("“{name}” still has files in it."),
        _ => format!("“{name}”: {error}"),
    }
}

/// Knows what the computer needs. That is not moved, renamed or deleted.
pub struct Guard {
    /// These, and what they are in.
    folders: Vec<Vec<String>>,
    /// These, and all in them.
    system: Vec<Vec<String>>,
    /// Where folders really are. By way of a link they have another path.
    real: HashMap<PathBuf, PathBuf>,
}

impl Guard {
    pub fn new() -> Guard {
        let home = std::env::home_dir();
        let of_variables = |names: &[&str]| names.iter().filter_map(std::env::var_os).map(PathBuf::from).collect::<Vec<_>>();
        let (mut folders, system) = if cfg!(windows) {
            (
                of_variables(&["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "PUBLIC", "APPDATA", "LOCALAPPDATA"]),
                of_variables(&["SystemRoot"]),
            )
        } else {
            let names = ["/Applications", "/Library", "/Users", "/Volumes", "/etc", "/home", "/opt", "/private/etc", "/private/var", "/tmp", "/var"];
            let mut folders: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
            folders.extend(home.as_ref().map(|home| home.join("Library")));
            (folders, ["/System", "/bin", "/dev", "/sbin", "/usr"].iter().map(PathBuf::from).collect())
        };
        folders.extend(home);
        let pieces_of = |folders: Vec<PathBuf>| -> Vec<Vec<String>> {
            folders.iter().filter(|folder| folder.is_absolute()).map(|folder| pieces(folder)).collect()
        };
        Guard { folders: pieces_of(folders), system: pieces_of(system), real: HashMap::new() }
    }

    /// Says why something has to stay as it is.
    pub fn check(&mut self, path: &Path) -> Result<(), String> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(format!("“{}” is a whole drive. UniView does not move, rename or delete drives.", name_of(path)));
        };
        let real = self.real.entry(parent.to_path_buf()).or_insert_with(|| fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf())).join(name);
        // Each folder there is a drive.
        let is_drive = cfg!(target_os = "macos") && folder_of(&real) == Path::new("/Volumes");
        let is_needed = |path: &[String]| {
            self.folders.iter().chain(&self.system).any(|folder| folder.starts_with(path)) || self.system.iter().any(|folder| path.starts_with(folder))
        };
        if is_drive || is_needed(&pieces(path)) || is_needed(&pieces(&real)) {
            return Err(format!("“{}” belongs to the system. UniView leaves it as it is.", name_of(path)));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Goes;
    impl Progress for Goes {
        fn goes_on(&self) -> bool {
            true
        }
        fn bytes(&self, _: u64) {}
        fn starts(&self, _: &Path) {}
        fn file_done(&self) {}
    }

    #[cfg(windows)]
    #[test]
    fn turns_paths_around() {
        for (usual, own) in [
            (r"C:\a\b.stp", r"\\?\C:\a\b.stp"),
            (r"C:\", r"\\?\C:\"),
            (r"\\server\share\a. ", r"\\?\UNC\server\share\a. "),
            (r"\\server\share\", r"\\?\UNC\server\share\"),
        ] {
            assert_eq!(exact(Path::new(usual)).to_str(), Some(own));
            assert_eq!(shown(Path::new(own)).to_str(), Some(usual));
            assert_eq!(exact(Path::new(own)).to_str(), Some(own));
        }
        assert_eq!(exact(Path::new(r"C:\a\..\b/c")).to_str(), Some(r"\\?\C:\b\c"));
        assert_eq!(exact(Path::new(r"C:\a")).parent().and_then(Path::to_str), Some(r"\\?\C:\"));
        assert_eq!(exact(Path::new(r"C:\")).parent(), None);
    }

    /// In the usual form of the path, Windows would take the other file.
    #[cfg(windows)]
    #[test]
    fn tells_a_dot_at_the_end_apart() {
        let folder = tempfile::tempdir().unwrap();
        let root = exact(folder.path());
        fs::write(root.join("a"), "without").unwrap();
        fs::write(root.join("a."), "with").unwrap();
        let item = Found::at(&exact(&folder.path().join("a."))).unwrap();
        remove_one(&item.path, &item.about).unwrap();
        assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "without");
        assert!(!is_there(&root.join("a.")));
    }

    #[test]
    fn never_renames_onto_something() {
        let folder = tempfile::tempdir().unwrap();
        let root = exact(folder.path());
        let (a, b) = (root.join("a.txt"), root.join("b.txt"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        assert_eq!(rename_new(&a, &b).unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert_eq!((fs::read_to_string(&a).unwrap(), fs::read_to_string(&b).unwrap()), ("a".into(), "b".into()));
        rename_any(&a, &root.join("A.txt")).unwrap();
        let mut names: Vec<_> = read(&root).unwrap().0.iter().map(|item| name_of(&item.path)).collect();
        names.sort();
        assert_eq!(names, ["A.txt", "b.txt"]);
    }

    #[test]
    fn compares_contents() {
        let folder = tempfile::tempdir().unwrap();
        let root = exact(folder.path());
        let (a, b) = (root.join("a"), root.join("b"));
        for size in [0, 1, SECTOR, SECTOR + 1, BLOCK, BLOCK + SECTOR, BLOCK + 7] {
            let mut bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            fs::write(&a, &bytes).unwrap();
            fs::write(&b, &bytes).unwrap();
            assert_eq!(is_same_content(&a, &b, &Goes).unwrap(), Some(true), "{size}");
            fs::write(&b, [bytes.as_slice(), b"x"].concat()).unwrap();
            assert_eq!(is_same_content(&a, &b, &Goes).unwrap(), Some(false), "{size} and one more");
            if let Some(last) = bytes.last_mut() {
                *last ^= 1;
                fs::write(&b, &bytes).unwrap();
                assert_eq!(is_same_content(&a, &b, &Goes).unwrap(), Some(false), "{size} with another end");
            }
        }
    }

    #[test]
    fn leaves_what_the_computer_needs() {
        let mut guard = Guard::new();
        let home = std::env::home_dir().unwrap();
        for needed in home.ancestors() {
            assert!(guard.check(&exact(needed)).is_err(), "{needed:?}");
        }
        if let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from) {
            assert!(guard.check(&exact(&windows)).is_err());
            assert!(guard.check(&exact(&windows.join("System32"))).is_err());
        }
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(guard.check(&exact(folder.path())), Ok(()));
    }

    #[test]
    fn knows_a_folder_below_another() {
        let folder = tempfile::tempdir().unwrap();
        let root = exact(folder.path());
        fs::create_dir_all(root.join("a").join("b")).unwrap();
        fs::create_dir(root.join("ab")).unwrap();
        let a = root.join("a");
        assert!(Target::new(&a).is_in(&a) && Target::new(&a.join("b")).is_in(&a));
        assert!(!Target::new(&root.join("ab")).is_in(&a) && !Target::new(&root).is_in(&a));
        assert!(is_same_folder(&a, &a) && !is_same_folder(&a, &root));
    }

    #[test]
    fn keeps_the_outermost() {
        let paths = ["r/a/b", "r/a", "r/c", "r/A", "r/ab"].map(PathBuf::from).to_vec();
        assert_eq!(outermost(paths), ["r/a", "r/c", "r/ab"].map(PathBuf::from));
    }
}
