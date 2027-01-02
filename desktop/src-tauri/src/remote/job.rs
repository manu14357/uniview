//! Copying, moving and deleting where at least one side is not on a drive. There is one way for all places: they only
//! list, read and write. Between two places that are both far away a file goes through a temporary one on this computer.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use super::address::{is_remote, Address};
use super::place::{Place, Trouble};
use crate::archive;
use crate::item::{Item, Progress, FOLDER, LINK};
use crate::ops::bin::Bin;
use crate::ops::files::{self, Found, Guard, Part};
use crate::ops::past::Step;
use crate::ops::plan::{self, Request};
use crate::ops::transfer::{self, Conflict, Log, Transfer};
use crate::ops::work::{Choice, Host, JobKind, Question, Side};
use crate::ops::names;

/// Bytes at a time.
const STEP: usize = 1 << 17;
/// So often a broken connection is made anew without any progress in between.
const TRIES: u32 = 5;
/// Folders in folders. Links on a server can lead round in circles.
const DEEPEST: usize = 64;
/// So many names are tried until a free one is found.
const MOST_NAMES: u32 = 10_000;

/// Where something is.
#[derive(Clone)]
pub enum Spot {
    /// On a drive, in the form that `ops` uses.
    Here(PathBuf),
    There(Address, Arc<dyn Place>),
}

impl Spot {
    fn path(&self) -> PathBuf {
        match self {
            Spot::Here(path) => path.clone(),
            Spot::There(address, _) => address.path(),
        }
    }

    fn text(&self) -> String {
        files::in_text(&self.path())
    }

    fn name(&self) -> String {
        match self {
            Spot::Here(path) => files::name_of(path),
            Spot::There(address, _) => address.name(),
        }
    }

    fn join(&self, name: &str) -> Spot {
        match self {
            Spot::Here(path) => Spot::Here(path.join(name)),
            Spot::There(address, place) => Spot::There(address.join(name), place.clone()),
        }
    }

    fn is_within(&self, folder: &Spot) -> bool {
        match (self, folder) {
            (Spot::Here(path), Spot::Here(folder)) => files::is_within(path, folder),
            (Spot::There(address, _), Spot::There(folder, _)) => address.is_within(folder),
            _ => false,
        }
    }

    fn is_same(&self, other: &Spot) -> bool {
        self.is_within(other) && other.is_within(self)
    }
}

/// What is to be done, when all of it may be done.
pub struct Plan {
    pub kind: JobKind,
    sources: Vec<Spot>,
    target: Option<Spot>,
    conflict: Conflict,
    verifies: bool,
}

/// Looks whether the work may be done, without asking a server or a device. `find` gives the place of an address.
pub fn prepare(request: &Request, find: &dyn Fn(&Address) -> Result<Arc<dyn Place>, String>) -> Result<Plan, String> {
    match request.kind {
        JobKind::Trash => return Err("Servers and phones have no Recycle Bin. There it can only be deleted for good.".into()),
        JobKind::Extract | JobKind::Pack | JobKind::Tidy => return Err("That only works on this computer. Copy the files here first.".into()),
        JobKind::Copy | JobKind::Move | JobKind::Delete => {}
    }
    if request.sources.is_empty() {
        return Err("Nothing is selected.".into());
    }
    let spot = |path: &Path| -> Result<Spot, String> {
        if !is_remote(path) {
            return plan::whole(path).map(Spot::Here);
        }
        let address = Address::of(path)?;
        let place = find(&address)?;
        Ok(Spot::There(address, place))
    };
    let target = match request.kind {
        JobKind::Delete => None,
        _ => Some(spot(request.target.as_deref().ok_or("Choose where to put it.")?)?),
    };
    if let Some(Spot::Here(folder)) = &target {
        plan::check_target(folder)?;
    }
    let mut sources: Vec<Spot> = Vec::with_capacity(request.sources.len());
    let mut guard = Guard::new();
    for path in &request.sources {
        let source = spot(path)?;
        match &source {
            Spot::Here(path) => {
                plan::check_outside(path)?;
                if request.kind != JobKind::Copy {
                    guard.check(path)?;
                }
            }
            Spot::There(address, _) if address.pieces.is_empty() && request.kind != JobKind::Copy => {
                return Err(format!("“{}” is all that is there. UniView does not move or delete that.", address.name()));
            }
            Spot::There(..) => {}
        }
        // What is done to a folder is done to all in it.
        if request.kind != JobKind::Copy {
            if sources.iter().any(|known| source.is_within(known)) {
                continue;
            }
            sources.retain(|known| !known.is_within(&source));
        }
        sources.push(source);
    }
    Ok(Plan { kind: request.kind, sources, target, conflict: request.conflict, verifies: request.verify })
}

/// A file or folder that is to be brought somewhere, with all that is in it.
struct Node {
    spot: Spot,
    item: Item,
    children: Vec<Node>,
    /// All that is in it is known.
    is_whole: bool,
    /// It only gets another path on the same server, which takes no time. What is in it is not looked at.
    is_quick: bool,
}

impl Node {
    fn is_link(&self) -> bool {
        self.item.flags & LINK != 0
    }
}

/// The folder that something goes to.
enum Target {
    Here(PathBuf),
    There {
        address: Address,
        place: Arc<dyn Place>,
        /// What is there, by the small letters of its name.
        known: HashMap<String, Item>,
    },
}

enum Way {
    /// Nothing has this name.
    Put(String),
    Replace(String),
    /// Both are folders.
    Merge(String),
    Leave,
    Fail(String),
}

enum Failure {
    Ended,
    Words(String),
}

impl From<String> for Failure {
    fn from(words: String) -> Failure {
        Failure::Words(words)
    }
}

/// What became of something.
#[derive(Default)]
struct Done {
    at: Option<PathBuf>,
    /// Nothing of it was skipped, failed or not reached.
    is_whole: bool,
}

/// The name of something from elsewhere, as this computer can have it. It never leads out of its folder.
pub fn name_here(name: &str) -> String {
    let name = archive::paths::file_name(&name.replace(['/', '\\', '\0'], "_"), cfg!(windows));
    if name.is_empty() || name == "." || name == ".." {
        "_".into()
    } else {
        name
    }
}

fn say(name: &str, trouble: &Trouble) -> String {
    format!("“{name}”: {trouble}")
}

impl Target {
    fn open(spot: &Spot, is_new: bool) -> Result<Target, String> {
        Ok(match spot {
            Spot::Here(path) => Target::Here(path.clone()),
            Spot::There(address, place) => {
                let items = if is_new { Vec::new() } else { place.list(&address.pieces).map_err(|trouble| say(&address.name(), &trouble))? };
                let known = items.into_iter().map(|item| (item.name.to_lowercase(), item)).collect();
                Target::There { address: address.clone(), place: place.clone(), known }
            }
        })
    }

    fn spot(&self, name: &str) -> Spot {
        match self {
            Target::Here(path) => Spot::Here(path.join(name)),
            Target::There { address, place, .. } => Spot::There(address.join(name), place.clone()),
        }
    }

    /// What has this name there, with the name as it is written there.
    fn find(&self, name: &str) -> Result<Option<Item>, String> {
        match self {
            Target::There { known, .. } => Ok(known.get(&name.to_lowercase()).cloned()),
            Target::Here(folder) => {
                let path = folder.join(name);
                match fs::symlink_metadata(&path) {
                    Ok(about) => Ok(Some(crate::folders::described(name.to_string(), &about))),
                    Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                    Err(error) => Err(files::in_words(&error, &path)),
                }
            }
        }
    }

    fn add(&mut self, name: &str, size: u64, flags: u8) {
        if let Target::There { known, .. } = self {
            known.insert(name.to_lowercase(), Item { name: name.to_string(), size, flags, ..Item::default() });
        }
    }

    /// Beside what is there, with a number in its name.
    fn free(&self, name: &str, is_folder: bool) -> Result<String, String> {
        if let Target::Here(folder) = self {
            return names::free(folder, name, is_folder).map(|path| files::name_of(&path));
        }
        let numbered = |number: u32| if is_folder { format!("{name} ({number})") } else { archive::paths::numbered(name, number) };
        for name in (2..MOST_NAMES).map(numbered) {
            if self.find(&name)?.is_none() {
                return Ok(name);
            }
        }
        Err(format!("There are too many files named “{name}” already."))
    }
}

/// Reads a file of this computer for a place, and tells how far it is.
struct Sending<'a> {
    file: File,
    host: &'a dyn Host,
    sent: u64,
    is_ended: bool,
    problem: Option<io::Error>,
}

impl Read for Sending<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !self.host.goes_on() {
            self.is_ended = true;
            return Err(io::Error::other("It was cancelled."));
        }
        match self.file.read(buffer) {
            Ok(count) => {
                self.sent += count as u64;
                self.host.bytes(count as u64);
                Ok(count)
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => Err(error),
            Err(error) => {
                let told = io::Error::new(error.kind(), "The file could not be read.");
                self.problem = Some(error);
                Err(told)
            }
        }
    }
}

/// Waits before a connection is tried again, longer each time. False if the work was ended.
fn rests(host: &dyn Host, tries: u32) -> bool {
    let second = if cfg!(test) { 2 } else { 1000 };
    let end = Instant::now() + Duration::from_millis(second << (tries - 1).min(4));
    while Instant::now() < end {
        if host.is_ended() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(second / 10 + 1));
    }
    host.goes_on()
}

fn pieces_of(spot: &Spot) -> &[String] {
    match spot {
        Spot::Here(_) => &[],
        Spot::There(address, _) => &address.pieces,
    }
}

/// How a file that was begun is going on.
struct Progressing {
    done: u64,
    tries: u32,
    /// How far it was when the connection broke the last time.
    before: u64,
    has_begun_again: bool,
}

impl Progressing {
    fn new() -> Progressing {
        Progressing { done: 0, tries: 0, before: 0, has_begun_again: false }
    }

    /// Whether it is worth another try, after a pause.
    fn goes_on(&mut self, host: &dyn Host, trouble: &Trouble, name: &str) -> Result<(), Failure> {
        if self.done > self.before {
            self.tries = 0;
        }
        self.before = self.done;
        self.tries += 1;
        if self.tries > TRIES {
            return Err(Failure::Words(say(name, trouble)));
        }
        if rests(host, self.tries) {
            Ok(())
        } else {
            Err(Failure::Ended)
        }
    }

    /// Takes back what was told, as far as it is not there.
    fn begins_at(&mut self, host: &dyn Host, at: u64) {
        host.takes_back(self.done.saturating_sub(at));
        self.done = at.min(self.done);
        self.before = self.before.min(self.done);
    }
}

/// Brings a file from a place to a path where nothing is. What is half stays there, for the one who called.
fn fetch(host: &dyn Host, place: &dyn Place, from: &[String], item: &Item, to: &Path) -> Result<(), Failure> {
    let words = |error: &io::Error| Failure::Words(files::in_words(error, to));
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(|error| words(&error))?;
    let mut state = Progressing::new();
    let mut size = item.size;
    let mut buffer = vec![0; STEP];
    let result = loop {
        let piece = || -> Result<Box<dyn Read + Send>, Trouble> {
            // It may be another file by now.
            if state.done > 0 && place.size_of(from)? != Some(size) {
                return Err(Trouble::CannotGoOn);
            }
            place.read(from, state.done)
        };
        let trouble = match piece() {
            Err(trouble) => trouble,
            Ok(mut content) => loop {
                if !host.goes_on() {
                    return stop(host, &state);
                }
                match content.read(&mut buffer) {
                    Ok(0) => {
                        if state.done == size {
                            break Trouble::Words(String::new());
                        }
                        drop(content);
                        // It may have been written to since it was listed.
                        match place.size_of(from) {
                            Ok(Some(now)) if now == state.done => {
                                size = now;
                                break Trouble::Words(String::new());
                            }
                            Ok(Some(now)) if state.done < now => break Trouble::Broken("The connection broke off.".into()),
                            Ok(_) => break Trouble::CannotGoOn,
                            Err(trouble) => break trouble,
                        }
                    }
                    Ok(count) => {
                        if let Err(error) = file.write_all(&buffer[..count]) {
                            host.takes_back(state.done);
                            return Err(words(&error));
                        }
                        state.done += count as u64;
                        host.bytes(count as u64);
                    }
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    // All of it is here, only the goodbye is missing.
                    Err(_) if state.done == size && size > 0 => break Trouble::Words(String::new()),
                    Err(error) => break Trouble::Broken(error.to_string()),
                }
            },
        };
        match trouble {
            Trouble::Words(words) if words.is_empty() => break Ok(()),
            Trouble::Broken(_) => {
                if let Err(failure) = state.goes_on(host, &trouble, &item.name) {
                    break Err(failure);
                }
                if !place.goes_on() {
                    state.begins_at(host, 0);
                }
            }
            Trouble::CannotGoOn if !state.has_begun_again => {
                state.has_begun_again = true;
                size = match place.size_of(from) {
                    Ok(Some(size)) => size,
                    Ok(None) => break Err(Failure::Words(format!("“{}” is not there any more.", item.name))),
                    Err(_) => size,
                };
                state.begins_at(host, 0);
            }
            trouble => break Err(Failure::Words(say(&item.name, &trouble))),
        }
        let at = file.set_len(state.done).and_then(|()| file.seek(SeekFrom::Start(state.done)));
        if let Err(error) = at {
            break Err(words(&error));
        }
    };
    if let Err(failure) = result {
        host.takes_back(state.done);
        return Err(failure);
    }
    if item.modified > 0 {
        let _ = file.set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_millis(item.modified)));
    }
    Ok(())
}

fn stop<T>(host: &dyn Host, state: &Progressing) -> Result<T, Failure> {
    host.takes_back(state.done);
    Err(Failure::Ended)
}

/// Brings a file from this computer to a place. What is half stays there, for the one who called.
fn send(host: &dyn Host, from: &Path, name: &str, place: &dyn Place, to: &[String]) -> Result<u64, Failure> {
    let words = |error: &io::Error| Failure::Words(files::in_words(error, from));
    let size = fs::metadata(from).map_err(|error| words(&error))?.len();
    let mut state = Progressing::new();
    loop {
        let mut file = File::open(from).map_err(|error| words(&error))?;
        file.seek(SeekFrom::Start(state.done)).map_err(|error| words(&error))?;
        let mut content = Sending { file, host, sent: 0, is_ended: false, problem: None };
        let result = place.write(to, &mut content, size - state.done, state.done);
        state.done += content.sent;
        if content.is_ended {
            return stop(host, &state);
        }
        if let Some(error) = content.problem {
            host.takes_back(state.done);
            return Err(words(&error));
        }
        let result = match result {
            Ok(()) => match place.size_of(to) {
                Ok(Some(there)) if there == size => return Ok(size),
                // Some devices do not tell it at once.
                Ok(None) if !place.can_move() => return Ok(size),
                Ok(_) => Err(Trouble::CannotGoOn),
                Err(trouble) => Err(trouble),
            },
            result => result,
        };
        match result {
            Ok(()) => return Ok(size),
            Err(trouble @ Trouble::Broken(_)) => {
                if let Err(failure) = state.goes_on(host, &trouble, name) {
                    host.takes_back(state.done);
                    return Err(failure);
                }
                let there = if place.goes_on() { place.size_of(to).ok().flatten().unwrap_or(0) } else { 0 };
                if there == size && size > 0 && state.done == size {
                    return Ok(size);
                }
                state.begins_at(host, if there <= state.done { there } else { 0 });
            }
            Err(Trouble::CannotGoOn) if !state.has_begun_again => {
                state.has_begun_again = true;
                state.begins_at(host, 0);
            }
            Err(Trouble::CannotGoOn) => {
                host.takes_back(state.done);
                return Err(Failure::Words(format!("“{name}” did not arrive whole. Try again.")));
            }
            Err(trouble) => {
                host.takes_back(state.done);
                return Err(Failure::Words(say(name, &trouble)));
            }
        }
    }
}

/// Whether two files have the same contents; `None` if it was ended before.
fn is_same_content(host: &dyn Host, mut one: impl Read, mut other: impl Read) -> io::Result<Option<bool>> {
    fn fill(file: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
        let mut filled = 0;
        while filled < buffer.len() {
            match file.read(&mut buffer[filled..]) {
                Ok(0) => break,
                Ok(count) => filled += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(filled)
    }
    let (mut first, mut second) = (vec![0; STEP], vec![0; STEP]);
    loop {
        if !host.goes_on() {
            return Ok(None);
        }
        let (a, b) = (fill(&mut one, &mut first)?, fill(&mut other, &mut second)?);
        if first[..a] != second[..b] {
            return Ok(Some(false));
        }
        if a == 0 {
            return Ok(Some(true));
        }
    }
}

/// Files that pass through this computer, and those that were fetched to be looked at.
pub fn temporary() -> PathBuf {
    std::env::temp_dir().join("uniview-far")
}

/// Fetches a file to look at it. Nobody hears how far it is.
pub fn fetch_to(place: &dyn Place, from: &[String], item: &Item, to: &Path) -> Result<(), String> {
    let mut part = Part::new(files::part_path(files::folder_of(to), &files::name_of(to)));
    fetch(&Quiet, place, from, item, &part.path).map_err(|failure| match failure {
        Failure::Words(words) => words,
        Failure::Ended => "It was cancelled.".into(),
    })?;
    files::rename_patiently(&part.path, to).map_err(|error| files::in_words(&error, to))?;
    part.is_settled = true;
    Ok(())
}

/// Work that nobody sees.
struct Quiet;

impl Progress for Quiet {
    fn goes_on(&self) -> bool {
        true
    }
    fn bytes(&self, _: u64) {}
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {}
}

impl Host for Quiet {
    fn adds(&self, _: u64, _: u64) {}
    fn ends_count(&self) {}
    fn waits_for_count(&self) {}
    fn leaves_out(&self, _: u64, _: u64) {}
    fn takes_back(&self, _: u64) {}
    fn skips(&self) {}
    fn fails(&self, _: &Path, _: String) {}
    fn asks(&self, _: Question) -> Choice {
        Choice::Skip
    }
    fn is_ended(&self) -> bool {
        false
    }
    fn lets_go(&self, _: &Path) {}
}

impl Plan {
    /// The folder that files go to, or come from.
    pub fn place(&self) -> PathBuf {
        match (&self.target, self.sources.first()) {
            (Some(target), _) => target.path(),
            (None, Some(Spot::There(address, _))) => address.folder().path(),
            (None, Some(Spot::Here(path))) => files::folder_of(path).to_path_buf(),
            (None, None) => PathBuf::new(),
        }
    }

    pub fn label(&self) -> String {
        let what = match self.kind {
            JobKind::Copy => "Copy",
            JobKind::Move => "Move",
            _ => "Delete",
        };
        plan::label(what, &self.sources.iter().map(Spot::name).collect::<Vec<_>>())
    }

    /// There is no way back: only what was copied to this computer can go to its bin.
    fn is_final(&self) -> bool {
        self.kind != JobKind::Copy || !matches!(self.target, Some(Spot::Here(_)))
    }

    /// Does it. Gives what to select, and how to undo it.
    pub fn run(&self, host: &dyn Host, bin: &dyn Bin) -> (Vec<PathBuf>, Step) {
        if self.is_final() {
            host.has_no_way_back();
        }
        let Some(target) = &self.target else {
            self.delete(host);
            return (Vec::new(), Step::default());
        };
        let is_move = self.kind == JobKind::Move;
        let mut log = Log::default();
        let mut made = Vec::new();
        let (mut near, mut far) = (Vec::new(), Vec::new());
        for source in &self.sources {
            match (source, target) {
                (Spot::Here(from), Spot::Here(folder)) => near.push((from.clone(), folder.join(from.file_name().unwrap_or_default()))),
                _ => far.push(source),
            }
        }
        // From a drive to a drive, as always.
        if !near.is_empty() {
            for done in Transfer::new(host, bin, is_move, self.conflict).run(near) {
                made.extend(done.at);
                log.add(done.log);
            }
        }
        let is_through = |source: &Spot| matches!((source, target), (Spot::There(..), Spot::There(..)));
        let run = Run { host, bin, is_move, conflict: self.conflict, verifies: self.verifies, log };
        let nodes: Vec<(Node, u64)> = far
            .into_iter()
            .filter_map(|source| {
                // Such a file is fetched and then sent, and both take their time.
                let legs = if is_through(source) { 2 } else { 1 };
                let is_quick = is_move && is_through(source) && is_quick_way(source, target);
                run.look(source, target, legs, is_quick).map(|node| (node, legs))
            })
            .collect();
        host.ends_count();
        let mut run = run;
        match Target::open(target, false) {
            Ok(mut into) => {
                for (node, legs) in &nodes {
                    made.extend(run.bring(node, &mut into, *legs, false).at);
                }
            }
            Err(reason) => host.fails(&target.path(), reason),
        }
        let step = if self.is_final() { Step::default() } else { Step::after(run.log, None, bin) };
        (made, step)
    }

    fn delete(&self, host: &dyn Host) {
        let run = Run { host, bin: &crate::ops::bin::SystemBin, is_move: false, conflict: Conflict::Skip, verifies: false, log: Log::default() };
        let mut nodes = Vec::new();
        for source in &self.sources {
            if let Spot::Here(path) = source {
                match Found::at(path) {
                    Ok(item) => {
                        if files::kind_of(&item.about) == files::Kind::Folder {
                            files::count(path, host);
                        } else {
                            host.adds(1, files::size_of(&item.about));
                        }
                        transfer::delete(host, &item);
                    }
                    Err(error) => host.fails(path, files::in_words(&error, path)),
                }
            } else {
                nodes.extend(run.find(source).map(|item| run.walk(source.clone(), item, 1, 0)));
            }
        }
        host.ends_count();
        nodes.iter().for_each(|node| {
            run.remove(node);
        });
    }
}

/// Whether something only has to get another path on the same server.
fn is_quick_way(source: &Spot, target: &Spot) -> bool {
    matches!((source, target), (Spot::There(from, place), Spot::There(to, _)) if from.root == to.root && place.can_move())
}

struct Run<'a> {
    host: &'a dyn Host,
    bin: &'a dyn Bin,
    is_move: bool,
    conflict: Conflict,
    verifies: bool,
    log: Log,
}

impl Run<'_> {
    /// What is known of a source. Tells it if that is nothing.
    fn find(&self, source: &Spot) -> Option<Item> {
        let found = match source {
            Spot::Here(path) => Found::at(path).map(|found| item_of(&found)).map_err(|error| files::in_words(&error, path)),
            Spot::There(address, _) if address.pieces.is_empty() => Ok(Item { name: address.name(), flags: FOLDER, ..Item::default() }),
            Spot::There(address, place) => match place.about(&address.pieces) {
                Ok(Some(item)) => Ok(item),
                Ok(None) => Err(format!("“{}” is not there any more.", address.name())),
                Err(trouble) => Err(say(&address.name(), &trouble)),
            },
        };
        found.map_err(|reason| self.host.fails(&source.path(), reason)).ok()
    }

    fn look(&self, source: &Spot, target: &Spot, legs: u64, is_quick: bool) -> Option<Node> {
        let item = self.find(source)?;
        if item.is_folder() && target.is_within(source) {
            let what = if self.is_move { "moved" } else { "copied" };
            self.host.fails(&source.path(), format!("“{}” cannot be {what} into itself. Choose another folder.", item.name));
            return None;
        }
        if is_quick {
            self.host.adds(1, 0);
            return Some(Node { spot: source.clone(), item, children: Vec::new(), is_whole: true, is_quick: true });
        }
        Some(self.walk(source.clone(), item, legs, 0))
    }

    /// Lists all that is in something, and counts it.
    fn walk(&self, spot: Spot, item: Item, legs: u64, depth: usize) -> Node {
        let mut node = Node { spot, item, children: Vec::new(), is_whole: true, is_quick: false };
        if node.is_link() {
            return node;
        }
        if !node.item.is_folder() {
            self.host.adds(1, node.item.size * legs);
            return node;
        }
        let found = match &node.spot {
            _ if !self.host.goes_on() => Ok((Vec::new(), false)),
            _ if depth >= DEEPEST => Err("There are too many folders in folders. What is further down was left out.".to_string()),
            Spot::Here(path) => match files::read(path) {
                Ok((found, None)) => Ok((found.iter().map(item_of).collect(), true)),
                Ok((_, Some(error))) | Err(error) => Err(files::in_words(&error, path)),
            },
            Spot::There(address, place) => place.list(&address.pieces).map(|items| (items, true)).map_err(|trouble| say(&address.name(), &trouble)),
        };
        match found {
            Ok((items, is_whole)) => {
                node.is_whole = is_whole;
                node.children = items.into_iter().map(|item| self.walk(node.spot.join(&item.name), item, legs, depth + 1)).collect();
            }
            Err(reason) => {
                node.is_whole = false;
                self.host.fails(&node.spot.path(), reason);
            }
        }
        node
    }

    /// Where something goes, after a question if there is one.
    fn way(&self, node: &Node, into: &Target, name: &str) -> Way {
        let there = match into.find(name) {
            Ok(Some(there)) => there,
            Ok(None) => return Way::Put(name.to_string()),
            Err(reason) => return Way::Fail(reason),
        };
        let is_folder = node.item.is_folder();
        let beside = || into.free(name, is_folder).map_or_else(Way::Fail, Way::Put);
        let spot = into.spot(&there.name);
        if node.spot.is_same(&spot) {
            return if self.is_move { Way::Fail(format!("“{name}” is this same file already.")) } else { beside() };
        }
        // A folder is not mixed with the one that it is in.
        if is_folder != there.is_folder() || (is_folder && node.spot.is_within(&spot)) {
            return beside();
        }
        if is_folder {
            return Way::Merge(there.name);
        }
        let side = |path: String, item: &Item| Side { path, size: item.size, modified: item.modified };
        let choice = match self.conflict {
            Conflict::Ask => self.host.asks(Question { from: side(node.spot.text(), &node.item), to: side(spot.text(), &there) }),
            Conflict::Replace => Choice::Replace,
            Conflict::Skip => Choice::Skip,
            Conflict::Both => Choice::Both,
        };
        match choice {
            Choice::Replace => Way::Replace(there.name),
            Choice::Both => beside(),
            Choice::Skip | Choice::Cancel => Way::Leave,
        }
    }

    fn bring(&mut self, node: &Node, into: &mut Target, legs: u64, is_in_new: bool) -> Done {
        if !self.host.goes_on() {
            return Done::default();
        }
        let path = node.spot.path();
        self.host.starts(&path);
        if node.is_link() {
            self.host.fails(&path, format!("“{}” is a link, and only leads to something else. It was left out.", node.item.name));
            return Done::default();
        }
        let name = if matches!(into, Target::Here(_)) { name_here(&node.item.name) } else { node.item.name.clone() };
        let way = self.way(node, into, &name);
        if node.is_quick {
            return self.move_there(node, into, way);
        }
        if node.item.is_folder() {
            return self.folder(node, into, way, legs, is_in_new);
        }
        let weight = node.item.size * legs;
        match self.file(node, into, way) {
            Ok(Some((name, size))) => {
                self.host.file_done();
                let at = into.spot(&name).path();
                into.add(&name, size, 0);
                if let (Target::Here(_), false) = (&*into, is_in_new) {
                    self.log.made.push(at.clone());
                }
                let is_whole = !self.is_move || self.remove_source(node);
                Done { at: Some(at), is_whole }
            }
            Ok(None) => {
                if !self.host.is_ended() {
                    self.host.skips();
                    self.host.leaves_out(1, weight);
                }
                Done::default()
            }
            Err(Failure::Ended) => Done::default(),
            Err(Failure::Words(reason)) => {
                self.host.leaves_out(1, weight);
                self.host.fails(&path, reason);
                Done::default()
            }
        }
    }

    /// Gives something another path on its server.
    fn move_there(&mut self, node: &Node, into: &mut Target, way: Way) -> Done {
        let path = node.spot.path();
        let (Spot::There(_, place), Target::There { address, .. }) = (&node.spot, &*into) else { return Done::default() };
        let (place, folder) = (place.clone(), address.clone());
        let fails = |reason: String| {
            self.host.leaves_out(1, 0);
            self.host.fails(&path, reason);
            Done::default()
        };
        let (name, replaces) = match way {
            Way::Put(name) => (name, false),
            Way::Replace(name) => (name, true),
            Way::Merge(_) => {
                // Now it matters what is in it. All of it goes file by file, which the server does quickly, too.
                self.host.leaves_out(1, 0);
                return self.merge_there(node, into, way);
            }
            Way::Leave => {
                if !self.host.is_ended() {
                    self.host.skips();
                    self.host.leaves_out(1, 0);
                }
                return Done::default();
            }
            Way::Fail(reason) => return fails(reason),
        };
        let to = folder.join(&name);
        match settle_there(&*place, pieces_of(&node.spot), &to.pieces, replaces) {
            Ok(()) => {
                self.host.file_done();
                into.add(&name, node.item.size, node.item.flags);
                Done { at: Some(to.path()), is_whole: true }
            }
            Err(stuck) => fails(stuck.reason),
        }
    }

    /// Moves what is in a folder into the one of the same name on the same server.
    fn merge_there(&mut self, node: &Node, into: &mut Target, way: Way) -> Done {
        let (Spot::There(address, place), Way::Merge(name)) = (&node.spot, way) else { return Done::default() };
        let spot = into.spot(&name);
        let items = place.list(&address.pieces).map_err(|trouble| say(&address.name(), &trouble));
        let (items, mut next) = match items.and_then(|items| Ok((items, Target::open(&spot, false)?))) {
            Ok(found) => found,
            Err(reason) => {
                self.host.fails(&address.path(), reason);
                return Done::default();
            }
        };
        self.host.adds(items.len() as u64, 0);
        let mut is_whole = true;
        for item in items {
            let child = Node { spot: node.spot.join(&item.name), item, children: Vec::new(), is_whole: true, is_quick: true };
            // A link on the server is moved as what it is.
            is_whole &= if child.is_link() {
                let way = self.way(&child, &next, &child.item.name);
                self.move_there(&child, &mut next, way).is_whole
            } else {
                self.bring(&child, &mut next, 1, false).is_whole
            };
        }
        let is_whole = is_whole && self.remove_empty(node);
        Done { at: Some(spot.path()), is_whole }
    }

    fn folder(&mut self, node: &Node, into: &mut Target, way: Way, legs: u64, is_in_new: bool) -> Done {
        let path = node.spot.path();
        let (name, is_new) = match way {
            Way::Put(name) => (name, true),
            Way::Merge(name) => (name, false),
            Way::Leave | Way::Replace(_) => return Done::default(),
            Way::Fail(reason) => {
                self.leaves_all(node, legs);
                self.host.fails(&path, reason);
                return Done::default();
            }
        };
        let spot = into.spot(&name);
        let made = match &spot {
            _ if !is_new => Ok(()),
            Spot::Here(path) => fs::create_dir(path).map_err(|error| files::in_words(&error, path)),
            Spot::There(address, place) => place.make_folder(&address.pieces).map_err(|trouble| say(&name, &trouble)),
        };
        let mut next = match made.and_then(|()| Target::open(&spot, is_new)) {
            Ok(next) => next,
            Err(reason) => {
                self.leaves_all(node, legs);
                self.host.fails(&path, reason);
                return Done::default();
            }
        };
        let at = spot.path();
        if is_new {
            into.add(&name, 0, FOLDER);
            if let (Target::Here(_), false) = (&*into, is_in_new) {
                self.log.made.push(at.clone());
            }
        }
        let mut is_whole = node.is_whole;
        for child in &node.children {
            is_whole &= self.bring(child, &mut next, legs, is_in_new || is_new).is_whole;
        }
        let is_whole = is_whole && (!self.is_move || self.remove_empty(node));
        Done { at: Some(at), is_whole }
    }

    /// What is in a folder that could not be made is not done either.
    fn leaves_all(&self, node: &Node, legs: u64) {
        if node.item.is_folder() {
            node.children.iter().for_each(|child| self.leaves_all(child, legs));
        } else if !node.is_link() {
            self.host.leaves_out(1, node.item.size * legs);
        }
    }

    /// Copies a file. Gives its name and size, or nothing if it was left out.
    fn file(&mut self, node: &Node, into: &Target, way: Way) -> Result<Option<(String, u64)>, Failure> {
        let way = match way {
            Way::Leave => return Ok(None),
            Way::Fail(reason) => return Err(Failure::Words(reason)),
            Way::Merge(_) => return Err(Failure::Words("A file cannot take the place of a folder.".into())),
            way => way,
        };
        match (&node.spot, into) {
            (Spot::There(from, place), Target::Here(folder)) => {
                let mut part = Part::new(files::part_path(folder, &name_here(&node.item.name)));
                fetch(self.host, &**place, &from.pieces, &node.item, &part.path)?;
                if self.verifies {
                    self.verify(node, &part.path, &**place, &from.pieces)?;
                }
                let size = fs::metadata(&part.path).map_or(node.item.size, |about| about.len());
                let name = self.settle_here(node, into, &part.path, folder, way)?;
                part.is_settled = name.is_some();
                Ok(name.map(|name| (name, size)))
            }
            (Spot::Here(from), Target::There { address, place, .. }) => self.put_there(node, from, address, &**place, way).map(Some),
            (Spot::There(from, place), Target::There { address, place: other, .. }) => {
                let folder = temporary();
                fs::create_dir_all(&folder).map_err(|error| files::in_words(&error, &folder))?;
                let part = Part::new(files::part_path(&folder, &name_here(&node.item.name)));
                fetch(self.host, &**place, &from.pieces, &node.item, &part.path)?;
                if self.verifies {
                    self.verify(node, &part.path, &**place, &from.pieces)?;
                }
                self.put_there(node, &part.path, address, &**other, way).map(Some)
            }
            (Spot::Here(_), Target::Here(_)) => Err(Failure::Words("This is done in another way.".into())),
        }
    }

    /// Reads both files again, and compares them.
    fn verify(&self, node: &Node, here: &Path, place: &dyn Place, there: &[String]) -> Result<(), Failure> {
        let file = File::open(here).map_err(|error| files::in_words(&error, here))?;
        let content = place.read(there, 0).map_err(|trouble| say(&node.item.name, &trouble))?;
        match is_same_content(self.host, file, content) {
            Ok(Some(true)) => Ok(()),
            Ok(Some(false)) => Err(Failure::Words(format!("The copy of “{}” is not the same as the file. It was thrown away. Try again.", node.item.name))),
            Ok(None) => Err(Failure::Ended),
            Err(error) => Err(Failure::Words(format!("“{}” could not be compared with its copy: {error}", node.item.name))),
        }
    }

    /// Gives a fetched file its real name.
    fn settle_here(&mut self, node: &Node, into: &Target, part: &Path, folder: &Path, mut way: Way) -> Result<Option<String>, Failure> {
        for _ in 0..20 {
            match way {
                Way::Put(name) => match files::rename_patiently(part, &folder.join(&name)) {
                    Ok(()) => return Ok(Some(name)),
                    // Another program was quicker.
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => way = self.way(node, into, &name),
                    Err(error) => return Err(Failure::Words(files::in_words(&error, &folder.join(&name)))),
                },
                Way::Replace(name) => {
                    let old = Transfer::new(self.host, self.bin, false, Conflict::Replace).replace(part, &folder.join(&name))?;
                    self.log.replaced.push(old);
                    return Ok(Some(name));
                }
                Way::Leave => return Ok(None),
                Way::Merge(_) => return Err(Failure::Words("A file cannot take the place of a folder.".into())),
                Way::Fail(reason) => return Err(Failure::Words(reason)),
            }
        }
        Err(Failure::Words("There is always something in its way. Try again.".into()))
    }

    /// Sends a file, and gives it its name when all of it is there.
    fn put_there(&self, node: &Node, from: &Path, folder: &Address, place: &dyn Place, way: Way) -> Result<(String, u64), Failure> {
        let (name, replaces) = match way {
            Way::Replace(name) => (name, true),
            Way::Put(name) => (name, false),
            _ => return Err(Failure::Words("There is something in its way.".into())),
        };
        let size = fs::metadata(from).map_or(0, |about| about.len());
        if place.free().is_some_and(|(free, _)| free < size) {
            return Err(Failure::Words(format!("There is not enough room for “{name}” there.")));
        }
        let to = folder.join(&name);
        let part = folder.join(&files::name_of(&files::part_path(Path::new(""), &name)));
        // Where a file cannot be moved to its place later, it is written there at once, and the old one steps aside.
        let writes_to = if place.can_move() { &part } else { &to };
        let steps_aside = replaces && !place.can_move();
        if steps_aside {
            place.rename(&to.pieces, &part.pieces).map_err(|_| Failure::Words(format!("This device cannot replace “{name}”. Delete the old one there first.")))?;
        }
        let sent = send(self.host, from, &name, place, &writes_to.pieces).and_then(|size| {
            if self.verifies {
                self.verify(node, from, place, &writes_to.pieces)?;
            }
            Ok(size)
        });
        if let (Ok(_), true) = (&sent, place.can_move()) {
            match settle_there(place, &part.pieces, &to.pieces, replaces) {
                Ok(()) => {}
                Err(stuck) if stuck.stays => return Err(Failure::Words(stuck.reason)),
                Err(stuck) => {
                    let _ = place.remove_file(&part.pieces);
                    return Err(Failure::Words(stuck.reason));
                }
            }
        }
        match sent {
            Ok(size) => {
                if steps_aside {
                    let _ = place.remove_file(&part.pieces);
                }
                place.set_modified(&to.pieces, node.item.modified);
                Ok((name, size))
            }
            Err(failure) => {
                let is_left = place.remove_file(&writes_to.pieces).is_err() && matches!(place.about(&writes_to.pieces), Ok(Some(_)) | Err(Trouble::Broken(_)));
                let is_back = !steps_aside || place.rename(&part.pieces, &to.pieces).is_ok();
                if !is_back {
                    self.host.fails(&to.path(), format!("The old file is now named “{}”.", part.name()));
                } else if is_left {
                    self.host.fails(&writes_to.path(), format!("An incomplete file named “{}” may be left there. You can delete it.", writes_to.name()));
                }
                Err(failure)
            }
        }
    }

    /// Removes what was moved, if it is still as it was.
    fn remove_source(&self, node: &Node) -> bool {
        let changed = || format!("“{}” was changed while it was moved. It is still at its old place too.", node.item.name);
        let result = match &node.spot {
            Spot::Here(path) => match Found::at(path) {
                Ok(now) if item_of(&now).size != node.item.size || item_of(&now).modified != node.item.modified => Err(changed()),
                Ok(now) => files::remove_one(path, &now.about).map_err(|error| files::in_words(&error, path)),
                Err(error) => Err(files::in_words(&error, path)),
            },
            Spot::There(address, place) => match place.size_of(&address.pieces) {
                Ok(Some(size)) if size != node.item.size => Err(changed()),
                Ok(_) => place.remove_file(&address.pieces).map_err(|trouble| say(&node.item.name, &trouble)),
                Err(trouble) => Err(say(&node.item.name, &trouble)),
            },
        };
        result.map_err(|reason| self.host.fails(&node.spot.path(), reason)).is_ok()
    }

    /// Removes a folder when nothing is in it any more.
    fn remove_empty(&self, node: &Node) -> bool {
        let result = match &node.spot {
            Spot::Here(path) => {
                self.host.lets_go(path);
                fs::remove_dir(path).map_err(|error| files::in_words(&error, path))
            }
            // Some servers remove a folder with all that is in it, which may have come since.
            Spot::There(address, place) => match place.list(&address.pieces) {
                Ok(left) if !left.is_empty() => Err(format!("“{}” still has files in it.", node.item.name)),
                Ok(_) => place.remove_folder(&address.pieces).map_err(|trouble| say(&node.item.name, &trouble)),
                Err(trouble) => Err(say(&node.item.name, &trouble)),
            },
        };
        result.map_err(|reason| self.host.fails(&node.spot.path(), reason)).is_ok()
    }

    /// Deletes something for good, and never what a link leads to. Gives whether all of it is gone.
    fn remove(&self, node: &Node) -> bool {
        let Spot::There(address, place) = &node.spot else { return false };
        if !self.host.goes_on() {
            return false;
        }
        self.host.starts(&address.path());
        if node.item.is_folder() && !node.is_link() {
            let are_gone = node.children.iter().filter(|child| !self.remove(child)).count() == 0;
            return are_gone && node.is_whole && self.remove_empty(node);
        }
        match place.remove_file(&address.pieces) {
            Ok(()) => {
                if !node.is_link() {
                    self.host.bytes(node.item.size);
                    self.host.file_done();
                }
                true
            }
            Err(trouble) => {
                if !node.is_link() {
                    self.host.leaves_out(1, node.item.size);
                }
                self.host.fails(&address.path(), say(&node.item.name, &trouble));
                false
            }
        }
    }
}

fn item_of(found: &Found) -> Item {
    let mut item = crate::folders::described(files::name_of(&found.path), &found.about);
    // A pipe is no more a file than a link is.
    if files::kind_of(&found.about) == files::Kind::Other {
        item.flags |= LINK;
    }
    item
}

/// Why something did not get its path.
pub struct Stuck {
    pub reason: String,
    /// What was to get the path is the only one left now, or may be: it has to stay.
    pub stays: bool,
}

/// Gives what is complete its path. Many servers replace a file without a word, so this looks first.
pub fn settle_there(place: &dyn Place, from: &[String], to: &[String], replaces: bool) -> Result<(), Stuck> {
    let name = to.last().cloned().unwrap_or_default();
    let fails = |reason: String| Err(Stuck { reason, stays: false });
    if !replaces && place.seems_taken(to) {
        return fails(format!("Something named “{name}” has come there in the meantime. Try again."));
    }
    // The answer can get lost when the work is done already.
    let rename = || match place.rename(from, to) {
        Err(trouble @ Trouble::Broken(_)) => match (place.about(from), place.about(to)) {
            (Ok(None), Ok(Some(_))) => Ok(()),
            _ => Err(trouble),
        },
        result => result,
    };
    match rename() {
        Ok(()) => Ok(()),
        Err(trouble @ Trouble::Broken(_)) => Err(Stuck { reason: say(&name, &trouble), stays: true }),
        Err(trouble) if !replaces => fails(say(&name, &trouble)),
        // Others want the old one to be gone first.
        Err(_) => {
            if let Err(trouble) = place.remove_file(to) {
                return fails(say(&name, &trouble));
            }
            let words = |trouble: Trouble| format!("{} It is there as “{}”.", say(&name, &trouble), from.last().cloned().unwrap_or_default());
            rename().map_err(|trouble| Stuck { reason: words(trouble), stays: true })
        }
    }
}
