//! Hears from the system which files come and go on whole disks.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use notify::event::ModifyKind;
use notify::{Config, Event, EventKind, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};

/// What happens together is looked at together.
const GATHER: Duration = Duration::from_millis(500);
/// With more changes than these at once, it is quicker to compare the disks.
const MANY: usize = 20_000;

/// What was heard since it was last asked.
#[derive(Debug, Default)]
pub struct Heard {
    /// Here something came, went or got another name. What is there now has to be looked up.
    pub paths: HashSet<PathBuf>,
    /// Some changes were missed.
    pub is_lost: bool,
    /// The system tells no more.
    pub is_deaf: bool,
    /// The user wants all of it read again.
    pub is_again: bool,
    /// Whoever waits for news has to look up: it was turned off, perhaps.
    pub is_called: bool,
}

impl Heard {
    fn is_empty(&self) -> bool {
        self.paths.is_empty() && !self.is_lost && !self.is_deaf && !self.is_again && !self.is_called
    }
}

#[derive(Default)]
pub struct News {
    heard: Mutex<Heard>,
    /// What was given to the one who looks it up, until that is done.
    at_work: Mutex<Vec<PathBuf>>,
    bell: Condvar,
}

impl News {
    pub fn tell(&self, change: impl FnOnce(&mut Heard)) {
        let mut heard = self.heard.lock().unwrap();
        change(&mut heard);
        if heard.paths.len() > MANY {
            heard.paths = HashSet::new();
            heard.is_lost = true;
        }
        drop(heard);
        self.bell.notify_all();
    }

    /// Waits for news, but not longer than this, and then a moment for what comes with them.
    pub fn wait(&self, longest: Duration) -> Heard {
        let heard = self.heard.lock().unwrap();
        let mut heard = self.bell.wait_timeout_while(heard, longest, |heard| heard.is_empty()).unwrap().0;
        if !heard.is_empty() {
            heard = self.bell.wait_timeout_while(heard, GATHER, |heard| !heard.is_called).unwrap().0;
        }
        *self.at_work.lock().unwrap() = heard.paths.iter().cloned().collect();
        std::mem::take(&mut *heard)
    }

    /// All that `wait` gave last is in the table now.
    pub fn done(&self) {
        self.at_work.lock().unwrap().clear();
    }

    /// Where something changed that the table does not have yet. None when it is not known where.
    pub fn pending(&self) -> Option<Vec<PathBuf>> {
        let heard = self.heard.lock().unwrap();
        if heard.is_lost || heard.is_deaf || heard.is_again {
            return None;
        }
        let at_work = self.at_work.lock().unwrap();
        Some(heard.paths.iter().chain(at_work.iter()).cloned().collect())
    }

    /// Lets this time pass, unless it is called. All that is heard stays for `wait`.
    pub fn pause(&self, time: Duration) {
        let heard = self.heard.lock().unwrap();
        drop(self.bell.wait_timeout_while(heard, time, |heard| !heard.is_called).unwrap());
    }

    fn hear(&self, event: notify::Result<Event>) {
        match event {
            Err(_) => self.tell(|heard| heard.is_deaf = true),
            Ok(event) if event.need_rescan() => self.tell(|heard| heard.is_lost = true),
            Ok(event) if is_of_names(&event.kind) => self.tell(|heard| heard.paths.extend(event.paths)),
            Ok(_) => {}
        }
    }
}

/// Most news are of what is written into files, which changes no name.
fn is_of_names(kind: &EventKind) -> bool {
    matches!(kind, EventKind::Any | EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)))
}

/// Listens to these disks until the result is dropped. The second value says whether it hears all of them.
pub fn listen(roots: &[PathBuf], news: &Arc<News>) -> (Option<RecommendedWatcher>, bool) {
    let own = news.clone();
    let kinds = EventKindMask::CREATE | EventKindMask::REMOVE | EventKindMask::MODIFY_NAME;
    let watcher = RecommendedWatcher::new(move |event: notify::Result<Event>| own.hear(event), Config::default().with_event_kinds(kinds));
    let Ok(mut watcher) = watcher else { return (None, false) };
    let heard = roots.iter().filter(|root| watcher.watch(root, RecursiveMode::Recursive).is_ok()).count();
    (Some(watcher), heard == roots.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_what_was_heard_once() {
        let news = News::default();
        assert!(news.wait(Duration::ZERO).is_empty());
        news.tell(|heard| heard.paths.extend(["a", "b", "a"].map(PathBuf::from)));
        news.tell(|heard| heard.is_called = true);
        let heard = news.wait(Duration::from_secs(10));
        assert!(heard.paths.len() == 2 && heard.is_called && !heard.is_lost);
        // Until it is looked up, others know of it.
        assert_eq!(news.pending().unwrap().len(), 2);
        news.done();
        assert!(news.pending().unwrap().is_empty());
        assert!(news.wait(Duration::ZERO).is_empty());
    }

    #[test]
    fn too_many_changes_count_as_lost() {
        let news = News::default();
        news.tell(|heard| heard.paths.extend((0..=MANY).map(|i| PathBuf::from(i.to_string()))));
        assert!(news.pending().is_none());
        let heard = news.wait(Duration::ZERO);
        assert!(heard.paths.is_empty() && heard.is_lost);
    }

    #[test]
    fn hears_only_of_names() {
        use notify::event::{CreateKind, DataChange, RenameMode};
        assert!(is_of_names(&EventKind::Create(CreateKind::Any)) && is_of_names(&EventKind::Modify(ModifyKind::Name(RenameMode::To))));
        assert!(!is_of_names(&EventKind::Modify(ModifyKind::Any)) && !is_of_names(&EventKind::Modify(ModifyKind::Data(DataChange::Any))));
    }
}
