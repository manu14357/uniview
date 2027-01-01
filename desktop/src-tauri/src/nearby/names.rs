//! Where received files go: names that are good on this computer, and paths that are free and lead nowhere else.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const LONGEST_PATH: usize = 4096;
/// In units of UTF-16, as Windows and macOS count them.
const LONGEST_PIECE: usize = 255;
const MOST_TRIES: u32 = 100_000;

/// The path of a received file below the folder for them. `None` if it would lead elsewhere, or nowhere.
pub fn local(path: &str, is_windows: bool) -> Option<PathBuf> {
    if path.len() > LONGEST_PATH || path.contains(['\\', '\0']) {
        return None;
    }
    let mut out = PathBuf::new();
    for (at, piece) in path.split('/').enumerate() {
        let is_drive = at == 0 && matches!(piece.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic());
        if matches!(piece, "" | "." | "..") || is_drive || piece.encode_utf16().count() > LONGEST_PIECE {
            return None;
        }
        out.push(good_name(piece, is_windows));
    }
    Some(out)
}

/// Windows forbids some names that other systems have. It reads `.. ` as `..`, and `a:b` as something hidden in the file `a`.
fn good_name(piece: &str, is_windows: bool) -> String {
    if !is_windows {
        return piece.to_owned();
    }
    let mut name: String = piece.chars().map(|letter| if letter < ' ' || "<>:\"/\\|?*".contains(letter) { '_' } else { letter }).collect();
    if name.ends_with(['.', ' ']) {
        name.pop();
        name.push('_');
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let is_port = ["COM", "LPT"].iter().any(|start| {
        let mut rest = stem.strip_prefix(start).unwrap_or_default().chars();
        matches!((rest.next(), rest.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
    });
    if is_port || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        name.insert(0, '_');
    }
    name
}

/// The first is the name itself, the second `a (2).stp`. A folder has no ending, and neither has `.git`.
pub fn numbered(name: &str, number: u32, is_folder: bool) -> String {
    if number == 1 {
        return name.to_owned();
    }
    let (stem, ending) = match name.rfind('.') {
        Some(at) if at > 0 && !is_folder => name.split_at(at),
        _ => (name, ""),
    };
    format!("{stem} ({number}){ending}")
}

/// Makes a file, and never takes the place of another one.
pub fn new_file(path: &Path) -> io::Result<(PathBuf, fs::File)> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for number in 1..MOST_TRIES {
        let path = path.with_file_name(numbered(&name, number, false));
        match fs::File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            // Windows says this when there is a folder of that name.
            Err(error) if error.kind() == ErrorKind::PermissionDenied && path.is_dir() => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Brings something that is complete into a folder, under its name or one beside it that is free. Gives the name.
pub fn settle(from: &Path, folder: &Path) -> io::Result<String> {
    let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let is_folder = fs::symlink_metadata(from)?.is_dir();
    for number in 1..MOST_TRIES {
        let name = numbered(&name, number, is_folder);
        let to = folder.join(&name);
        if is_there(&to) {
            continue;
        }
        match move_new(from, &to, is_folder) {
            Ok(()) => return Ok(name),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// If in doubt, yes.
fn is_there(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

/// Another program, often one that looks for viruses, can hold new files for a moment.
fn move_new(from: &Path, to: &Path, is_folder: bool) -> io::Result<()> {
    for wait in [10, 50, 200, 500, 1000] {
        match rename_new(from, to) {
            Err(error) if is_in_use(&error) => std::thread::sleep(Duration::from_millis(wait)),
            result => return result,
        }
    }
    match rename_new(from, to) {
        // A folder does not move while one file in it is held. Its other files do.
        Err(error) if is_in_use(&error) && is_folder => {
            fs::create_dir(to)?;
            move_pieces(from, to).inspect_err(|_| drop(fs::remove_dir_all(to)))
        }
        result => result,
    }
}

fn move_pieces(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        move_new(&entry.path(), &to.join(entry.file_name()), entry.file_type()?.is_dir())?;
    }
    fs::remove_dir(from)
}

/// Denied, used by another program, or locked by one.
fn is_in_use(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// In the form that Windows takes at any length.
#[cfg(windows)]
fn wide(path: &Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = std::path::absolute(path)?.as_os_str().encode_wide().collect();
    let slash = u16::from(b'\\');
    let (start, rest) = match path.as_slice() {
        // It begins with `\\?\` or `\\.\` already.
        [a, b, c, d, ..] if [*a, *b, *d] == [slash; 3] && [u16::from(b'?'), u16::from(b'.')].contains(c) => ("", &path[..]),
        [a, b, rest @ ..] if [*a, *b] == [slash; 2] => (r"\\?\UNC\", rest),
        _ => (r"\\?\", &path[..]),
    };
    Ok(start.encode_utf16().chain(rest.iter().copied()).chain([0]).collect())
}

/// Gives something another path on the same drive. Fails with `AlreadyExists` if that one is taken.
#[cfg(windows)]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let (from, to) = (wide(from)?, wide(to)?);
    // Without flags it neither replaces anything nor copies to another drive.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let c_path = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
        let (old, new) = (c_path(from)?, c_path(to)?);
        if unsafe { libc::renamex_np(old.as_ptr(), new.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        // Not every drive can do that, for example one of another computer.
        if !matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL | libc::ENOSYS)) {
            return Err(error);
        }
    }
    if is_there(to) {
        return Err(ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

/// The bytes that are free for the user on the drive of a folder, if the system tells.
#[cfg(windows)]
pub fn free_room(folder: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path = wide(folder).ok()?;
    let mut free = 0u64;
    let is_told = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0;
    is_told.then_some(free)
}

#[cfg(target_os = "macos")]
pub fn free_room(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut about: libc::statvfs = unsafe { std::mem::zeroed() };
    let is_told = unsafe { libc::statvfs(path.as_ptr(), &mut about) } == 0;
    is_told.then(|| u64::from(about.f_bavail).saturating_mul(about.f_frsize))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn free_room(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_that_lead_elsewhere_are_not_taken() {
        for bad in ["", "/", "/etc/passwd", "..", "../a", "a/../b", "a/..", "a//b", "a/", "./a", "C:/a", "c:", "..\\a", "\\\\server\\a", "a\\b", "a\0"] {
            assert_eq!(local(bad, true), None, "{bad}");
            assert_eq!(local(bad, false), None, "{bad}");
        }
        assert_eq!(local(&"x".repeat(256), true), None);
        assert_eq!(local(&"x/".repeat(3000), true), None);
        assert_eq!(local("a/b c/ü.stp", true), Some(Path::new("a").join("b c").join("ü.stp")));
    }

    #[test]
    fn names_are_made_good_for_windows() {
        let named = |name: &str| local(name, true).unwrap().to_string_lossy().into_owned();
        // Something hidden in another file, a path of a drive, and what Windows would read as `..`.
        assert_eq!(named("a.txt:evil.exe"), "a.txt_evil.exe");
        assert_eq!(named("C:a"), "C_a");
        assert_eq!((named(".. "), named("..."), named("a.")), (".._".into(), ".._".into(), "a_".into()));
        for device in ["CON", "nul.txt", "Com1", "lpt9.a.b", "COM¹", "aux .txt"] {
            assert_eq!(named(device), format!("_{device}"));
        }
        assert_eq!((named("common"), named("com10"), named("con1")), ("common".into(), "com10".into(), "con1".into()));
        assert_eq!(local("a:b", false), Some(PathBuf::from("a:b")));
    }

    #[test]
    fn nothing_takes_the_place_of_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        for path in [&from, &to] {
            fs::create_dir(path).unwrap();
        }
        fs::write(to.join("a.stp"), "old").unwrap();
        fs::create_dir(to.join("v1.2")).unwrap();
        fs::write(from.join("a.stp"), "new").unwrap();
        fs::create_dir(from.join("v1.2")).unwrap();
        fs::write(from.join("v1.2").join("b"), "b").unwrap();
        assert_eq!(settle(&from.join("a.stp"), &to).unwrap(), "a (2).stp");
        assert_eq!(settle(&from.join("v1.2"), &to).unwrap(), "v1.2 (2)");
        assert_eq!(fs::read_to_string(to.join("a.stp")).unwrap(), "old");
        assert_eq!(fs::read_to_string(to.join("a (2).stp")).unwrap(), "new");
        assert!(to.join("v1.2 (2)").join("b").is_file());
        assert_eq!(fs::read_dir(&from).unwrap().count(), 0);
        assert_eq!(rename_new(&to.join("a (2).stp"), &to.join("a.stp")).unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert!(new_file(&to.join("a.stp")).unwrap().0.ends_with("a (3).stp"));
        assert!(new_file(&to.join("v1.2")).unwrap().0.ends_with("v1 (2).2"));
    }

    #[test]
    fn moves_a_folder_piece_by_piece() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::create_dir_all(from.join("deep")).unwrap();
        fs::write(from.join("deep").join("a"), "a").unwrap();
        fs::create_dir(&to).unwrap();
        move_pieces(&from, &to).unwrap();
        assert!(to.join("deep").join("a").is_file() && !from.exists());
    }
}
