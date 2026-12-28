//! Looks through all drives for parts that are not where their assembly says.
//! That is only done when the user asks for it. Only the names and places of
//! files are kept, on this computer, so that the next search is quick.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::parts::{is_same, pieces};

/// The files that assemblies are made of.
const PARTS: [&str; 34] = [
    "3dm", "asab", "asat", "asm", "catpart", "catproduct", "cgr", "easm", "eprt", "f3d", "fcstd", "glb", "gltf", "iam", "iges", "igs", "ipt", "jt", "par",
    "prt", "psm", "sab", "sat", "sldasm", "sldprt", "smb", "smt", "step", "stp", "stpz", "usd", "usda", "x_b", "x_t",
];
/// Large folders where nobody keeps parts, wherever they are.
const LEFT_OUT: [&str; 3] = ["$recycle.bin", "appdata", "node_modules"];
/// Those of the system, straight on a drive: somebody else may well have a folder with parts called `Windows` or `Library`.
const SYSTEM: [&str; 13] = [
    "$windows.~bt", "applications", "library", "perflogs", "private", "program files", "program files (x86)", "recovery", "system",
    "system volume information", "usr", "windows", "windows.old",
];
/// Names that programs give by themselves: another project surely has them too.
const USUAL: [&str; 14] =
    ["assem", "assembly", "bauteil", "baugruppe", "body", "component", "model", "new part", "part", "piece", "pieza", "solid", "teil", "untitled"];
/// A drive is gone through again after this time, if a part is missing.
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);
/// A search does not keep a network drive busy for longer. The next one goes on from there.
const LONGEST: Duration = Duration::from_secs(180);
/// Between two messages to the page.
const TELL: Duration = Duration::from_millis(300);
/// The first line of a kept index. Another version of the app that keeps it in another way does not read it.
const KEPT: &str = "UniView index 2";

/// A search that has not come to the end of a drive.
#[derive(Default)]
struct Rest {
    /// The folders that were looked into, by their hashes: a drive can have a million.
    seen: HashSet<u64>,
    /// Those that were found but not yet looked into.
    waiting: VecDeque<PathBuf>,
}

/// The CAD files of a drive.
#[derive(Default)]
struct Files {
    folders: Vec<PathBuf>,
    /// By the names in small letters, and those of Creo without their versions.
    names: HashMap<Box<str>, Vec<(u32, Box<str>)>>,
    count: usize,
}

impl Files {
    fn add(&mut self, folder: PathBuf, names: Vec<String>) {
        if names.is_empty() {
            return;
        }
        let at = self.folders.len() as u32;
        self.folders.push(folder);
        for name in names {
            self.names.entry(key_of(&name).into()).or_default().push((at, name.into()));
            self.count += 1;
        }
    }

    fn places<'a>(&'a self, name: &str) -> impl Iterator<Item = (&'a Path, &'a str)> + use<'a> {
        self.names.get(name).into_iter().flatten().map(|(folder, name)| (self.folders[*folder as usize].as_path(), &**name))
    }
}

struct Drive {
    root: PathBuf,
    files: RwLock<Files>,
    /// When all of it was gone through, in seconds since 1970, or 0.
    done: AtomicU64,
    rest: Mutex<Option<Rest>>,
}

pub struct Index {
    /// Where the names are kept until the app is started again.
    kept: PathBuf,
    drives: Mutex<Vec<Arc<Drive>>>,
    /// Counts the searches: a new one ends the one before.
    turn: AtomicU64,
    is_busy: AtomicBool,
}

/// A part that was found by its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    /// More than the name speaks for it.
    pub is_sure: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// The assembly that is searched for.
    pub from: PathBuf,
    pub place: PathBuf,
    pub folders: usize,
    pub found: usize,
    pub wanted: usize,
    pub is_done: bool,
    /// Some drives were not gone through to their end.
    pub has_more: bool,
}

/// A drive, and whether others use it too.
#[derive(Debug, Clone, PartialEq)]
pub struct Root {
    pub path: PathBuf,
    pub is_shared: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Known {
    pub files: usize,
    pub drives: Vec<PathBuf>,
    pub is_busy: bool,
}

/// `bolt.prt.3` is a version of `bolt.prt`.
fn key_of(name: &str) -> String {
    let name = name.to_lowercase();
    match name.rsplit_once('.') {
        Some((start, version)) if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) && (start.ends_with(".prt") || start.ends_with(".asm")) => start.to_string(),
        _ => name,
    }
}

fn version_of(name: &str) -> u32 {
    name.rsplit('.').next().and_then(|end| end.parse().ok()).unwrap_or(0)
}

fn is_part(name: &str) -> bool {
    let key = key_of(name);
    key.rsplit_once('.').is_some_and(|(_, extension)| PARTS.binary_search(&extension).is_ok())
}

/// Such as `Part1.ipt`: found alone, it can be of any project.
fn is_usual(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(|c: char| c.is_ascii_digit() || " _-()".contains(c));
    stem.len() < 2 || USUAL.contains(&stem.to_lowercase().as_str())
}

/// The folders that both paths end with.
fn same_end(a: &[&str], b: &[&str]) -> usize {
    a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| is_same(a, b)).count()
}

/// The folders that both paths start with.
fn same_start(a: &[&str], b: &[&str]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| is_same(a, b)).count()
}

impl Index {
    pub fn new(kept: PathBuf) -> Self {
        Self { kept, drives: Mutex::default(), turn: AtomicU64::new(0), is_busy: AtomicBool::new(false) }
    }

    fn drive(&self, root: &Path) -> Arc<Drive> {
        let mut drives = self.drives.lock().unwrap();
        if let Some(drive) = drives.iter().find(|drive| drive.root == root) {
            return drive.clone();
        }
        let (files, done) = read_kept(&self.file_of(root)).unwrap_or_default();
        let rest = if done == 0 { read_rest(&self.file_of(root).with_extension("rest")) } else { None };
        let drive = Arc::new(Drive { root: root.to_path_buf(), files: RwLock::new(files), done: AtomicU64::new(done), rest: Mutex::new(rest) });
        drives.push(drive.clone());
        drive
    }

    fn file_of(&self, root: &Path) -> PathBuf {
        let name: String = root.to_string_lossy().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        self.kept.join(format!("{name}.txt"))
    }

    /// Reads what was kept the last time, for all drives of this computer.
    pub fn load(&self, roots: &[Root]) {
        for root in roots {
            self.drive(&root.path);
        }
    }

    pub fn known(&self) -> Known {
        let drives = self.drives.lock().unwrap().clone();
        let drives: Vec<_> = drives.iter().filter(|drive| drive.files.read().unwrap().count > 0).collect();
        Known {
            files: drives.iter().map(|drive| drive.files.read().unwrap().count).sum(),
            drives: drives.iter().map(|drive| drive.root.clone()).collect(),
            is_busy: self.is_busy.load(Ordering::Relaxed),
        }
    }

    pub fn forget(&self) {
        self.stop();
        self.drives.lock().unwrap().clear();
        let _ = fs::remove_dir_all(&self.kept);
    }

    pub fn stop(&self) {
        self.turn.fetch_add(1, Ordering::Relaxed);
    }

    /// The place that fits best: with the folders of the stored path, or else the nearest to the assembly.
    pub fn find(&self, stored: &str, assembly: &Path) -> Option<Found> {
        let stored = pieces(stored);
        let (name, above) = stored.split_last()?;
        let key = key_of(name);
        let from = assembly.parent()?.to_string_lossy().into_owned();
        let from = pieces(&from);
        let drives = self.drives.lock().unwrap().clone();
        let mut places = Vec::new();
        for drive in &drives {
            for (folder, name) in drive.files.read().unwrap().places(&key) {
                let text = folder.to_string_lossy();
                let own = pieces(&text);
                places.push(((same_end(&own, above), same_start(&own, &from), version_of(name)), folder.join(name)));
            }
        }
        places.sort_by(|a, b| b.0.cmp(&a.0));
        let others = places.len();
        // A file can be gone since its name was kept.
        let ((end, start, _), path) = places.into_iter().find(|(_, path)| path != assembly && path.is_file())?;
        let is_near = start > 1 && start + 2 >= from.len();
        Some(Found { path, is_sure: end > 0 || is_near || (others == 1 && !is_usual(name)) })
    }

    /// Goes through the drives until all of `wanted` are found: first what is
    /// around the assembly, then the rest of its drive, then the other drives.
    /// Returns how many were found.
    pub fn search(&self, assembly: &Path, wanted: &[String], roots: &[Root], tell: impl Fn(Progress)) -> usize {
        let own = self.turn.fetch_add(1, Ordering::Relaxed) + 1;
        let is_wanted = || self.turn.load(Ordering::Relaxed) == own;
        self.is_busy.store(true, Ordering::Relaxed);
        let mut progress =
            Progress { from: assembly.to_path_buf(), place: PathBuf::new(), folders: 0, found: 0, wanted: wanted.len(), is_done: false, has_more: false };
        let mut missing: HashSet<String> = wanted.iter().filter_map(|stored| pieces(stored).last().map(|name| key_of(name))).collect();
        let home = roots.iter().filter(|root| assembly.starts_with(&root.path)).max_by_key(|root| root.path.as_os_str().len());
        let order = home.into_iter().chain(roots.iter().filter(|root| Some(*root) != home));
        for root in order {
            let drive = self.drive(&root.path);
            {
                let files = drive.files.read().unwrap();
                missing.retain(|key| files.places(key).next().is_none());
            }
            if missing.is_empty() || !is_wanted() {
                break;
            }
            // With nothing new to see there, the names from the last time say it all.
            if now().saturating_sub(drive.done.load(Ordering::Relaxed)) < FRESH.as_secs() {
                continue;
            }
            // A drive that is not connected now can be there the next time.
            if fs::read_dir(&root.path).is_err() {
                progress.has_more = true;
                continue;
            }
            let start = if Some(root) == home { assembly.parent().unwrap_or(&root.path) } else { &root.path };
            let kept = drive.rest.lock().unwrap().take();
            let goes_on = kept.is_some();
            let mut rest = kept.unwrap_or_default();
            // From the assembly outwards. What was seen already is left out, with what waits below it.
            let around: Vec<_> = start.ancestors().take_while(|folder| folder.starts_with(&root.path)).map(Path::to_path_buf).collect();
            let mut files = Files::default();
            let mut told = Instant::now();
            let started = Instant::now();
            let is_whole = walk(&around, &mut rest, |folder, found| {
                progress.folders += 1;
                for name in &found {
                    missing.remove(&key_of(name));
                }
                files.add(folder.to_path_buf(), found);
                if told.elapsed() > TELL {
                    told = Instant::now();
                    progress.place = folder.to_path_buf();
                    progress.found = wanted.len().saturating_sub(missing.len());
                    tell(progress.clone());
                }
                is_wanted() && !missing.is_empty() && !(root.is_shared && started.elapsed() > LONGEST)
            });
            progress.has_more |= !is_whole;
            self.keep(&drive, files, rest, is_whole, goes_on);
        }
        progress.found = if is_wanted() { wanted.iter().filter(|stored| self.find(stored, assembly).is_some()).count() } else { 0 };
        progress.is_done = true;
        let found = progress.found;
        if is_wanted() {
            self.is_busy.store(false, Ordering::Relaxed);
        }
        tell(progress);
        found
    }

    /// Adds what a search has seen. What was known before still helps for folders that it did not come to.
    fn keep(&self, drive: &Drive, mut files: Files, rest: Rest, is_whole: bool, goes_on: bool) {
        let mut known = drive.files.write().unwrap();
        if goes_on || !is_whole {
            let seen: HashSet<PathBuf> = files.folders.iter().cloned().collect();
            let mut old: HashMap<u32, Vec<String>> = HashMap::new();
            for (folder, name) in known.names.values().flatten() {
                old.entry(*folder).or_default().push(name.to_string());
            }
            for (folder, names) in old {
                let folder = &known.folders[folder as usize];
                if !seen.contains(folder) {
                    files.add(folder.clone(), names);
                }
            }
        }
        *known = files;
        let done = if is_whole { now() } else { 0 };
        drive.done.store(done, Ordering::Relaxed);
        // Without these files, the next start of the app only has to look again.
        let path = self.file_of(&drive.root);
        let _ = write_kept(&path, &known, done);
        let path = path.with_extension("rest");
        if is_whole {
            let _ = fs::remove_file(path);
        } else {
            let _ = write_rest(&path, &rest);
            *drive.rest.lock().unwrap() = Some(rest);
        }
    }
}

/// In seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn hash_of(folder: &Path) -> u64 {
    // The same on each start of the app, unlike the hashes of a `HashSet`.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    // In pieces and in small letters: a typed path can be written in another way.
    for piece in folder.components() {
        for byte in piece.as_os_str().to_string_lossy().to_lowercase().bytes().chain([b'/']) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
    hash
}

/// The hashes of the folders that were seen, and the paths of those that wait.
fn write_rest(path: &Path, rest: &Rest) -> std::io::Result<()> {
    let mut out = BufWriter::new(fs::File::create(path)?);
    out.write_all(&(rest.seen.len() as u64).to_le_bytes())?;
    for hash in &rest.seen {
        out.write_all(&hash.to_le_bytes())?;
    }
    for folder in &rest.waiting {
        writeln!(out, "{}", folder.to_string_lossy())?;
    }
    out.flush()
}

fn read_rest(path: &Path) -> Option<Rest> {
    let data = fs::read(path).ok()?;
    let number = |at: usize| Some(u64::from_le_bytes(data.get(at..at.checked_add(8)?)?.try_into().ok()?));
    let count = usize::try_from(number(0)?).ok()?;
    let end = count.checked_mul(8)?.checked_add(8)?;
    let waiting = std::str::from_utf8(data.get(end..)?).ok()?.lines().map(PathBuf::from).collect();
    Some(Rest { seen: (0..count).map(|i| number(8 + 8 * i)).collect::<Option<_>>()?, waiting })
}

fn write_kept(path: &Path, files: &Files, done: u64) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(path))?;
    let mut names: Vec<Vec<&str>> = vec![Vec::new(); files.folders.len()];
    for (folder, name) in files.names.values().flatten() {
        names[*folder as usize].push(name);
    }
    let next = path.with_extension("new");
    let mut out = BufWriter::new(fs::File::create(&next)?);
    writeln!(out, "{KEPT}\n{done}")?;
    for (folder, names) in files.folders.iter().zip(names) {
        writeln!(out, "/{}", folder.to_string_lossy())?;
        for name in names {
            writeln!(out, "{name}")?;
        }
    }
    out.into_inner()?.sync_all()?;
    fs::rename(next, path)
}

fn read_kept(path: &Path) -> Option<(Files, u64)> {
    let mut lines = BufReader::new(fs::File::open(path).ok()?).lines().map_while(Result::ok);
    if lines.next()? != KEPT {
        return None;
    }
    let done = lines.next()?.parse().ok()?;
    let mut files = Files::default();
    let mut open: Option<(PathBuf, Vec<String>)> = None;
    // No name of a file starts with a slash.
    for line in lines {
        if let Some(folder) = line.strip_prefix('/') {
            if let Some((folder, names)) = open.replace((folder.into(), Vec::new())) {
                files.add(folder, names);
            }
        } else if let Some((_, names)) = &mut open {
            names.push(line);
        }
    }
    if let Some((folder, names)) = open {
        files.add(folder, names);
    }
    Some((files, done))
}

/// On macOS, the programs of a user keep their data in `Library` there.
fn is_home(folder: &Path) -> bool {
    cfg!(target_os = "macos") && std::env::home_dir().is_some_and(|home| home == folder)
}

/// Looks into the folders below the first of `around`, then below the next, and
/// so on, and at last into those that wait from another time. `see` gets each
/// folder with the CAD files in it, and says whether to go on. Returns whether
/// there is nothing left to look into; what is left stays in `rest`.
///
/// One folder after the other: others work on a network drive too.
fn walk(around: &[PathBuf], rest: &mut Rest, mut see: impl FnMut(&Path, Vec<String>) -> bool) -> bool {
    let mut later: VecDeque<PathBuf> = around.iter().cloned().chain(rest.waiting.drain(..)).collect();
    while let Some(base) = later.pop_front() {
        let mut waiting = VecDeque::from([base]);
        while let Some(folder) = waiting.pop_front() {
            if !rest.seen.insert(hash_of(&folder)) {
                continue;
            }
            let mut names = Vec::new();
            for item in fs::read_dir(&folder).into_iter().flatten().flatten() {
                // Links are not followed: they can lead back.
                let Ok(kind) = item.file_type() else { continue };
                let name = item.file_name().to_string_lossy().into_owned();
                if kind.is_dir() {
                    let small = name.to_lowercase();
                    let is_system = SYSTEM.contains(&small.as_str()) && (folder.parent().is_none() || small == "library" && is_home(&folder));
                    if !name.starts_with('.') && !LEFT_OUT.contains(&small.as_str()) && !is_system {
                        waiting.push_back(item.path());
                    }
                } else if kind.is_file() && is_part(&name) && !name.starts_with("~$") {
                    names.push(name);
                }
            }
            if !see(&folder, names) {
                rest.waiting = waiting.into_iter().chain(later).collect();
                return rest.waiting.is_empty();
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: PathBuf) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x").unwrap();
        path
    }

    fn wanted(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn list_is_in_order() {
        assert!(PARTS.is_sorted());
    }

    #[test]
    fn finds_parts_on_all_drives_and_keeps_their_places() {
        let folder = tempfile::tempdir().unwrap();
        let (one, two, kept) = (folder.path().join("one"), folder.path().join("two"), folder.path().join("kept"));
        let assembly = file(one.join("jobs/42/main.iam"));
        let far = file(one.join("old/library/Bearing 6204.ipt"));
        let other = file(two.join("vendors/motor.ipt"));
        file(two.join("node_modules/hidden.ipt"));
        file(two.join("vendors/readme.txt"));
        let roots = [one.clone(), two.clone()].map(|path| Root { path, is_shared: false });
        let index = Index::new(kept.clone());
        let told = Mutex::new(Vec::new());
        let names = wanted(&[r"W:\x\bearing 6204.ipt", "motor.ipt", "hidden.ipt"]);
        assert_eq!(index.search(&assembly, &names, &roots, |progress| told.lock().unwrap().push(progress)), 2);
        assert_eq!(index.find("bearing 6204.ipt", &assembly), Some(Found { path: far.clone(), is_sure: true }));
        assert_eq!(index.find(r"Q:\vendors\MOTOR.ipt", &assembly).unwrap().path, other);
        assert_eq!(index.find("hidden.ipt", &assembly), None);
        let last = told.lock().unwrap().pop().unwrap();
        assert!(last.is_done && last.found == 2 && last.wanted == 3 && last.folders >= 6, "{}", last.folders);
        assert_eq!(index.known().files, 3);

        // The next start knows them without a look at the drives.
        let next = Index::new(kept.clone());
        next.load(&roots);
        assert_eq!(next.known().files, 3);
        assert_eq!(next.find("motor.ipt", &assembly).unwrap().path, other);
        fs::remove_file(&far).unwrap();
        assert_eq!(next.find("bearing 6204.ipt", &assembly), None);
        next.forget();
        assert!(!kept.exists() && next.known().files == 0);
    }

    #[test]
    fn takes_the_part_of_the_right_project() {
        let folder = tempfile::tempdir().unwrap();
        let root: PathBuf = folder.path().join("drive");
        let file = |path: PathBuf| file(path.components().collect());
        let assembly = file(root.join("a/pump/asm/main.sldasm"));
        file(root.join("b/mill/parts/shaft.sldprt"));
        let near = file(root.join("a/shared/shaft.sldprt"));
        let stored = file(root.join("c/press/parts/shaft.sldprt"));
        file(root.join("z/y/x/w/Part1.sldprt"));
        file(root.join("c/creo/bolt.prt.2"));
        let last = file(root.join("c/creo/bolt.prt.11"));
        let index = Index::new(folder.path().join("kept"));
        index.search(&assembly, &wanted(&["nowhere.sldprt"]), &[Root { path: root.clone(), is_shared: true }], |_| ());
        assert_eq!(index.find(r"W:\old\press\parts\shaft.sldprt", &assembly).unwrap(), Found { path: stored, is_sure: true });
        // By its name alone, the nearest one: of the same project, or else it is a guess.
        assert_eq!(index.find("shaft.sldprt", &assembly).unwrap(), Found { path: near, is_sure: true });
        let elsewhere = file(root.join("q/r/s/t/other.sldasm"));
        assert!(!index.find("shaft.sldprt", &elsewhere).unwrap().is_sure);
        assert!(!index.find("part1.sldprt", &assembly).unwrap().is_sure);
        assert_eq!(index.find("BOLT.PRT", &assembly).unwrap().path, last);
        // An assembly does not find itself.
        assert_eq!(index.find("main.sldasm", &assembly), None);
    }

    #[test]
    fn goes_on_where_the_last_search_stopped() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("drive");
        let assembly = file(root.join("a/main.iam"));
        for i in 0..50 {
            file(root.join(format!("many/{i}/part {i}.ipt")));
        }
        let roots = [Root { path: root.clone(), is_shared: true }];
        let kept = folder.path().join("kept");
        let index = Index::new(kept.clone());
        let drive = index.drive(&root);
        let mut rest = Rest::default();
        let mut files = Files::default();
        let is_whole = walk(&[assembly.parent().unwrap().to_path_buf(), root.clone()], &mut rest, |folder, names| {
            files.add(folder.to_path_buf(), names);
            files.count < 10
        });
        assert!(!is_whole && !rest.waiting.is_empty());
        index.keep(&drive, files, rest, is_whole, false);
        assert_eq!(index.known().files, 10);

        // Also after a new start of the app: it looks into the other folders only, and still knows the first ones.
        let next = Index::new(kept);
        let folders = AtomicU64::new(0);
        next.search(&assembly, &wanted(&["nowhere.ipt"]), &roots, |progress| folders.store(progress.folders as u64, Ordering::Relaxed));
        assert_eq!(next.known().files, 51);
        assert!(folders.load(Ordering::Relaxed) < 45, "{folders:?}");
        // A drive that is not there is not taken for one without parts.
        let gone = folder.path().join("gone");
        next.search(&assembly, &wanted(&["nowhere.ipt"]), &[Root { path: gone.clone(), is_shared: true }], |progress| assert!(!progress.is_done || progress.has_more));
        assert_eq!(next.drive(&gone).done.load(Ordering::Relaxed), 0);
        // All of it is known now.
        next.search(&assembly, &wanted(&["nowhere.ipt"]), &roots, |progress| folders.store(progress.folders as u64, Ordering::Relaxed));
        assert_eq!(folders.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_damaged_file_of_the_index_is_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.rest");
        for data in [&b""[..], &[1, 0, 0], &[0xff; 24], &[0, 0, 0, 0, 0, 0, 0, 0, 0xff]] {
            fs::write(&path, data).unwrap();
            assert!(read_rest(&path).is_none());
            assert!(read_kept(&path).is_none());
        }
    }
}
