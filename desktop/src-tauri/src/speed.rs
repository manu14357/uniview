//! How fast this computer is with files. It makes files of its own in a temporary folder, works on them with the same
//! code as the rest of the app, and removes them again.
//!
//! The files were made a moment ago, so the system still has them in its memory: this is how fast folders are that
//! were looked at before, and not how fast the drive itself is. A copy counts as done when the system has taken
//! it, and some of it may still be on its way to the drive.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use rayon::prelude::*;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::item::{self, Progress};
use crate::{ops, scan};

/// The quick ones are done so often, and the time in the middle counts.
const TIMES: usize = 3;
/// The large file is left out when there is less room than this.
const LEAST_ROOM: u64 = 1 << 30;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Speed {
    name: &'static str,
    /// How many files it was done with.
    files: usize,
    ms: f64,
}

/// What it is done with.
struct Amounts {
    /// Empty files in one folder, and as many in several folders.
    many: usize,
    folders: usize,
    /// Files of 4 KB.
    small: usize,
    /// Bytes of the large file.
    large: u64,
}

const USUAL: Amounts = Amounts { many: 5_000, folders: 50, small: 500, large: 256 << 20 };

/// Times this computer, and tells each result by the event `speed`.
#[tauri::command]
pub async fn test_speed(app: AppHandle) -> Result<Vec<Speed>, String> {
    let work = move || {
        run(&std::env::temp_dir(), &USUAL, |speed| {
            let _ = app.emit("speed", speed);
        })
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "The test did not finish. Try again.".to_string())?
}

/// A new folder that is removed in the end, also when something fails.
struct Own(PathBuf);

const OWN: &str = "uniview-speed-";

/// Removes what stayed there when the app was ended in the middle of a test.
pub fn tidy() {
    tidy_in(&std::env::temp_dir());
}

fn tidy_in(place: &Path) {
    for folder in fs::read_dir(place).into_iter().flatten().flatten() {
        let name = folder.file_name().to_string_lossy().into_owned();
        let is_own = name.strip_prefix(OWN).is_some_and(|rest| rest.len() == 16 && rest.bytes().all(|letter| letter.is_ascii_hexdigit()));
        if is_own && folder.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(folder.path());
        }
    }
}

impl Own {
    fn new(place: &Path) -> io::Result<Self> {
        for _ in 0..16 {
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).map_err(io::Error::other)?;
            let path = place.join(format!("{OWN}{:016x}", u64::from_le_bytes(bytes)));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Nobody ends it, and only the time counts.
struct Quiet;

impl Progress for Quiet {
    fn goes_on(&self) -> bool {
        true
    }
    fn bytes(&self, _: u64) {}
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {}
}

fn in_words(error: io::Error) -> String {
    match error.kind() {
        ErrorKind::StorageFull => "There is not enough room on the drive for the test.".into(),
        _ => format!("The files for the test could not be made or removed: {error}"),
    }
}

/// The milliseconds that some work takes.
fn timed(work: impl FnOnce() -> Result<(), String>) -> Result<f64, String> {
    let started = Instant::now();
    work()?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

/// The time in the middle: one that was held up by something else does not count.
fn middle(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times.get(times.len() / 2).copied().unwrap_or(0.0)
}

/// Does all of it in a new folder in `place`.
fn run(place: &Path, amounts: &Amounts, mut tell: impl FnMut(&Speed)) -> Result<Vec<Speed>, String> {
    let own = Own::new(place).map_err(in_words)?;
    let [list, search, small, copies] = ["list", "search", "small", "copies"].map(|name| own.0.join(name));
    let mut made = 0;
    let mut all = Vec::new();
    let mut add = |name: &'static str, files: usize, ms: f64| {
        let speed = Speed { name, files, ms };
        tell(&speed);
        all.push(speed);
    };

    // Reading the folder and making it ready for the page. What the page does with it then is not in it.
    make_files(&list, amounts.many, &[])?;
    made += amounts.many;
    let times: Result<Vec<f64>, String> = (0..TIMES).map(|_| timed(|| list_folder(&list))).collect();
    add("List a folder", amounts.many, middle(times?));

    // No list of names is kept: each search reads the folders again.
    let folders: Vec<PathBuf> = (0..amounts.folders).map(|number| search.join(format!("folder {number}"))).collect();
    let each = amounts.many / amounts.folders.max(1);
    folders.iter().try_for_each(|folder| make_files(folder, each, &[]))?;
    made += each * folders.len();
    let times: Result<Vec<f64>, String> = (0..TIMES).map(|_| timed(|| search_names(&search, each * folders.len()))).collect();
    add("Search names", each * folders.len(), middle(times?));

    // Each time into another folder, as if it were the first.
    make_files(&small, amounts.small, &[7; 4096])?;
    made += amounts.small;
    let mut times = Vec::new();
    for number in 0..TIMES {
        let target = copies.join(number.to_string());
        fs::create_dir_all(&target).map_err(in_words)?;
        times.push(timed(|| ops::copy_all(std::slice::from_ref(&small), &target, &Quiet))?);
        made += amounts.small;
    }
    add("Copy small files", amounts.small, middle(times));

    if free_room(&own.0).is_none_or(|free| free >= LEAST_ROOM) {
        let large = own.0.join("large.bin");
        write_large(&large, amounts.large).map_err(in_words)?;
        let target = copies.join("large");
        fs::create_dir_all(&target).map_err(in_words)?;
        let ms = timed(|| ops::copy_all(std::slice::from_ref(&large), &target, &Quiet))?;
        made += 2;
        add("Copy a large file", 1, ms);
    }

    // For good, and not into the Recycle Bin: that would be full of them.
    let ms = timed(|| delete(&own.0).map_err(in_words))?;
    add("Delete", made, ms);
    Ok(all)
}

/// Makes a folder with so many files in it. Several at a time: making them is not measured.
fn make_files(folder: &Path, count: usize, content: &[u8]) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(in_words)?;
    (0..count).into_par_iter().try_for_each(|number| fs::write(folder.join(format!("file {number}.txt")), content)).map_err(in_words)
}

/// As the page gets a folder: in the order of the names, and packed.
fn list_folder(folder: &Path) -> Result<(), String> {
    let (items, what) = scan::read(folder, false)?;
    std::hint::black_box(item::pack(folder, &items, what, 0.0));
    Ok(())
}

/// As the page searches: in all folders below, for a word in the names that some of the files have.
fn search_names(folder: &Path, most: usize) -> Result<(), String> {
    let query = scan::Query { words: "77".into(), ..Default::default() };
    let found = scan::search(folder, &query, false, most, &AtomicBool::new(false), &|_: usize, _: usize| {})?;
    std::hint::black_box(found);
    Ok(())
}

/// Empties a folder, several of the folders in it at a time.
fn delete(folder: &Path) -> io::Result<()> {
    let mut folders = Vec::new();
    for item in fs::read_dir(folder)? {
        let path = item?.path();
        // The folders in these are as large as they are themselves.
        let has_folders = path.ends_with("search") || path.ends_with("copies");
        if has_folders {
            for inner in fs::read_dir(&path)? {
                folders.push(inner?.path());
            }
        } else if path.is_dir() {
            folders.push(path);
        } else {
            fs::remove_file(path)?;
        }
    }
    folders.par_iter().try_for_each(fs::remove_dir_all)?;
    fs::remove_dir_all(folder)
}

/// Writes a file that no drive can make smaller, and waits until it is on the drive, so that this does not slow down the copy.
fn write_large(path: &Path, size: u64) -> io::Result<()> {
    const STEP: u64 = 1 << 20;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut block = Vec::with_capacity(STEP as usize);
    while block.len() < STEP as usize {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        block.extend_from_slice(&state.to_le_bytes());
    }
    let mut file = File::create_new(path)?;
    let mut left = size;
    while left > 0 {
        // No two blocks are the same.
        block[..8].copy_from_slice(&left.to_le_bytes());
        let count = left.min(STEP);
        file.write_all(&block[..count as usize])?;
        left -= count;
    }
    file.sync_all()
}

/// The bytes that are free for the user on the drive of a folder, if the system tells.
#[cfg(windows)]
fn free_room(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free = 0u64;
    let is_told = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0;
    is_told.then_some(free)
}

#[cfg(target_os = "macos")]
fn free_room(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut about: libc::statvfs = unsafe { std::mem::zeroed() };
    let is_told = unsafe { libc::statvfs(path.as_ptr(), &mut about) } == 0;
    is_told.then(|| u64::from(about.f_bavail).saturating_mul(about.f_frsize))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn free_room(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_all_and_leaves_nothing() {
        let place = tempfile::tempdir().unwrap();
        let amounts = Amounts { many: 60, folders: 6, small: 20, large: (1 << 20) + 5 };
        let mut told = Vec::new();
        let all = run(place.path(), &amounts, |speed| told.push(speed.name)).unwrap();
        let seen: Vec<(&str, usize)> = all.iter().map(|speed| (speed.name, speed.files)).filter(|(name, _)| !name.contains("large")).collect();
        let deleted = 60 + 60 + 20 * 4 + if told.contains(&"Copy a large file") { 2 } else { 0 };
        assert_eq!(seen, [("List a folder", 60), ("Search names", 60), ("Copy small files", 20), ("Delete", deleted)]);
        assert_eq!(told.len(), all.len());
        assert!(all.iter().all(|speed| speed.ms > 0.0));
        assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);
    }

    #[test]
    fn removes_its_folder_when_something_fails() {
        let place = tempfile::tempdir().unwrap();
        let failed = (|| -> Result<(), String> {
            let own = Own::new(place.path()).map_err(in_words)?;
            make_files(&own.0.join("a"), 3, b"a")?;
            Err("failed".into())
        })();
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);
        assert!(run(&place.path().join("gone"), &USUAL, |_| ()).is_err());
    }

    #[test]
    fn makes_a_large_file_of_any_size() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("large.bin");
        write_large(&path, (2 << 20) + 3).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), (2 << 20) + 3);
    }

    #[test]
    fn takes_the_time_in_the_middle() {
        assert_eq!(middle(vec![9.0, 1.0, 2.0]), 2.0);
        assert_eq!(middle(Vec::new()), 0.0);
    }

    #[test]
    fn removes_only_what_is_its_own() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["uniview-speed-0123456789abcdef", "uniview-speed-mine", "other"] {
            fs::create_dir(folder.path().join(name)).unwrap();
            fs::write(folder.path().join(name).join("a.txt"), "a").unwrap();
        }
        tidy_in(folder.path());
        let mut left: Vec<_> = fs::read_dir(folder.path()).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["other", "uniview-speed-mine"]);
    }
}
