//! The names of all files on the disks of this computer, in memory, so that a search over everything takes a few
//! milliseconds. They are read once beside everything else, kept in a file, and then follow what changes.
//!
//! Only one thread changes the names: it reads the disks and hears the news of them. Searches read at the same time,
//! and only wait for the short moments in which a folder is put into the table.

mod about;
mod below;
mod disks;
mod hunt;
mod kept;
mod news;
mod table;
mod walk;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::folders::Entry;
use crate::scan::Query;
use about::Hit;
pub use below::{First, Later};
use hunt::Hunt;
use news::News;
use table::{Change, Names};

/// The window comes first: the disks are looked at a little later.
const LATE: Duration = Duration::from_secs(4);
/// The times of folders do not tell every change on every disk, so now and then all of them are read: in seconds.
const WHOLE: u64 = 7 * 24 * 60 * 60;
/// While the disks are read for the first time, what is there is kept this often.
const SLICE: Duration = Duration::from_secs(45);
/// When changes were missed, the disks are compared no more often than this.
const REST: Duration = Duration::from_secs(60);
/// How often the names are kept later on. The next start finds out what is missing anyway.
const KEEP: Duration = Duration::from_secs(60 * 60);
/// It is not worth it for fewer changes.
const MANY_CHANGES: usize = 500;
/// With more changes in a folder at once, it is read as a whole.
const MANY_IN_FOLDER: usize = 32;
/// Between two messages to the page while the disks are read, and afterwards.
const TELL: Duration = Duration::from_millis(400);
const TELL_SELDOM: Duration = Duration::from_secs(5);
/// So many of the best names are looked at when their size or time counts.
const CANDIDATES: usize = 20_000;
const MOST: usize = 5_000;

// ── Commands ───────────────────────────────────────────────────────────────

/// What was found, the best first.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// The number that the page gave the search.
    pub id: u64,
    pub entries: Vec<Entry>,
    /// How many fit in all.
    pub found: usize,
    /// There are more than those that were counted.
    pub is_cut: bool,
    /// A newer search ended this one.
    pub is_stopped: bool,
    pub ms: f64,
    /// How many names there are.
    pub all: usize,
    pub is_ready: bool,
    pub is_walking: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub names: usize,
    pub folders: usize,
    /// The disks were gone through to their end at least once.
    pub is_ready: bool,
    pub is_walking: bool,
    /// When the names were the same as on the disks: in milliseconds since 1970, or 0.
    pub updated: u64,
    /// What it takes in memory.
    pub bytes: usize,
    pub is_on: bool,
}

/// Finds files by their names on all disks of this computer. It ends the search before it.
#[tauri::command]
pub async fn find_everywhere(app: AppHandle, id: u64, query: Query, most: usize) -> Result<Found, String> {
    // Right here, and not first on the other thread, so that the newest one wins.
    let turn = app.state::<Everywhere>().begin_search();
    crate::beside(move || app.state::<Everywhere>().search(id, turn, &query, most.clamp(1, MOST))).await
}

#[tauri::command]
pub async fn find_state(app: AppHandle) -> Result<State, String> {
    crate::beside(move || app.state::<Everywhere>().state()).await
}

/// Turns the index on or off. Off, nothing of it stays, neither in memory nor on the disk.
#[tauri::command]
pub async fn find_set(app: AppHandle, is_on: bool) -> Result<State, String> {
    let set = move || -> Result<State, String> {
        let everywhere = app.state::<Everywhere>();
        if is_on != everywhere.is_on.load(Ordering::Relaxed) {
            if is_on {
                everywhere.turn_on()?;
                keep_up(&app, Duration::ZERO);
            } else {
                everywhere.turn_off()?;
            }
            tell(&app);
        }
        Ok(everywhere.state())
    };
    crate::beside(set).await?
}

/// Reads all disks again. What is known stays until then.
#[tauri::command]
pub async fn find_again(app: AppHandle) -> Result<(), String> {
    app.state::<Everywhere>().news.tell(|heard| heard.is_again = true);
    Ok(())
}

/// Call this once when the app starts.
pub fn start(app: &AppHandle) -> tauri::Result<()> {
    app.manage(Everywhere::new(app.path().app_local_data_dir()?.join("names")));
    if app.state::<Everywhere>().is_on.load(Ordering::Relaxed) {
        keep_up(app, LATE);
    }
    Ok(())
}

fn tell(app: &AppHandle) {
    let _ = app.emit("find-state", app.state::<Everywhere>().state());
}

/// The thread that reads the disks and hears of changes, until it is turned off.
fn keep_up(app: &AppHandle, late: Duration) {
    let app = app.clone();
    let turn = app.state::<Everywhere>().keeper_turn.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || app.state::<Everywhere>().keep_up(turn, &disks::roots(), late, &|| tell(&app)));
}

// ── The index ──────────────────────────────────────────────────────────────

pub struct Everywhere {
    /// Where the names are kept until the app is started again.
    folder: PathBuf,
    names: RwLock<Names>,
    news: Arc<News>,
    is_on: AtomicBool,
    is_ready: AtomicBool,
    is_walking: AtomicBool,
    /// The names were compared with the disks, and all changes since then were heard.
    is_sure: AtomicBool,
    updated: AtomicU64,
    /// Counts the searches: a new one ends the one before.
    search_turn: AtomicU64,
    /// Counts the threads that keep the names, in the same way.
    keeper_turn: AtomicU64,
    /// Held by the thread that keeps the names, so that there is never a second one.
    keeper: Mutex<()>,
}

/// Tells the page how far it is, but not too often.
struct Teller<'a> {
    tell: &'a (dyn Fn() + Sync),
    last: Mutex<Instant>,
}

impl Teller<'_> {
    fn now(&self) {
        *self.last.lock().unwrap() = Instant::now();
        (self.tell)();
    }

    fn after(&self, rest: Duration) {
        // Who finds it taken goes on: another thread is telling just now.
        if self.last.try_lock().is_ok_and(|last| last.elapsed() >= rest) {
            self.now();
        }
    }
}

fn since_1970() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// Some programs still know files by names such as `PROGRA~1`, and then the system tells of those.
fn may_be_short(name: &str) -> bool {
    name.split_once('~').is_some_and(|(_, rest)| rest.starts_with(|letter: char| letter.is_ascii_digit()))
}

impl Everywhere {
    pub fn new(folder: PathBuf) -> Self {
        let is_on = !folder.join("off").exists();
        Self {
            folder,
            names: RwLock::default(),
            news: Arc::default(),
            is_on: AtomicBool::new(is_on),
            is_ready: AtomicBool::new(false),
            is_walking: AtomicBool::new(false),
            is_sure: AtomicBool::new(false),
            updated: AtomicU64::new(0),
            search_turn: AtomicU64::new(0),
            keeper_turn: AtomicU64::new(0),
            keeper: Mutex::new(()),
        }
    }

    fn file(&self) -> PathBuf {
        self.folder.join("names.bin")
    }

    fn state(&self) -> State {
        let names = self.names.read().unwrap();
        State {
            names: names.len(),
            folders: names.folder_count(),
            is_ready: self.is_ready.load(Ordering::Relaxed),
            is_walking: self.is_walking.load(Ordering::Relaxed),
            updated: self.updated.load(Ordering::Relaxed),
            bytes: names.bytes(),
            is_on: self.is_on.load(Ordering::Relaxed),
        }
    }

    fn turn_on(&self) -> Result<(), String> {
        let mark = self.folder.join("off");
        if mark.exists() {
            fs::remove_file(&mark).map_err(|error| format!("The search could not be turned on: {error}"))?;
        }
        self.is_on.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn turn_off(&self) -> Result<(), String> {
        let mark = self.folder.join("off");
        let marked = fs::create_dir_all(&self.folder).and_then(|()| fs::write(&mark, ""));
        marked.map_err(|error| format!("The search could not be turned off: {error}"))?;
        self.is_on.store(false, Ordering::Relaxed);
        self.keeper_turn.fetch_add(1, Ordering::Relaxed);
        self.search_turn.fetch_add(1, Ordering::Relaxed);
        self.news.tell(|heard| heard.is_called = true);
        // Until its thread has ended, it could still write the file.
        let _only = self.keeper.lock().unwrap();
        let old = std::mem::take(&mut *self.names.write().unwrap());
        drop(old);
        self.is_ready.store(false, Ordering::Relaxed);
        self.is_sure.store(false, Ordering::Relaxed);
        self.updated.store(0, Ordering::Relaxed);
        let file = self.file();
        if file.exists() {
            fs::remove_file(&file).map_err(|error| format!("The list of names could not be removed: {error}"))?;
        }
        Ok(())
    }

    // ── Searching ──────────────────────────────────────────────────────────

    fn begin_search(&self) -> u64 {
        self.search_turn.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn search(&self, id: u64, turn: u64, query: &Query, most: usize) -> Found {
        let started = Instant::now();
        let is_stopped = || self.search_turn.load(Ordering::Relaxed) != turn;
        let hunt = Hunt::new(query);
        let (hits, mut found, all) = {
            let names = self.names.read().unwrap();
            let (best, found) = hunt.best(&names, if hunt.has_conditions { CANDIDATES } else { most }, &is_stopped);
            let hits: Vec<Hit> = best.into_iter().map(|at| Hit { path: names.path(at), flags: names.flags(at as usize) }).collect();
            (hits, found, names.len())
        };
        let read = about::read(&hits, &hunt, most, &is_stopped);
        let mut is_cut = false;
        if hunt.has_conditions {
            // How many of the others are as large or as new as wanted is not known.
            is_cut = read.is_cut || found > hits.len();
            found = read.entries.len();
        } else {
            found = found.saturating_sub(read.gone.len());
        }
        if !read.gone.is_empty() {
            self.news.tell(|heard| heard.paths.extend(read.gone));
        }
        Found {
            id,
            entries: read.entries,
            found,
            is_cut,
            is_stopped: is_stopped(),
            ms: started.elapsed().as_secs_f64() * 1000.0,
            all,
            is_ready: self.is_ready.load(Ordering::Relaxed),
            is_walking: self.is_walking.load(Ordering::Relaxed),
        }
    }

    // ── Keeping up ─────────────────────────────────────────────────────────

    /// Loads the names, compares them with the disks, and then follows the changes. Ends when it is not its `turn` any more.
    fn keep_up(&self, turn: u64, roots: &[PathBuf], late: Duration, tell: &(dyn Fn() + Sync)) {
        let _only = self.keeper.lock().unwrap();
        let goes_on = || self.keeper_turn.load(Ordering::Relaxed) == turn;
        if !goes_on() {
            return;
        }
        // What is left of the time before it was turned off.
        drop(self.news.wait(Duration::ZERO));
        let teller = Teller { tell, last: Mutex::new(Instant::now()) };
        let mut whole = self.load(roots);
        teller.now();
        self.news.pause(late);
        // Before the disks are looked at, so that no change falls between the two.
        let (mut watcher, mut hears_all) = news::listen(roots, &self.news);
        let mut is_lost = true;
        let mut is_again = since_1970().as_secs().saturating_sub(whole) > WHOLE;
        let mut compared: Option<Instant> = None;
        let mut kept = Instant::now();
        while goes_on() {
            if is_again || (is_lost && compared.is_none_or(|time| time.elapsed() >= REST)) {
                if !self.compare(is_again, whole, &goes_on, &teller) {
                    break;
                }
                if is_again {
                    whole = since_1970().as_secs();
                }
                if is_again || self.names.read().unwrap().changes >= MANY_CHANGES {
                    self.keep(whole);
                    kept = Instant::now();
                }
                (is_lost, is_again) = (false, false);
                compared = Some(Instant::now());
                self.is_sure.store(hears_all, Ordering::Relaxed);
            }
            let heard = self.news.wait(if is_lost { REST } else { KEEP });
            if !goes_on() {
                break;
            }
            is_again |= heard.is_again;
            // A disk that tells nothing is compared now and then.
            is_lost |= heard.is_lost || heard.is_deaf || (!hears_all && compared.is_none_or(|time| time.elapsed() >= KEEP));
            if is_lost || is_again {
                self.is_sure.store(false, Ordering::Relaxed);
            }
            if heard.is_deaf {
                // The old one first: two would tell everything twice.
                drop(watcher.take());
                (watcher, hears_all) = news::listen(roots, &self.news);
            }
            if !heard.paths.is_empty() {
                self.catch_up(&heard.paths, &goes_on);
                self.updated.store(since_1970().as_millis() as u64, Ordering::Relaxed);
                teller.after(TELL_SELDOM);
            }
            self.news.done();
            self.repack();
            if kept.elapsed() >= KEEP && self.names.read().unwrap().changes >= MANY_CHANGES {
                self.keep(whole);
                kept = Instant::now();
            }
        }
        self.is_walking.store(false, Ordering::Relaxed);
        self.is_sure.store(false, Ordering::Relaxed);
    }

    /// Takes the names from the last time. Gives when all folders were read last, in seconds since 1970.
    fn load(&self, roots: &[PathBuf]) -> u64 {
        let (mut names, whole, was_ready) = kept::read(&self.file()).map_or_else(|| (Names::default(), 0, false), |kept| (kept.names, kept.whole, kept.is_ready));
        let roots: Vec<String> = roots.iter().map(|root| root.to_string_lossy().into_owned()).collect();
        let has_new = names.set_roots(&roots);
        *self.names.write().unwrap() = names;
        self.is_ready.store(was_ready && !has_new, Ordering::Relaxed);
        whole
    }

    fn keep(&self, whole: u64) {
        // The disk is only written to when the names are free again.
        let bytes = kept::pack(&self.names.read().unwrap(), whole, self.is_ready.load(Ordering::Relaxed));
        // Without the file, the next start of the app only has to read the disks again.
        if kept::write(&self.file(), &bytes).is_ok() {
            self.names.write().unwrap().changes = 0;
        }
    }

    /// Goes through the disks, and reads the folders that changed since the last time, or all of them.
    /// False if it was ended before it was through.
    fn compare(&self, is_again: bool, whole: u64, goes_on: &(dyn Fn() -> bool + Sync), teller: &Teller) -> bool {
        self.is_walking.store(true, Ordering::Relaxed);
        teller.now();
        if is_again {
            self.names.write().unwrap().mark_unread();
        }
        let is_long = is_again || !self.is_ready.load(Ordering::Relaxed);
        let mut waiting = self.names.read().unwrap().roots().to_vec();
        loop {
            let started = Instant::now();
            let goes_on_now = || goes_on() && !(is_long && started.elapsed() > SLICE);
            let is_through = walk::walk(&self.names, waiting, &goes_on_now, &|| teller.after(TELL));
            if !goes_on() {
                self.is_walking.store(false, Ordering::Relaxed);
                return false;
            }
            if is_through {
                break;
            }
            // Who closes the app now goes on from here the next time.
            self.keep(whole);
            waiting = self.names.read().unwrap().unread();
        }
        self.is_ready.store(true, Ordering::Relaxed);
        self.is_walking.store(false, Ordering::Relaxed);
        self.updated.store(since_1970().as_millis() as u64, Ordering::Relaxed);
        teller.now();
        true
    }

    /// Looks up what is at these paths now. In which order things happened does not matter.
    fn catch_up(&self, paths: &HashSet<PathBuf>, goes_on: &(dyn Fn() -> bool + Sync)) {
        let mut places: HashMap<u32, HashSet<String>> = HashMap::new();
        // A new folder can have the name of one that went just before: these are compared, too.
        let mut known = Vec::new();
        {
            let names = self.names.read().unwrap();
            for (folder, name) in paths.iter().filter_map(|path| names.belongs(path)) {
                known.extend(names.folder_named(folder, &name));
                places.entry(folder).or_default().insert(name);
            }
        }
        let mut all = Change::default();
        for (folder, pieces) in places {
            if !goes_on() {
                return;
            }
            let path = PathBuf::from(self.names.read().unwrap().folder_path(folder));
            let change = self.look_up(folder, &path, pieces).unwrap_or_default();
            all.come.extend(change.come);
            all.gone.extend(change.gone);
        }
        let mut waiting = self.move_folders(all);
        {
            let names = self.names.read().unwrap();
            waiting.extend(known.into_iter().filter(|folder| names.is_there(*folder)));
        }
        if !waiting.is_empty() {
            walk::walk(&self.names, waiting, goes_on, &|| ());
        }
    }

    /// Takes what these names in a folder are now. None if the folder itself is not there.
    fn look_up(&self, folder: u32, path: &Path, pieces: HashSet<String>) -> Option<Change> {
        if pieces.len() <= MANY_IN_FOLDER && !pieces.iter().any(|name| may_be_short(name)) {
            let now = |name: String| {
                let flags = walk::flags_of(&path.join(&name));
                (name, flags)
            };
            let seen: Vec<(String, Option<u8>)> = pieces.into_iter().map(now).collect();
            if let Some(change) = self.names.write().unwrap().set(folder, &seen) {
                return Some(change);
            }
        }
        let (modified, items) = walk::read(path, 0)?;
        let items = items?;
        Some(self.names.write().unwrap().fill(folder, modified, &items))
    }

    /// A folder that came and has the same time as one that is gone is that one, with another name or in another place:
    /// its files need not be read again. Gives the folders to look through.
    fn move_folders(&self, Change { come, gone }: Change) -> Vec<u32> {
        let times: Vec<Option<u64>> = {
            let paths: Vec<String> = come.iter().map(|folder| self.names.read().unwrap().folder_path(*folder)).collect();
            paths.iter().map(|path| if gone.is_empty() { None } else { walk::modified_of(Path::new(path)) }).collect()
        };
        let mut names = self.names.write().unwrap();
        let mut by_time: HashMap<u64, (Vec<u32>, Vec<u32>)> = HashMap::new();
        for folder in &gone {
            by_time.entry(names.folder(*folder).modified).or_default().0.push(*folder);
        }
        for (folder, time) in come.iter().zip(times) {
            let Some(time) = time else { continue };
            if let Some((_, new)) = by_time.get_mut(&time) {
                new.push(*folder);
            }
        }
        // 0 is no time. And with two of the same time, nobody knows which one is which.
        for (_, (old, new)) in by_time.iter().filter(|(time, _)| **time != 0) {
            if let ([from], [to]) = (&old[..], &new[..]) {
                if !names.folder(*to).is_closed {
                    names.adopt(*from, *to);
                }
            }
        }
        gone.into_iter().for_each(|folder| names.strike(folder));
        come
    }

    fn repack(&self) {
        if self.names.read().unwrap().needs_repacking() {
            let new = self.names.read().unwrap().repacked();
            // The old one is let go of after the names are free again.
            let old = std::mem::replace(&mut *self.names.write().unwrap(), new);
            drop(old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(60);

    fn words(words: &str) -> Query {
        Query { words: words.into(), ..Query::default() }
    }

    fn found(all: &Everywhere, text: &str) -> Vec<PathBuf> {
        let turn = all.begin_search();
        all.search(1, turn, &words(text), 200).entries.into_iter().map(|entry| entry.path).collect()
    }

    /// A folder to look through, with its real path: on macOS the temporary folder is behind a link.
    fn place(folder: &tempfile::TempDir) -> PathBuf {
        let root = folder.path().join("disk");
        fs::create_dir(&root).unwrap();
        if cfg!(windows) { root } else { root.canonicalize().unwrap() }
    }

    fn write(path: PathBuf) -> PathBuf {
        let path: PathBuf = path.components().collect();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x").unwrap();
        path
    }

    /// Runs the thread that keeps the names while `work` is done.
    fn kept_up(all: &Arc<Everywhere>, root: &Path, work: impl FnOnce()) {
        let (own, roots) = (all.clone(), [root.to_path_buf()]);
        let turn = all.keeper_turn.fetch_add(1, Ordering::Relaxed) + 1;
        let thread = std::thread::spawn(move || own.keep_up(turn, &roots, Duration::ZERO, &|| ()));
        until("the disk was not read", || all.updated.load(Ordering::Relaxed) > 0 && !all.is_walking.load(Ordering::Relaxed));
        work();
        all.keeper_turn.fetch_add(1, Ordering::Relaxed);
        all.news.tell(|heard| heard.is_called = true);
        thread.join().unwrap();
    }

    fn until(problem: &str, is_so: impl Fn() -> bool) {
        let started = Instant::now();
        while !is_so() {
            assert!(started.elapsed() < LONG, "{problem}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    #[test]
    fn follows_what_changes_on_the_disk() {
        let folder = tempfile::tempdir().unwrap();
        let root = place(&folder);
        let plan = write(root.join("jobs/42/plan.dwg"));
        write(root.join("jobs/42/deep/plan of the pump.txt"));
        let all = Arc::new(Everywhere::new(folder.path().join("kept")));
        kept_up(&all, &root, || {
            assert!(all.state().is_ready && all.state().names == 6);
            assert_eq!(found(&all, "plan")[0], plan);

            let new = write(root.join("jobs/43/new plan.dwg"));
            until("a new folder was not seen", || found(&all, "new plan") == [new.clone()]);

            // In its own folder a file is found as soon as it is there, heard of or not.
            let newest = write(root.join("jobs/43/newest.dwg"));
            let below = all.search_below(&root.join("jobs"), &words("newest"), false, 10, &|| false).unwrap();
            let items = below.later.and_then(|later| later.finish(&|| false)).map_or(below.items, |(items, _)| items);
            assert_eq!(items.iter().map(|item| root.join("jobs").join(&item.name)).collect::<Vec<_>>(), [newest.clone()]);
            fs::remove_file(newest).unwrap();
            // And once it was heard of, the names are good for folders of any size.
            until("the names are not sure", || all.is_sure.load(Ordering::Relaxed));

            fs::remove_file(&plan).unwrap();
            until("a file is still there", || all.state().names == 7);

            // All below it moves along.
            fs::rename(root.join("jobs/42"), root.join("pumps")).unwrap();
            let moved: PathBuf = root.join("pumps/deep/plan of the pump.txt").components().collect();
            until("a renamed folder was not seen", || found(&all, "plan pump") == [moved.clone()]);

            fs::remove_dir_all(root.join("pumps")).unwrap();
            until("a folder is still there", || found(&all, "pump").is_empty() && all.state().names == 4);
        });
    }

    #[test]
    fn starts_with_what_was_kept_and_finds_out_what_changed() {
        let folder = tempfile::tempdir().unwrap();
        let root = place(&folder);
        write(root.join("a/one.txt"));
        let two = write(root.join("b/two.txt"));
        let kept = folder.path().join("kept");
        let all = Arc::new(Everywhere::new(kept.clone()));
        kept_up(&all, &root, || ());
        drop(all);

        fs::remove_dir_all(root.join("a")).unwrap();
        let three = write(root.join("b/c/three.txt"));
        let all = Arc::new(Everywhere::new(kept.clone()));
        all.load(&[root.clone()]);
        // Right at the start, before the disk was looked at.
        assert!(all.state().is_ready && all.state().names == 5);
        assert_eq!(found(&all, "two"), [two]);
        kept_up(&all, &root, || {
            assert_eq!(found(&all, "three"), [three]);
            assert!(found(&all, "one").is_empty() && all.state().names == 5);
        });

        // A damaged file does no harm.
        fs::write(all.file(), "damaged").unwrap();
        let all = Arc::new(Everywhere::new(kept));
        kept_up(&all, &root, || assert_eq!(all.state().names, 5));
    }

    #[test]
    fn off_nothing_of_it_stays() {
        let folder = tempfile::tempdir().unwrap();
        let root = place(&folder);
        write(root.join("one.txt"));
        let kept = folder.path().join("kept");
        let all = Arc::new(Everywhere::new(kept.clone()));
        kept_up(&all, &root, || ());
        assert!(all.file().is_file());
        all.turn_off().unwrap();
        assert!(!all.file().exists() && found(&all, "one").is_empty() && !all.state().is_ready);
        assert!(!Everywhere::new(kept.clone()).is_on.load(Ordering::Relaxed));
        all.turn_on().unwrap();
        assert!(Everywhere::new(kept).is_on.load(Ordering::Relaxed));
        kept_up(&all, &root, || assert_eq!(found(&all, "one").len(), 1));
    }

    #[test]
    fn moves_folders_without_reading_them_again() {
        let folder = tempfile::tempdir().unwrap();
        let root = place(&folder);
        write(root.join("old/a/one.txt"));
        let all = Everywhere::new(folder.path().join("kept"));
        all.load(&[root.clone()]);
        let roots = all.names.read().unwrap().roots().to_vec();
        walk::walk(&all.names, roots, &|| true, &|| ());
        let before = all.names.read().unwrap().slots();
        fs::rename(root.join("old"), root.join("new")).unwrap();
        all.catch_up(&HashSet::from([root.join("old"), root.join("new")]), &|| true);
        // Only the name of the folder itself is a new one.
        assert_eq!(all.names.read().unwrap().slots(), before + 1);
        let moved: PathBuf = root.join("new/a/one.txt").components().collect();
        assert_eq!(found(&all, "one"), [moved]);
    }

    #[test]
    fn a_new_folder_does_not_get_the_files_of_one_with_its_name() {
        let folder = tempfile::tempdir().unwrap();
        let root = place(&folder);
        write(root.join("a/one.txt"));
        let all = Everywhere::new(folder.path().join("kept"));
        all.load(&[root.clone()]);
        let roots = all.names.read().unwrap().roots().to_vec();
        walk::walk(&all.names, roots, &|| true, &|| ());
        fs::rename(root.join("a"), root.join("b")).unwrap();
        let two = write(root.join("a/two.txt"));
        all.catch_up(&HashSet::from([root.join("a"), root.join("b")]), &|| true);
        assert_eq!(found(&all, "two"), [two]);
        let moved: PathBuf = root.join("b/one.txt").components().collect();
        assert_eq!(found(&all, "one"), [moved]);
        assert_eq!(all.state().names, 5);
    }

    #[test]
    fn a_search_finds_out_what_is_gone_and_a_newer_one_ends_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = place(&folder);
        let path = write(root.join("one.txt"));
        let all = Everywhere::new(folder.path().join("kept"));
        all.load(&[root.clone()]);
        let roots = all.names.read().unwrap().roots().to_vec();
        walk::walk(&all.names, roots, &|| true, &|| ());
        let old = all.begin_search();
        let turn = all.begin_search();
        let result = all.search(7, turn, &words("one"), 10);
        assert!(result.id == 7 && result.found == 1 && !result.is_stopped && !result.is_cut && result.all == 2);
        assert!(all.search(6, old, &words("one"), 10).is_stopped);

        fs::remove_file(&path).unwrap();
        assert!(found(&all, "one").is_empty());
        assert!(all.news.wait(Duration::ZERO).paths.contains(&path));
    }

    #[test]
    fn knows_short_names() {
        assert!(may_be_short("PROGRA~1") && may_be_short("LONGNA~12.TXT"));
        assert!(!may_be_short("~$plan.docx") && !may_be_short("plan~.txt") && !may_be_short("plan"));
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let state = State { names: 2, folders: 1, is_ready: true, is_walking: false, updated: 5, bytes: 9, is_on: true };
        let text = serde_json::to_string(&state).unwrap();
        assert_eq!(text, r#"{"names":2,"folders":1,"isReady":true,"isWalking":false,"updated":5,"bytes":9,"isOn":true}"#);
    }
}
