//! The Recycle Bin, and the Trash of macOS.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{files, held};

/// Something that was put into the bin, with what is needed to find it there again.
#[derive(Debug, Clone, PartialEq)]
pub struct Binned {
    /// Where it was.
    pub path: PathBuf,
    /// The seconds since 1970 between which it was put there.
    pub since: i64,
    pub until: i64,
}

/// Where deleted files go. Tests have one of their own.
pub trait Bin: Sync {
    /// Whether there is one for what is at this path.
    fn is_for(&self, path: &Path) -> bool;
    /// Whether `restore` can bring something back.
    fn can_restore(&self) -> bool;
    /// Puts a file or folder there. It never removes anything for good.
    fn put(&self, path: &Path) -> Result<Binned, String>;
    /// Brings things back to where they were, if nothing is there now. Gives their paths, or what is wrong.
    fn restore(&self, items: &[Binned]) -> Vec<Result<PathBuf, String>>;
}

pub struct SystemBin;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

/// Does all that has to do with the bin on one thread, one after another. Windows wants a thread to be set up for it,
/// which takes a moment and would meet what others need on theirs.
fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    type Work = Box<dyn FnOnce() + Send>;
    static WORKER: Mutex<Option<mpsc::Sender<Work>>> = Mutex::new(None);
    let (tell, told) = mpsc::channel();
    let work: Work = Box::new(move || {
        let _ = tell.send(work());
    });
    {
        let mut worker = held(&WORKER);
        if worker.is_none() {
            let (give, given) = mpsc::channel::<Work>();
            std::thread::Builder::new().name("bin".into()).spawn(move || given.into_iter().for_each(|work| work())).ok()?;
            *worker = Some(give);
        }
        worker.as_ref()?.send(work).ok()?;
    }
    told.recv().ok()
}

fn in_words(error: trash::Error, path: &Path) -> String {
    let name = files::name_of(path);
    let reason = match error {
        trash::Error::Os { description, .. } | trash::Error::Unknown { description } => description,
        trash::Error::TargetedRoot => "it is a whole drive".into(),
        _ => "it cannot be reached".into(),
    };
    format!("“{name}” could not be put into the {BIN}: {reason}")
}

pub const BIN: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };

#[cfg(target_os = "macos")]
fn delete(path: &Path) -> Result<(), trash::Error> {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut context = trash::TrashContext::new();
    // The other way asks the Finder, for which the user would have to give a permission.
    context.set_delete_method(DeleteMethod::NsFileManager);
    context.delete(path)
}

#[cfg(not(target_os = "macos"))]
fn delete(path: &Path) -> Result<(), trash::Error> {
    trash::delete(path)
}

impl Bin for SystemBin {
    fn is_for(&self, path: &Path) -> bool {
        crate::drives::has_bin(&files::shown(path))
    }

    fn can_restore(&self) -> bool {
        cfg!(windows)
    }

    fn put(&self, path: &Path) -> Result<Binned, String> {
        let name = files::name_of(path);
        // Asked again right before: nothing may be lost because a caller forgot to.
        if !self.is_for(path) {
            return Err(format!("“{name}” is on a drive without a {BIN}."));
        }
        let Some(file_name) = path.file_name() else { return Err(format!("“{name}” is a whole drive.")) };
        // The bin knows it by the real path of its folder.
        let folder = fs::canonicalize(files::folder_of(path)).map_err(|error| files::in_words(&error, path))?;
        let since = now();
        let given = path.to_path_buf();
        match apart(move || delete(&given).map_err(|error| in_words(error, &given))) {
            Some(result) => result?,
            None => return Err(format!("The {BIN} could not be reached.")),
        }
        if files::is_there(path) {
            return Err(format!("“{name}” could not be put into the {BIN}."));
        }
        Ok(Binned { path: folder.join(file_name), since, until: now() })
    }

    fn restore(&self, items: &[Binned]) -> Vec<Result<PathBuf, String>> {
        if items.is_empty() {
            return Vec::new();
        }
        let wanted = items.to_vec();
        apart(move || restore(&wanted)).unwrap_or_else(|| items.iter().map(|_| Err(format!("The {BIN} could not be reached."))).collect())
    }
}

#[cfg(windows)]
fn restore(items: &[Binned]) -> Vec<Result<PathBuf, String>> {
    let mut there = match trash::os_limited::list() {
        Ok(there) => there,
        Err(_) => return items.iter().map(|_| Err(format!("The {BIN} could not be read."))).collect(),
    };
    let mut bring = |item: &Binned| -> Result<PathBuf, String> {
        let name = files::name_of(&item.path);
        let key = files::key(&item.path);
        // The clock of the bin and ours may differ a little.
        let times = item.since - 2..=item.until + 2;
        let fitting = there.iter().enumerate().filter(|(_, entry)| times.contains(&entry.time_deleted) && files::key(&entry.original_path()) == key);
        let Some(at) = fitting.max_by_key(|(_, entry)| entry.time_deleted).map(|(at, _)| at) else {
            return Err(format!("“{name}” is not in the {BIN} any more."));
        };
        // Windows would ask whether to replace it.
        if files::is_there(&item.path) {
            return Err(format!("“{name}” cannot come back: there is something with this name again."));
        }
        let folder = files::folder_of(&item.path);
        fs::create_dir_all(folder).map_err(|error| files::in_words(&error, folder))?;
        trash::os_limited::restore_all([there.swap_remove(at)]).map_err(|_| format!("“{name}” could not be taken out of the {BIN}."))?;
        if files::is_there(&item.path) {
            Ok(item.path.clone())
        } else {
            Err(format!("“{name}” could not be taken out of the {BIN}."))
        }
    };
    items.iter().map(&mut bring).collect()
}

#[cfg(not(windows))]
fn restore(items: &[Binned]) -> Vec<Result<PathBuf, String>> {
    items.iter().map(|item| Err(format!("“{}” is in the {BIN}. Take it out there.", files::name_of(&item.path)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Puts a file into the real bin and takes it out again, so it only runs when it is asked for.
    #[test]
    #[ignore]
    fn puts_into_the_real_bin_and_back() {
        let folder = tempfile::tempdir().unwrap();
        let path = files::exact(&folder.path().join("UniView test.txt"));
        fs::write(&path, "x").unwrap();
        let binned = SystemBin.put(&path).unwrap();
        assert!(!files::is_there(&path));
        if SystemBin.can_restore() {
            assert!(SystemBin.restore(&[binned])[0].is_ok());
            assert_eq!(fs::read_to_string(&path).unwrap(), "x");
        }
    }

    #[test]
    fn works_apart_one_after_another() {
        assert_eq!(apart(|| 1), Some(1));
        let first = apart(|| std::thread::current().id());
        assert_eq!(first, apart(|| std::thread::current().id()));
        assert_ne!(first, Some(std::thread::current().id()));
    }
}
