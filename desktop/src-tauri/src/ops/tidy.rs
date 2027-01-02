//! Tidies up a folder. The page makes the steps from the rules of the user, who saw each of them before.
//!
//! All of it is one job, and one step for undo. Nothing is replaced, nothing is deleted for good, and folders
//! are only made below the folder that is tidied up.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::Deserialize;

use super::bin::{Bin, Binned, BIN};
use super::files::{self, Found, Guard, Kind};
use super::past::{Step, Tagging};
use super::plan::{check_outside, check_target, label, whole};
use super::transfer::{Conflict, Log, Transfer};
use super::work::{Choice, Host, Question};
use super::{names, within};
use crate::item::Progress;
use crate::{drives, folders};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "does", rename_all = "lowercase")]
pub enum Deed {
    /// To another folder, to another name, or both.
    Move { to: PathBuf },
    Trash,
    /// The tags themselves are kept by the page.
    Tag { tag: String },
}

/// What happens to one file or folder, and how that looked when the user saw it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub path: PathBuf,
    pub size: u64,
    /// In milliseconds since 1970.
    pub modified: u64,
    pub is_folder: bool,
    pub deed: Deed,
}

#[derive(Debug)]
pub struct Tidy {
    folder: PathBuf,
    steps: Vec<Asked>,
    /// Reads again what is copied to another drive.
    verifies: bool,
    threads: usize,
    /// Copies and removes even where a rename would do.
    pub never_renames: bool,
}

/// Looks whether all of it may be done, and says why not. Nothing is changed before all of it is good.
pub fn prepare(folder: &Path, asked: Vec<Asked>, verifies: bool) -> Result<Tidy, String> {
    let folder = whole(folder)?;
    check_target(&folder)?;
    let mut steps = Vec::with_capacity(asked.len());
    for mut step in asked {
        step.path = whole(&step.path)?;
        if let Deed::Move { to } = &mut step.deed {
            *to = whole(to)?;
            if *to == step.path {
                continue;
            }
        }
        steps.push(step);
    }
    if steps.is_empty() {
        return Err("There is nothing to do. Tick what is to be tidied up.".into());
    }
    let mut guard = Guard::new();
    let mut known = HashSet::new();
    let mut leaving = HashSet::new();
    for step in &steps {
        let name = files::name_of(&step.path);
        if files::key(&step.path) == files::key(&folder) || !files::is_within(&step.path, &folder) {
            return Err(format!("“{name}” is not in the folder that is tidied up."));
        }
        if !known.insert(files::key(&step.path)) {
            return Err(format!("Two things would happen to “{name}”. Look at the preview again."));
        }
        check_outside(&step.path)?;
        if !matches!(step.deed, Deed::Tag { .. }) {
            guard.check(&step.path)?;
            leaving.insert(files::key(&step.path));
        }
    }
    let is_leaving = |path: &Path| path.ancestors().skip(1).any(|above| leaving.contains(&files::key(above)));
    /// What a folder is to those that go there.
    struct Place {
        problem: Option<String>,
        target: files::Target,
    }
    let mut places: HashMap<PathBuf, Place> = HashMap::new();
    for step in &steps {
        let name = files::name_of(&step.path);
        // The path of the one inside would change with the folder.
        if is_leaving(&step.path) {
            return Err(format!("“{name}” is in a folder that is tidied up too. Do one after the other."));
        }
        let Deed::Move { to } = &step.deed else { continue };
        if is_leaving(to) {
            return Err(format!("“{name}” would go into a folder that is moved itself. Change one of the rules."));
        }
        let new_name = files::name_of(to);
        if new_name != name {
            names::check(&new_name)?;
        }
        let target = files::folder_of(to);
        let place = places.entry(target.to_path_buf()).or_insert_with(|| {
            let is_below = files::is_within(target, &folder);
            // Those that are still to be made say nothing.
            let there = if is_below { target.ancestors().find(|above| files::is_there(above)).unwrap_or(&folder) } else { target };
            let missing = target.strip_prefix(there).unwrap_or(Path::new(""));
            let problem = check_target(there).and_then(|()| missing.iter().try_for_each(|piece| names::check(&piece.to_string_lossy())));
            Place { problem: problem.err(), target: files::Target::new(there) }
        });
        if let Some(problem) = &place.problem {
            return Err(problem.clone());
        }
        if step.is_folder && place.target.is_in(&step.path) {
            return Err(format!("“{name}” cannot be moved into itself. Change the rule."));
        }
    }
    // On a disk a new name takes no time, and several threads would only be in each other's way. Each one waits for a server.
    let threads = if drives::kind_of(&files::shown(&folder)) == drives::Kind::Disk { 1 } else { 4 };
    Ok(Tidy { folder, steps, verifies, threads, never_renames: false })
}

/// What came of one step.
#[derive(Default)]
struct Outcome {
    log: Log,
    at: Option<PathBuf>,
    binned: Option<Binned>,
    tag: Option<Tagging>,
}

/// Passes on what is done. How much there is to do was told before, for all steps together.
struct Counted<'a>(&'a dyn Host);

impl Progress for Counted<'_> {
    fn goes_on(&self) -> bool {
        self.0.goes_on()
    }
    fn bytes(&self, count: u64) {
        self.0.bytes(count);
    }
    fn starts(&self, path: &Path) {
        self.0.starts(path);
    }
    fn file_done(&self) {
        self.0.file_done();
    }
}

impl Host for Counted<'_> {
    fn adds(&self, _: u64, _: u64) {}
    fn ends_count(&self) {}
    fn waits_for_count(&self) {}
    fn leaves_out(&self, files: u64, bytes: u64) {
        self.0.leaves_out(files, bytes);
    }
    fn takes_back(&self, bytes: u64) {
        self.0.takes_back(bytes);
    }
    fn skips(&self) {
        self.0.skips();
    }
    fn fails(&self, path: &Path, reason: String) {
        self.0.fails(path, reason);
    }
    fn asks(&self, question: Question) -> Choice {
        self.0.asks(question)
    }
    fn is_ended(&self) -> bool {
        self.0.is_ended()
    }
    fn lets_go(&self, folder: &Path) {
        self.0.lets_go(folder);
    }
}

impl Asked {
    /// Looks whether it is still the one that the user saw.
    fn check(&self) -> Result<(), String> {
        let about = Found::at(&self.path).map_err(|error| files::in_words(&error, &self.path))?.about;
        // Nothing is known of what a link leads to, and the link itself is only moved.
        let is_same = match files::kind_of(&about) {
            Kind::Link => true,
            // Windows lists the time of a folder from before something came into it, so that says nothing.
            Kind::Folder => self.is_folder,
            _ => !self.is_folder && about.len() == self.size && folders::milliseconds(about.modified()) == self.modified,
        };
        if is_same {
            Ok(())
        } else {
            Err(format!("“{}” was changed after the preview, so it was left as it is.", files::name_of(&self.path)))
        }
    }
}

impl Tidy {
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Such as `Tidy up “Downloads”`.
    pub fn label(&self) -> String {
        label("Tidy up", &[files::name_of(&self.folder)])
    }

    /// Does it. Gives what to select in the folder, and how to undo it.
    pub fn run(&self, host: &dyn Host, bin: &dyn Bin) -> (Vec<PathBuf>, Step) {
        let (mut quick, mut slow, mut last) = (Vec::new(), Vec::new(), Vec::new());
        let mut same: HashMap<(&Path, &Path), bool> = HashMap::new();
        for step in &self.steps {
            let Deed::Move { to } = &step.deed else {
                host.adds(1, 0);
                last.push(step);
                continue;
            };
            let (from, to) = (files::folder_of(&step.path), files::folder_of(to));
            let is_same_drive = *same.entry((from, to)).or_insert_with(|| {
                let there = to.ancestors().find(|above| files::is_there(above)).unwrap_or(to);
                files::is_same_drive(from, there) != Some(false)
            });
            if is_same_drive && !self.never_renames {
                host.adds(1, 0);
                quick.push(step);
            } else {
                if step.is_folder {
                    files::count(&step.path, host);
                } else {
                    host.adds(1, step.size);
                }
                slow.push(step);
            }
        }
        host.ends_count();

        let (made_folders, problems) = self.make_folders(host);
        let one = |step: &&Asked| self.one(step, &problems, host, bin);
        let mut results: Vec<Outcome> = if quick.len() > 1 && self.threads > 1 {
            within(self.threads, || quick.par_iter().with_max_len(1).map(one).collect())
        } else {
            quick.iter().map(one).collect()
        };
        // Large copies would only slow each other down, and the bin takes one after another.
        results.extend(slow.iter().chain(&last).map(one));

        let (mut log, mut binned, mut tags, mut made) = (Log::default(), Vec::new(), Vec::new(), Vec::new());
        let mut seen = HashSet::new();
        for result in results {
            log.add(result.log);
            binned.extend(result.binned);
            tags.extend(result.tag);
            // The folder itself shows only what is directly in it.
            let piece = result.at.as_ref().and_then(|at| at.strip_prefix(&self.folder).ok()?.iter().next());
            if let Some(path) = piece.map(|piece| self.folder.join(piece)) {
                if seen.insert(files::key(&path)) {
                    made.push(path);
                }
            }
        }
        // Folders whose files were all left where they are go again. The inner ones come last in the list.
        for path in made_folders.into_iter().rev() {
            if Found::at(&path).and_then(|item| files::remove_one(&path, &item.about)).is_err() {
                log.made_folders.push(path);
            }
        }
        let made_by_us = std::mem::take(&mut log.made_folders);
        let mut step = Step::after(log, None, bin);
        step.clear = made_by_us;
        step.tags = tags;
        if bin.can_restore() {
            step.back.extend(binned);
        } else {
            step.kept = binned.into_iter().map(|item| item.path).collect();
        }
        (made, step)
    }

    /// Makes the folders that files go to. Gives those that are new, the outer ones first, and why some could not be made.
    fn make_folders(&self, host: &dyn Host) -> (Vec<PathBuf>, HashMap<PathBuf, String>) {
        let (mut made, mut problems) = (Vec::new(), HashMap::new());
        let mut wanted: Vec<&Path> = self.steps.iter().filter_map(|step| if let Deed::Move { to } = &step.deed { Some(files::folder_of(to)) } else { None }).collect();
        wanted.sort();
        wanted.dedup();
        for folder in wanted {
            if !host.goes_on() {
                break;
            }
            // Elsewhere nothing is made: a drive that is away now would get its folders in a wrong place.
            let is_below = files::is_within(folder, &self.folder);
            let missing: Vec<&Path> = folder.ancestors().take_while(|above| is_below && !files::is_there(above)).collect();
            for path in missing.into_iter().rev() {
                match fs::create_dir(path) {
                    Ok(()) => made.push(path.to_path_buf()),
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                    Err(error) => {
                        problems.insert(folder.to_path_buf(), files::in_words(&error, path));
                        break;
                    }
                }
            }
            if !problems.contains_key(folder) && !folder.is_dir() {
                let name = files::name_of(folder);
                let reason = if files::is_there(folder) { format!("“{name}” is not a folder.") } else { format!("The folder “{name}” is not there any more.") };
                problems.insert(folder.to_path_buf(), reason);
            }
        }
        (made, problems)
    }

    fn one(&self, step: &Asked, problems: &HashMap<PathBuf, String>, host: &dyn Host, bin: &dyn Bin) -> Outcome {
        if !host.goes_on() {
            return Outcome::default();
        }
        host.starts(&step.path);
        let fails = |reason: String| {
            host.leaves_out(1, 0);
            host.fails(&step.path, reason);
            Outcome::default()
        };
        if let Err(reason) = step.check() {
            return fails(reason);
        }
        match &step.deed {
            Deed::Tag { tag } => {
                host.file_done();
                Outcome { tag: Some(Tagging { path: step.path.clone(), tag: tag.clone(), is_on: false }), ..Outcome::default() }
            }
            Deed::Trash => {
                if !bin.is_for(&step.path) {
                    return fails(format!("“{}” is on a drive without a {BIN}, so it was left as it is.", files::name_of(&step.path)));
                }
                host.lets_go(&step.path);
                match bin.put(&step.path) {
                    Ok(binned) => {
                        host.file_done();
                        Outcome { binned: Some(binned), ..Outcome::default() }
                    }
                    Err(reason) => fails(reason),
                }
            }
            Deed::Move { to } => {
                let folder = files::folder_of(to);
                if let Some(reason) = problems.get(folder) {
                    return fails(reason.clone());
                }
                // A folder is not mixed with one that is there. Two files never are.
                let is_only_letters = files::key(&step.path) == files::key(to);
                let to = if step.is_folder && !is_only_letters { names::free(folder, &files::name_of(to), true) } else { Ok(to.clone()) };
                let to = match to {
                    Ok(to) => to,
                    Err(reason) => return fails(reason),
                };
                let counted = Counted(host);
                let mut transfer = Transfer::new(&counted, bin, true, Conflict::Both);
                (transfer.verifies, transfer.never_renames) = (self.verifies, self.never_renames);
                let mut result = Outcome::default();
                for done in transfer.run(vec![(step.path.clone(), to)]) {
                    result.at = result.at.or(done.at);
                    result.log.add(done.log);
                }
                result
            }
        }
    }
}
