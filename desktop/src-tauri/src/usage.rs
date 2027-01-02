//! What takes the room on a drive: how large a folder is, and what is in it, level by level.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::item::{Item, LINK};
use crate::{folders, scan};

/// So many of one folder are told of one by one, the rest in one sum.
const MOST_CHILDREN: usize = 200;
/// Of all levels together, so that the answer for a whole drive stays small.
const MOST_NODES: usize = 50_000;
const MOST_LEVELS: usize = 6;
const REST: &str = "others";

/// A file or folder, as `UsageNode` of the page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    name: String,
    /// Empty for the one that stands for all smaller ones.
    path: PathBuf,
    /// With all that is below it, however deep.
    size: u64,
    files: u64,
    folders: u64,
    /// Folders below it that could not be read, and so are not in the sums.
    unread: u64,
    modified: u64,
    is_folder: bool,
    /// The largest first. None at the last level.
    children: Vec<Node>,
}

impl Node {
    fn add(&mut self, other: &Node) {
        self.size += other.size;
        self.files += other.files;
        self.folders += other.folders;
        self.unread += other.unread;
    }

    fn is_rest(&self) -> bool {
        self.path.as_os_str().is_empty()
    }
}

/// The counts that go on, by the numbers that the page gave them.
#[derive(Default)]
pub struct Running(scan::Stops);

#[derive(Clone, Serialize)]
struct Progress<'a> {
    id: u64,
    files: u64,
    size: u64,
    current: &'a Path,
}

/// Counts all that is in a folder, and tells of what is in it for `depth` levels. Each call has a number of its own.
#[tauri::command]
pub async fn disk_usage(app: AppHandle, id: u64, path: PathBuf, depth: usize) -> Result<Node, String> {
    crate::remote::refuse(&path)?;
    let is_stopped = app.state::<Running>().0.begin(id);
    let (teller, own) = (app.clone(), is_stopped.clone());
    let count = move || {
        look_into(&path, depth, &own, &|files: u64, size: u64, current: &Path| {
            let _ = teller.emit("usage", Progress { id, files, size, current });
        })
    };
    let found = crate::beside(count).await;
    app.state::<Running>().0.end(id, &is_stopped);
    found?
}

// Not async, so that it comes at once and after what it stops.
#[tauri::command]
pub fn stop_usage(app: AppHandle, id: u64) {
    app.state::<Running>().0.stop(id);
}

/// A folder while it is counted. What is deeper than the page wants to know is added to the last one above it.
#[derive(Default)]
struct Place {
    name: String,
    modified: u64,
    size: AtomicU64,
    files: AtomicU64,
    folders: AtomicU64,
    unread: AtomicU64,
    inside: Mutex<Inside>,
}

#[derive(Default)]
struct Inside {
    folders: Vec<Arc<Place>>,
    files: Vec<Node>,
}

/// A folder to read, whom it is counted for, and how deep it is.
type Work = (PathBuf, Arc<Place>, usize);

/// What is in a folder. Links are not followed. A file that has several names is counted for each of them: to find out
/// that they are the same, every file would have to be opened.
/// `tell` hears now and then of how many files and bytes there are so far, and where it is.
fn look_into(path: &Path, depth: usize, is_stopped: &AtomicBool, tell: &(dyn Fn(u64, u64, &Path) + Sync)) -> Result<Node, String> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let depth = depth.clamp(1, MOST_LEVELS);
    let root = Arc::new(Place { name: folders::name_of(&path), ..Place::default() });
    let problem: Mutex<Option<String>> = Mutex::new(None);
    let (all_files, all_bytes) = (AtomicU64::new(0), AtomicU64::new(0));
    let told = Mutex::new(Instant::now());
    let goes_on = || !is_stopped.load(Ordering::Relaxed);

    let read = |(folder, place, level): Work| -> Vec<Work> {
        let has_parts = level < depth;
        let mut next: Vec<Work> = Vec::new();
        let mut inside = Inside::default();
        let (mut size, mut files, mut folders) = (0, 0, 0);
        let done = scan::each_in(&folder, |item: Item| {
            let goes_in = scan::goes_into(&folder, &item);
            if item.is_folder() {
                folders += 1;
                if goes_in {
                    let below = folder.join(&item.name);
                    let owner = if has_parts {
                        let part = Arc::new(Place { name: item.name, modified: item.modified, ..Place::default() });
                        inside.folders.push(part.clone());
                        part
                    } else {
                        place.clone()
                    };
                    next.push((below, owner, level + 1));
                }
            } else {
                // A link takes no room of its own.
                let own = if item.flags & LINK == 0 { item.size } else { 0 };
                files += 1;
                size += own;
                if has_parts {
                    let path = folder.join(&item.name);
                    inside.files.push(Node { name: item.name, path, size: own, files: 1, modified: item.modified, ..Node::default() });
                }
            }
            goes_on()
        });
        if let Err(error) = done {
            place.unread.fetch_add(1, Ordering::Relaxed);
            if level == 0 {
                *problem.lock().unwrap() = Some(scan::why(&error, &folder));
            }
        }
        place.size.fetch_add(size, Ordering::Relaxed);
        place.files.fetch_add(files, Ordering::Relaxed);
        place.folders.fetch_add(folders, Ordering::Relaxed);
        if has_parts {
            inside.files = largest(inside.files, None);
            *place.inside.lock().unwrap() = inside;
        }
        let files = all_files.fetch_add(files, Ordering::Relaxed) + files;
        let bytes = all_bytes.fetch_add(size, Ordering::Relaxed) + size;
        // Who finds it taken goes on: another thread is telling just now.
        if let Ok(mut told) = told.try_lock() {
            if told.elapsed() >= scan::TELL {
                *told = Instant::now();
                tell(files, bytes, &folder);
            }
        }
        next
    };
    scan::work_off(vec![(path.clone(), root.clone(), 0)], scan::threads_for(std::slice::from_ref(&path)), true, &goes_on, &read);
    if !goes_on() {
        return Err("Counting was stopped.".into());
    }
    if let Some(problem) = problem.lock().unwrap().take() {
        return Err(problem);
    }

    let mut node = node_of(&root, path);
    let mut sizes = Vec::new();
    add_sizes(&node, &mut sizes);
    if sizes.len() > MOST_NODES {
        let (_, least, _) = sizes.select_nth_unstable_by(MOST_NODES, |a, b| b.cmp(a));
        shorten(&mut node, *least);
    }
    Ok(node)
}

/// All work is done: what is below is added up.
fn node_of(place: &Place, path: PathBuf) -> Node {
    let inside = std::mem::take(&mut *place.inside.lock().unwrap());
    let mut node = Node {
        name: place.name.clone(),
        size: place.size.load(Ordering::Relaxed),
        files: place.files.load(Ordering::Relaxed),
        folders: place.folders.load(Ordering::Relaxed),
        unread: place.unread.load(Ordering::Relaxed),
        modified: place.modified,
        is_folder: true,
        ..Node::default()
    };
    // The files are in the sums of the place already.
    let mut children = inside.files;
    for folder in &inside.folders {
        let child = node_of(folder, path.join(&folder.name));
        node.add(&child);
        children.push(child);
    }
    node.children = largest(children, None);
    node.path = path;
    node
}

/// The largest ones in order, and behind them one that stands for the rest. With `above` only those that are larger stay.
fn largest(mut nodes: Vec<Node>, above: Option<u64>) -> Vec<Node> {
    let old = nodes.iter().position(Node::is_rest);
    let old = old.map(|at| nodes.swap_remove(at));
    nodes.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    let end = above.map_or(nodes.len(), |least| nodes.partition_point(|node| node.size > least));
    let small = nodes.split_off(end.min(MOST_CHILDREN));
    if old.is_some() || !small.is_empty() {
        let mut rest = old.unwrap_or_else(|| Node { name: REST.into(), ..Node::default() });
        for node in &small {
            rest.add(node);
            rest.folders += u64::from(node.is_folder);
        }
        nodes.push(rest);
    }
    nodes
}

fn add_sizes(node: &Node, sizes: &mut Vec<u64>) {
    sizes.push(node.size);
    node.children.iter().for_each(|child| add_sizes(child, sizes));
}

/// Leaves out what is not larger than `above`, in all levels.
fn shorten(node: &mut Node, above: u64) {
    node.children = largest(std::mem::take(&mut node.children), Some(above));
    node.children.iter_mut().for_each(|child| shorten(child, above));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn make(folder: &Path, files: &[(&str, usize)]) {
        for (name, size) in files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![b'x'; *size]).unwrap();
        }
    }

    fn look(path: &Path, depth: usize) -> Node {
        look_into(path, depth, &AtomicBool::new(false), &|_: u64, _: u64, _: &Path| {}).unwrap()
    }

    fn about(nodes: &[Node]) -> Vec<(&str, u64, u64, u64)> {
        nodes.iter().map(|node| (node.name.as_str(), node.size, node.files, node.folders)).collect()
    }

    #[test]
    fn adds_up_all_levels() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("small.bin", 5), ("a/one.bin", 100), ("a/b/two.bin", 50), ("a/b/c/d/deep.bin", 1_000), ("e/three.bin", 60)]);
        fs::create_dir(folder.path().join("empty")).unwrap();
        let node = look(folder.path(), 2);
        assert_eq!((node.size, node.files, node.folders, node.unread, node.is_folder), (1_215, 5, 6, 0, true));
        assert_eq!(about(&node.children), [("a", 1_150, 3, 3), ("e", 60, 1, 0), ("small.bin", 5, 1, 0), ("empty", 0, 0, 0)]);
        let a = &node.children[0];
        assert_eq!(a.path, folder.path().join("a"));
        // The last level has complete sums too, but does not say of what.
        assert_eq!(about(&a.children), [("b", 1_050, 2, 2), ("one.bin", 100, 1, 0)]);
        assert!(a.children[0].children.is_empty() && !a.children[1].is_folder && a.children[1].modified > 1_600_000_000_000);
        // However deep one looks, the sums are the same.
        assert_eq!(look(folder.path(), 5).size, 1_215);
        assert_eq!(look(&folder.path().join("a/b"), 3).children[0].children[0].children[0].name, "deep.bin");
    }

    #[test]
    fn puts_the_smaller_ones_together() {
        let folder = tempfile::tempdir().unwrap();
        for n in 0..MOST_CHILDREN + 5 {
            fs::write(folder.path().join(format!("{n}.bin")), vec![0; n + 1]).unwrap();
        }
        make(folder.path(), &[("tiny/a.bin", 1), ("large/b.bin", 1_000)]);
        let node = look(folder.path(), 3);
        assert_eq!(node.children.len(), MOST_CHILDREN + 1);
        assert_eq!((node.children[0].name.as_str(), node.children[1].size), ("large", 205));
        let rest = node.children.last().unwrap();
        // The six smallest files, and the folder with one byte in it.
        assert_eq!((rest.name.as_str(), rest.size, rest.files, rest.folders, rest.is_folder), (REST, 1 + 2 + 3 + 4 + 5 + 6 + 1, 7, 1, false));
        assert!(rest.is_rest() && rest.children.is_empty());
        assert_eq!(node.children.iter().map(|child| child.size).sum::<u64>(), node.size);
        assert_eq!(node.children.iter().map(|child| child.files).sum::<u64>(), node.files);
    }

    #[test]
    fn a_long_answer_gets_shorter() {
        let file = |name: &str, size: u64| Node { name: name.into(), path: name.into(), size, files: 1, ..Node::default() };
        let folder = Node { name: "f".into(), path: "f".into(), size: 30, files: 3, is_folder: true, children: vec![file("x", 20), file("y", 9), file("z", 1)], ..Node::default() };
        let mut root = Node { size: 35, files: 4, folders: 1, is_folder: true, children: vec![folder, file("w", 5)], ..Node::default() };
        shorten(&mut root, 9);
        assert_eq!(about(&root.children), [("f", 30, 3, 0), (REST, 5, 1, 0)]);
        assert_eq!(about(&root.children[0].children), [("x", 20, 1, 0), (REST, 10, 2, 0)]);
        // Once more adds to the same one.
        shorten(&mut root, 20);
        assert_eq!(about(&root.children[0].children), [(REST, 30, 3, 0)]);
    }

    #[test]
    fn does_not_follow_links() {
        let folder = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        make(other.path(), &[("one.bin", 900)]);
        make(folder.path(), &[("own.bin", 10)]);
        // Needs a right that not every user of Windows has.
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(other.path(), folder.path().join("link"));
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(other.path(), folder.path().join("link"));
        if made.is_ok() {
            assert_eq!(look(folder.path(), 3).size, 10);
        }
    }

    #[test]
    fn ends_when_it_is_stopped_and_says_what_is_wrong() {
        let folder = tempfile::tempdir().unwrap();
        make(folder.path(), &[("a.bin", 1)]);
        let nobody = |_: u64, _: u64, _: &Path| {};
        assert!(look_into(folder.path(), 3, &AtomicBool::new(true), &nobody).unwrap_err().contains("stopped"));
        assert!(look_into(&folder.path().join("gone"), 3, &AtomicBool::new(false), &nobody).unwrap_err().contains("not there any more"));
        assert!(look_into(&folder.path().join("a.bin"), 3, &AtomicBool::new(false), &nobody).unwrap_err().contains("is a file"));
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let node = Node { name: "a".into(), path: "p".into(), size: 1, files: 1, modified: 7, ..Node::default() };
        let text = serde_json::to_string(&node).unwrap();
        assert_eq!(text, r#"{"name":"a","path":"p","size":1,"files":1,"folders":0,"unread":0,"modified":7,"isFolder":false,"children":[]}"#);
    }
}
