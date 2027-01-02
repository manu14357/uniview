//! Finds the parts of an assembly on this computer. An assembly stores the
//! full paths of the computer that saved it (`W:\Projects\job\bolt.ipt`). When
//! its project was copied or archived since, those paths are gone, but the
//! parts are still next to the assembly, often under another root.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::folders::{self, Entry};
use crate::index::Index;
use crate::projects;

/// How far up from the folder of the assembly a part counts that is in none of its stored folders.
const UP: usize = 3;
/// What is in a folder is looked at again after this time.
const FRESH: Duration = Duration::from_secs(60);
/// A folder that is not there can come soon, with the drive it is on.
const GONE: Duration = Duration::from_secs(5);
/// A drive or server that takes longer is not there.
const PATIENCE: Duration = Duration::from_secs(4);

/// How a part was found.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    /// Where the assembly says, or in the folders around it.
    Near,
    /// In another place, and more than its name fits.
    Elsewhere,
    /// Only by its name, which other files can have too.
    Guess,
}

#[derive(Debug, Serialize)]
pub struct Part {
    pub entry: Entry,
    pub way: Way,
}

/// The files and folders in a folder, by their names in small letters.
type Names = Arc<HashMap<String, PathBuf>>;

#[derive(Default)]
pub struct Finder {
    /// The drives and the folder of the user, where a project or its libraries can be too.
    roots: Vec<PathBuf>,
    /// Where the parts of an assembly in this folder can start from.
    bases: Mutex<HashMap<PathBuf, (Instant, Arc<Vec<PathBuf>>)>>,
    known: Mutex<HashMap<PathBuf, (Instant, Names)>>,
    /// Roots that did not answer, and when.
    silent: Mutex<HashMap<PathBuf, Instant>>,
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
pub fn pieces(path: &str) -> Vec<&str> {
    path.split(['\\', '/']).filter(|piece| !piece.is_empty()).collect()
}

pub fn is_same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Finder {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self { roots, ..Self::default() }
    }

    /// By the stored path or near the assembly, and else wherever the index knows a file with this name.
    pub fn find(&self, stored: &str, assembly: &Path, index: &Index) -> Option<Part> {
        let path = self.path_of(stored, assembly.parent()?).map(|path| (path, Way::Near));
        // An assembly that names itself would load for ever.
        let path = path.filter(|(path, _)| path != assembly);
        let elsewhere = || index.find(stored, assembly).map(|found| (found.path, if found.is_sure { Way::Elsewhere } else { Way::Guess }));
        let (path, way) = path.or_else(elsewhere)?;
        let entry = folders::entry(&path).ok().filter(|entry| !entry.is_folder)?;
        Some(Part { entry, way })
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
        // A path that starts nowhere leads from the folder itself: `../parts/wheel.usd`.
        if !Path::new(stored).is_absolute() && !above.is_empty() {
            let mut place = folder.to_path_buf();
            let is_there = above.iter().all(|piece| match *piece {
                "." => true,
                ".." => place.pop(),
                piece => {
                    place.push(piece);
                    true
                }
            });
            if let Some(found) = is_there.then(|| self.in_folder(&place, name)).flatten() {
                return Some(found);
            }
        }
        // Around this assembly before anything that was learnt from others: a project can be there in two copies.
        if let Some((found, learnt)) = self.follow(above, name, folder) {
            let mut moves = self.moves.lock().unwrap();
            if let Some(learnt) = learnt.filter(|learnt| !moves.contains(learnt)) {
                moves.push_front(learnt);
                moves.truncate(8);
            }
            return Some(found);
        }
        let moves = self.moves.lock().unwrap().clone();
        let moved = moves.iter().find_map(|known| self.in_folder(moved(above, known)?.as_path(), name));
        // At last by its name alone, as CAD programs do.
        moved.or_else(|| folder.ancestors().take(UP + 1).find_map(|base| self.in_folder(base, name)))
    }

    /// Follows the stored folders from each folder above the assembly, and from
    /// the drives: `W:\Projects\job\Parts` can be `job\Parts` in one of them.
    /// Of several, the one with most of the stored folders is the right one. It
    /// also shows where the project moved to.
    fn follow(&self, above: &[&str], name: &str, folder: &Path) -> Option<(PathBuf, Option<Move>)> {
        let bases = self.bases(folder);
        for start in 0..above.len() {
            for base in bases.iter() {
                // What is in the folders above is known after one look: most of the places need none.
                if self.names(base).contains_key(&above[start].to_lowercase()) {
                    let place = base.join(above[start..].join(MAIN_SEPARATOR_STR));
                    if let Some(found) = self.in_folder(&place, name) {
                        return Some((found, move_of(above, base, above.len() - start)));
                    }
                }
            }
        }
        None
    }

    /// The folders above the assembly, then those that its project names, and then the drives.
    fn bases(&self, folder: &Path) -> Arc<Vec<PathBuf>> {
        if let Some((_, bases)) = self.bases.lock().unwrap().get(folder).filter(|(at, _)| at.elapsed() < FRESH) {
            return bases.clone();
        }
        let mut bases: Vec<PathBuf> = folder.ancestors().map(Path::to_path_buf).collect();
        for above in folder.ancestors() {
            for (_, project) in self.names(above).iter().filter(|(name, _)| name.ends_with(".ipj")) {
                let named = projects::folders(project);
                bases.extend(named.iter().flat_map(|path| same_places(&path.to_string_lossy())));
            }
        }
        bases.extend(self.roots.iter().cloned());
        let mut seen = HashSet::new();
        bases.retain(|base| seen.insert(base.clone()));
        let bases = Arc::new(bases);
        self.bases.lock().unwrap().insert(folder.to_path_buf(), (Instant::now(), bases.clone()));
        bases
    }

    fn in_folder(&self, folder: &Path, name: &str) -> Option<PathBuf> {
        in_names(&self.names(folder), name)
    }

    /// One look into a folder is quicker than to ask for each of its files, above all on a network drive.
    fn names(&self, folder: &Path) -> Names {
        let is_fresh = |(at, names): &&(Instant, Names)| at.elapsed() < if names.is_empty() { GONE } else { FRESH };
        if let Some((_, names)) = self.known.lock().unwrap().get(folder).filter(is_fresh) {
            return names.clone();
        }
        let names = self.read(folder);
        self.known.lock().unwrap().insert(folder.to_path_buf(), (Instant::now(), names.clone()));
        names
    }

    fn read(&self, folder: &Path) -> Names {
        let root = folder.ancestors().last().unwrap_or(folder).to_path_buf();
        if self.silent.lock().unwrap().get(&root).is_some_and(|at| at.elapsed() < FRESH) {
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
            self.silent.lock().unwrap().insert(root, Instant::now());
            Names::default()
        })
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
#[cfg(windows)]
fn same_places(path: &str) -> Vec<PathBuf> {
    let mut all = vec![PathBuf::from(path)];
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

#[cfg(not(windows))]
fn same_places(path: &str) -> Vec<PathBuf> {
    vec![path.into()]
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
        file(root.join("Archive/Projects/job/x/y/z/ring.ipt"));
        let finder = Finder::default();
        let index = Index::new(root.join("kept"));
        let find = |stored: &str| finder.find(stored, &assembly, &index).map(|part| part.entry.path);
        assert_eq!(find(r"W:\Projects\job\bolt.ipt"), Some(beside.clone()));
        assert_eq!(find(r"W:\Projects\job\Parts\plate.ipt"), Some(below));
        // What was learnt from the first ones: W: is now Archive.
        assert_eq!(find(r"W:\Library\nut.ipt"), Some(shared));
        // Nothing in its path says where it is, and nobody asked for a search.
        assert_eq!(find(r"Q:\elsewhere\ring.ipt"), None);
        assert_eq!(find("bolt.ipt"), Some(beside.clone()));
        assert_eq!(find(beside.to_str().unwrap()), Some(beside));
        assert_eq!(find(r"W:\Projects\job\gone.ipt"), None);
        assert_eq!(find(r"W:\Projects\job\main.iam"), None);
        assert_eq!(find(""), None);
    }

    #[test]
    fn follows_the_stored_folders_on_all_drives() {
        let folder = tempfile::tempdir().unwrap();
        let (one, two) = (folder.path().join("one"), folder.path().join("two"));
        let assembly = file(one.join("Archive/2021/Customer/job/CAD/Top/main.iam"));
        // Next to the assembly there is another file with this name.
        let beside = file(one.join("Archive/2021/Customer/job/CAD/Top/bolt.ipt"));
        let bolt = file(one.join("Archive/2021/Customer/job/CAD/Parts/New/bolt.ipt"));
        let library = file(two.join("Library/Norm/DIN/nut.ipt"));
        let index = Index::new(folder.path().join("kept"));
        let finder = Finder::new(vec![one.clone(), two.clone()]);
        let find = |stored: &str| finder.find(stored, &assembly, &index).map(|part| part.entry.path);
        assert_eq!(find(r"W:\Work\Customer\job\CAD\Parts\New\bolt.ipt"), Some(bolt));
        assert_eq!(find(r"\\server\cad\Library\Norm\DIN\nut.ipt"), Some(library));
        // Gone from there: then the one beside the assembly, as CAD programs do.
        assert_eq!(find(r"W:\Work\Customer\job\CAD\Parts\Old\bolt.ipt"), Some(beside));
    }

    #[test]
    fn follows_a_path_from_the_folder_itself() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let scene = file(root.join("car/scene/main.usda"));
        let wheel = file(root.join("car/parts/wheel.usd"));
        // One with the same folder and name is below the scene.
        let other = file(root.join("car/scene/parts/wheel.usd"));
        let data = file(root.join("car/scene/data/main.bin"));
        let finder = Finder::default();
        let index = Index::new(root.join("kept"));
        let find = |stored: &str| finder.find(stored, &scene, &index).map(|part| part.entry.path);
        assert_eq!(find("../parts/wheel.usd"), Some(wheel));
        assert_eq!(find("./parts/wheel.usd"), Some(other.clone()));
        assert_eq!(find("parts/wheel.usd"), Some(other));
        assert_eq!(find("data/main.bin"), Some(data));
        assert_eq!(find("../parts/gone.usd"), None);
    }

    #[test]
    fn finds_standard_parts_through_the_project() {
        let folder = tempfile::tempdir().unwrap();
        let job = folder.path().join("Archive").join("job");
        let assembly = file(job.join("CAD").join("Top").join("main.iam"));
        let screw = file(job.join("CAD").join("Std").join("R2021").join("en-US").join("ISO 4762").join("M8x20.ipt"));
        fs::write(job.join("CAD").join("job.ipj"), r"<a><ContentCenterFolder><Path>.\Std\</Path></ContentCenterFolder></a>").unwrap();
        let home = folder.path().join("home");
        let own = file(home.join("Documents").join("Inventor").join("own.ipt"));
        let index = Index::new(folder.path().join("kept"));
        let finder = Finder::new(vec![home]);
        let find = |stored: &str| finder.find(stored, &assembly, &index).map(|part| part.entry.path);
        assert_eq!(find(r"C:\Users\ada\Documents\Inventor\Content Center Files\R2021\en-US\ISO 4762\M8x20.ipt"), Some(screw));
        assert_eq!(find(r"C:\Users\ada\Documents\Inventor\own.ipt"), Some(own));
    }

    #[test]
    fn keeps_two_copies_of_a_project_apart() {
        let folder = tempfile::tempdir().unwrap();
        let index = Index::new(folder.path().join("kept"));
        let finder = Finder::new(Vec::new());
        for copy in ["first", "second"] {
            let job = folder.path().join(copy).join("job");
            let assembly = file(job.join("Assemblies").join("main.iam"));
            let part = file(job.join("Parts").join("bolt.ipt"));
            let found = finder.find(r"W:\job\Parts\bolt.ipt", &assembly, &index).unwrap();
            assert_eq!((found.entry.path, found.way), (part, Way::Near));
        }
        // What was learnt helps where there is nothing around the assembly.
        let alone = file(folder.path().join("a").join("b").join("c").join("d").join("main.iam"));
        assert!(finder.find(r"W:\job\Parts\bolt.ipt", &alone, &index).is_some());
    }

    #[test]
    fn takes_the_last_version_of_a_creo_file() {
        let folder = tempfile::tempdir().unwrap();
        let assembly = file(folder.path().join("top.asm.3"));
        file(folder.path().join("bolt.prt.9"));
        let last = file(folder.path().join("bolt.prt.12"));
        file(folder.path().join("bolt.prt.old"));
        let index = Index::new(folder.path().join("kept"));
        assert_eq!(Finder::new(Vec::new()).find("BOLT.PRT", &assembly, &index).map(|part| part.entry.path), Some(last));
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
