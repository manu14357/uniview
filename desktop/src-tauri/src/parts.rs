//! Finds the parts of an assembly on this computer. An assembly stores the
//! full paths of the computer that saved it (`W:\Projects\job\bolt.ipt`). When
//! its project was copied or archived since, those paths are gone, but the
//! parts are still next to the assembly, often under another root.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use crate::folders::{self, Entry};

/// How far up from the folder of the assembly, and how many of the stored folders down.
const UP: usize = 3;
const DOWN: usize = 4;
/// What is in a folder is looked at again after this time.
const FRESH: Duration = Duration::from_secs(60);
/// A drive or server that takes longer is not there.
const PATIENCE: Duration = Duration::from_secs(4);
/// The last search goes through the folders below the assembly, but not through a whole drive.
const MOST_FOLDERS: usize = 400;

/// The files in a folder, by their names in small letters.
type Names = Arc<HashMap<String, PathBuf>>;

#[derive(Default)]
pub struct Finder {
    known: Mutex<HashMap<PathBuf, (Instant, Names)>>,
    below: Mutex<HashMap<PathBuf, (Instant, Names)>>,
    /// Roots that did not answer.
    silent: Mutex<HashSet<PathBuf>>,
    /// Roots that projects were seen to move between, the last one first.
    moves: Mutex<VecDeque<Move>>,
}

/// An old root, in pieces, and the one it moved to, such as `W:` and `A:\Archive`.
#[derive(Debug, Clone, PartialEq)]
struct Move {
    from: Vec<String>,
    to: PathBuf,
}

/// The pieces of a stored path, whichever separator it has.
fn pieces(path: &str) -> Vec<&str> {
    path.split(['\\', '/']).filter(|piece| !piece.is_empty()).collect()
}

fn is_same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Finder {
    pub fn find(&self, stored: &str, assembly: &Path) -> Option<Entry> {
        let path = self.path_of(stored, assembly.parent()?)?;
        // An assembly that names itself would load for ever.
        (path != assembly).then(|| folders::entry(&path).ok()).flatten().filter(|entry| !entry.is_folder)
    }

    fn path_of(&self, stored: &str, folder: &Path) -> Option<PathBuf> {
        let pieces = pieces(stored);
        let (name, above) = pieces.split_last()?;
        if Path::new(stored).is_absolute() {
            let found = same_places(stored).iter().find_map(|place| self.in_folder(place.parent()?, name));
            if found.is_some() {
                return found;
            }
        }
        let moves = self.moves.lock().unwrap().clone();
        let moved = moves.iter().find_map(|known| self.in_folder(moved(above, known)?.as_path(), name));
        if moved.is_some() {
            return moved;
        }
        for (base, kept) in nearby(above, folder) {
            let place = base.join(above[above.len() - kept..].join(MAIN_SEPARATOR_STR));
            let Some(found) = self.in_folder(&place, name) else { continue };
            if let Some(learnt) = move_of(above, &base, kept) {
                let mut moves = self.moves.lock().unwrap();
                if !moves.contains(&learnt) {
                    moves.push_front(learnt);
                    moves.truncate(8);
                }
            }
            return Some(found);
        }
        in_names(&self.below(folder), name)
    }

    fn in_folder(&self, folder: &Path, name: &str) -> Option<PathBuf> {
        in_names(&self.names(folder), name)
    }

    /// One look into a folder is quicker than to ask for each of its files, above all on a network drive.
    fn names(&self, folder: &Path) -> Names {
        if let Some((_, names)) = self.known.lock().unwrap().get(folder).filter(|(at, _)| at.elapsed() < FRESH) {
            return names.clone();
        }
        let names = self.read(folder);
        self.known.lock().unwrap().insert(folder.to_path_buf(), (Instant::now(), names.clone()));
        names
    }

    fn read(&self, folder: &Path) -> Names {
        let root = folder.ancestors().last().unwrap_or(folder).to_path_buf();
        if self.silent.lock().unwrap().contains(&root) {
            return Names::default();
        }
        let (send, answer) = mpsc::channel();
        let path = folder.to_path_buf();
        std::thread::spawn(move || {
            let files = std::fs::read_dir(path).into_iter().flatten().flatten();
            let names = files.map(|file| (file.file_name().to_string_lossy().to_lowercase(), file.path())).collect();
            let _ = send.send(Names::new(names));
        });
        answer.recv_timeout(PATIENCE).unwrap_or_else(|_| {
            self.silent.lock().unwrap().insert(root);
            Names::default()
        })
    }

    /// The files in all folders below this one. The nearest of those with the same name counts.
    fn below(&self, folder: &Path) -> Names {
        // The others wait for the first who asks.
        let mut below = self.below.lock().unwrap();
        if let Some((_, names)) = below.get(folder).filter(|(at, _)| at.elapsed() < FRESH) {
            return names.clone();
        }
        let mut all = HashMap::new();
        let mut waiting = VecDeque::from([folder.to_path_buf()]);
        for _ in 0..MOST_FOLDERS {
            let Some(next) = waiting.pop_front() else { break };
            for (name, path) in self.names(&next).iter() {
                // Only a folder can lack an ending that a CAD program knows.
                if !name.contains('.') && path.is_dir() {
                    waiting.push_back(path.clone());
                } else {
                    all.entry(name.clone()).or_insert_with(|| path.clone());
                }
            }
        }
        let names = Names::new(all);
        below.insert(folder.to_path_buf(), (Instant::now(), names.clone()));
        names
    }
}

/// The file with this name, or the last version of it: Creo saves `bolt.prt` as `bolt.prt.1`, `bolt.prt.2` and so on.
fn in_names(names: &Names, name: &str) -> Option<PathBuf> {
    let name = name.to_lowercase();
    if let Some(path) = names.get(&name) {
        return Some(path.clone());
    }
    if !name.ends_with(".prt") && !name.ends_with(".asm") {
        return None;
    }
    let version = |other: &str| other.strip_prefix(&name)?.strip_prefix('.')?.parse::<u32>().ok();
    names.iter().filter_map(|(other, path)| Some((version(other)?, path))).max_by_key(|(version, _)| *version).map(|(_, path)| path.clone())
}

/// Folders to look into for a part, and how many of its stored folders are to be under them.
fn nearby(above: &[&str], folder: &Path) -> Vec<(PathBuf, usize)> {
    let bases = || folder.ancestors().take(UP + 1);
    (0..=DOWN.min(above.len())).flat_map(|kept| bases().map(move |base| (base.to_path_buf(), kept))).collect()
}

/// What a found part shows: the stored folders without the last `kept` ones are
/// now at `base`. Folders that both end in are left out: `W:\Projects\job` at
/// `A:\Archive\Projects\job` means `W:` at `A:\Archive`, which then holds for
/// all other parts of the project.
fn move_of(above: &[&str], base: &Path, kept: usize) -> Option<Move> {
    let mut from = above[..above.len() - kept].to_vec();
    let mut to = base;
    while from.len() > 1 {
        let (Some(last), Some(name), Some(parent)) = (from.last(), to.file_name().and_then(|name| name.to_str()), to.parent()) else { break };
        if !is_same(last, name) {
            break;
        }
        from.pop();
        to = parent;
    }
    (!from.is_empty()).then(|| Move { from: from.into_iter().map(String::from).collect(), to: to.to_path_buf() })
}

/// The folder after a move, if it was below its old root.
fn moved(above: &[&str], Move { from, to }: &Move) -> Option<PathBuf> {
    let is_below = above.len() >= from.len() && above.iter().zip(from).all(|(a, b)| is_same(a, b));
    is_below.then(|| to.join(above[from.len()..].join(MAIN_SEPARATOR_STR)))
}

/// A path, and the same one through a network drive: `W:\a.ipt` can be `\\server\work\a.ipt`.
fn same_places(path: &str) -> Vec<PathBuf> {
    let mut all = vec![PathBuf::from(path)];
    #[cfg(windows)]
    for (letter, share) in drives() {
        let drive = format!("{letter}:");
        let starts = |start: &str| path.get(..start.len()).is_some_and(|own| is_same(own, start)) && path[start.len()..].starts_with('\\');
        if starts(&drive) {
            all.push(format!("{share}{}", &path[2..]).into());
        } else if starts(&share) {
            all.push(format!("{drive}{}", &path[share.len()..]).into());
        }
    }
    all
}

/// The network drives with the shares they stand for.
#[cfg(windows)]
fn drives() -> &'static [(char, String)] {
    static DRIVES: std::sync::OnceLock<Vec<(char, String)>> = std::sync::OnceLock::new();
    DRIVES.get_or_init(|| ('A'..='Z').filter_map(|letter| Some((letter, share_of(letter)?))).collect())
}

/// Such as `\\server\work` for `W`.
#[cfg(windows)]
pub fn share_of(letter: char) -> Option<String> {
    use windows_sys::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    let drive = [letter as u16, ':' as u16, 0];
    let mut share = [0u16; 1024];
    let mut length = share.len() as u32;
    let is_there = unsafe { WNetGetConnectionW(drive.as_ptr(), share.as_mut_ptr(), &mut length) } == 0;
    let end = share.iter().position(|letter| *letter == 0)?;
    (is_there && end > 0).then(|| String::from_utf16_lossy(&share[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn file(path: PathBuf) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x").unwrap();
        path
    }

    #[test]
    fn finds_parts_of_a_project_that_moved() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let assembly = file(root.join("Archive/Projects/job/main.iam"));
        let beside = file(root.join("Archive/Projects/job/Bolt.ipt"));
        let below = file(root.join("Archive/Projects/job/Parts/plate.ipt"));
        let shared = file(root.join("Archive/Library/nut.ipt"));
        let deep = file(root.join("Archive/Projects/job/x/y/z/ring.ipt"));
        let finder = Finder::default();
        let find = |stored: &str| finder.find(stored, &assembly).map(|entry| entry.path);
        assert_eq!(find(r"W:\Projects\job\bolt.ipt"), Some(beside.clone()));
        assert_eq!(find(r"W:\Projects\job\Parts\plate.ipt"), Some(below));
        // What was learnt from the first ones: W: is now Archive.
        assert_eq!(find(r"W:\Library\nut.ipt"), Some(shared));
        assert_eq!(find(r"Q:\elsewhere\ring.ipt"), Some(deep));
        assert_eq!(find("bolt.ipt"), Some(beside.clone()));
        assert_eq!(find(beside.to_str().unwrap()), Some(beside));
        assert_eq!(find(r"W:\Projects\job\gone.ipt"), None);
        assert_eq!(find(r"W:\Projects\job\main.iam"), None);
        assert_eq!(find(""), None);
    }

    #[test]
    fn takes_the_last_version_of_a_creo_file() {
        let folder = tempfile::tempdir().unwrap();
        let assembly = file(folder.path().join("top.asm.3"));
        file(folder.path().join("bolt.prt.9"));
        let last = file(folder.path().join("bolt.prt.12"));
        file(folder.path().join("bolt.prt.old"));
        assert_eq!(Finder::default().find("BOLT.PRT", &assembly).map(|entry| entry.path), Some(last));
    }

    #[test]
    fn learns_the_shortest_move() {
        let above = ["W:", "Projects", "job", "Parts"];
        let base = Path::new("root").join("Projects").join("Job");
        assert_eq!(move_of(&above, &base, 1), Some(Move { from: vec!["W:".into()], to: "root".into() }));
        let learnt = Move { from: vec!["w:".into(), "projects".into()], to: "new".into() };
        assert_eq!(moved(&above, &learnt), Some(Path::new("new").join("job").join("Parts")));
        assert_eq!(moved(&["X:", "Projects"], &learnt), None);
    }
}
