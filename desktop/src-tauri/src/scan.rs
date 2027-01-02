//! What is in folders, fast: lists them, searches them and counts what is in them.
//! Each folder is read with as few questions to the disk as the system allows.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf, MAIN_SEPARATOR, MAIN_SEPARATOR_STR};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use std::{fs, io};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager};

use crate::item::{self, Item, ARCHIVE, CUT, FOLDER, HIDDEN, LINK, MORE};
use crate::names::{Everywhere, First, Later};
use crate::{archive, drives, folders, remote};

/// A folder with more entries is cut off, so that the window stays quick.
const MOST: usize = 200_000;
/// From so many on, the work on a list is shared between all processors.
const MANY: usize = 2_000;
/// The page hears of slow work this often.
pub(crate) const TELL: Duration = Duration::from_millis(150);

// ── Commands ───────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_folder(path: PathBuf, shows_hidden: bool) -> Result<Response, String> {
    let list = move || -> Result<Response, String> {
        let started = Instant::now();
        if remote::is_remote(&path) {
            let (path, items) = remote::listed(&path, shows_hidden)?;
            return Ok(Response::new(item::pack(&path, &items, 0, started.elapsed().as_secs_f64() * 1000.0)));
        }
        let path = whole(&path)?;
        let (items, what) = match in_archive(&path) {
            Some((archive, inside)) => read_archive(&archive, &inside, shows_hidden)?,
            None => read(&path, shows_hidden)?,
        };
        let read_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok(Response::new(item::pack(&path, &items, what, read_ms)))
    };
    crate::beside(list).await?
}

#[derive(Clone, Serialize)]
struct SearchProgress {
    id: u64,
    folders: usize,
    found: usize,
}

#[tauri::command]
pub async fn search_folder(app: AppHandle, id: u64, path: PathBuf, query: Query, shows_hidden: bool, most: usize) -> Result<Response, String> {
    let is_stopped = app.state::<Running>().searches.begin(id);
    let (teller, own) = (app.clone(), is_stopped.clone());
    // Whether it goes on after this answer.
    let search = move || -> Result<(Response, bool), String> {
        let started = Instant::now();
        let is_stopped = || own.load(Ordering::Relaxed);
        if remote::is_remote(&path) {
            let (path, items, what) = remote::search(&path, &query, shows_hidden, most, &is_stopped, &|folders, found| {
                let _ = teller.emit("search-progress", SearchProgress { id, folders, found });
            })?;
            return Ok((Response::new(item::pack(&path, &items, what, started.elapsed().as_secs_f64() * 1000.0)), false));
        }
        let path = whole(&path)?;
        let (items, what) = if let Some((archive, inside)) = in_archive(&path) {
            search_archive(&archive, &inside, &query, shows_hidden, most, &own)?
        } else if let Some(first) = by_names(&teller, &path, &query, shows_hidden, most, &is_stopped) {
            let First { items, what, later } = first;
            let read_ms = started.elapsed().as_secs_f64() * 1000.0;
            let goes_on = later.is_some_and(|later| look_further(teller, id, path.clone(), later, own.clone(), started));
            // Nobody is to wait for the rest if it does not come.
            let what = if goes_on || what & MORE == 0 { what } else { CUT };
            return Ok((Response::new(item::pack(&path, &items, what, read_ms)), goes_on));
        } else {
            search(&path, &query, shows_hidden, most, &own, &|folders: usize, found: usize| {
                let _ = teller.emit("search-progress", SearchProgress { id, folders, found });
            })?
        };
        let read_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok((Response::new(item::pack(&path, &items, what, read_ms)), false))
    };
    let found = crate::beside(search).await.and_then(|found| found);
    if !matches!(found, Ok((_, true))) {
        app.state::<Running>().searches.end(id, &is_stopped);
    }
    found.map(|(response, _)| response)
}

/// On a disk whose names are all known, nothing has to be gone through.
fn by_names(app: &AppHandle, path: &Path, query: &Query, shows_hidden: bool, most: usize, is_stopped: &(dyn Fn() -> bool + Sync)) -> Option<First> {
    app.try_state::<Everywhere>()?.search_below(path, query, shows_hidden, most, is_stopped)
}

#[derive(Clone, Serialize)]
struct SearchMore {
    id: u64,
    found: usize,
}

/// Compares what the names said with the disk, beside everything else. Only if it was something else, or not yet all,
/// the page hears of it, and then asks for it by `more_found`.
fn look_further(app: AppHandle, id: u64, path: PathBuf, later: Later, is_stopped: Arc<AtomicBool>, started: Instant) -> bool {
    let work = move || {
        let found = later.finish(&|| is_stopped.load(Ordering::Relaxed));
        let running = app.state::<Running>();
        if let Some((items, what)) = found {
            let bytes = item::pack(&path, &items, what, started.elapsed().as_secs_f64() * 1000.0);
            running.keep(id, bytes);
            let _ = app.emit("search-more", SearchMore { id, found: items.len() });
        }
        running.searches.end(id, &is_stopped);
    };
    std::thread::Builder::new().name("search".into()).spawn(work).is_ok()
}

/// All that a search found in the end, after the event `search-more`. It is given once.
#[tauri::command]
pub async fn more_found(app: AppHandle, id: u64) -> Result<Response, String> {
    app.state::<Running>().take(id).map(Response::new).ok_or_else(|| "The search was ended. Search again.".into())
}

// This and `stop_measuring` are not async, so that they come at once and after what they stop.
#[tauri::command]
pub fn stop_search(app: AppHandle, id: u64) {
    app.state::<Running>().searches.stop(id);
}

#[tauri::command]
pub async fn measure_folders(app: AppHandle, id: u64, paths: Vec<PathBuf>) -> Result<Vec<FolderSize>, String> {
    remote::refuse_any(&paths)?;
    let is_stopped = app.state::<Running>().measures.begin(id);
    let (teller, own) = (app.clone(), is_stopped.clone());
    let count = move || {
        measure(&paths, &own, &|size: &FolderSize| {
            let _ = teller.emit("folder-size", size);
        })
    };
    let sizes = crate::beside(count).await;
    app.state::<Running>().measures.end(id, &is_stopped);
    sizes
}

#[tauri::command]
pub fn stop_measuring(app: AppHandle, id: u64) {
    app.state::<Running>().measures.stop(id);
}

/// The searches and counts that go on, by the numbers that the page gave them.
#[derive(Default)]
pub struct Running {
    searches: Stops,
    measures: Stops,
    /// What searches found after their first answer, until the page asks for it.
    more: Mutex<VecDeque<(u64, Vec<u8>)>>,
}

impl Running {
    /// The page may not want it any more, so only the newest ones stay.
    fn keep(&self, id: u64, bytes: Vec<u8>) {
        const MOST_KEPT: usize = 4;
        let mut more = self.more.lock().unwrap();
        more.push_back((id, bytes));
        if more.len() > MOST_KEPT {
            more.pop_front();
        }
    }

    fn take(&self, id: u64) -> Option<Vec<u8>> {
        let mut more = self.more.lock().unwrap();
        let at = more.iter().position(|(own, _)| *own == id)?;
        more.remove(at).map(|(_, bytes)| bytes)
    }
}

#[derive(Default)]
pub(crate) struct Stops(Mutex<HashMap<u64, Arc<AtomicBool>>>);

impl Stops {
    pub(crate) fn begin(&self, id: u64) -> Arc<AtomicBool> {
        let is_stopped = Arc::new(AtomicBool::new(false));
        // After the page was loaded again it counts from the start: nobody waits for the old one.
        if let Some(old) = self.0.lock().unwrap().insert(id, is_stopped.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        is_stopped
    }

    pub(crate) fn stop(&self, id: u64) {
        if let Some(is_stopped) = self.0.lock().unwrap().get(&id) {
            is_stopped.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn end(&self, id: u64, own: &Arc<AtomicBool>) {
        let mut all = self.0.lock().unwrap();
        if all.get(&id).is_some_and(|other| Arc::ptr_eq(other, own)) {
            all.remove(&id);
        }
    }
}

// ── Paths ──────────────────────────────────────────────────────────────────

/// A path as the user may type it, in the form that the system gives.
fn whole(path: &Path) -> Result<PathBuf, String> {
    remote::refuse(path)?;
    // `C:` alone means the folder the app was started in, and not the drive.
    let is_drive = cfg!(windows) && path.as_os_str().to_string_lossy().ends_with(':');
    let path = if is_drive { path.join(MAIN_SEPARATOR_STR) } else { path.to_path_buf() };
    if !path.is_absolute() {
        return Err("Type a whole path, from the drive on.".into());
    }
    let path = std::path::absolute(&path).unwrap_or(path);
    // Without a separator at its end, but for a drive.
    Ok(if path.file_name().is_some() { path.components().as_path().to_path_buf() } else { path })
}

fn in_archive(path: &Path) -> Option<(PathBuf, String)> {
    archive::split(path).filter(|(archive, _)| archive.is_file())
}

/// Why a folder could not be read.
pub(crate) fn why(error: &io::Error, path: &Path) -> String {
    if path.is_file() {
        return format!("“{}” is a file and not a folder.", folders::name_of(path));
    }
    folders::in_words(error, path)
}

// ── One folder ─────────────────────────────────────────────────────────────

/// What is in a folder, in the order of the names, and `CUT` if there is more.
pub fn read(path: &Path, shows_hidden: bool) -> Result<(Vec<Item>, u32), String> {
    let (mut items, is_cut) = all_in(path, shows_hidden).map_err(|error| why(&error, path))?;
    if items.iter().any(is_link_to_see) {
        items.par_iter_mut().filter(|item| is_link_to_see(item)).for_each(|item| look_behind(path, item));
    }
    sort(&mut items);
    Ok((items, if is_cut { CUT } else { 0 }))
}

fn read_archive(archive: &Path, inside: &str, shows_hidden: bool) -> Result<(Vec<Item>, u32), String> {
    let mut items = archive::list(archive, inside)?;
    items.retain(|item| shows_hidden || item.flags & HIDDEN == 0);
    sort(&mut items);
    let is_cut = items.len() > MOST;
    items.truncate(MOST);
    Ok((items, if is_cut { ARCHIVE | CUT } else { ARCHIVE }))
}

/// A link that does not say yet what it leads to. Windows marks those to folders by itself.
pub(crate) fn is_link_to_see(item: &Item) -> bool {
    item.flags & (LINK | FOLDER) == LINK
}

/// Gives a link the size and time of its target. One that leads nowhere stays as it is.
pub(crate) fn look_behind(folder: &Path, item: &mut Item) {
    let Ok(about) = fs::metadata(folder.join(&item.name)) else { return };
    item.modified = folders::milliseconds(about.modified());
    if about.is_dir() {
        item.flags |= FOLDER;
        item.size = 0;
    } else {
        item.size = about.len();
    }
}

#[cfg(windows)]
fn all_in(folder: &Path, shows_hidden: bool) -> io::Result<(Vec<Item>, bool)> {
    let mut items = Vec::new();
    let mut is_cut = false;
    each_in(folder, |item| {
        if shows_hidden || item.flags & HIDDEN == 0 {
            is_cut = items.len() == MOST;
            if !is_cut {
                items.push(item);
            }
        }
        !is_cut
    })?;
    Ok((items, is_cut))
}

/// Here each file has to be asked for its size and times, which goes faster side by side.
#[cfg(not(windows))]
fn all_in(folder: &Path, shows_hidden: bool) -> io::Result<(Vec<Item>, bool)> {
    let files: Vec<fs::DirEntry> = fs::read_dir(folder)?.flatten().collect();
    let mut items: Vec<Item> = files.par_iter().with_min_len(100).filter_map(item_of).filter(|item| shows_hidden || item.flags & HIDDEN == 0).collect();
    let is_cut = items.len() > MOST;
    items.truncate(MOST);
    Ok((items, is_cut))
}

#[cfg(not(windows))]
fn item_of(file: &fs::DirEntry) -> Option<Item> {
    Some(folders::described(file.file_name().to_string_lossy().into_owned(), &file.metadata().ok()?))
}

/// Gives all that is in a folder to `take`, until that says false. Nothing is known of what is behind links.
#[cfg(not(windows))]
pub(crate) fn each_in(folder: &Path, mut take: impl FnMut(Item) -> bool) -> io::Result<()> {
    for file in fs::read_dir(folder)?.flatten() {
        if item_of(&file).is_some_and(|item| !take(item)) {
            break;
        }
    }
    Ok(())
}

/// Gives all that is in a folder to `take`, until that says false. Nothing is known of what is behind links.
/// The folder itself has the names, sizes, times and attributes: no file is opened, and many come with each answer.
#[cfg(windows)]
pub(crate) fn each_in(folder: &Path, mut take: impl FnMut(Item) -> bool) -> io::Result<()> {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, FIND_FIRST_EX_LARGE_FETCH, WIN32_FIND_DATAW,
    };

    struct Look(HANDLE);
    impl Drop for Look {
        fn drop(&mut self) {
            unsafe { FindClose(self.0) };
        }
    }
    let is_error = |error: &io::Error, code: u32| error.raw_os_error() == Some(code as i32);

    let all = all_of(folder);
    let mut data = WIN32_FIND_DATAW::default();
    let mut first = |flags: u32| {
        let handle = unsafe { FindFirstFileExW(all.as_ptr(), FindExInfoBasic, (&raw mut data).cast(), FindExSearchNameMatch, null(), flags) };
        if handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(Look(handle))
        }
    };
    let look = match first(FIND_FIRST_EX_LARGE_FETCH) {
        // Some old servers do not know large answers.
        Err(error) if is_error(&error, ERROR_INVALID_PARAMETER) => first(0),
        other => other,
    };
    let look = match look {
        // An empty drive: a folder has at least `.` in it.
        Err(error) if is_error(&error, ERROR_FILE_NOT_FOUND) => return Ok(()),
        other => other?,
    };
    loop {
        if let Some(item) = item_of(&data) {
            if !take(item) {
                return Ok(());
            }
        }
        if unsafe { FindNextFileW(look.0, &mut data) } == 0 {
            let error = io::Error::last_os_error();
            return if is_error(&error, ERROR_NO_MORE_FILES) { Ok(()) } else { Err(error) };
        }
    }
}

/// `\\?\C:\folder\*`: with this start a path can be longer than 260 letters.
#[cfg(windows)]
fn all_of(folder: &Path) -> Vec<u16> {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    let text = folder.to_string_lossy();
    let text = text.trim_end_matches('\\');
    let long = if text.starts_with(r"\\?\") || text.starts_with(r"\\.\") {
        format!(r"{text}\*")
    } else if let Some(share) = text.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{share}\*")
    } else {
        format!(r"\\?\{text}\*")
    };
    long.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn item_of(data: &windows_sys::Win32::Storage::FileSystem::WIN32_FIND_DATAW) -> Option<Item> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT};
    /// The mark of links among all that Windows calls a reparse point, which files in a cloud are too.
    const STANDS_FOR_ANOTHER: u32 = 0x2000_0000;

    let end = data.cFileName.iter().position(|letter| *letter == 0).unwrap_or(data.cFileName.len());
    let name = String::from_utf16_lossy(&data.cFileName[..end]);
    if name == "." || name == ".." {
        return None;
    }
    let has = |attribute: u32| data.dwFileAttributes & attribute != 0;
    let is_folder = has(FILE_ATTRIBUTE_DIRECTORY);
    let mut flags = 0;
    if is_folder {
        flags |= FOLDER;
    } else if has(FILE_ATTRIBUTE_READONLY) {
        flags |= item::READ_ONLY;
    }
    if !is_folder && folders::has_online_attribute(data.dwFileAttributes) {
        flags |= item::ONLINE;
    }
    if has(FILE_ATTRIBUTE_REPARSE_POINT) && data.dwReserved0 & STANDS_FOR_ANOTHER != 0 {
        flags |= LINK;
    }
    if folders::has_hidden_attribute(data.dwFileAttributes) || folders::has_hidden_name(&name) {
        flags |= HIDDEN;
    }
    let wide = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
    // Windows counts tenths of a microsecond since 1601.
    let since_1970 = |time: FILETIME| (wide(time.dwHighDateTime, time.dwLowDateTime) / 10_000).saturating_sub(11_644_473_600_000);
    Some(Item {
        name,
        size: if is_folder { 0 } else { wide(data.nFileSizeHigh, data.nFileSizeLow) },
        modified: since_1970(data.ftLastWriteTime),
        created: since_1970(data.ftCreationTime),
        flags,
    })
}

// ── Order ──────────────────────────────────────────────────────────────────

type Keyed = (Vec<u8>, Item);

/// By names as people read them, and as `Intl.Collator` has it with `numeric` and the sensitivity `base`:
/// `a2` before `a10`, and no regard to large letters and accents. Of a path the last piece counts.
pub fn sort(items: &mut [Item]) {
    fn keyed(item: &mut Item) -> Keyed {
        let item = std::mem::take(item);
        (key(item.name.rsplit(MAIN_SEPARATOR).next().unwrap_or(&item.name)), item)
    }
    fn compare(a: &Keyed, b: &Keyed) -> std::cmp::Ordering {
        a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name))
    }
    let sorted: Vec<Keyed> = if items.len() < MANY {
        let mut all: Vec<Keyed> = items.iter_mut().map(keyed).collect();
        all.sort_by(compare);
        all
    } else {
        let mut all: Vec<Keyed> = items.par_iter_mut().map(keyed).collect();
        all.par_sort_by(compare);
        all
    };
    for (place, (_, item)) in items.iter_mut().zip(sorted) {
        *place = item;
    }
}

/// Signs in the order of Unicode, which is not that of their numbers.
const SIGNS: &[u8] = b"_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
const SPACE: u8 = 2;
/// The signs beyond ASCII, then numbers, then letters, then those of other scripts.
const OTHER_SIGN: u8 = 0x30;
const NUMBER: u8 = 0x40;
const OTHER_LETTER: u8 = 0x80;
const RANKS: [u8; 128] = ranks();

const fn ranks() -> [u8; 128] {
    let mut ranks = [1; 128];
    ranks[b' ' as usize] = SPACE;
    let mut i = 0;
    while i < SIGNS.len() {
        ranks[SIGNS[i] as usize] = SPACE + 1 + i as u8;
        i += 1;
    }
    let mut letter = b'a';
    while letter <= b'z' {
        ranks[letter as usize] = letter;
        ranks[letter.to_ascii_uppercase() as usize] = letter;
        letter += 1;
    }
    ranks
}

/// Bytes that are in the same order as the names.
fn key(name: &str) -> Vec<u8> {
    let bytes = name.as_bytes();
    let mut key = Vec::with_capacity(bytes.len() + 8);
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte.is_ascii_digit() {
            let length = bytes[at..].iter().take_while(|byte| byte.is_ascii_digit()).count();
            let zeros = bytes[at..at + length].iter().take_while(|byte| **byte == b'0').count();
            let digits = &bytes[at + zeros..at + length];
            // The number with more digits is the larger one.
            key.push(NUMBER);
            key.extend_from_slice(&(digits.len() as u16).to_be_bytes());
            key.extend_from_slice(digits);
            at += length;
        } else if byte.is_ascii() {
            key.push(RANKS[byte as usize]);
            at += 1;
        } else {
            let Some(letter) = name[at..].chars().next() else { break };
            letter.to_lowercase().for_each(|letter| add_letter(letter, &mut key));
            at += letter.len_utf8();
        }
    }
    key
}

/// A small letter beyond ASCII.
fn add_letter(letter: char, key: &mut Vec<u8>) {
    let plain = match letter {
        // Accents on their own, as macOS stores them.
        '\u{300}'..='\u{36f}' => "",
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ if letter.is_ascii() => return key.push(RANKS[letter as usize]),
        _ if letter.is_whitespace() => return key.push(SPACE),
        _ => {
            key.push(if letter.is_alphanumeric() { OTHER_LETTER } else { OTHER_SIGN });
            return key.extend_from_slice(&(letter as u32).to_be_bytes()[1..]);
        }
    };
    key.extend_from_slice(plain.as_bytes());
}

// ── Many folders at once ───────────────────────────────────────────────────

/// A server answers few questions at once, a disk of this computer many.
pub(crate) fn threads_for(paths: &[PathBuf]) -> usize {
    if paths.iter().any(|path| drives::kind_of(path) == drives::Kind::Network) {
        return 4;
    }
    std::thread::available_parallelism().map_or(4, |count| count.get()).clamp(4, 12)
}

/// Does `each` piece of work, and then the pieces that came out of it, on several threads.
/// `is_deep` takes the newest piece first, which ends one folder before the next; else the nearest folders come first.
pub(crate) fn work_off<T: Send>(first: Vec<T>, threads: usize, is_deep: bool, goes_on: &(dyn Fn() -> bool + Sync), each: &(dyn Fn(T) -> Vec<T> + Sync)) {
    struct Work<T> {
        waiting: VecDeque<T>,
        busy: usize,
    }
    /// Who waits for work looks this often whether it was stopped.
    const LOOK: Duration = Duration::from_millis(50);

    let work = Mutex::new(Work { waiting: VecDeque::from(first), busy: 0 });
    let news = Condvar::new();
    let run = || {
        let mut now = work.lock().unwrap();
        while goes_on() {
            let next = if is_deep { now.waiting.pop_back() } else { now.waiting.pop_front() };
            if let Some(next) = next {
                now.busy += 1;
                drop(now);
                let more = each(next);
                now = work.lock().unwrap();
                now.busy -= 1;
                now.waiting.extend(more);
                if !now.waiting.is_empty() || now.busy == 0 {
                    news.notify_all();
                }
            } else if now.busy > 0 {
                now = news.wait_timeout(now, LOOK).unwrap().0;
            } else {
                break;
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(&run);
        }
        run();
    });
}

/// Whether to go into a folder that was found in another one. A link can lead back to a folder above it,
/// and macOS shows the whole disk once more in this place.
pub(crate) fn goes_into(folder: &Path, item: &Item) -> bool {
    let is_again = cfg!(target_os = "macos") && item.name == "Volumes" && folder == Path::new("/System");
    item.flags & (FOLDER | LINK) == FOLDER && !is_again
}

// ── Search ─────────────────────────────────────────────────────────────────

/// What to look for, as `SearchQuery` of the page. Numbers come from JavaScript, so they can have a fraction.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    /// All of them are in the name. One with `*` or `?` stands for the whole name.
    pub words: String,
    /// Without a dot. Empty for all.
    pub extensions: Vec<String>,
    pub is_folders_only: bool,
    pub min_size: Option<f64>,
    pub max_size: Option<f64>,
    /// In milliseconds since 1970.
    pub since: Option<f64>,
    pub until: Option<f64>,
}

/// A query, made ready to compare many names with it.
pub(crate) struct Wanted<'a> {
    query: &'a Query,
    words: Vec<String>,
    shapes: Vec<Vec<char>>,
    endings: Vec<String>,
}

impl<'a> Wanted<'a> {
    pub(crate) fn new(query: &'a Query) -> Self {
        let small = query.words.to_lowercase();
        let (shapes, words): (Vec<&str>, Vec<&str>) = small.split_whitespace().partition(|word| word.contains(['*', '?']));
        Self {
            query,
            words: words.into_iter().map(String::from).collect(),
            shapes: shapes.into_iter().map(|shape| shape.chars().collect()).collect(),
            endings: query.extensions.iter().map(|extension| format!(".{}", extension.trim_start_matches('.').to_lowercase())).collect(),
        }
    }

    pub(crate) fn has_name(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        let has_shapes = || {
            let letters: Vec<char> = name.chars().collect();
            self.shapes.iter().all(|shape| fits(shape, &letters))
        };
        self.words.iter().all(|word| name.contains(word.as_str()))
            && (self.endings.is_empty() || self.endings.iter().any(|ending| name.ends_with(ending.as_str()) || without_version(&name).ends_with(ending.as_str())))
            && (self.shapes.is_empty() || has_shapes())
    }

    /// All but the name. A folder has no size and no ending.
    pub(crate) fn has_rest(&self, item: &Item) -> bool {
        let Query { is_folders_only, min_size, max_size, since, until, .. } = self.query;
        let is_for_files = !self.endings.is_empty() || min_size.is_some() || max_size.is_some();
        let (size, modified) = (item.size as f64, item.modified as f64);
        (if item.is_folder() { !is_for_files } else { !is_folders_only })
            && min_size.is_none_or(|least| size >= least)
            && max_size.is_none_or(|most| size <= most)
            && since.is_none_or(|first| modified >= first)
            && until.is_none_or(|last| modified <= last)
    }
}

/// Creo saves `bolt.prt` as `bolt.prt.1`, `bolt.prt.2` and so on.
fn without_version(name: &str) -> &str {
    let is_version = |version: &str| !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit());
    match name.rsplit_once('.') {
        Some((start, version)) if is_version(version) && [".prt", ".asm", ".drw", ".frm"].iter().any(|ending| start.ends_with(ending)) => start,
        _ => name,
    }
}

/// Whether the whole name has this shape, where `*` stands for any letters and `?` for one.
fn fits(shape: &[char], name: &[char]) -> bool {
    let (mut s, mut n) = (0, 0);
    // The last `*`, and how far the letters go that it stands for.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if shape.get(s) == Some(&'*') {
            star = Some((s, n));
            s += 1;
        } else if shape.get(s).is_some_and(|letter| *letter == '?' || *letter == name[n]) {
            s += 1;
            n += 1;
        } else if let Some((at, end)) = star {
            star = Some((at, end + 1));
            s = at + 1;
            n = end + 1;
        } else {
            return false;
        }
    }
    shape[s..].iter().all(|letter| *letter == '*')
}

/// The path from a searched folder on. `below` is empty for that one itself.
pub(crate) fn joined(below: &str, name: &str) -> String {
    if below.is_empty() { name.to_string() } else { format!("{below}{MAIN_SEPARATOR}{name}") }
}

/// Gives all that is wanted in one folder to `take`, and the names of the folders in it to `next`.
/// `below`: the path of it from the searched folder on.
pub(crate) fn wanted_in(folder: &Path, below: &str, wanted: &Wanted, shows_hidden: bool, goes_on: &dyn Fn() -> bool, take: &mut dyn FnMut(Item), next: &mut dyn FnMut(&str)) -> io::Result<()> {
    each_in(folder, |mut item: Item| {
        if !shows_hidden && item.flags & HIDDEN != 0 {
            return goes_on();
        }
        if goes_into(folder, &item) {
            next(&item.name);
        }
        if wanted.has_name(&item.name) {
            if is_link_to_see(&item) {
                look_behind(folder, &mut item);
            }
            if wanted.has_rest(&item) {
                item.name = joined(below, &item.name);
                take(item);
            }
        }
        goes_on()
    })
}

/// What is below a folder and is wanted, with names from that folder on. It ends at `most`, or when it is stopped,
/// and then says `CUT`. `tell` hears now and then how many folders are done and how much is found.
pub fn search(
    path: &Path,
    query: &Query,
    shows_hidden: bool,
    most: usize,
    is_stopped: &AtomicBool,
    tell: &(dyn Fn(usize, usize) + Sync),
) -> Result<(Vec<Item>, u32), String> {
    let (mut found, is_cut) = search_in(path, vec![String::new()], &Wanted::new(query), shows_hidden, most, &|| is_stopped.load(Ordering::Relaxed), tell)?;
    sort(&mut found);
    Ok((found, if is_cut { CUT } else { 0 }))
}

/// The same for some folders below `path` and all that is in them, in any order. Says whether it ended before it was through.
pub(crate) fn search_in(
    path: &Path,
    first: Vec<String>,
    wanted: &Wanted,
    shows_hidden: bool,
    most: usize,
    is_stopped: &(dyn Fn() -> bool + Sync),
    tell: &(dyn Fn(usize, usize) + Sync),
) -> Result<(Vec<Item>, bool), String> {
    let found: Mutex<Vec<Item>> = Mutex::new(Vec::new());
    let problem: Mutex<Option<String>> = Mutex::new(None);
    let told = Mutex::new(Instant::now());
    let folders = AtomicUsize::new(0);
    let is_full = AtomicBool::new(false);
    let goes_on = || !is_stopped() && !is_full.load(Ordering::Relaxed);
    // `below` is the path from the searched folder on, and empty for that one itself.
    let look = |below: String| -> Vec<String> {
        let folder = if below.is_empty() { path.to_path_buf() } else { path.join(&below) };
        let mut next = Vec::new();
        let mut own = Vec::new();
        let read = wanted_in(&folder, &below, wanted, shows_hidden, &goes_on, &mut |item| own.push(item), &mut |name| next.push(joined(&below, name)));
        if let (Err(error), true) = (read, below.is_empty()) {
            *problem.lock().unwrap() = Some(why(&error, path));
        }
        let count = {
            let mut found = found.lock().unwrap();
            found.append(&mut own);
            if found.len() > most {
                found.truncate(most);
                is_full.store(true, Ordering::Relaxed);
            }
            found.len()
        };
        let done = folders.fetch_add(1, Ordering::Relaxed) + 1;
        // Who finds it taken goes on: another thread is telling just now.
        if let Ok(mut told) = told.try_lock() {
            if told.elapsed() >= TELL {
                *told = Instant::now();
                tell(done, count);
            }
        }
        next
    };
    work_off(first, threads_for(&[path.to_path_buf()]), false, &goes_on, &look);
    let is_cut = !goes_on();
    if let Some(problem) = problem.into_inner().unwrap() {
        return Err(problem);
    }
    Ok((found.into_inner().unwrap(), is_cut))
}

/// The same inside of an archive, folder by folder.
fn search_archive(archive: &Path, inside: &str, query: &Query, shows_hidden: bool, most: usize, is_stopped: &AtomicBool) -> Result<(Vec<Item>, u32), String> {
    let wanted = Wanted::new(query);
    let join = |folder: &str, name: &str| if folder.is_empty() || name.is_empty() { format!("{folder}{name}") } else { format!("{folder}/{name}") };
    let mut found = Vec::new();
    let mut waiting = VecDeque::from([String::new()]);
    let mut is_cut = false;
    while let Some(below) = waiting.pop_front() {
        if is_stopped.load(Ordering::Relaxed) || found.len() > most {
            is_cut = true;
            break;
        }
        for item in archive::list(archive, &join(inside, &below))? {
            if !shows_hidden && item.flags & HIDDEN != 0 {
                continue;
            }
            let name = join(&below, &item.name);
            if wanted.has_name(&item.name) && wanted.has_rest(&item) {
                found.push(Item { name: name.replace('/', MAIN_SEPARATOR_STR), ..item.clone() });
            }
            if item.is_folder() {
                waiting.push_back(name);
            }
        }
    }
    if found.len() > most {
        is_cut = true;
        found.truncate(most);
    }
    sort(&mut found);
    Ok((found, if is_cut { ARCHIVE | CUT } else { ARCHIVE }))
}

// ── Sizes ──────────────────────────────────────────────────────────────────

/// What is in a folder and all below it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSize {
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
    pub folders: u64,
    /// False while it is still counted, or when that was stopped.
    pub is_done: bool,
}

struct Tally<'a> {
    path: &'a Path,
    size: AtomicU64,
    files: AtomicU64,
    folders: AtomicU64,
    /// Folders that are not counted yet.
    open: AtomicUsize,
    told: Mutex<Instant>,
}

impl<'a> Tally<'a> {
    fn new(path: &'a Path) -> Self {
        let (size, files, folders) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
        Self { path, size, files, folders, open: AtomicUsize::new(1), told: Mutex::new(Instant::now()) }
    }

    fn add(&self, size: u64, files: u64, folders: u64) {
        self.size.fetch_add(size, Ordering::Relaxed);
        self.files.fetch_add(files, Ordering::Relaxed);
        self.folders.fetch_add(folders, Ordering::Relaxed);
    }

    fn so_far(&self) -> FolderSize {
        // First of all: when nothing is open, all of it is in the sums.
        let is_done = self.open.load(Ordering::Acquire) == 0;
        FolderSize {
            path: self.path.to_path_buf(),
            size: self.size.load(Ordering::Relaxed),
            files: self.files.load(Ordering::Relaxed),
            folders: self.folders.load(Ordering::Relaxed),
            is_done,
        }
    }
}

/// Counts what is in each of these, or gives the size of a file. Links are not followed, and what may not be read is
/// left out. `tell` hears now and then how far each one is, and at last when it is done.
pub fn measure(paths: &[PathBuf], is_stopped: &AtomicBool, tell: &(dyn Fn(&FolderSize) + Sync)) -> Vec<FolderSize> {
    let tallies: Vec<Tally> = paths.iter().map(|path| Tally::new(path)).collect();
    let goes_on = || !is_stopped.load(Ordering::Relaxed);
    // `None` for the path itself, which can also be a file.
    let count = |(at, folder): (usize, Option<PathBuf>)| -> Vec<(usize, Option<PathBuf>)> {
        let tally = &tallies[at];
        let folder = folder.or_else(|| start_of(tally));
        let mut next = Vec::new();
        if let Some(folder) = folder {
            let (mut size, mut files, mut folders) = (0, 0, 0);
            let _ = each_in(&folder, |item: Item| {
                if goes_into(&folder, &item) {
                    next.push((at, Some(folder.join(&item.name))));
                }
                if item.is_folder() {
                    folders += 1;
                } else {
                    files += 1;
                    // A link takes no room of its own.
                    size += if item.flags & LINK == 0 { item.size } else { 0 };
                }
                goes_on()
            });
            tally.add(size, files, folders);
        }
        if !goes_on() {
            return Vec::new();
        }
        if let Ok(mut told) = tally.told.try_lock() {
            if told.elapsed() >= TELL {
                *told = Instant::now();
                tell(&tally.so_far());
            }
        }
        tally.open.fetch_add(next.len(), Ordering::Relaxed);
        if tally.open.fetch_sub(1, Ordering::AcqRel) == 1 {
            tell(&tally.so_far());
        }
        next
    };
    // From the end on, as the newest work is done first.
    let first: Vec<(usize, Option<PathBuf>)> = (0..paths.len()).rev().map(|at| (at, None)).collect();
    work_off(first, threads_for(paths), true, &goes_on, &count);
    tallies.iter().map(Tally::so_far).collect()
}

/// The folder to count. A file, or what is inside of an archive, is counted here at once.
fn start_of(tally: &Tally) -> Option<PathBuf> {
    if let Some((archive, inside)) = in_archive(tally.path).filter(|(_, inside)| !inside.is_empty()) {
        if let Ok((files, size)) = archive::count(&archive, &[inside]) {
            tally.add(size, files, 0);
        }
        return None;
    }
    let about = fs::symlink_metadata(tally.path).ok()?;
    if about.is_dir() {
        return Some(tally.path.to_path_buf());
    }
    tally.add(if about.is_symlink() { 0 } else { about.len() }, 1, 0);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str]) -> Vec<Item> {
        names.iter().map(|name| Item { name: name.to_string(), ..Item::default() }).collect()
    }

    fn names(items: &[Item]) -> Vec<String> {
        items.iter().map(|item| item.name.replace(MAIN_SEPARATOR, "/")).collect()
    }

    fn make(folder: &Path, files: &[(&str, usize)]) {
        for (name, size) in files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![b'x'; *size]).unwrap();
        }
    }

    /// Needs a right that not every user of Windows has. False without it.
    fn link(target: &Path, link: &Path) -> bool {
        #[cfg(windows)]
        let made = if target.is_dir() { std::os::windows::fs::symlink_dir(target, link) } else { std::os::windows::fs::symlink_file(target, link) };
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(target, link);
        made.is_ok()
    }

    #[test]
    fn sorts_as_people_read() {
        let right = ["_x", "a", "a 1.stp", "a-1.stp", "a1.stp", "a1b.stp", "A2.stp", "a02b.stp", "a10.stp", "ab", "Äc", "ad", "Straße", "strasse 2", "z", "Ж", "中"];
        let mut items = named(&right);
        items.reverse();
        sort(&mut items);
        assert_eq!(names(&items), right);
    }

    #[test]
    fn puts_equal_names_in_a_fixed_order() {
        let mut items = named(&["a01", "A1", "a1"]);
        sort(&mut items);
        assert_eq!(names(&items), ["A1", "a01", "a1"]);
        // The accent on its own, as macOS stores it, is the same letter.
        assert_eq!(key("a\u{308}b"), key("Äb"));
    }

    #[test]
    fn sorts_many_as_it_sorts_few() {
        let mut items: Vec<Item> = (0..5_000).rev().map(|n| Item { name: format!("Part {n}.ipt"), size: n, ..Item::default() }).collect();
        sort(&mut items);
        assert!(items.iter().enumerate().all(|(n, item)| item.size == n as u64 && item.name == format!("Part {n}.ipt")));
    }

    #[test]
    fn sorts_paths_by_their_last_piece() {
        let below = |folder: &str, name: &str| format!("{folder}{MAIN_SEPARATOR}{name}");
        let mut items = named(&[&below("a", "9.stp"), &below("z", "1.stp"), "5.stp"]);
        sort(&mut items);
        assert_eq!(names(&items), ["z/1.stp", "5.stp", "a/9.stp"]);
    }

    #[test]
    fn lists_a_folder() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("part 10.ipt", 5), ("part 2.ipt", 7), ("~$part.sldprt", 1), ("sub/below.txt", 1)]);
        let (items, what) = read(folder.path(), false).unwrap();
        let seen: Vec<_> = items.iter().map(|item| (item.name.as_str(), item.size, item.flags)).collect();
        assert_eq!(seen, [("part 2.ipt", 7, 0), ("part 10.ipt", 5, 0), ("sub", 0, FOLDER)]);
        assert!(what == 0 && items.iter().all(|item| item.modified > 1_600_000_000_000));
        let (all, _) = read(folder.path(), true).unwrap();
        assert!(all.iter().any(|item| item.name == "~$part.sldprt" && item.flags & HIDDEN != 0));
        fs::create_dir(folder.path().join("empty")).unwrap();
        assert_eq!(read(&folder.path().join("empty"), true).unwrap(), (Vec::new(), 0));
    }

    #[test]
    fn says_the_same_as_the_system() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("a.bin", 70_000)]);
        let about = fs::metadata(folder.path().join("a.bin")).unwrap();
        let (items, _) = read(folder.path(), false).unwrap();
        assert_eq!((items[0].size, items[0].modified), (70_000, folders::milliseconds(about.modified())));
        assert_eq!(items[0].created, folders::milliseconds(about.created()));
    }

    #[test]
    fn reads_a_very_long_path() {
        let folder = tempfile::tempdir().unwrap();
        let mut long = folder.path().to_path_buf();
        for _ in 0..8 {
            long.push("a folder with quite a long name, as projects have them");
        }
        // Windows makes such a folder only with the long form of the path.
        let start = if cfg!(windows) { PathBuf::from(format!(r"\\?\{}", long.display())) } else { long.clone() };
        fs::create_dir_all(&start).unwrap();
        fs::write(start.join("deep.stp"), "1").unwrap();
        assert_eq!(names(&read(&long, false).unwrap().0), ["deep.stp"]);
        let all = Query { words: "deep".into(), ..Query::default() };
        assert_eq!(search(folder.path(), &all, false, 10, &AtomicBool::new(false), &|_, _| {}).unwrap().0.len(), 1);
    }

    #[test]
    fn shows_what_links_lead_to_and_does_not_follow_them() {
        let folder = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        make(other.path(), &[("one.stp", 9)]);
        if !link(other.path(), &folder.path().join("folder")) || !link(&other.path().join("one.stp"), &folder.path().join("file")) {
            return;
        }
        let (items, _) = read(folder.path(), false).unwrap();
        let seen: Vec<_> = items.iter().map(|item| (item.name.as_str(), item.size, item.flags & (LINK | FOLDER))).collect();
        assert_eq!(seen, [("file", 9, LINK), ("folder", 0, LINK | FOLDER)]);
        let all = search(folder.path(), &Query::default(), false, 100, &AtomicBool::new(false), &|_, _| {}).unwrap();
        assert_eq!(names(&all.0), ["file", "folder"]);
        let size = &measure(&[folder.path().to_path_buf()], &AtomicBool::new(false), &|_: &FolderSize| {})[0];
        // Only Windows tells at once that a link leads to a folder.
        assert_eq!((size.size, size.files + size.folders), (0, 2));
    }

    #[test]
    fn says_what_is_wrong_with_a_path() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("a.txt", 1)]);
        assert!(read(&folder.path().join("gone"), false).unwrap_err().contains("not there any more"));
        assert!(read(&folder.path().join("a.txt"), false).unwrap_err().contains("is a file"));
        assert!(whole(Path::new("a/b")).unwrap_err().contains("whole path"));
        let with_end = format!("{}{MAIN_SEPARATOR}", folder.path().display());
        assert_eq!(whole(Path::new(&with_end)).unwrap().as_os_str(), folder.path().as_os_str());
        #[cfg(windows)]
        assert_eq!(whole(Path::new("C:")).unwrap().as_os_str(), "C:\\");
    }

    #[test]
    fn compares_names_with_a_query() {
        let has = |words: &str, name: &str| Wanted::new(&Query { words: words.into(), ..Query::default() }).has_name(name);
        assert!(has("", "anything") && has("PUMP hous", "Housing of pump.pdf") && !has("pump x", "pump.stp"));
        assert!(has("*.stp", "A.STP") && !has("*.stp", "a.stp.txt") && has("a?c*", "abcd") && !has("a?c", "ac"));
        assert!(has("*a*b*", "xxaxxbxx") && !has("*a*b", "xxaxxbxx") && has("*.stp pump", "pump 1.stp") && has("gr?n*", "Grün.stp"));
        let ends = |name: &str| Wanted::new(&Query { extensions: vec!["prt".into(), "STEP".into()], ..Query::default() }).has_name(name);
        assert!(ends("a.step") && ends("bolt.PRT") && ends("bolt.prt.12") && !ends("step") && !ends("a.stp") && !ends("a.prt.old"));
    }

    #[test]
    fn takes_a_query_of_the_page() {
        let query: Query = serde_json::from_str(r#"{"words":"a","extensions":["stp"],"isFoldersOnly":true,"minSize":1153433.6,"since":1700000000000}"#).unwrap();
        assert!(query.is_folders_only && query.min_size == Some(1_153_433.6) && query.since == Some(1.7e12) && query.until.is_none());
    }

    #[test]
    fn searches_the_folders_below() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("Pump housing.ipt", 10), ("a/pump.stp", 2_000), ("a/b/HOUSING of pump.pdf", 30), ("a/b/other.txt", 1), ("~$x/pump.txt", 1)]);
        let run = |query: Query, shows_hidden: bool, most: usize| search(folder.path(), &query, shows_hidden, most, &AtomicBool::new(false), &|_, _| {}).unwrap();
        let words = |words: &str| Query { words: words.into(), ..Query::default() };
        assert_eq!(names(&run(words("pump housing"), false, 100).0), ["a/b/HOUSING of pump.pdf", "Pump housing.ipt"]);
        assert_eq!(names(&run(words("b"), false, 100).0), ["a/b"]);
        assert_eq!(run(words("pump"), true, 100).0.len(), 4);
        assert_eq!(names(&run(Query { min_size: Some(1_000.0), ..Query::default() }, false, 100).0), ["a/pump.stp"]);
        assert_eq!(names(&run(Query { is_folders_only: true, ..Query::default() }, false, 100).0), ["a", "a/b"]);
        assert!(run(Query { until: Some(1_000.0), ..Query::default() }, false, 100).0.is_empty());
        let (some, what) = run(words("pump"), false, 2);
        assert_eq!((some.len(), what), (2, CUT));
        assert_eq!(run(words("pump"), false, 3).1, 0);
    }

    #[test]
    fn a_search_ends_when_it_is_stopped() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("a.stp", 1)]);
        let running = Running::default();
        let is_stopped = running.searches.begin(7);
        running.searches.stop(7);
        assert_eq!(search(folder.path(), &Query::default(), false, 10, &is_stopped, &|_, _| {}).unwrap().1, CUT);
        // A new one with the same number is another one.
        let again = running.searches.begin(7);
        running.searches.end(7, &is_stopped);
        assert!(!again.load(Ordering::Relaxed));
        running.searches.stop(7);
        assert!(again.load(Ordering::Relaxed));
        let gone = search(&folder.path().join("gone"), &Query::default(), false, 10, &AtomicBool::new(false), &|_, _| {});
        assert!(gone.unwrap_err().contains("not there any more"));
    }

    #[test]
    fn measures_folders_and_files() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("one/a.bin", 100), ("one/b/c/d.bin", 50), ("one/b/~$e.bin", 7), ("two.bin", 9)]);
        fs::create_dir(folder.path().join("empty")).unwrap();
        let paths = ["one", "two.bin", "empty"].map(|name| folder.path().join(name));
        let last = Mutex::new(Vec::new());
        let sizes = measure(&paths, &AtomicBool::new(false), &|size: &FolderSize| last.lock().unwrap().push(size.clone()));
        let seen: Vec<_> = sizes.iter().map(|size| (size.size, size.files, size.folders, size.is_done)).collect();
        assert_eq!(seen, [(157, 3, 2, true), (9, 1, 0, true), (0, 0, 0, true)]);
        let last = last.into_inner().unwrap();
        assert!(sizes.iter().all(|size| last.iter().filter(|told| *told == size).count() == 1));
        assert!(!measure(&paths, &AtomicBool::new(true), &|_: &FolderSize| {})[0].is_done);
    }
}
