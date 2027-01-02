//! Tells the page when something in the folder of a pane changes.
//! A folder that cannot be watched is silently not watched: the page can still read it again.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{archive, drives, remote};

/// Changes often come together, and are told together.
const GATHER: Duration = Duration::from_millis(250);
/// While files keep changing, the page reads the folder no more often than this.
const REST: Duration = Duration::from_secs(1);
/// How often to look at a folder on a network drive, which does not tell its changes reliably.
const LOOK: Duration = Duration::from_secs(5);
/// How long a folder is let go for, so that one above it can be renamed.
const LET_GO: Duration = Duration::from_secs(2);

/// The folders that are watched, by the pane that shows them.
#[derive(Default)]
pub struct Watches(Mutex<HashMap<String, Watch>>);

#[derive(Clone, Serialize)]
struct Changed {
    pane: String,
}

/// Watches the folder of a pane in place of the one before. Not async, so that two of these keep their order;
/// all that may take a moment is done on the thread of the watch.
#[tauri::command]
pub fn watch(app: AppHandle, pane: String, path: Option<PathBuf>) {
    let watches = app.state::<Watches>();
    let mut all = watches.0.lock().unwrap();
    all.remove(&pane);
    let Some(path) = path else { return };
    let (teller, changed) = (app.clone(), Changed { pane: pane.clone() });
    let tell = move || {
        let _ = teller.emit("changed", changed.clone());
    };
    all.insert(pane, Watch::start(path, tell));
}

/// Windows does not rename or move a folder while one below it is watched. Call this right before:
/// it returns when `path` and all below it are let go, and they are watched again by themselves after a moment.
pub fn let_go(app: &AppHandle, path: &Path) {
    if let Some(watches) = app.try_state::<Watches>() {
        watches.let_go(path);
    }
}

impl Watches {
    fn let_go(&self, path: &Path) {
        let (done, all_done) = mpsc::channel();
        for watch in self.0.lock().unwrap().values().filter(|watch| is_in(&watch.path, path)) {
            let _ = watch.news.send(News::LetGo(done.clone()));
        }
        drop(done);
        // Nothing is ever sent: it ends when each watch has dropped its end, or is too slow.
        let _ = all_done.recv_timeout(Duration::from_millis(500));
    }
}

/// Whether a folder is another one or below it, where Windows has no regard to large letters.
fn is_in(folder: &Path, above: &Path) -> bool {
    let small = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    folder.starts_with(above) || (cfg!(windows) && small(folder).starts_with(small(above)))
}

enum News {
    Changed,
    LetGo(Sender<()>),
    End,
}

/// One watched folder, with a thread of its own that ends with this.
struct Watch {
    path: PathBuf,
    news: Sender<News>,
}

impl Watch {
    fn start(path: PathBuf, tell: impl Fn() + Send + 'static) -> Self {
        let (news, heard) = mpsc::channel();
        let (own, sender) = (path.clone(), news.clone());
        std::thread::spawn(move || {
            // An archive does not change while it is looked at, and servers and phones do not tell.
            if remote::is_remote(&own) || archive::split(&own).is_some() {
                return;
            }
            // A watched folder on a USB stick would keep Windows from letting go of the stick.
            if drives::kind_of(&own) != drives::Kind::Disk {
                look_at_times(&own, &heard, LOOK, tell);
            } else {
                listen(&own, &sender, &heard, tell);
            }
        });
        Self { path, news }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.news.send(News::End);
    }
}

fn watcher(path: &Path, news: &Sender<News>) -> Option<RecommendedWatcher> {
    let news = news.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // That a file was opened or read changes nothing. An error can mean that changes were missed.
        if !event.is_ok_and(|event| matches!(event.kind, EventKind::Access(_))) {
            let _ = news.send(News::Changed);
        }
    })
    .ok()?;
    watcher.watch(path, RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

/// When to tell a change that is heard now.
fn due_at(now: Instant, last: Option<Instant>) -> Instant {
    let soon = now + GATHER;
    last.map_or(soon, |last| soon.max(last + REST))
}

fn listen(path: &Path, news: &Sender<News>, heard: &Receiver<News>, tell: impl Fn()) {
    let Some(first) = watcher(path, news) else { return };
    let mut watching = Some(first);
    let mut last: Option<Instant> = None;
    let mut due: Option<Instant> = None;
    let mut again: Option<Instant> = None;
    loop {
        let now = Instant::now();
        if again.is_some_and(|again| again <= now) {
            again = None;
            watching = watcher(path, news);
            // Nobody listened in the meantime.
            due = due.or(Some(now));
        }
        if due.is_some_and(|due| due <= now) {
            due = None;
            last = Some(now);
            tell();
        }
        let next = [due, again].into_iter().flatten().min();
        let message = match next {
            Some(next) => heard.recv_timeout(next.saturating_duration_since(now)),
            None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match message {
            Ok(News::Changed) => due = due.or_else(|| Some(due_at(Instant::now(), last))),
            Ok(News::LetGo(done)) => {
                // Ended by its path and not just dropped: only this waits until the folder is closed.
                if let Some(mut watcher) = watching.take() {
                    let _ = watcher.unwatch(path);
                }
                again = Some(Instant::now() + LET_GO);
                drop(done);
            }
            Ok(News::End) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Asks a folder now and then only for its own time, which changes with each file that comes, goes or gets another name.
fn look_at_times(path: &Path, heard: &Receiver<News>, every: Duration, tell: impl Fn()) {
    let time = || fs::metadata(path).and_then(|about| about.modified()).ok();
    let mut before = time();
    loop {
        match heard.recv_timeout(every) {
            Err(RecvTimeoutError::Timeout) => {
                let now = time();
                if now != before {
                    before = now;
                    tell();
                }
            }
            Ok(News::End) | Err(RecvTimeoutError::Disconnected) => return,
            // Nothing is held open here.
            Ok(News::Changed | News::LetGo(_)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(10);

    #[test]
    fn tells_a_change_soon_and_many_not_too_often() {
        let now = Instant::now();
        assert_eq!(due_at(now, None), now + GATHER);
        assert_eq!(due_at(now + REST * 5, Some(now)), now + REST * 5 + GATHER);
        assert_eq!(due_at(now, Some(now)), now + REST);
    }

    #[test]
    fn knows_what_is_below_a_folder() {
        let above = Path::new("a").join("b");
        assert!(is_in(&above.join("c"), &above) && is_in(&above, &above));
        assert!(!is_in(Path::new("a"), &above) && !is_in(&Path::new("a").join("bc"), &above));
    }

    #[test]
    fn tells_when_a_file_comes() {
        let folder = tempfile::tempdir().unwrap();
        // On macOS the temporary folder is behind a link.
        let path = folder.path().canonicalize().unwrap();
        let (send, told) = mpsc::channel();
        let watch = Watch::start(path.clone(), move || {
            let _ = send.send(());
        });
        // The thread needs a moment to begin: write until it hears.
        let started = Instant::now();
        let mut count = 0;
        while told.recv_timeout(Duration::from_millis(400)).is_err() {
            assert!(started.elapsed() < LONG, "no change was told");
            count += 1;
            fs::write(path.join(format!("{count}.txt")), "x").unwrap();
        }
        drop(watch);
        // The thread ends, and with it the sender.
        while told.recv_timeout(LONG).is_ok() {}
        assert_eq!(told.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }

    #[test]
    fn lets_go_of_a_folder_whose_parent_is_renamed() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("a").join("b")).unwrap();
        let watches = Watches::default();
        watches.0.lock().unwrap().insert("left".into(), Watch::start(root.join("a").join("b"), || {}));
        std::thread::sleep(Duration::from_millis(300));
        watches.let_go(&root.join("a"));
        fs::rename(root.join("a"), root.join("c")).unwrap();
        assert!(root.join("c").join("b").is_dir());
    }

    #[test]
    fn looks_at_the_time_of_a_folder_on_a_network_drive() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_path_buf();
        let (news, heard) = mpsc::channel();
        let (send, told) = mpsc::channel();
        let own = path.clone();
        let thread = std::thread::spawn(move || {
            look_at_times(&own, &heard, Duration::from_millis(50), || {
                let _ = send.send(());
            });
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(told.try_recv().is_err());
        fs::write(path.join("a.txt"), "x").unwrap();
        assert!(told.recv_timeout(LONG).is_ok());
        news.send(News::End).unwrap();
        thread.join().unwrap();
    }
}
