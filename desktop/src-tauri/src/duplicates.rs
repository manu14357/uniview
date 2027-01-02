//! Finds files with the same content below some folders. First by their size, then by a checksum of their two ends,
//! and then of all that is in them, so that of most files nothing or little is read.
//!
//! Nothing is changed here. Before the page lets go of a copy, `check_duplicates` compares it byte by byte with the
//! one that stays.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::hash::Hash;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use blake2::digest::consts::U32;
use blake2::{Blake2b, Digest};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::item::{Item, HIDDEN, LINK, ONLINE};
use crate::{drives, folders, scan};

/// So much of the beginning and of the end of a file tells most of them apart.
const END: u64 = 64 << 10;
const BLOCK: usize = 1 << 20;
/// Those that free the most come first, and nobody looks at more.
const MOST_GROUPS: usize = 10_000;
/// Others use a network drive too, and a disk that has to move its head gets slower with each reader.
const FEW_READERS: usize = 2;

const STOPPED: &str = "The search was stopped.";

// ── For the page ───────────────────────────────────────────────────────────

/// Files with the same content, as `Twins` of the page.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    /// Of each of them.
    size: u64,
    files: Vec<Twin>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Twin {
    path: PathBuf,
    name: String,
    modified: u64,
    created: u64,
    /// The same file is in other places too (a hard link). Without this name of it, it still takes its room.
    has_other_names: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Duplicates {
    /// The ones that take the most room first.
    groups: Vec<Group>,
    /// All files that were compared.
    files: u64,
    /// These are only in the cloud. To read them would download them.
    online: u64,
    /// Files and folders that could not be read.
    unread: u64,
    /// Files that were changed in the meantime.
    changed: u64,
    is_cut: bool,
    ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Step {
    Looking,
    /// The ends of files with the same size.
    Comparing,
    Reading,
    /// Once more, before some of them go.
    Checking,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    id: u64,
    step: Step,
    files: u64,
    /// 0 while it is not known.
    all_files: u64,
    bytes: u64,
    all_bytes: u64,
    current: &'a Path,
}

/// A file that stays, and its copies that are to go.
#[derive(Debug, Deserialize)]
pub struct Set {
    keep: PathBuf,
    copies: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Checked {
    /// Byte by byte the same as the one that stays.
    same: Vec<PathBuf>,
    /// Changed, gone, not to be read, or one and the same file.
    other: Vec<PathBuf>,
}

/// The searches that go on, by the numbers that the page gave them.
#[derive(Default)]
pub struct Running(scan::Stops);

/// Looks for files with the same content below these folders. Smaller ones than `least` bytes are left out.
#[tauri::command]
pub async fn find_duplicates(app: AppHandle, id: u64, paths: Vec<PathBuf>, least: u64, shows_hidden: bool) -> Result<Duplicates, String> {
    crate::remote::refuse_any(&paths)?;
    crate::remote::refuse_any(&paths)?;
    followed(app, id, move |work| find(paths, least, shows_hidden, work)).await
}

// Not async, so that it comes at once and after what it stops.
#[tauri::command]
pub fn stop_duplicates(app: AppHandle, id: u64) {
    app.state::<Running>().0.stop(id);
}

/// Compares copies with the files that stay, right before they go to the Recycle Bin.
#[tauri::command]
pub async fn check_duplicates(app: AppHandle, id: u64, sets: Vec<Set>) -> Result<Checked, String> {
    crate::remote::refuse_any(sets.iter().flat_map(|set| set.copies.iter().chain([&set.keep])))?;
    followed(app, id, move |work| check(sets, work)).await
}

/// Which of these are not there any more.
#[tauri::command]
pub async fn gone_files(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let is_gone = |path: &PathBuf| !crate::remote::is_remote(path) && fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound);
    crate::beside(move || paths.into_iter().filter(is_gone).collect()).await
}

/// Runs work that the page can stop, and tells it how far that is.
async fn followed<T: Send + 'static>(app: AppHandle, id: u64, run: impl FnOnce(&Work) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let is_stopped = app.state::<Running>().0.begin(id);
    let (teller, own) = (app.clone(), is_stopped.clone());
    let all = move || {
        let tell = |step: Step, [files, all_files, bytes, all_bytes]: [u64; 4], current: &Path| {
            let _ = teller.emit("duplicates", Progress { id, step, files, all_files, bytes, all_bytes, current });
        };
        run(&Work::new(&own, &tell))
    };
    let done = crate::beside(all).await;
    app.state::<Running>().0.end(id, &is_stopped);
    done?
}

type Tell<'a> = &'a (dyn Fn(Step, [u64; 4], &Path) + Sync);

/// How far it is, and whether it is to go on.
struct Work<'a> {
    is_stopped: &'a AtomicBool,
    tell: Tell<'a>,
    told: Mutex<Instant>,
    files: AtomicU64,
    all_files: AtomicU64,
    bytes: AtomicU64,
    all_bytes: AtomicU64,
}

impl<'a> Work<'a> {
    fn new(is_stopped: &'a AtomicBool, tell: Tell<'a>) -> Self {
        let none = || AtomicU64::new(0);
        Self { is_stopped, tell, told: Mutex::new(Instant::now()), files: none(), all_files: none(), bytes: none(), all_bytes: none() }
    }

    fn goes_on(&self) -> bool {
        !self.is_stopped.load(Ordering::Relaxed)
    }

    fn begin(&self, files: u64, bytes: u64) {
        for (count, value) in [(&self.files, 0), (&self.all_files, files), (&self.bytes, 0), (&self.all_bytes, bytes)] {
            count.store(value, Ordering::Relaxed);
        }
    }

    fn add(&self, step: Step, files: u64, bytes: u64, current: &Path) {
        self.files.fetch_add(files, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
        // Who finds it taken goes on: another thread is telling just now.
        if let Ok(mut told) = self.told.try_lock() {
            if told.elapsed() >= scan::TELL {
                *told = Instant::now();
                (self.tell)(step, [&self.files, &self.all_files, &self.bytes, &self.all_bytes].map(|count| count.load(Ordering::Relaxed)), current);
            }
        }
    }
}

// ── Reading ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct Found {
    path: PathBuf,
    size: u64,
    modified: u64,
    created: u64,
}

/// Why a file is left out.
#[derive(Debug, PartialEq)]
enum Left {
    Online,
    Changed,
    Unread,
    Stopped,
}

impl From<io::Error> for Left {
    fn from(error: io::Error) -> Self {
        if error.kind() == ErrorKind::NotFound { Left::Changed } else { Left::Unread }
    }
}

/// A checksum so long that two files never have the same by chance.
type Sum = [u8; 32];
type Hasher = Blake2b<U32>;

/// The disk, the number of the file on it, and how many names it has.
type Identity = (u64, u64, u64);

#[cfg(windows)]
fn identity_of(file: &File) -> Option<Identity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let mut about: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut about) } == 0 {
        return None;
    }
    let number = (u64::from(about.nFileIndexHigh) << 32) | u64::from(about.nFileIndexLow);
    // Some servers do not number their files.
    (number != 0).then_some((u64::from(about.dwVolumeSerialNumber), number, u64::from(about.nNumberOfLinks)))
}

#[cfg(not(windows))]
fn identity_of(file: &File) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    let about = file.metadata().ok()?;
    Some((about.dev(), about.ino(), about.nlink()))
}

/// Opens a file, which does not download it yet, and looks whether it can be read.
fn open(path: &Path) -> Result<(File, fs::Metadata), Left> {
    let file = File::open(path)?;
    let about = file.metadata()?;
    if folders::is_online(&about) {
        return Err(Left::Online);
    }
    if about.is_file() { Ok((file, about)) } else { Err(Left::Changed) }
}

/// Opens a file as it was when it was found.
fn open_found(found: &Found) -> Result<File, Left> {
    let (file, about) = open(&found.path)?;
    if is_as_found(found, &about) { Ok(file) } else { Err(Left::Changed) }
}

fn is_as_found(found: &Found, about: &fs::Metadata) -> bool {
    about.len() == found.size && folders::milliseconds(about.modified()) == found.modified
}

/// Fills the whole room, or as much as there is until the end of the file.
fn fill(file: &mut File, room: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < room.len() {
        match file.read(&mut room[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// The checksum of the two ends of a file. One that is not longer than these is read whole.
fn sum_of_ends(found: &Found) -> Result<(Sum, Option<Identity>), Left> {
    let mut file = open_found(found)?;
    let mut hasher = Hasher::new();
    let mut room = vec![0; (2 * END).min(found.size) as usize];
    let mut count = 0;
    if found.size <= 2 * END {
        count += fill(&mut file, &mut room)?;
    } else {
        let (first, last) = room.split_at_mut(END as usize);
        count += fill(&mut file, first)?;
        file.seek(SeekFrom::Start(found.size - END))?;
        count += fill(&mut file, last)?;
    }
    if count != room.len() || !is_as_found(found, &file.metadata()?) {
        return Err(Left::Changed);
    }
    hasher.update(&room);
    Ok((hasher.finalize().into(), identity_of(&file)))
}

/// The checksum of all that is in a file.
fn sum_of_all(found: &Found, work: &Work) -> Result<Sum, Left> {
    let mut file = open_found(found)?;
    let mut hasher = Hasher::new();
    let mut room = vec![0; BLOCK];
    let mut all = 0;
    loop {
        if !work.goes_on() {
            return Err(Left::Stopped);
        }
        let count = fill(&mut file, &mut room)?;
        if count == 0 {
            break;
        }
        hasher.update(&room[..count]);
        all += count as u64;
        work.add(Step::Reading, 0, count as u64, &found.path);
    }
    if all == found.size && is_as_found(found, &file.metadata()?) { Ok(hasher.finalize().into()) } else { Err(Left::Changed) }
}

/// So many read at the same time without being slower for it.
fn readers(paths: &[PathBuf]) -> usize {
    let is_slow = |path: &PathBuf| drives::kind_of(path) != drives::Kind::Disk || has_moving_head(path);
    if paths.iter().any(is_slow) { FEW_READERS } else { scan::threads_for(paths) }
}

/// Asks a disk whether it turns. That needs no rights, and wakes no disk.
#[cfg(windows)]
fn has_moving_head(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Component, Prefix};
    use windows_sys::Win32::System::IO::DeviceIoControl;
    /// `IOCTL_STORAGE_QUERY_PROPERTY`
    const ASK: u32 = 0x2d_1400;
    /// `StorageDeviceSeekPenaltyProperty`
    const MOVES: u32 = 7;

    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else { return false };
    let Ok(disk) = fs::OpenOptions::new().access_mode(0).share_mode(7).open(format!(r"\\.\{}:", char::from(letter))) else { return false };
    let question = [MOVES, 0, 0];
    // `DEVICE_SEEK_PENALTY_DESCRIPTOR`: the third number has the answer.
    let mut answer = [0u32; 3];
    let mut length = 0;
    let is_known = unsafe {
        DeviceIoControl(
            disk.as_raw_handle(),
            ASK,
            question.as_ptr().cast(),
            std::mem::size_of_val(&question) as u32,
            answer.as_mut_ptr().cast(),
            std::mem::size_of_val(&answer) as u32,
            &mut length,
            std::ptr::null_mut(),
        )
    } != 0;
    is_known && length >= 9 && answer[2] & 0xff != 0
}

/// Macs have had none for years.
#[cfg(not(windows))]
fn has_moving_head(_: &Path) -> bool {
    false
}

// ── Finding ────────────────────────────────────────────────────────────────

/// The same for two paths that only differ in large and small letters.
fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Folders that are not below another one of them, each once.
fn outermost(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let keys: HashSet<String> = paths.iter().map(|path| key(path)).collect();
    let mut seen = HashSet::new();
    paths.into_iter().filter(|path| seen.insert(key(path)) && !path.ancestors().skip(1).any(|above| keys.contains(&key(above)))).collect()
}

/// Counts of what is left out.
#[derive(Default)]
struct Counts {
    online: AtomicU64,
    unread: AtomicU64,
    changed: AtomicU64,
}

impl Counts {
    fn add(&self, left: &Left) {
        match left {
            Left::Online => &self.online,
            Left::Changed => &self.changed,
            Left::Unread => &self.unread,
            Left::Stopped => return,
        }
        .fetch_add(1, Ordering::Relaxed);
    }
}

/// All files below these folders that come into question.
fn files_below(paths: &[PathBuf], least: u64, shows_hidden: bool, counts: &Counts, work: &Work) -> Result<Vec<Found>, String> {
    let found: Mutex<Vec<Found>> = Mutex::default();
    let problem: Mutex<Option<String>> = Mutex::default();
    let goes_on = || work.goes_on();
    let look = |(folder, is_first): (PathBuf, bool)| -> Vec<(PathBuf, bool)> {
        let (mut next, mut own, mut files) = (Vec::new(), Vec::new(), 0);
        let done = scan::each_in(&folder, |item: Item| {
            if !shows_hidden && item.flags & HIDDEN != 0 {
                return goes_on();
            }
            if scan::goes_into(&folder, &item) {
                next.push((folder.join(&item.name), false));
            } else if item.flags & LINK == 0 && !item.is_folder() {
                files += 1;
                if item.size < least {
                } else if item.flags & ONLINE != 0 {
                    counts.add(&Left::Online);
                } else {
                    own.push(Found { path: folder.join(&item.name), size: item.size, modified: item.modified, created: item.created });
                }
            }
            goes_on()
        });
        if let Err(error) = done {
            counts.add(&Left::Unread);
            if is_first {
                *problem.lock().unwrap() = Some(scan::why(&error, &folder));
            }
        }
        found.lock().unwrap().append(&mut own);
        work.add(Step::Looking, files, 0, &folder);
        next
    };
    scan::work_off(paths.iter().map(|path| (path.clone(), true)).collect(), scan::threads_for(paths), true, &goes_on, &look);
    if let Some(problem) = problem.into_inner().unwrap() {
        return Err(problem);
    }
    Ok(found.into_inner().unwrap())
}

/// Does `each` with all files on several threads, and puts those together that give the same. Single ones are left out.
fn grouped<T: Send, K: Eq + Hash + Send, R: Send>(files: Vec<T>, threads: usize, counts: &Counts, work: &Work, each: &(dyn Fn(T) -> Result<(K, R), Left> + Sync)) -> Vec<Vec<R>> {
    let groups: Mutex<HashMap<K, Vec<R>>> = Mutex::new(HashMap::new());
    let run = |file: T| -> Vec<T> {
        match each(file) {
            Ok((key, done)) => groups.lock().unwrap().entry(key).or_default().push(done),
            Err(left) => counts.add(&left),
        }
        Vec::new()
    };
    scan::work_off(files, threads, false, &|| work.goes_on(), &run);
    groups.into_inner().unwrap().into_values().filter(|group| group.len() > 1).collect()
}

fn find(paths: Vec<PathBuf>, least: u64, shows_hidden: bool, work: &Work) -> Result<Duplicates, String> {
    let started = Instant::now();
    let paths = outermost(paths.iter().map(|path| std::path::absolute(path).unwrap_or_else(|_| path.clone())).collect());
    let counts = Counts::default();
    // Empty files are all the same, and take no room.
    let mut files = files_below(&paths, least.max(1), shows_hidden, &counts, work)?;
    let all = files.len() as u64;
    let threads = readers(&paths);

    // Side by side with those of the same size, and the largest first.
    files.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    let alike: Vec<Found> = files.chunk_by(|a, b| a.size == b.size).filter(|group| group.len() > 1).flatten().cloned().collect();
    drop(files);
    work.begin(alike.len() as u64, 0);
    let groups = grouped(alike, threads, &counts, work, &|found: Found| {
        let (sum, identity) = sum_of_ends(&found)?;
        work.add(Step::Comparing, 1, 0, &found.path);
        Ok(((found.size, sum), (found, identity)))
    });
    let (done, open): (Vec<_>, Vec<_>) = groups.into_iter().map(without_other_names).filter(|group| group.len() > 1).partition(|group| group[0].0.size <= 2 * END);
    let mut open: Vec<(Found, bool)> = open.into_iter().flatten().collect();
    open.sort_unstable_by(|a, b| b.0.size.cmp(&a.0.size).then_with(|| a.0.path.cmp(&b.0.path)));
    work.begin(open.len() as u64, open.iter().map(|(found, _)| found.size).sum());
    let read = grouped(open, threads, &counts, work, &|file: (Found, bool)| {
        let sum = sum_of_all(&file.0, work)?;
        work.add(Step::Reading, 1, 0, &file.0.path);
        Ok(((file.0.size, sum), file))
    });
    if !work.goes_on() {
        return Err(STOPPED.into());
    }

    let mut groups: Vec<Group> = done.into_iter().chain(read).map(group_of).collect();
    groups.sort_by(|a, b| freed(b).cmp(&freed(a)).then_with(|| a.files[0].path.cmp(&b.files[0].path)));
    let is_cut = groups.len() > MOST_GROUPS;
    groups.truncate(MOST_GROUPS);
    let [online, unread, changed] = [counts.online, counts.unread, counts.changed].map(AtomicU64::into_inner);
    Ok(Duplicates { groups, files: all, online, unread, changed, is_cut, ms: started.elapsed().as_secs_f64() * 1000.0 })
}

/// A file that is in the list with several names is there once, with the shortest one. Says for each whether it has others.
fn without_other_names(mut group: Vec<(Found, Option<Identity>)>) -> Vec<(Found, bool)> {
    group.sort_by(|(a, _), (b, _)| a.path.as_os_str().len().cmp(&b.path.as_os_str().len()).then_with(|| a.path.cmp(&b.path)));
    let mut seen = HashSet::new();
    let mut is_new = |identity: &Option<Identity>| identity.is_none_or(|(disk, number, _)| seen.insert((disk, number)));
    group.into_iter().filter(|(_, identity)| is_new(identity)).map(|(found, identity)| (found, identity.is_some_and(|(_, _, names)| names > 1))).collect()
}

fn group_of(mut files: Vec<(Found, bool)>) -> Group {
    files.sort_by(|(a, _), (b, _)| a.path.cmp(&b.path));
    let size = files[0].0.size;
    let twin = |(found, has_other_names): (Found, bool)| Twin { name: folders::name_of(&found.path), path: found.path, modified: found.modified, created: found.created, has_other_names };
    Group { size, files: files.into_iter().map(twin).collect() }
}

/// The room that there is when one of them stays.
fn freed(group: &Group) -> u64 {
    group.size.saturating_mul(group.files.len() as u64 - 1)
}

// ── Checking ───────────────────────────────────────────────────────────────

/// Whether two different files have the same in them, byte by byte.
fn is_same(keep: &Path, copy: &Path, work: &Work) -> Result<bool, Left> {
    let ((mut first, about), (mut second, other)) = (open(keep)?, open(copy)?);
    let is_one = match (identity_of(&first), identity_of(&second)) {
        (Some((disk, number, _)), Some((other_disk, other_number, _))) => (disk, number) == (other_disk, other_number),
        _ => key(keep) == key(copy),
    };
    if is_one || about.len() != other.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (vec![0; BLOCK], vec![0; BLOCK]);
    loop {
        if !work.goes_on() {
            return Err(Left::Stopped);
        }
        let (in_first, in_second) = (fill(&mut first, &mut a)?, fill(&mut second, &mut b)?);
        if a[..in_first] != b[..in_second] {
            return Ok(false);
        }
        if in_first == 0 {
            return Ok(true);
        }
        work.add(Step::Checking, 0, in_first as u64, copy);
    }
}

fn check(sets: Vec<Set>, work: &Work) -> Result<Checked, String> {
    let kept: HashSet<String> = sets.iter().map(|set| key(&set.keep)).collect();
    let pairs: Vec<(PathBuf, PathBuf)> = sets.into_iter().flat_map(|Set { keep, copies }| copies.into_iter().map(move |copy| (keep.clone(), copy))).collect();
    let count = pairs.len();
    work.begin(count as u64, pairs.iter().filter_map(|(_, copy)| fs::metadata(copy).ok()).map(|about| about.len()).sum());
    let drives: HashSet<PathBuf> = pairs.iter().flat_map(|(keep, copy)| [keep, copy]).filter_map(|path| path.ancestors().last()).map(Path::to_path_buf).collect();
    let threads = readers(&drives.into_iter().collect::<Vec<_>>());
    let pairs: Vec<(usize, (PathBuf, PathBuf))> = pairs.into_iter().enumerate().collect();
    let results: Mutex<Vec<(usize, PathBuf, bool)>> = Mutex::new(Vec::with_capacity(count));
    let compare = |(at, (keep, copy)): (usize, (PathBuf, PathBuf))| -> Vec<(usize, (PathBuf, PathBuf))> {
        // What stays for one is never a copy for another.
        let is_same = !kept.contains(&key(&copy)) && is_same(&keep, &copy, work).unwrap_or(false);
        work.add(Step::Checking, 1, 0, &copy);
        results.lock().unwrap().push((at, copy, is_same));
        Vec::new()
    };
    scan::work_off(pairs, threads, false, &|| work.goes_on(), &compare);
    if !work.goes_on() {
        return Err(STOPPED.into());
    }
    let mut results = results.into_inner().unwrap();
    results.sort_unstable_by_key(|(at, ..)| *at);
    let (same, other): (Vec<_>, Vec<_>) = results.into_iter().partition(|(_, _, is_same)| *is_same);
    let paths = |all: Vec<(usize, PathBuf, bool)>| all.into_iter().map(|(_, path, _)| path).collect();
    Ok(Checked { same: paths(same), other: paths(other) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: usize = 3 * END as usize;

    fn write(path: PathBuf, content: &[u8]) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn nobody(_: Step, _: [u64; 4], _: &Path) {}

    fn look(paths: &[&Path], least: u64, shows_hidden: bool) -> Duplicates {
        let is_stopped = AtomicBool::new(false);
        find(paths.iter().map(|path| path.to_path_buf()).collect(), least, shows_hidden, &Work::new(&is_stopped, &nobody)).unwrap()
    }

    fn compared(sets: Vec<Set>) -> Checked {
        let is_stopped = AtomicBool::new(false);
        check(sets, &Work::new(&is_stopped, &nobody)).unwrap()
    }

    fn names(found: &Duplicates) -> Vec<(u64, Vec<&str>)> {
        found.groups.iter().map(|group| (group.size, group.files.iter().map(|file| file.name.as_str()).collect())).collect()
    }

    #[test]
    fn finds_files_with_the_same_content() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let large = vec![7u8; LARGE];
        // Only in the middle they are different.
        let mut nearly = large.clone();
        nearly[LARGE / 2] = 8;
        write(root.join("a/large 1.bin"), &large);
        write(root.join("b/large 2.bin"), &large);
        write(root.join("b/c/large 3.bin"), &large);
        write(root.join("nearly.bin"), &nearly);
        write(root.join("one.txt"), &[1; 2_000]);
        write(root.join("a/two.txt"), &[1; 2_000]);
        write(root.join("three.txt"), &[3; 2_000]);
        write(root.join("~$hidden.txt"), &[1; 2_000]);
        write(root.join("tiny 1"), b"x");
        write(root.join("tiny 2"), b"x");
        write(root.join("empty 1"), b"");
        write(root.join("empty 2"), b"");
        let found = look(&[root], 1_024, false);
        assert_eq!(names(&found), [(LARGE as u64, vec!["large 1.bin", "large 3.bin", "large 2.bin"]), (2_000, vec!["two.txt", "one.txt"])]);
        assert_eq!((found.files, found.online, found.unread, found.changed, found.is_cut), (7, 0, 0, 0, false));
        let file = &found.groups[1].files[1];
        assert!(file.path == root.join("one.txt") && file.modified > 1_600_000_000_000 && !file.has_other_names);

        assert_eq!(names(&look(&[root], 1_024, true))[1].1.len(), 3);
        // Nothing is the same as nothing, but that is of no use.
        assert_eq!(names(&look(&[root], 0, false)).last().unwrap(), &(1, vec!["tiny 1", "tiny 2"]));
        // A folder that is in another one is not looked at twice.
        assert_eq!(look(&[root, &root.join("b"), root], 1_024, false).files, 7);
        assert_eq!(names(&look(&[&root.join("a"), &root.join("b/c")], 1_024, false)), [(LARGE as u64, vec!["large 1.bin", "large 3.bin"])]);
    }

    #[test]
    fn two_names_of_one_file_are_no_copies() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let first = write(root.join("a.bin"), &[5; 5_000]);
        if fs::hard_link(&first, root.join("another name.bin")).is_err() {
            return;
        }
        assert!(look(&[root], 1, false).groups.is_empty());
        let copy = write(root.join("copy.bin"), &[5; 5_000]);
        let found = look(&[root], 1, false);
        let files: Vec<(&str, bool)> = found.groups[0].files.iter().map(|file| (file.name.as_str(), file.has_other_names)).collect();
        assert_eq!(files, [("a.bin", true), ("copy.bin", false)]);
        let checked = compared(vec![Set { keep: first, copies: vec![root.join("another name.bin"), copy.clone()] }]);
        assert_eq!(checked, Checked { same: vec![copy], other: vec![root.join("another name.bin")] });
    }

    #[test]
    fn does_not_follow_links() {
        let folder = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        write(folder.path().join("a.bin"), &[5; 5_000]);
        write(other.path().join("b.bin"), &[5; 5_000]);
        #[cfg(windows)]
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(folder.path().join("link")).arg(other.path()).output().is_ok_and(|done| done.status.success());
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(other.path(), folder.path().join("link")).is_ok();
        assert!(made);
        assert!(look(&[folder.path()], 1, false).groups.is_empty());
    }

    #[test]
    fn compares_once_more_before_something_goes() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let content = vec![9u8; BLOCK + 5];
        let mut other = content.clone();
        other[BLOCK + 2] = 1;
        let keep = write(root.join("keep"), &content);
        let good = write(root.join("good"), &content);
        let changed = write(root.join("changed"), &other);
        let longer = write(root.join("longer"), &[&content[..], b"x"].concat());
        let gone = root.join("gone");
        let set = |keep: &PathBuf, copies: &[&PathBuf]| Set { keep: keep.clone(), copies: copies.iter().map(|path| path.to_path_buf()).collect() };
        let checked = compared(vec![set(&keep, &[&changed, &good, &longer, &gone, &keep])]);
        assert_eq!(checked, Checked { same: vec![good.clone()], other: vec![changed, longer, gone.clone(), keep.clone()] });
        // Without the one that stays nothing goes, and not both of two.
        assert!(compared(vec![set(&gone, &[&good])]).same.is_empty());
        assert!(compared(vec![set(&keep, &[&good]), set(&good, &[&keep])]).same.is_empty());
    }

    #[test]
    fn leaves_out_what_was_changed_meanwhile() {
        let folder = tempfile::tempdir().unwrap();
        let path = write(folder.path().join("a.bin"), &vec![1; LARGE]);
        let about = fs::metadata(&path).unwrap();
        let found = Found { path: path.clone(), size: about.len(), modified: folders::milliseconds(about.modified()), created: 0 };
        let is_stopped = AtomicBool::new(false);
        let work = Work::new(&is_stopped, &nobody);
        assert!(sum_of_ends(&found).is_ok() && sum_of_all(&found, &work).is_ok());
        let older = Found { modified: found.modified - 5_000, ..found.clone() };
        assert_eq!(sum_of_ends(&older).unwrap_err(), Left::Changed);
        write(path.clone(), b"short");
        assert_eq!(sum_of_all(&found, &work).unwrap_err(), Left::Changed);
        fs::remove_file(&path).unwrap();
        assert_eq!(sum_of_ends(&found).unwrap_err(), Left::Changed);
    }

    #[cfg(windows)]
    #[test]
    fn never_reads_what_is_only_in_the_cloud() {
        use std::os::windows::ffi::OsStrExt;
        let folder = tempfile::tempdir().unwrap();
        write(folder.path().join("a.bin"), &[5; 5_000]);
        let online = write(folder.path().join("b.bin"), &[5; 5_000]);
        let wide: Vec<u16> = online.as_os_str().encode_wide().chain(Some(0)).collect();
        // The mark that old programs set. That of OneDrive cannot be set by hand.
        assert!(unsafe { windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(wide.as_ptr(), 0x1000) } != 0);
        let found = look(&[folder.path()], 1, false);
        assert!(found.groups.is_empty() && found.online == 1);
        assert!(matches!(open(&online), Err(Left::Online)));
        assert!(folders::has_online_attribute(0x40_0000) && folders::has_online_attribute(0x4_0000) && !folders::has_online_attribute(0x20));
        assert_eq!(compared(vec![Set { keep: folder.path().join("a.bin"), copies: vec![online.clone()] }]).other, [online]);
    }

    #[test]
    fn ends_when_it_is_stopped_and_says_what_is_wrong() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path().join("a.bin"), &[1; 50]);
        let (stopped, running) = (AtomicBool::new(true), AtomicBool::new(false));
        assert_eq!(find(vec![folder.path().into()], 1, false, &Work::new(&stopped, &nobody)).unwrap_err(), STOPPED);
        assert_eq!(check(Vec::new(), &Work::new(&stopped, &nobody)).unwrap_err(), STOPPED);
        assert!(find(vec![folder.path().join("gone")], 1, false, &Work::new(&running, &nobody)).unwrap_err().contains("not there any more"));
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let twin = Twin { path: "p".into(), name: "n".into(), modified: 1, created: 2, has_other_names: false };
        let all = Duplicates { groups: vec![Group { size: 3, files: vec![twin] }], files: 4, online: 5, unread: 6, changed: 7, is_cut: false, ms: 1.5 };
        let text = serde_json::to_string(&all).unwrap();
        assert_eq!(text, r#"{"groups":[{"size":3,"files":[{"path":"p","name":"n","modified":1,"created":2,"hasOtherNames":false}]}],"files":4,"online":5,"unread":6,"changed":7,"isCut":false,"ms":1.5}"#);
        let progress = Progress { id: 1, step: Step::Looking, files: 2, all_files: 0, bytes: 3, all_bytes: 4, current: Path::new("c") };
        assert_eq!(serde_json::to_string(&progress).unwrap(), r#"{"id":1,"step":"looking","files":2,"allFiles":0,"bytes":3,"allBytes":4,"current":"c"}"#);
    }
}
