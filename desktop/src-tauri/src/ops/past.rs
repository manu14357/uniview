//! What was done of late, to undo it and to do it again.
//!
//! A step says what to do to get back. Doing it gives the step that leads forward again, so both ways are the same.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use super::bin::{Bin, Binned};
use super::files::{self, Found};
use super::plan::Plan;
use super::rename::rename_all;
use super::transfer::{Conflict, Log, Transfer};
use super::work::Host;
use super::held;

/// So many steps are kept.
const MOST: usize = 100;

/// What is done, in this order. Nothing that is there is replaced.
#[derive(Debug, Default)]
pub struct Step {
    /// These go into the bin.
    pub away: Vec<PathBuf>,
    /// These folders are made.
    pub make: Vec<PathBuf>,
    /// These go from the first path to the second.
    pub pairs: Vec<(PathBuf, PathBuf)>,
    /// All of `pairs` or none, and they can swap their names.
    pub is_rename: bool,
    /// These folders are removed if they are empty.
    pub clear: Vec<PathBuf>,
    /// These come out of the bin.
    pub back: Vec<Binned>,
    /// These were replaced and cannot come back.
    pub lost: Vec<PathBuf>,
    /// How to do it once more where the bin cannot give anything back.
    pub again: Option<Again>,
}

/// Work that made something new.
#[derive(Debug, Clone)]
pub enum Again {
    Job(Plan),
    Folder(PathBuf),
    File(PathBuf),
}

impl Again {
    fn run(&self, host: &dyn Host, bin: &dyn Bin) -> Result<(Vec<PathBuf>, Step), String> {
        let path = match self {
            Again::Job(plan) => return Ok(plan.run(host, bin)),
            Again::Folder(path) => fs::create_dir(path).map(|()| path),
            Again::File(path) => fs::OpenOptions::new().write(true).create_new(true).open(path).map(|_| path),
        };
        let path = path.map_err(|error| {
            let (Again::Folder(path) | Again::File(path)) = self else { return error.to_string() };
            files::in_words(&error, if error.kind() == ErrorKind::AlreadyExists { path.as_path() } else { files::folder_of(path) })
        })?;
        Ok((vec![path.clone()], Step::of_new(path.clone(), self.clone(), bin)))
    }
}

impl Step {
    pub fn is_empty(&self) -> bool {
        self.away.is_empty() && self.pairs.is_empty() && self.back.is_empty()
    }

    /// Makes a new folder or file, and gives how to undo that.
    pub fn making(again: Again, host: &dyn Host, bin: &dyn Bin) -> Result<Step, String> {
        again.run(host, bin).map(|(_, step)| step)
    }

    fn of_new(path: PathBuf, again: Again, bin: &dyn Bin) -> Step {
        Step::after(Log { made: vec![path], ..Log::default() }, Some(again), bin)
    }

    pub fn of_rename(pairs: Vec<(PathBuf, PathBuf)>) -> Step {
        Step { pairs: turned(pairs), is_rename: true, ..Step::default() }
    }

    /// How to undo what was copied or moved.
    pub fn after(log: Log, again: Option<Again>, bin: &dyn Bin) -> Step {
        let mut step = Step { pairs: turned(log.moved), make: log.removed_folders, clear: log.made_folders, again, ..Step::default() };
        // What was made is not deleted for good where there is no bin: it may have been changed since.
        if log.made.first().is_some_and(|path| bin.is_for(path)) {
            step.away = log.made;
        }
        for old in log.replaced {
            match old.binned {
                Some(binned) if bin.can_restore() => step.back.push(binned),
                _ => step.lost.push(old.path),
            }
        }
        // If what took their place stays, they have to stay away too.
        if step.away.is_empty() && step.pairs.is_empty() {
            return Step::default();
        }
        step
    }

    /// The folder that it is about.
    fn place(&self) -> &Path {
        let first = self.pairs.first().map(|(_, to)| to).or(self.away.first()).or(self.back.first().map(|item| &item.path));
        first.map_or(Path::new(""), |path| files::folder_of(path))
    }
}

fn turned(pairs: Vec<(PathBuf, PathBuf)>) -> Vec<(PathBuf, PathBuf)> {
    pairs.into_iter().map(|(from, to)| (to, from)).collect()
}

/// Why nothing was done.
struct Refusal {
    reason: String,
    /// It can work when the user did something about it.
    stays: bool,
}

/// What came of a step: the one that leads the other way, what to select, and what did not work.
#[derive(Default)]
struct Outcome {
    other: Option<Deed>,
    select: Vec<PathBuf>,
    problems: Vec<String>,
}

enum Deed {
    Turn(Step),
    Again(Again),
}

impl Deed {
    // What could not be done comes back whole, to be tried again.
    #[allow(clippy::result_large_err)]
    fn run(self, host: &dyn Host, bin: &dyn Bin) -> Result<Outcome, (Refusal, Deed)> {
        match self {
            Deed::Turn(step) => match step.check(bin) {
                Err(refusal) => Err((refusal, Deed::Turn(step))),
                Ok(()) => step.run(host, bin).map_err(|(reason, step)| (Refusal { reason, stays: true }, Deed::Turn(step))),
            },
            Deed::Again(again) => match again.run(host, bin) {
                Err(reason) => Err((Refusal { reason, stays: true }, Deed::Again(again))),
                Ok((select, step)) => Ok(Outcome { other: (!step.is_empty()).then_some(Deed::Turn(step)), select, problems: Vec::new() }),
            },
        }
    }
}

impl Step {
    /// Looks whether all of it can be done, before anything is.
    fn check(&self, bin: &dyn Bin) -> Result<(), Refusal> {
        let gone = |path: &Path| Refusal { reason: format!("“{}” is not at its place any more.", files::name_of(path)), stays: false };
        if let Some((from, _)) = self.pairs.iter().find(|(from, _)| !files::is_there(from)) {
            return Err(gone(from));
        }
        if self.pairs.is_empty() && self.back.is_empty() {
            if let Some(first) = self.away.first().filter(|_| !self.away.iter().any(|path| files::is_there(path))) {
                return Err(gone(first));
            }
        }
        if let Some(path) = self.away.iter().find(|path| files::is_there(path) && !bin.is_for(path)) {
            return Err(Refusal { reason: format!("“{}” is on a drive where it would be deleted for good.", files::name_of(path)), stays: false });
        }
        // These paths are free by then.
        let leaving: HashSet<String> = self.away.iter().chain(self.pairs.iter().map(|(from, _)| from)).map(|path| files::key(path)).collect();
        let coming = self.pairs.iter().map(|(_, to)| to).chain(self.back.iter().map(|item| &item.path));
        for path in coming {
            if files::is_there(path) && !leaving.contains(&files::key(path)) {
                let reason = format!("There is something else named “{}” now. Rename it or move it away, then try again.", files::name_of(path));
                return Err(Refusal { reason, stays: true });
            }
        }
        Ok(())
    }

    /// Fails only when nothing was changed, and then gives itself back.
    #[allow(clippy::result_large_err)]
    fn run(mut self, host: &dyn Host, bin: &dyn Bin) -> Result<Outcome, (String, Step)> {
        if self.is_rename {
            if let Err(reason) = rename_all(&self.pairs, &|path| host.lets_go(path)) {
                return Err((reason, self));
            }
            let select = self.pairs.iter().map(|(_, to)| to.clone()).collect();
            let other = Step { pairs: turned(self.pairs), is_rename: true, ..Step::default() };
            return Ok(Outcome { other: Some(Deed::Turn(other)), select, problems: Vec::new() });
        }
        let mut other = Step::default();
        let mut outcome = Outcome::default();
        for path in std::mem::take(&mut self.away) {
            if !files::is_there(&path) {
                continue;
            }
            host.starts(&path);
            host.lets_go(&path);
            match bin.put(&path) {
                Ok(binned) => other.back.push(binned),
                Err(reason) => outcome.problems.push(reason),
            }
        }
        // The folder that something came from can be gone by now.
        for (_, to) in &self.pairs {
            for above in to.ancestors().skip(1).take_while(|above| !files::is_there(above)) {
                if !self.make.iter().any(|known| known == above) {
                    self.make.push(above.to_path_buf());
                }
            }
        }
        // Those above others first.
        self.make.sort_by_key(|path| path.components().count());
        for path in &self.make {
            match fs::create_dir(path) {
                Ok(()) => other.clear.push(path.clone()),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => outcome.problems.push(files::in_words(&error, path)),
            }
        }
        if !self.pairs.is_empty() {
            // Nothing is there, as was looked at before. If something comes in between, it stays.
            let transfer = Transfer::new(host, bin, true, Conflict::Skip);
            let mut is_whole = true;
            for done in transfer.run(std::mem::take(&mut self.pairs)) {
                is_whole &= done.is_whole;
                outcome.select.extend(done.at);
                outcome.problems.extend(done.log.problems);
                other.pairs.extend(turned(done.log.moved));
                other.make.extend(done.log.removed_folders);
                other.clear.extend(done.log.made_folders);
            }
            if !is_whole && outcome.problems.is_empty() {
                outcome.problems.push("Some files were not moved.".into());
            }
        }
        self.clear.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        for path in &self.clear {
            host.lets_go(path);
            // Anything that the user put there since keeps its folder.
            if Found::at(path).and_then(|item| files::remove_one(path, &item.about)).is_ok() {
                other.make.push(path.clone());
            }
        }
        for result in bin.restore(&self.back) {
            match result {
                Ok(path) => {
                    other.away.push(path.clone());
                    outcome.select.push(path);
                }
                Err(reason) => outcome.problems.push(reason),
            }
        }
        if let Some(first) = self.lost.first() {
            let name = files::name_of(first);
            outcome.problems.push(match self.lost.len() {
                1 => format!("“{name}” was replaced and cannot come back from here."),
                count => format!("{count} files, such as “{name}”, were replaced and cannot come back from here."),
            });
        }
        outcome.other = if !other.back.is_empty() && !bin.can_restore() {
            self.again.map(Deed::Again)
        } else {
            (!other.is_empty()).then_some(Deed::Turn(other))
        };
        Ok(outcome)
    }
}

struct Entry {
    label: String,
    deed: Deed,
}

#[derive(Default)]
struct Stacks {
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
}

/// What can be undone and redone, in words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct History {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

#[derive(Default)]
pub struct Past {
    stacks: Mutex<Stacks>,
    /// One at a time, in their order.
    turning: Mutex<()>,
    /// What the page has not been told of.
    moves: Mutex<Vec<(PathBuf, PathBuf)>>,
}

impl Past {
    /// Keeps how to undo something. What was undone before cannot be redone after it.
    pub fn add(&self, label: String, step: Step) {
        if step.is_empty() {
            return;
        }
        self.keep_moves(&step);
        let mut stacks = held(&self.stacks);
        stacks.redo.clear();
        stacks.undo.push_back(Entry { label, deed: Deed::Turn(step) });
        if stacks.undo.len() > MOST {
            stacks.undo.pop_front();
        }
    }

    /// The way back says what went where.
    fn keep_moves(&self, back: &Step) {
        held(&self.moves).extend(back.pairs.iter().map(|(to, from)| (from.clone(), to.clone())));
    }

    /// What got another name or place since this was asked last, from the first path to the second.
    pub fn take_moves(&self) -> Vec<(PathBuf, PathBuf)> {
        std::mem::take(&mut held(&self.moves))
    }

    pub fn history(&self) -> History {
        let stacks = held(&self.stacks);
        History { undo: stacks.undo.back().map(|entry| entry.label.clone()), redo: stacks.redo.last().map(|entry| entry.label.clone()) }
    }

    /// The folder that the next step is about.
    pub fn place(&self, is_undo: bool) -> PathBuf {
        let stacks = held(&self.stacks);
        let next = if is_undo { stacks.undo.back() } else { stacks.redo.last() };
        match next.map(|entry| &entry.deed) {
            Some(Deed::Turn(step)) => step.place().to_path_buf(),
            Some(Deed::Again(Again::Job(plan))) => plan.place().to_path_buf(),
            Some(Deed::Again(Again::Folder(path) | Again::File(path))) => files::folder_of(path).to_path_buf(),
            None => PathBuf::new(),
        }
    }

    /// Undoes the last thing, or does again what was undone last. Gives what to select.
    /// With an error, what could be done is done all the same, and the error says the rest.
    pub fn turn(&self, is_undo: bool, host: &dyn Host, bin: &dyn Bin) -> Result<Vec<PathBuf>, String> {
        let _one = held(&self.turning);
        let entry = {
            let mut stacks = held(&self.stacks);
            if is_undo { stacks.undo.pop_back() } else { stacks.redo.pop() }
        };
        let Some(Entry { label, deed }) = entry else {
            return Err(if is_undo { "There is nothing to undo." } else { "There is nothing to redo." }.into());
        };
        let (deed, goes_back, result) = match deed.run(host, bin) {
            Ok(outcome) => {
                if let Some(Deed::Turn(step)) = &outcome.other {
                    self.keep_moves(step);
                }
                let what = if is_undo { "Undone" } else { "Done again" };
                let result = if outcome.problems.is_empty() { Ok(outcome.select) } else { Err(format!("{what}, but not all of it. {}", summary(&outcome.problems))) };
                (outcome.other, false, result)
            }
            Err((refusal, deed)) => (refusal.stays.then_some(deed), true, Err(refusal.reason)),
        };
        if let Some(deed) = deed {
            let mut stacks = held(&self.stacks);
            let entry = Entry { label, deed };
            if is_undo == goes_back {
                stacks.undo.push_back(entry);
            } else {
                stacks.redo.push(entry);
            }
        }
        result
    }
}

/// The first few, for a short message.
fn summary(problems: &[String]) -> String {
    let first = problems.iter().take(3).cloned().collect::<Vec<_>>().join(" ");
    match problems.len() {
        0..=3 => first,
        count => format!("{first} And {} more.", count - 3),
    }
}
