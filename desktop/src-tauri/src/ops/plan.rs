//! What a job is to do: whether that may be done at all, and how.

use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::Deserialize;

use super::bin::{Bin, BIN};
use super::files::{self, Found, Guard, Part};
use super::past::{Again, Step};
use super::transfer::{self, Conflict, Log, Transfer};
use super::work::{Host, JobKind};
use super::{names, within};
use crate::{archive, drives};

/// As the page asks for it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub kind: JobKind,
    pub sources: Vec<PathBuf>,
    pub target: Option<PathBuf>,
    pub conflict: Conflict,
    pub verify: bool,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub kind: JobKind,
    pub sources: Vec<PathBuf>,
    /// What comes out of archives: each with the paths inside of it, or with none for all of it.
    pub archives: Vec<(PathBuf, Vec<String>)>,
    /// A folder, or the archive to make. Empty if nothing goes anywhere.
    pub target: PathBuf,
    pub conflict: Conflict,
    pub verifies: bool,
    pub threads: usize,
    pub never_renames: bool,
}

/// The path in our form, if it is a whole one.
pub fn whole(path: &Path) -> Result<PathBuf, String> {
    crate::remote::refuse(path)?;
    if !path.is_absolute() {
        return Err(format!("“{}” is not a whole path, from the drive on.", path.display()));
    }
    Ok(files::exact(path))
}

/// Whether the path is inside of an archive. The archive itself is a file like others.
fn is_in_archive(path: &Path) -> bool {
    archive::split(&files::shown(path)).is_some_and(|(_, inside)| !inside.is_empty())
}

/// For what changes files where they are.
pub fn check_outside(path: &Path) -> Result<(), String> {
    if is_in_archive(path) {
        return Err(format!("“{}” is inside of an archive, where nothing can be changed. Extract it first.", files::name_of(path)));
    }
    Ok(())
}

/// A folder to put something into.
pub fn check_target(target: &Path) -> Result<(), String> {
    if archive::split(&files::shown(target)).is_some() {
        return Err("Nothing can be put into an archive. Choose a folder.".into());
    }
    match std::fs::metadata(target) {
        Ok(about) if about.is_dir() => Ok(()),
        Ok(_) => Err(format!("“{}” is not a folder.", files::name_of(target))),
        Err(error) => Err(files::in_words(&error, target)),
    }
}

/// Each folder that these are in, once.
fn folders_of(paths: &[PathBuf]) -> Vec<&Path> {
    let mut folders: Vec<&Path> = paths.iter().map(|path| files::folder_of(path)).collect();
    folders.sort();
    folders.dedup();
    folders
}

/// Looks whether the work may be done, and says why not. Nothing is changed before all of it is good.
pub fn prepare(request: &Request, bin: &dyn Bin) -> Result<Plan, String> {
    if request.sources.is_empty() || request.kind == JobKind::Tidy {
        return Err("Nothing is selected.".into());
    }
    let mut sources = request.sources.iter().map(|path| whole(path)).collect::<Result<Vec<_>, _>>()?;
    let mut archives: Vec<(PathBuf, Vec<String>)> = Vec::new();
    let target = match request.kind {
        JobKind::Trash | JobKind::Delete | JobKind::Tidy => PathBuf::new(),
        _ => whole(request.target.as_deref().ok_or("Choose where to put it.")?)?,
    };
    match request.kind {
        JobKind::Copy | JobKind::Move | JobKind::Extract => check_target(&target)?,
        JobKind::Pack => {
            check_target(files::folder_of(&target))?;
            names::check(&files::name_of(&target))?;
        }
        JobKind::Trash | JobKind::Delete | JobKind::Tidy => {}
    }
    match request.kind {
        JobKind::Copy | JobKind::Extract => {
            let mut outside = Vec::new();
            for source in sources {
                match archive::split(&files::shown(&source)) {
                    Some((path, inside)) if !inside.is_empty() => {
                        match archives.iter().position(|(known, wanted)| *known == path && !wanted.is_empty()) {
                            Some(at) => archives[at].1.push(inside),
                            None => archives.push((path, vec![inside])),
                        }
                    }
                    Some((path, _)) if request.kind == JobKind::Extract => archives.push((path, Vec::new())),
                    None if request.kind == JobKind::Extract => return Err(format!("“{}” is not an archive that UniView can extract.", files::name_of(&source))),
                    _ => outside.push(source),
                }
            }
            sources = outside;
        }
        JobKind::Move | JobKind::Trash | JobKind::Delete => {
            let mut guard = Guard::new();
            for source in &sources {
                check_outside(source)?;
                guard.check(source)?;
            }
            sources = files::outermost(sources);
        }
        JobKind::Pack => sources.iter().try_for_each(|source| check_outside(source))?,
        JobKind::Tidy => {}
    }
    if matches!(request.kind, JobKind::Copy | JobKind::Move) {
        let into = files::Target::new(&target);
        for source in &sources {
            let is_folder = Found::at(source).is_ok_and(|item| files::kind_of(&item.about) == files::Kind::Folder);
            if is_folder && into.is_in(source) {
                let what = if request.kind == JobKind::Copy { "copied" } else { "moved" };
                return Err(format!("“{}” cannot be {what} into itself. Choose another folder.", files::name_of(source)));
            }
        }
    }
    if request.kind == JobKind::Trash {
        // Windows would delete them for good.
        if let Some(folder) = folders_of(&sources).into_iter().find(|folder| !bin.is_for(folder)) {
            let name = sources.iter().find(|source| files::folder_of(source) == folder).map(|source| files::name_of(source)).unwrap_or_default();
            return Err(format!("“{name}” is on a drive without a {BIN}. It can only be deleted for good."));
        }
    }
    // Several at once are quick on a disk, and too much for a server.
    let is_disk = |path: &Path| path.as_os_str().is_empty() || drives::kind_of(&files::shown(path)) == drives::Kind::Disk;
    let is_local = is_disk(&target) && folders_of(&sources).into_iter().all(is_disk);
    Ok(Plan {
        kind: request.kind,
        sources,
        archives,
        target,
        conflict: request.conflict,
        verifies: request.verify,
        threads: if is_local { 8 } else { 4 },
        never_renames: false,
    })
}

impl Plan {
    /// The folder that files go to, or come from.
    pub fn place(&self) -> &Path {
        match self.kind {
            JobKind::Trash | JobKind::Delete => self.sources.first().map_or(Path::new(""), |source| files::folder_of(source)),
            JobKind::Pack => files::folder_of(&self.target),
            _ => &self.target,
        }
    }

    /// Such as `Move 3 items`.
    pub fn label(&self) -> String {
        let what = match self.kind {
            JobKind::Copy => "Copy",
            JobKind::Move => "Move",
            JobKind::Trash | JobKind::Delete => "Delete",
            JobKind::Extract => "Extract",
            JobKind::Pack => "Pack",
            JobKind::Tidy => "Tidy up",
        };
        let inside = self.archives.iter().flat_map(|(path, wanted)| {
            let all = wanted.is_empty().then(|| files::name_of(path));
            all.into_iter().chain(wanted.iter().map(|inside| inside.rsplit('/').next().unwrap_or(inside).to_string()))
        });
        label(what, &self.sources.iter().map(|source| files::name_of(source)).chain(inside).collect::<Vec<_>>())
    }

    /// Does it. Gives what to select, and how to undo it.
    pub fn run(&self, host: &dyn Host, bin: &dyn Bin) -> (Vec<PathBuf>, Step) {
        match self.kind {
            JobKind::Copy | JobKind::Move | JobKind::Extract => self.bring(host, bin),
            JobKind::Pack => self.pack(host, bin),
            JobKind::Trash => (Vec::new(), self.trash(host, bin)),
            JobKind::Delete => {
                self.delete(host);
                (Vec::new(), Step::default())
            }
            // Made from steps, and not from one plan: see `tidy`.
            JobKind::Tidy => (Vec::new(), Step::default()),
        }
    }

    fn bring(&self, host: &dyn Host, bin: &dyn Bin) -> (Vec<PathBuf>, Step) {
        let is_move = self.kind == JobKind::Move;
        let mut made = Vec::new();
        let mut log = Log::default();
        for (path, wanted) in &self.archives {
            // What is wrong with an archive is told when it is its turn.
            if let Ok((files, bytes)) = archive::count(path, wanted) {
                host.adds(files, bytes);
            }
        }
        if self.sources.is_empty() {
            host.ends_count();
        } else {
            let mut transfer = Transfer::new(host, bin, is_move, self.conflict);
            (transfer.verifies, transfer.threads, transfer.never_renames) = (self.verifies, self.threads, self.never_renames);
            let to = |source: &PathBuf| self.target.join(source.file_name().map_or_else(|| root_name(source).into(), |name| name.to_os_string()));
            let pairs = self.sources.iter().map(|source| (source.clone(), to(source))).collect();
            for done in transfer.run(pairs) {
                made.extend(done.at);
                log.add(done.log);
            }
        }
        for (path, wanted) in &self.archives {
            if !host.goes_on() {
                break;
            }
            self.extract(path, wanted, host, bin, &mut made, &mut log);
        }
        let again = (!is_move).then(|| Again::Job(self.clone()));
        (made, Step::after(log, again, bin))
    }

    /// Unpacks into a temporary folder first, so that nothing half has a real name.
    fn extract(&self, path: &Path, wanted: &[String], host: &dyn Host, bin: &dyn Bin, made: &mut Vec<PathBuf>, log: &mut Log) {
        let name = files::name_of(path);
        let mut part = match Part::folder(&self.target, &name) {
            Ok(part) => part,
            Err(error) => return host.fails(path, files::in_words(&error, &self.target)),
        };
        host.starts(path);
        if let Err(reason) = archive::extract(path, wanted, &files::shown(&part.path), host) {
            return host.fails(path, reason);
        }
        if host.is_ended() {
            return;
        }
        if !wanted.is_empty() {
            let children = match files::read(&part.path) {
                Ok((children, None)) => children,
                Ok((_, Some(error))) | Err(error) => return host.fails(path, files::in_words(&error, path)),
            };
            let mut transfer = Transfer::new(host, bin, true, self.conflict);
            transfer.threads = self.threads;
            transfer.unpacked = Some((part.path.clone(), path.to_path_buf()));
            let to = |child: &Found| self.target.join(child.path.file_name().unwrap_or_default());
            for done in transfer.run(children.iter().map(|child| (child.path.clone(), to(child))).collect()) {
                made.extend(done.at);
                log.add(done.log);
            }
            return;
        }
        // All of it goes into a folder with the name of the archive.
        let stem = match archive::paths::stem(&name).trim_end_matches(['.', ' ']) {
            "" => "Archive",
            stem => stem,
        };
        match settle(&part.path, &self.target, stem, true) {
            Ok(folder) => {
                part.is_settled = true;
                made.push(folder.clone());
                log.made.push(folder);
            }
            Err(reason) => host.fails(path, reason),
        }
    }

    fn pack(&self, host: &dyn Host, bin: &dyn Bin) -> (Vec<PathBuf>, Step) {
        for source in &self.sources {
            match Found::at(source) {
                Ok(item) if files::kind_of(&item.about) == files::Kind::Folder => files::count(source, host),
                Ok(item) => host.adds(1, files::size_of(&item.about)),
                // The packing itself tells what is wrong.
                Err(_) => {}
            }
        }
        host.ends_count();
        let name = files::name_of(&self.target);
        let mut part = Part::new(files::part_path(files::folder_of(&self.target), &name));
        let sources: Vec<PathBuf> = self.sources.iter().map(|source| files::shown(source)).collect();
        let result = archive::pack_as(&name, &sources, &files::shown(&part.path), host).and_then(|()| {
            if host.is_ended() {
                return Ok(None);
            }
            settle(&part.path, files::folder_of(&self.target), &name, false).map(Some)
        });
        match result {
            Ok(None) => (Vec::new(), Step::default()),
            Ok(Some(path)) => {
                part.is_settled = true;
                let log = Log { made: vec![path.clone()], ..Log::default() };
                (vec![path], Step::after(log, Some(Again::Job(self.clone())), bin))
            }
            Err(reason) => {
                host.fails(&self.target, reason);
                (Vec::new(), Step::default())
            }
        }
    }

    fn trash(&self, host: &dyn Host, bin: &dyn Bin) -> Step {
        host.adds(self.sources.len() as u64, 0);
        host.ends_count();
        let mut step = Step::default();
        for source in &self.sources {
            if !host.goes_on() {
                break;
            }
            host.starts(source);
            host.lets_go(source);
            match bin.put(source) {
                Ok(binned) => {
                    step.back.push(binned);
                    host.file_done();
                }
                Err(reason) => {
                    host.leaves_out(1, 0);
                    host.fails(source, reason);
                }
            }
        }
        if bin.can_restore() {
            step
        } else {
            Step::default()
        }
    }

    fn delete(&self, host: &dyn Host) {
        let mut items = Vec::new();
        for source in &self.sources {
            match Found::at(source) {
                Ok(item) => items.push(item),
                Err(error) => host.fails(source, files::in_words(&error, source)),
            }
        }
        // Counted before: what is gone cannot be counted any more.
        for item in &items {
            if files::kind_of(&item.about) == files::Kind::Folder {
                files::count(&item.path, host);
            } else {
                host.adds(1, files::size_of(&item.about));
            }
        }
        host.ends_count();
        within(self.threads, || {
            items.par_iter().with_max_len(1).for_each(|item| {
                transfer::delete(host, item);
            });
        });
    }
}

/// Gives something of our own its real name, or one beside it when that is taken.
fn settle(part: &Path, folder: &Path, name: &str, is_folder: bool) -> Result<PathBuf, String> {
    for _ in 0..20 {
        let path = names::free(folder, name, is_folder)?;
        match files::rename_patiently(part, &path) {
            Ok(()) => return Ok(path),
            // Another program was quicker.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(files::in_words(&error, &path)),
        }
    }
    Err(format!("There is always something in the way of “{name}”. Try again."))
}

/// The name of a folder with a copy of a whole drive.
fn root_name(drive: &Path) -> String {
    let letters: String = files::in_text(drive).chars().filter(|letter| letter.is_alphanumeric()).collect();
    if letters.is_empty() {
        "Drive".into()
    } else {
        format!("Drive {letters}")
    }
}

/// Such as `Rename “a.stp”` or `Move 3 items`.
pub fn label(what: &str, names: &[String]) -> String {
    match names {
        [name] => format!("{what} “{name}”"),
        _ => format!("{what} {} items", names.len()),
    }
}
