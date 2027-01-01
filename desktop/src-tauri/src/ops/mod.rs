//! Everything that changes files: copying, moving, deleting, packing, new names, and the way back from all of it.
//!
//! - `files`, `names`: what the system can do to one file, and how files may be named
//! - `bin`: the Recycle Bin
//! - `transfer`: copying and moving trees
//! - `rename`: new names, all or none
//! - `plan`: what a job is to do, and whether it may
//! - `work`: how far a job is, and what it waits for
//! - `past`: undo and redo

mod bin;
mod files;
mod names;
mod past;
mod plan;
mod rename;
mod transfer;
mod work;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::item::Progress;
use crate::{drives, watch};
use bin::SystemBin;
pub use past::Past;
use past::{Again, History, Step};
use plan::Request;
use transfer::{Conflict, Transfer};
use work::{Choice, Control, Host, Job, JobKind, JobState, Question, Work};

/// Takes a lock also after a panic of another thread: what it guards is good at any time.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs work with so many threads of its own. They wait while a job is paused, which would hold up others in a shared pool.
fn within<T: Send>(threads: usize, work: impl FnOnce() -> T + Send) -> T {
    match rayon::ThreadPoolBuilder::new().num_threads(threads).stack_size(8 << 20).build() {
        Ok(pool) => pool.install(work),
        Err(_) => work(),
    }
}

async fn beside<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "The app did not finish this. Look at the folder and try again.".to_string())?
}

fn in_texts(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|path| files::in_text(path)).collect()
}

/// The jobs that go on, by their number.
#[derive(Default)]
pub struct Jobs {
    last: AtomicU64,
    running: Mutex<HashMap<u64, Arc<Work>>>,
}

impl Jobs {
    fn add(&self, app: &AppHandle, kind: JobKind, place: &Path, tell: impl FnMut(&Job) + Send + 'static) -> (u64, Arc<Work>) {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let app = app.clone();
        let work = Arc::new(Work::new(id, kind, place, tell, move |folder| watch::let_go(&app, folder)));
        held(&self.running).insert(id, work.clone());
        (id, work)
    }

    fn get(&self, id: u64) -> Option<Arc<Work>> {
        held(&self.running).get(&id).cloned()
    }

    fn forget(&self, id: u64) {
        held(&self.running).remove(&id);
    }
}

/// Tells what can be undone now, and what got another name or place.
fn tell_history(app: &AppHandle) {
    let past = app.state::<Past>();
    let moves: Vec<_> = past.take_moves().iter().map(|(from, to)| (files::in_text(from), files::in_text(to))).collect();
    if !moves.is_empty() {
        let _ = app.emit("moved", moves);
    }
    let _ = app.emit("history", past.history());
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Safety {
    has_bin: bool,
    is_network: bool,
}

/// What to ask the user before these are changed.
#[tauri::command]
pub async fn safety(paths: Vec<PathBuf>) -> Result<Safety, String> {
    beside(move || {
        let folders: HashSet<&Path> = paths.iter().map(|path| files::folder_of(path)).collect();
        Ok(Safety {
            has_bin: folders.iter().all(|folder| drives::has_bin(folder)),
            is_network: folders.iter().any(|folder| drives::kind_of(folder) == drives::Kind::Network),
        })
    })
    .await
}

/// Begins some work on a thread of its own. Says at once why it cannot be done.
#[tauri::command]
pub async fn start_job(app: AppHandle, request: Request) -> Result<u64, String> {
    beside(move || {
        let plan = plan::prepare(&request, &SystemBin)?;
        let teller = app.clone();
        let (id, work) = app.state::<Jobs>().add(&app, plan.kind, plan.place(), move |job| {
            let _ = teller.emit("job", job);
        });
        work.tell();
        let (own, handle) = (work.clone(), app.clone());
        let thread = std::thread::Builder::new().name("job".into()).spawn(move || {
            let (made, step) = plan.run(&*own, &SystemBin);
            handle.state::<Past>().add(plan.label(), step);
            tell_history(&handle);
            // Forgotten before the end is told: then nothing can be asked of it any more.
            handle.state::<Jobs>().forget(id);
            own.finish(&made);
        });
        if thread.is_err() {
            app.state::<Jobs>().forget(id);
            work.control(Control::Cancel);
            work.finish(&[]);
            return Err("The computer has too much to do right now. Try again in a moment.".into());
        }
        Ok(id)
    })
    .await
}

/// One that is done already is left as it is.
#[tauri::command]
pub async fn control_job(app: AppHandle, id: u64, what: Control) -> Result<(), String> {
    if let Some(work) = app.state::<Jobs>().get(id) {
        work.control(what);
    }
    Ok(())
}

#[tauri::command]
pub async fn answer_job(app: AppHandle, id: u64, choice: Choice, is_for_all: bool) -> Result<(), String> {
    if let Some(work) = app.state::<Jobs>().get(id) {
        work.answer(choice, is_for_all);
    }
    Ok(())
}

async fn make(app: AppHandle, folder: PathBuf, name: String, what: &'static str, again: fn(PathBuf) -> Again) -> Result<String, String> {
    beside(move || {
        names::check(&name)?;
        let folder = plan::whole(&folder)?;
        plan::check_target(&folder)?;
        let path = folder.join(&name);
        let step = Step::making(again(path.clone()), &Plain::new(&Silent), &SystemBin)?;
        app.state::<Past>().add(plan::label(what, &[name]), step);
        tell_history(&app);
        Ok(files::in_text(&path))
    })
    .await
}

#[tauri::command]
pub async fn new_folder(app: AppHandle, folder: PathBuf, name: String) -> Result<String, String> {
    make(app, folder, name, "New folder", Again::Folder).await
}

#[tauri::command]
pub async fn new_file(app: AppHandle, folder: PathBuf, name: String) -> Result<String, String> {
    make(app, folder, name, "New file", Again::File).await
}

#[derive(Deserialize)]
pub struct NewName {
    path: PathBuf,
    name: String,
}

/// The old path and the new one of each, if they may all be renamed.
fn renames(names: &[NewName]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut guard = files::Guard::new();
    let mut pairs = Vec::with_capacity(names.len());
    for NewName { path, name } in names {
        let from = plan::whole(path)?;
        // One with a bad name from elsewhere can keep it.
        if files::name_of(&from) != *name {
            names::check(name)?;
        }
        plan::check_outside(&from)?;
        guard.check(&from)?;
        let to = files::folder_of(&from).join(name);
        pairs.push((from, to));
    }
    Ok(pairs)
}

fn rename_now(app: &AppHandle, names: &[NewName]) -> Result<Vec<String>, String> {
    let pairs = renames(names)?;
    rename::rename_all(&pairs, &|path| watch::let_go(app, &files::shown(path)))?;
    let paths = pairs.iter().map(|(_, to)| files::in_text(to)).collect();
    let changed: Vec<_> = pairs.into_iter().filter(|(from, to)| from != to).collect();
    if !changed.is_empty() {
        let old: Vec<String> = changed.iter().map(|(from, _)| files::name_of(from)).collect();
        app.state::<Past>().add(plan::label("Rename", &old), Step::of_rename(changed));
        tell_history(app);
    }
    Ok(paths)
}

#[tauri::command]
pub async fn rename(app: AppHandle, path: PathBuf, name: String) -> Result<String, String> {
    beside(move || rename_now(&app, &[NewName { path, name }]).map(|paths| paths.concat())).await
}

#[tauri::command]
pub async fn rename_many(app: AppHandle, names: Vec<NewName>) -> Result<Vec<String>, String> {
    beside(move || rename_now(&app, &names)).await
}

/// A step that takes longer than this is shown as a job.
const LONG: u64 = 700;

async fn turn(app: AppHandle, is_undo: bool) -> Result<Vec<String>, String> {
    beside(move || {
        let past = app.state::<Past>();
        let jobs = app.state::<Jobs>();
        let teller = app.clone();
        let mut is_shown = false;
        let (id, work) = jobs.add(&app, JobKind::Move, &past.place(is_undo), move |job| {
            is_shown |= job.state == JobState::Asking || (job.ms > LONG && matches!(job.state, JobState::Counting | JobState::Running));
            if is_shown {
                let _ = teller.emit("job", job);
            }
        });
        let result = past.turn(is_undo, &*work, &SystemBin);
        jobs.forget(id);
        work.finish(result.as_deref().unwrap_or_default());
        tell_history(&app);
        result.map(|paths| in_texts(&paths))
    })
    .await
}

#[tauri::command]
pub async fn undo(app: AppHandle) -> Result<Vec<String>, String> {
    turn(app, true).await
}

#[tauri::command]
pub async fn redo(app: AppHandle) -> Result<Vec<String>, String> {
    turn(app, false).await
}

#[tauri::command]
pub fn history(app: AppHandle) -> History {
    app.state::<Past>().history()
}

/// Work that nobody waits for.
struct Silent;

impl Progress for Silent {
    fn goes_on(&self) -> bool {
        true
    }
    fn bytes(&self, _: u64) {}
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {}
}

/// Only tells how far it is, and keeps the first problem.
struct Plain<'a> {
    progress: &'a dyn Progress,
    problem: Mutex<Option<String>>,
}

impl<'a> Plain<'a> {
    fn new(progress: &'a dyn Progress) -> Plain<'a> {
        Plain { progress, problem: Mutex::new(None) }
    }
}

impl Progress for Plain<'_> {
    fn goes_on(&self) -> bool {
        self.progress.goes_on()
    }
    fn bytes(&self, count: u64) {
        self.progress.bytes(count);
    }
    fn starts(&self, path: &Path) {
        self.progress.starts(&files::shown(path));
    }
    fn file_done(&self) {
        self.progress.file_done();
    }
}

impl Host for Plain<'_> {
    fn adds(&self, _: u64, _: u64) {}
    fn ends_count(&self) {}
    fn waits_for_count(&self) {}
    fn leaves_out(&self, _: u64, _: u64) {}
    fn takes_back(&self, _: u64) {}
    fn skips(&self) {}
    fn fails(&self, _: &Path, reason: String) {
        held(&self.problem).get_or_insert(reason);
    }
    fn asks(&self, _: Question) -> Choice {
        Choice::Both
    }
    fn is_ended(&self) -> bool {
        !self.progress.goes_on()
    }
    fn lets_go(&self, _: &Path) {}
}

/// Copies into a folder without any questions, and without a way back: for the speed test.
pub fn copy_all(sources: &[PathBuf], target: &Path, progress: &dyn Progress) -> Result<(), String> {
    let host = Plain::new(progress);
    let target = plan::whole(target)?;
    let mut pairs = Vec::with_capacity(sources.len());
    for source in sources {
        let source = plan::whole(source)?;
        let to = target.join(files::name_of(&source));
        pairs.push((source, to));
    }
    Transfer::new(&host, &SystemBin, false, Conflict::Both).run(pairs);
    let problem = held(&host.problem).take();
    problem.map_or(Ok(()), Err)
}

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
