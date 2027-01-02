//! Copying and moving. A file only gets its real name when all of it is there, and never that of another file;
//! what is moved is only removed when its copy is complete.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use rayon::prelude::*;
use serde::Deserialize;

use super::bin::{Bin, Binned, BIN};
use super::files::{self, Found, Kind, Part};
use super::work::{Choice, Host, Question, Side};
use super::{held, names, within};
use crate::drives;
use crate::item::Progress;

/// Files from this size on are copied one after another: several at once would only slow each other down.
const LARGE: u64 = 1 << 20;
/// How often a name is looked at again when another program is quicker.
const TRIES: usize = 20;

/// What to do when a file with the same name is there.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Conflict {
    Ask,
    Replace,
    Skip,
    Both,
}

/// A file that another one took the place of.
#[derive(Debug, PartialEq)]
pub struct Old {
    pub path: PathBuf,
    /// `None` if it is gone for good.
    pub binned: Option<Binned>,
}

/// What was done, as far as it takes to undo it. What is in a new folder is not listed.
#[derive(Debug, Default)]
pub struct Log {
    pub made: Vec<PathBuf>,
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// Folders that were made for only a part of what is in the one they are like.
    pub made_folders: Vec<PathBuf>,
    /// Folders that were left empty.
    pub removed_folders: Vec<PathBuf>,
    pub replaced: Vec<Old>,
    pub problems: Vec<String>,
}

impl Log {
    pub fn add(&mut self, mut other: Log) {
        self.made.append(&mut other.made);
        self.moved.append(&mut other.moved);
        self.made_folders.append(&mut other.made_folders);
        self.removed_folders.append(&mut other.removed_folders);
        self.replaced.append(&mut other.replaced);
        self.problems.append(&mut other.problems);
    }
}

/// What became of one file or folder.
#[derive(Debug, Default)]
pub struct Done {
    /// Where it is now, or a part of it.
    pub at: Option<PathBuf>,
    /// Nothing of it was skipped, failed or not reached.
    pub is_whole: bool,
    pub log: Log,
}

/// What became of a copy that went to its place at once.
enum Straight {
    Done,
    /// The work was ended.
    Ended,
    /// There is something of that name by now.
    Taken,
}

/// Where something goes.
enum Way {
    /// Nothing was there.
    Put(PathBuf),
    Replace(PathBuf),
    /// Both are folders.
    Merge(PathBuf),
    Leave,
    Fail(String),
}

enum Failure {
    /// A rename cannot bring it there.
    OtherDrive(PathBuf),
    Words(String),
}

struct Errand {
    item: Found,
    to: PathBuf,
    /// By giving it another path, which takes no time.
    renames: bool,
}

pub struct Transfer<'a> {
    pub host: &'a dyn Host,
    pub bin: &'a dyn Bin,
    pub is_move: bool,
    pub conflict: Conflict,
    /// Reads each copy again.
    pub verifies: bool,
    pub threads: usize,
    /// Copies and removes even where a rename would do.
    pub never_renames: bool,
    /// What is moved was unpacked into this temporary folder, and comes from that archive.
    pub unpacked: Option<(PathBuf, PathBuf)>,
    large: Mutex<()>,
    /// What was put somewhere by this and what it brings, if some have the same name. They do not replace each other.
    own: Mutex<HashSet<String>>,
    has_twins: bool,
    /// Held while one of those gets its name.
    twins: Mutex<()>,
    has_bin: OnceLock<bool>,
    /// On a disk of this computer: see `all`.
    is_on_disk: bool,
}

/// Passes on how many bytes are done, and knows them for the case that it was in vain.
struct Counted<'a> {
    host: &'a dyn Host,
    bytes: AtomicU64,
}

impl Progress for Counted<'_> {
    fn goes_on(&self) -> bool {
        self.host.goes_on()
    }

    fn bytes(&self, count: u64) {
        self.bytes.fetch_add(count, Ordering::Relaxed);
        self.host.bytes(count);
    }

    fn starts(&self, path: &Path) {
        self.host.starts(path);
    }

    fn file_done(&self) {
        self.host.file_done();
    }
}

fn side(path: &Path, about: &fs::Metadata) -> Side {
    let modified = about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_millis() as u64);
    Side { path: files::in_text(path), size: files::size_of(about), modified }
}

impl<'a> Transfer<'a> {
    pub fn new(host: &'a dyn Host, bin: &'a dyn Bin, is_move: bool, conflict: Conflict) -> Transfer<'a> {
        Transfer {
            host,
            bin,
            is_move,
            conflict,
            verifies: false,
            threads: 8,
            never_renames: false,
            unpacked: None,
            large: Mutex::new(()),
            own: Mutex::default(),
            has_twins: false,
            twins: Mutex::new(()),
            has_bin: OnceLock::new(),
            is_on_disk: false,
        }
    }

    /// Brings each of these to the path behind it. What becomes of them does not keep their order.
    pub fn run(mut self, pairs: Vec<(PathBuf, PathBuf)>) -> Vec<Done> {
        self.has_twins = pairs.iter().map(|(_, to)| files::key(to)).collect::<HashSet<_>>().len() < pairs.len();
        if self.has_twins {
            held(&self.own).extend(pairs.iter().map(|(from, _)| files::key(from)));
        }
        self.is_on_disk = pairs.first().is_some_and(|(_, to)| drives::kind_of(&files::shown(files::folder_of(to))) == drives::Kind::Disk);
        let this = &self;
        let mut done = Vec::new();
        let mut errands = Vec::new();
        let mut trees = Vec::new();
        // Whether two folders are the same one, and whether they are on the same drive.
        let mut known: HashMap<(PathBuf, PathBuf), (bool, bool)> = HashMap::new();
        for (from, to) in pairs {
            let item = match Found::at(&from) {
                Ok(item) => item,
                Err(error) => {
                    done.push(this.fails(&from, files::in_words(&error, &from), (0, 0)));
                    continue;
                }
            };
            let (is_same, renames) = if this.is_move {
                let (folder, target) = (files::folder_of(&from), files::folder_of(&to));
                // If nothing can be said of the drives, a rename is tried.
                let ask = || (files::is_same_folder(folder, target), files::is_same_drive(folder, target) != Some(false));
                let (is_same_folder, is_same_drive) = *known.entry((folder.to_path_buf(), target.to_path_buf())).or_insert_with(ask);
                (is_same_folder && from.file_name() == to.file_name(), is_same_drive && !this.never_renames)
            } else {
                (false, false)
            };
            if is_same {
                // It is there already.
                this.adds(1, 0);
                this.file_done();
                done.push(Done { at: Some(from), is_whole: true, log: Log::default() });
                continue;
            }
            match files::kind_of(&item.about) {
                _ if renames => this.adds(1, 0),
                Kind::Folder => trees.push(from),
                _ => this.adds(1, files::size_of(&item.about)),
            }
            errands.push(Errand { item, to, renames });
        }
        let is_single = errands.len() < 2 && trees.is_empty() && errands.iter().all(|errand| files::kind_of(&errand.item.about) != Kind::Folder);
        let work = || if is_single { this.all(errands, false) } else { within(this.threads, || this.all(errands, false)) };
        if trees.is_empty() {
            if this.unpacked.is_none() {
                this.host.ends_count();
            }
            done.extend(work());
        } else {
            // Counted beside the work, which does not wait for it.
            done.extend(std::thread::scope(|scope| {
                scope.spawn(|| {
                    trees.iter().for_each(|tree| files::count(tree, this.host));
                    this.host.ends_count();
                });
                work()
            }));
        }
        done
    }

    /// What was unpacked is counted already.
    fn adds(&self, files: u64, bytes: u64) {
        if self.unpacked.is_none() {
            self.host.adds(files, bytes);
        }
    }

    fn file_done(&self) {
        if self.unpacked.is_none() {
            self.host.file_done();
        }
    }

    fn leaves_out(&self, (files, bytes): (u64, u64)) {
        if self.unpacked.is_none() {
            self.host.leaves_out(files, bytes);
        }
    }

    /// The path to tell the user: what was unpacked comes from its archive.
    fn origin(&self, path: &Path) -> PathBuf {
        let inside = self.unpacked.as_ref().and_then(|(folder, archive)| Some(archive.join(path.strip_prefix(folder).ok()?)));
        inside.unwrap_or_else(|| path.to_path_buf())
    }

    fn fails(&self, path: &Path, reason: String, weight: (u64, u64)) -> Done {
        self.leaves_out(weight);
        self.host.fails(&self.origin(path), reason.clone());
        Done { log: Log { problems: vec![reason], ..Log::default() }, ..Done::default() }
    }

    fn leaves(&self, weight: (u64, u64)) -> Done {
        if !self.host.is_ended() {
            self.leaves_out(weight);
            self.host.skips();
        }
        Done::default()
    }

    /// The small ones and the folders at the same time, and then the large ones one after another.
    fn all(&self, errands: Vec<Errand>, is_in_new: bool) -> Vec<Done> {
        let is_large = |errand: &Errand| !errand.renames && files::size_of(&errand.item.about) >= LARGE;
        let (large, others): (Vec<Errand>, Vec<Errand>) = errands.into_iter().partition(is_large);
        let bring = |errand: &Errand| self.bring(errand, is_in_new);
        // Windows refuses a new name while another thread changes the same folder. Waiting for that takes far longer than one after another.
        let (renames, others): (Vec<Errand>, Vec<Errand>) = others.into_iter().partition(|errand| errand.renames && self.is_on_disk);
        let mut done: Vec<Done> = renames.iter().map(bring).collect();
        done.extend::<Vec<Done>>(if others.len() > 1 { others.par_iter().with_max_len(1).map(bring).collect() } else { others.iter().map(bring).collect() });
        done.extend(large.iter().map(bring));
        done
    }

    fn bring(&self, errand: &Errand, is_in_new: bool) -> Done {
        if !self.host.goes_on() {
            return Done::default();
        }
        self.host.starts(&self.origin(&errand.item.path));
        // In a folder that was just made nothing is looked for, and a rename tells by itself: both fail if something is there.
        let way = if is_in_new || errand.renames { Way::Put(errand.to.clone()) } else { self.way(&errand.item, &errand.to) };
        match files::kind_of(&errand.item.about) {
            Kind::Folder => self.folder(&errand.item, way, errand.renames),
            Kind::Other if !errand.renames => {
                let reason = format!("“{}” is not a file that can be copied.", files::name_of(&errand.item.path));
                self.fails(&errand.item.path, reason, (1, 0))
            }
            _ => self.file(&errand.item, way, errand.renames),
        }
    }

    /// Looks what is at the path that something is to go to.
    fn way(&self, item: &Found, to: &Path) -> Way {
        let there = match fs::symlink_metadata(to) {
            Ok(there) => there,
            Err(error) if error.kind() == ErrorKind::NotFound => return Way::Put(to.to_path_buf()),
            Err(error) => return Way::Fail(files::in_words(&error, to)),
        };
        if files::is_same_file(&item.path, to) {
            return if self.is_move { Way::Fail(format!("“{}” is this same file already.", files::name_of(to))) } else { self.beside(item, to) };
        }
        let is_folder = files::kind_of(&item.about) == Kind::Folder;
        let is_folder_there = files::kind_of(&there) == Kind::Folder;
        if is_folder != is_folder_there {
            return self.beside(item, to);
        }
        if is_folder {
            // A folder is not mixed with the one that it is in.
            return if files::is_within(&item.path, to) { self.beside(item, to) } else { Way::Merge(to.to_path_buf()) };
        }
        if self.has_twins {
            let own = held(&self.own);
            if to.ancestors().any(|path| own.contains(&files::key(path))) {
                drop(own);
                return self.beside(item, to);
            }
        }
        let choice = match self.conflict {
            Conflict::Ask => self.host.asks(Question { from: side(&self.origin(&item.path), &item.about), to: side(to, &there) }),
            Conflict::Replace => Choice::Replace,
            Conflict::Skip => Choice::Skip,
            Conflict::Both => Choice::Both,
        };
        match choice {
            Choice::Replace => Way::Replace(to.to_path_buf()),
            Choice::Both => self.beside(item, to),
            Choice::Skip | Choice::Cancel => Way::Leave,
        }
    }

    /// Beside what is there, with a number in its name.
    fn beside(&self, item: &Found, to: &Path) -> Way {
        let is_folder = files::kind_of(&item.about) == Kind::Folder;
        names::free(files::folder_of(to), &files::name_of(to), is_folder).map_or_else(Way::Fail, Way::Put)
    }

    fn folder(&self, item: &Found, mut way: Way, mut renames: bool) -> Done {
        let weight = |renames: bool| if renames { (1, 0) } else { (0, 0) };
        let mut tries = 0;
        let (to, is_new) = loop {
            tries += 1;
            if tries > TRIES {
                return self.fails(&item.path, "There is always something in its way. Try again.".into(), weight(renames));
            }
            match way {
                Way::Put(to) => {
                    let result = if renames {
                        self.host.lets_go(&item.path);
                        files::rename_patiently(&item.path, &to)
                    } else {
                        fs::create_dir(&to)
                    };
                    match result {
                        Ok(()) if renames => return self.moved(item, to, None),
                        Ok(()) => break (to, true),
                        Err(error) if error.kind() == ErrorKind::AlreadyExists => way = self.way(item, &to),
                        Err(error) if renames && files::crosses_drives(&error, &item.path, &to) => {
                            renames = false;
                            way = self.way(item, &to);
                        }
                        Err(error) => {
                            let about = if renames { &item.path } else { &to };
                            return self.fails(&item.path, files::in_words(&error, about), weight(renames));
                        }
                    }
                }
                Way::Merge(to) => break (to, false),
                Way::Replace(_) => return self.fails(&item.path, "A folder cannot take the place of a file.".into(), weight(renames)),
                Way::Leave => return self.leaves(weight(renames)),
                Way::Fail(reason) => return self.fails(&item.path, reason, weight(renames)),
            }
        };
        self.contents(item, to, is_new, renames)
    }

    fn contents(&self, item: &Found, to: PathBuf, is_new: bool, renames: bool) -> Done {
        let mut log = Log::default();
        let mut is_whole = true;
        let children = match files::read(&item.path) {
            Ok((children, None)) => children,
            Ok((children, Some(error))) => {
                is_whole = false;
                log.add(self.fails(&item.path, files::in_words(&error, &item.path), (0, 0)).log);
                children
            }
            Err(error) => {
                is_whole = false;
                log.add(self.fails(&item.path, files::in_words(&error, &item.path), (0, 0)).log);
                Vec::new()
            }
        };
        if renames {
            self.adds(children.len() as u64, 0);
        }
        let errand = |child: Found| Errand { to: to.join(child.path.file_name().unwrap_or_default()), item: child, renames };
        for done in self.all(children.into_iter().map(errand).collect(), is_new) {
            is_whole &= done.is_whole;
            log.add(done.log);
        }
        is_whole &= self.host.goes_on();
        if is_new {
            if self.is_move {
                files::keep_created(&item.about, &to);
            }
            files::finish_folder(&item.about, &to);
        }
        let mut is_gone = false;
        if self.is_move && is_whole {
            self.host.waits_for_count();
            self.host.lets_go(&item.path);
            // Only an empty folder can be removed this way, so nothing that came into it meanwhile is lost.
            match files::remove_one(&item.path, &item.about) {
                Ok(()) => is_gone = true,
                Err(error) => {
                    is_whole = false;
                    log.add(self.fails(&item.path, files::in_words(&error, &item.path), (0, 0)).log);
                }
            }
        }
        if renames {
            self.file_done();
        }
        // What was unpacked is new here, and its temporary folder is nothing to come back to.
        let is_moved = self.is_move && self.unpacked.is_none();
        let log = match (is_new, is_moved) {
            (true, false) => Log { made: vec![to.clone()], problems: log.problems, ..Log::default() },
            (true, true) if is_gone => Log { moved: vec![(item.path.clone(), to.clone())], ..Log::default() },
            _ => {
                if is_new {
                    log.made_folders.push(to.clone());
                }
                if is_gone && is_moved {
                    log.removed_folders.push(item.path.clone());
                }
                log
            }
        };
        Done { at: Some(to), is_whole, log }
    }

    /// A rename brought it there.
    fn moved(&self, item: &Found, to: PathBuf, old: Option<Old>) -> Done {
        self.file_done();
        self.arrived(item, to, old)
    }

    fn arrived(&self, item: &Found, to: PathBuf, old: Option<Old>) -> Done {
        let mut log = Log { replaced: old.into_iter().collect(), ..Log::default() };
        if self.is_move && self.unpacked.is_none() {
            log.moved.push((item.path.clone(), to.clone()));
        } else {
            log.made.push(to.clone());
        }
        Done { at: Some(to), is_whole: true, log }
    }

    /// A file, or a link.
    fn file(&self, item: &Found, mut way: Way, renames: bool) -> Done {
        if renames {
            match self.settle(item, &item.path, way) {
                Ok(Some((to, old))) => return self.moved(item, to, old),
                Ok(None) => return self.leaves((1, 0)),
                Err(Failure::Words(reason)) => return self.fails(&item.path, reason, (1, 0)),
                Err(Failure::OtherDrive(to)) => {
                    self.adds(0, files::size_of(&item.about));
                    way = self.way(item, &to);
                }
            }
        }
        let weight = (1, files::size_of(&item.about));
        let folder = match &way {
            Way::Put(to) | Way::Replace(to) | Way::Merge(to) => files::folder_of(to).to_path_buf(),
            Way::Leave => return self.leaves(weight),
            Way::Fail(reason) => return self.fails(&item.path, reason.clone(), weight),
        };
        let _one = (weight.1 >= LARGE).then(|| held(&self.large));
        let counted = Counted { host: self.host, bytes: AtomicU64::new(0) };
        // What the folder said of it can be old, and before the source is removed it is looked at again.
        let before = self.is_move.then(|| Found::at(&item.path).map_err(|error| files::in_words(&error, &item.path)));
        let result = match &before {
            Some(Err(reason)) => Err(reason.clone()),
            Some(Ok(before)) => self.copy(before, &folder, way, &counted),
            None => self.copy(item, &folder, way, &counted),
        };
        if !matches!(result, Ok(Some(_))) {
            self.host.takes_back(counted.bytes.load(Ordering::Relaxed));
        }
        let (to, old) = match result {
            Ok(Some(there)) => there,
            Ok(None) => return self.leaves(weight),
            Err(reason) => return self.fails(&item.path, reason, weight),
        };
        self.file_done();
        if let Some(Ok(before)) = &before {
            if let Err(reason) = self.remove_source(before) {
                self.host.fails(&item.path, reason.clone());
                let log = Log { made: vec![to.clone()], replaced: old.into_iter().collect(), problems: vec![reason], ..Log::default() };
                return Done { at: Some(to), is_whole: false, log };
            }
        }
        self.arrived(item, to, old)
    }

    /// Copies under a temporary name, looks whether all is right, and gives the copy its real name.
    /// `None` if the work was ended, or the user wants to skip it after all.
    fn copy(&self, item: &Found, folder: &Path, mut way: Way, counted: &Counted) -> Result<Option<(PathBuf, Option<Old>)>, String> {
        let is_link = files::kind_of(&item.about) == Kind::Link;
        let name = files::name_of(&item.path);
        if let Way::Put(to) = &way {
            // A small file is there in one go: another name first would take twice as long.
            if cfg!(windows) && !is_link && !self.has_twins && item.about.len() < LARGE {
                let to = to.clone();
                match self.copy_straight(item, &to, counted)? {
                    Straight::Done => return Ok(Some((to, None))),
                    Straight::Ended => return Ok(None),
                    Straight::Taken => way = self.way(item, &to),
                }
            }
        }
        let mut tries = 0;
        let mut part = loop {
            tries += 1;
            let path = files::part_path(folder, &name);
            let result = if is_link {
                files::copy_link(&item.path, &item.about, &path).map(|()| true)
            } else {
                files::copy_file(&item.path, &path, item.about.len(), counted)
            };
            match result {
                // Left by an earlier start of the app, and not ours to remove.
                Err(error) if error.kind() == ErrorKind::AlreadyExists && tries < TRIES => continue,
                Err(error) if error.kind() == ErrorKind::AlreadyExists => return Err(files::in_words(&error, &path)),
                Err(error) => {
                    drop(Part::new(path));
                    return Err(files::in_words(&error, &item.path));
                }
                Ok(false) => {
                    drop(Part::new(path));
                    return Ok(None);
                }
                Ok(true) => break Part::new(path),
            }
        };
        if self.verifies && !is_link {
            match files::is_same_content(&item.path, &part.path, counted) {
                Ok(Some(true)) => {}
                Ok(Some(false)) => return Err(format!("The copy of “{name}” was not the same as the file, and was removed. Try again.")),
                Ok(None) => return Ok(None),
                Err(error) => return Err(files::in_words(&error, &item.path)),
            }
        }
        if self.is_move {
            files::keep_created(&item.about, &part.path);
        }
        match self.settle(item, &part.path, way) {
            Ok(there) => {
                part.is_settled = there.is_some();
                Ok(there)
            }
            Err(Failure::Words(reason)) => Err(reason),
            Err(Failure::OtherDrive(to)) => Err(format!("“{}” could not be made.", files::name_of(&to))),
        }
    }

    /// Copies to its place at once, if that is free. Windows leaves nothing there when it fails.
    fn copy_straight(&self, item: &Found, to: &Path, counted: &Counted) -> Result<Straight, String> {
        let is_first = self.claims(to);
        let free = || {
            if is_first {
                self.unclaims(to);
            }
        };
        match files::copy_file(&item.path, to, item.about.len(), counted) {
            Ok(true) => {}
            Ok(false) => {
                free();
                return Ok(Straight::Ended);
            }
            Err(error) => {
                free();
                return if error.kind() == ErrorKind::AlreadyExists { Ok(Straight::Taken) } else { Err(files::in_words(&error, &item.path)) };
            }
        }
        // From here on it is a file of ours, which goes again unless all is right.
        let mut part = Part::new(to.to_path_buf());
        if self.verifies {
            let problem = match files::is_same_content(&item.path, to, counted) {
                Ok(Some(true)) => None,
                Ok(Some(false)) => Some(Err(format!("The copy of “{}” was not the same as the file, and was removed. Try again.", files::name_of(to)))),
                Ok(None) => Some(Ok(Straight::Ended)),
                Err(error) => Some(Err(files::in_words(&error, &item.path))),
            };
            if let Some(problem) = problem {
                free();
                return problem;
            }
        }
        if self.is_move {
            files::keep_created(&item.about, to);
        }
        part.is_settled = true;
        Ok(Straight::Done)
    }

    /// Gives its path to what is ready at `new`: a copy under its temporary name, or the moved file itself.
    fn settle(&self, item: &Found, new: &Path, mut way: Way) -> Result<Option<(PathBuf, Option<Old>)>, Failure> {
        // While one takes the place of an old file, that place is free for a moment.
        let _one = self.has_twins.then(|| held(&self.twins));
        for _ in 0..TRIES {
            match way {
                Way::Put(to) => {
                    let is_first = self.claims(&to);
                    let error = match files::rename_patiently(new, &to) {
                        Ok(()) => return Ok(Some((to, None))),
                        Err(error) => error,
                    };
                    if is_first {
                        self.unclaims(&to);
                    }
                    if error.kind() == ErrorKind::AlreadyExists {
                        way = self.way(item, &to);
                    } else if files::crosses_drives(&error, new, &to) {
                        return Err(Failure::OtherDrive(to));
                    } else {
                        return Err(Failure::Words(files::in_words(&error, &item.path)));
                    }
                }
                Way::Replace(to) => {
                    if !self.claims(&to) {
                        // Another one of the same name was quicker.
                        way = self.beside(item, &to);
                        continue;
                    }
                    return match self.replace(new, &to) {
                        Ok(old) => Ok(Some((to, Some(old)))),
                        Err(reason) => {
                            self.unclaims(&to);
                            Err(Failure::Words(reason))
                        }
                    };
                }
                Way::Merge(_) => return Err(Failure::Words("A file cannot take the place of a folder.".into())),
                Way::Leave => return Ok(None),
                Way::Fail(reason) => return Err(Failure::Words(reason)),
            }
        }
        Err(Failure::Words("There is always something in its way. Try again.".into()))
    }

    /// Notes that a path is from this. False if another one with the same name has it.
    fn claims(&self, path: &Path) -> bool {
        !self.has_twins || held(&self.own).insert(files::key(path))
    }

    fn unclaims(&self, path: &Path) {
        if self.has_twins {
            held(&self.own).remove(&files::key(path));
        }
    }

    /// Puts `new` in the place of the file at `to`, which goes into the bin if there is one. If anything fails, all is as it was.
    pub fn replace(&self, new: &Path, to: &Path) -> Result<Old, String> {
        let words = |error: &std::io::Error| files::in_words(error, to);
        if *self.has_bin.get_or_init(|| self.bin.is_for(to)) {
            let binned = self.bin.put(to)?;
            let Err(error) = files::rename_patiently(new, to) else { return Ok(Old { path: to.to_path_buf(), binned: Some(binned) }) };
            let is_back = self.bin.restore(std::slice::from_ref(&binned)).first().is_some_and(|result| result.is_ok());
            return Err(if is_back { words(&error) } else { format!("{} The old one is in the {BIN}.", words(&error)) });
        }
        let aside = files::part_path(files::folder_of(to), &files::name_of(to));
        files::rename_patiently(to, &aside).map_err(|error| words(&error))?;
        let goes_back = |error: std::io::Error| match files::rename_patiently(&aside, to) {
            Ok(()) => words(&error),
            Err(_) => format!("{} The old one is now named “{}”.", words(&error), files::name_of(&aside)),
        };
        files::rename_patiently(new, to).map_err(goes_back)?;
        let removed = Found::at(&aside).and_then(|old| files::remove_one(&aside, &old.about));
        if let Err(error) = removed {
            if files::rename_patiently(to, new).is_ok() {
                return Err(goes_back(error));
            }
            return Err(format!("{} The old one is now named “{}”.", words(&error), files::name_of(&aside)));
        }
        Ok(Old { path: to.to_path_buf(), binned: None })
    }

    /// Removes what was moved to another drive, if it is still as it was when it was copied.
    fn remove_source(&self, before: &Found) -> Result<(), String> {
        let words = |error: std::io::Error| files::in_words(&error, &before.path);
        self.host.waits_for_count();
        let now = Found::at(&before.path).map_err(words)?;
        if now.about.len() != before.about.len() || now.about.modified().ok() != before.about.modified().ok() {
            return Err(format!("“{}” was changed while it was moved. It is still at its old place too.", files::name_of(&before.path)));
        }
        files::remove_one(&before.path, &now.about).map_err(words)
    }
}

/// Removes files and folders for good, and never what a link leads to. Gives whether all of it is gone.
pub fn delete(host: &dyn Host, item: &Found) -> bool {
    if !host.goes_on() {
        return false;
    }
    host.starts(&item.path);
    let size = files::size_of(&item.about);
    let is_folder = files::kind_of(&item.about) == Kind::Folder;
    if is_folder {
        let children = match files::read(&item.path) {
            Ok((children, _)) => children,
            Err(error) => {
                host.fails(&item.path, files::in_words(&error, &item.path));
                return false;
            }
        };
        let are_gone: Vec<bool> = children.par_iter().with_max_len(1).map(|child| delete(host, child)).collect();
        if are_gone.contains(&false) {
            return false;
        }
        host.lets_go(&item.path);
    }
    let mut result = files::remove_one(&item.path, &item.about);
    // Windows only lets go of a file when the last program that looks at it is done.
    for wait in [10, 50, 200] {
        if !(is_folder && matches!(&result, Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
        result = files::remove_one(&item.path, &item.about);
    }
    match result {
        Ok(()) => {
            if !is_folder {
                host.bytes(size);
                host.file_done();
            }
            true
        }
        Err(error) => {
            if !is_folder {
                host.leaves_out(1, size);
            }
            host.fails(&item.path, files::in_words(&error, &item.path));
            false
        }
    }
}
