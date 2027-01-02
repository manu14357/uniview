//! Searches one folder by the names that are known, with the same result as going through it on the disk.
//!
//! The first answer comes at once: the names from memory, and sizes and times from the disk for what was found.
//! Afterwards the folders are compared with the disk, and what the names did not tell is put right.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rayon::prelude::*;

use super::hunt::Hunt;
use super::news::News;
use super::table::Names;
use super::{walk, Everywhere};
use crate::item::{Item, CUT, FOLDER, HIDDEN, LINK, MORE, READ_ONLY};
use crate::scan::{self, Query, Wanted};
use crate::{folders, item};

/// The first answer does not wait longer for the disk. What is not read by then follows.
const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 10_000 } else { 150 });
/// With no more folders than these, all of them are compared with the disk afterwards.
const FEW_FOLDERS: usize = 2_000;
/// With more changes that are not looked up yet, it is better to go through the folder.
const MANY_CHANGES: usize = 500;
/// So many more names than are wanted: some of them may not be there any more.
const SPARE: usize = 1_000;
/// With more names whose size or time counts, whole folders are read and not one file after the other.
const MANY_NAMES: usize = 20_000;
/// So many folders are read at a time.
const PART: usize = 64;

pub struct First {
    /// In order, with names from the searched folder on.
    pub items: Vec<Item>,
    /// `CUT` and `MORE`, as in `item`.
    pub what: u32,
    /// What is still to be done. None when that could change nothing.
    pub later: Option<Later>,
}

/// A folder in which something was found, or that is to be compared with the disk.
#[derive(Debug, Default)]
struct Place {
    /// From the searched folder on, and empty for that one itself.
    below: String,
    /// When it was read.
    modified: u64,
    /// The folders that are known in it.
    folders: Vec<String>,
    /// The names that fit, with their flags.
    names: Vec<(String, u8)>,
    /// It is read as a whole.
    is_whole: bool,
    /// Something in it changed just now.
    is_changed: bool,
}

/// What was found in a place.
enum Seen {
    NotYet,
    Items(Vec<Item>),
    /// As it is on the disk now, so that it need not be compared.
    Sure(Vec<Item>),
}

/// What is known after the look into the table.
struct Plan {
    places: Vec<Place>,
    /// Folders whose files are not in the table.
    closed: Vec<String>,
    /// More names fit than are looked at.
    is_cut: bool,
}

/// The searched folder, and what is looked for in it.
struct Search<'a> {
    path: &'a Path,
    wanted: Wanted<'a>,
    shows_hidden: bool,
}

/// The names in the folder `top` that fit, by the folders they are in, with the nearest folders first, as when going through them.
/// `changed`: folders in which something is known to be different by now.
fn plan(names: &Names, top: u32, hunt: &Hunt, shows_hidden: bool, most: usize, changed: &[u32], must_be_few: bool, is_stopped: &(dyn Fn() -> bool + Sync)) -> Option<Plan> {
    let below = names.below(top, shows_hidden);
    let is_few = below.count <= FEW_FOLDERS;
    if must_be_few && !is_few {
        return None;
    }
    let is_inside = |at: usize| below.has(names.parent(at)) && (shows_hidden || names.flags(at) & HIDDEN == 0);
    let mut found = hunt.all(names, &is_inside, is_stopped);
    let depth_of = |at: &u32| (names.place(*at as usize).0, names.parent(*at as usize), *at);
    // Each of them may have the wrong size or time, and so all are needed.
    let limit = if hunt.has_conditions { usize::MAX } else { most.saturating_add(SPARE) };
    let is_cut = found.len() > limit;
    if is_cut {
        found.select_nth_unstable_by_key(limit, depth_of);
        found.truncate(limit);
    }
    found.par_sort_unstable_by_key(depth_of);

    let are_many = hunt.has_conditions && found.len() > MANY_NAMES;
    let changed: HashSet<u32> = changed.iter().copied().filter(|folder| below.has(*folder)).collect();
    let groups: Vec<&[u32]> = found.chunk_by(|a, b| names.parent(*a as usize) == names.parent(*b as usize)).collect();
    let place_of = |folder: u32, own: &[u32]| {
        // A folder tells all sizes at once, on Windows. Each file by itself has to be opened.
        let is_whole = are_many || (cfg!(windows) && own.len() > 3 && own.len() * 50 > names.count_in(folder));
        let named = |at: &u32| (names.name(*at).to_string(), names.flags(*at as usize));
        Place {
            below: names.path_below(folder, top),
            modified: names.folder(folder).modified,
            folders: names.names_of_folders(folder),
            names: if is_whole { Vec::new() } else { own.iter().map(named).collect() },
            is_whole,
            is_changed: changed.contains(&folder),
        }
    };
    let mut places: Vec<Place> = groups.par_iter().map(|own| place_of(names.parent(own[0] as usize), own)).collect();
    let has_place: HashSet<u32> = groups.iter().map(|own| names.parent(own[0] as usize)).collect();
    let others: Vec<u32> = if is_few { below.folders().collect() } else { changed.iter().copied().collect() };
    places.extend(others.into_iter().filter(|folder| !has_place.contains(folder)).map(|folder| place_of(folder, &[])));
    // First of all what was just made.
    places.sort_by_key(|place| !place.is_changed);
    let closed = below.closed.iter().map(|folder| names.path_below(*folder, top)).collect();
    Some(Plan { places, closed, is_cut })
}

impl Search<'_> {
    fn folder(&self, place: &Place) -> PathBuf {
        if place.below.is_empty() { self.path.to_path_buf() } else { self.path.join(&place.below) }
    }

    /// Reads a whole folder. Gives what is wanted in it, and the folders that were not known.
    fn read_whole(&self, place: &Place, goes_on: &dyn Fn() -> bool) -> (Vec<Item>, Vec<String>) {
        let known: HashSet<&str> = place.folders.iter().map(String::as_str).collect();
        let (mut items, mut new) = (Vec::new(), Vec::new());
        // Nothing is found in a folder that is gone or may not be read.
        let _ = scan::wanted_in(&self.folder(place), &place.below, &self.wanted, self.shows_hidden, goes_on, &mut |item| items.push(item), &mut |name| {
            if !known.contains(name) {
                new.push(scan::joined(&place.below, name));
            }
        });
        (items, new)
    }

    /// Reads the sizes and times of what was found in a folder. `gone` hears what is not there any more.
    fn read_found(&self, place: &Place, goes_on: &dyn Fn() -> bool, gone: &Mutex<Vec<PathBuf>>) -> Vec<Item> {
        if place.is_whole {
            return self.read_whole(place, goes_on).0;
        }
        let folder = self.folder(place);
        let mut items = Vec::with_capacity(place.names.len());
        for (name, flags) in &place.names {
            let path = folder.join(name);
            let about = match fs::symlink_metadata(&path) {
                Ok(about) => about,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    gone.lock().unwrap().push(path);
                    continue;
                }
                // The folder tells more than the file itself.
                Err(_) => return self.read_whole(place, goes_on).0,
            };
            let mut item = folders::described(name.clone(), &about);
            if flags & item.flags & LINK != 0 && flags & FOLDER != 0 {
                item.flags = (item.flags | FOLDER) & !(READ_ONLY | item::ONLINE);
                item.size = 0;
            } else if scan::is_link_to_see(&item) {
                scan::look_behind(&folder, &mut item);
            }
            if (self.shows_hidden || item.flags & HIDDEN == 0) && self.wanted.has_rest(&item) {
                item.name = scan::joined(&place.below, name);
                items.push(item);
            }
        }
        items
    }
}

/// The same for two paths that only differ in large and small letters.
fn key(path: &str) -> String {
    path.to_lowercase()
}

/// Whether a path is that of a folder or below it.
fn is_within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || folder.ends_with(MAIN_SEPARATOR) || rest.starts_with(MAIN_SEPARATOR))
}

/// Without those that are below another one.
fn outermost(mut folders: Vec<String>) -> Vec<String> {
    folders.sort_by_key(|folder| folder.len());
    let mut outer: Vec<String> = Vec::new();
    for folder in folders {
        if !outer.iter().any(|above| is_within(&key(&folder), &key(above))) {
            outer.push(folder);
        }
    }
    outer
}

/// All of it in order, and whether there is more than is wanted.
fn in_order(mut items: Vec<Item>, most: usize) -> (Vec<Item>, bool) {
    let is_cut = items.len() > most;
    items.truncate(most);
    scan::sort(&mut items);
    (items, is_cut)
}

impl Everywhere {
    /// What is below a folder and is wanted, as `scan::search` gives it. None when the names cannot tell it:
    /// then the folder has to be gone through.
    pub fn search_below(&self, path: &Path, query: &Query, shows_hidden: bool, most: usize, is_stopped: &(dyn Fn() -> bool + Sync)) -> Option<First> {
        if !self.is_on.load(Ordering::Relaxed) || !self.is_ready.load(Ordering::Relaxed) {
            return None;
        }
        // Before the names are read: what is put into them in between is then looked at once more, and not missed.
        let is_sure = self.is_sure.load(Ordering::Relaxed);
        let pending = self.news.pending().map(|mut paths| {
            paths.retain(|changed| is_within(&key(&changed.to_string_lossy()), &key(&path.to_string_lossy())));
            paths
        });
        let pending = pending.filter(|paths| paths.len() <= MANY_CHANGES);
        let must_be_few = !is_sure || pending.is_none();
        let hunt = Hunt::new(query);
        let Plan { places, closed, is_cut } = {
            let names = self.names.read().unwrap();
            let top = names.folder_of(path)?;
            let changed: Vec<u32> = pending.iter().flatten().filter_map(|path| names.belongs(path)).map(|(folder, _)| folder).collect();
            plan(&names, top, &hunt, shows_hidden, most, &changed, must_be_few, is_stopped)?
        };

        let search = Search { path, wanted: Wanted::new(query), shows_hidden };
        let end = Instant::now() + PATIENCE;
        let gone = Mutex::new(Vec::new());
        let new = Mutex::new(Vec::new());
        let goes_on = || !is_stopped();
        let look = |place: &Place| -> Seen {
            if is_stopped() || Instant::now() > end {
                return Seen::NotYet;
            }
            if place.is_changed {
                let (items, others) = search.read_whole(place, &goes_on);
                new.lock().unwrap().extend(others);
                return Seen::Sure(items);
            }
            Seen::Items(search.read_found(place, &goes_on, &gone))
        };
        let mut seen: Vec<Seen> = Vec::with_capacity(places.len());
        let mut count = 0;
        for part in places.chunks(PART) {
            if count > most {
                break;
            }
            let has_work = part.iter().any(|place| place.is_changed || place.is_whole || !place.names.is_empty());
            let looks: Vec<Seen> = if has_work { part.par_iter().map(look).collect() } else { part.iter().map(|_| Seen::Items(Vec::new())).collect() };
            count += looks.iter().map(|seen| if let Seen::Items(items) | Seen::Sure(items) = seen { items.len() } else { 0 }).sum::<usize>();
            seen.extend(looks);
        }
        seen.resize_with(places.len(), || Seen::NotYet);
        let gone = gone.into_inner().unwrap();
        if !gone.is_empty() {
            self.news.tell(|heard| heard.paths.extend(gone));
        }

        let items: Vec<Item> = seen.iter().flat_map(|seen| if let Seen::Items(items) | Seen::Sure(items) = seen { &items[..] } else { &[] }).cloned().collect();
        let (items, is_full) = in_order(items, most);
        // With more than are shown, it does not matter which of them are there.
        if is_cut || is_full || is_stopped() {
            return Some(First { items, what: CUT, later: None });
        }
        let new = new.into_inner().unwrap();
        let has_more = !new.is_empty() || !closed.is_empty() || seen.iter().any(|seen| matches!(seen, Seen::NotYet));
        let later = Later {
            path: path.to_path_buf(),
            query: query.clone(),
            shows_hidden,
            most,
            first: items.clone(),
            has_more,
            places,
            seen,
            unknown: new.into_iter().chain(closed).collect(),
            news: self.news.clone(),
        };
        Some(First { items, what: if has_more { MORE } else { 0 }, later: Some(later) })
    }
}

/// The rest of a search, after its first answer.
pub struct Later {
    path: PathBuf,
    query: Query,
    shows_hidden: bool,
    most: usize,
    first: Vec<Item>,
    /// The page was told that more comes.
    has_more: bool,
    places: Vec<Place>,
    seen: Vec<Seen>,
    /// Folders of which nothing is in the table.
    unknown: Vec<String>,
    news: Arc<News>,
}

impl Later {
    /// Compares it with the disk. Gives all that is there, with `CUT` if there is more, or None if the first answer was right or it was ended.
    pub fn finish(self, is_stopped: &(dyn Fn() -> bool + Sync)) -> Option<(Vec<Item>, u32)> {
        let Later { path, query, shows_hidden, most, first, has_more, places, seen, unknown, news } = self;
        let search = Search { path: &path, wanted: Wanted::new(&query), shows_hidden };
        let count = AtomicUsize::new(0);
        let goes_on = || !is_stopped() && count.load(Ordering::Relaxed) <= most;
        let unknown = Mutex::new(unknown);
        let gone = Mutex::new(Vec::new());
        let done: Mutex<HashMap<String, Vec<Item>>> = Mutex::new(HashMap::new());
        let compare = |(place, seen): (Place, Seen)| -> Vec<(Place, Seen)> {
            let read_again = || {
                let (items, others) = search.read_whole(&place, &goes_on);
                unknown.lock().unwrap().extend(others);
                items
            };
            let is_as_known = || walk::modified_of(&search.folder(&place)) == Some(place.modified);
            let items = match seen {
                Seen::Sure(items) => items,
                // To read it tells the same as its time, and more.
                Seen::NotYet if place.is_whole || place.is_changed => read_again(),
                _ if !is_as_known() => read_again(),
                Seen::NotYet => search.read_found(&place, &goes_on, &gone),
                Seen::Items(items) => items,
            };
            if !items.is_empty() {
                count.fetch_add(items.len(), Ordering::Relaxed);
                done.lock().unwrap().insert(place.below, items);
            }
            Vec::new()
        };
        let threads = scan::threads_for(&[]);
        scan::work_off(places.into_iter().zip(seen).collect(), threads, false, &goes_on, &compare);
        let gone = gone.into_inner().unwrap();
        if !gone.is_empty() {
            news.tell(|heard| heard.paths.extend(gone));
        }

        let mut done = done.into_inner().unwrap();
        let unknown = outermost(unknown.into_inner().unwrap());
        let mut is_cut = !goes_on();
        if !unknown.is_empty() && !is_cut {
            // A folder that only has other large letters now was known by its old name.
            let new: Vec<String> = unknown.iter().map(|folder| key(folder)).collect();
            done.retain(|place, _| !new.iter().any(|folder| is_within(&key(place), folder)));
            let room = most.saturating_sub(done.values().map(Vec::len).sum());
            // The folder itself is there, so nothing can be wrong with it.
            let (items, is_full) = scan::search_in(&path, unknown, &search.wanted, shows_hidden, room, is_stopped, &|_, _| {}).unwrap_or_default();
            is_cut = is_full;
            done.entry(String::new()).or_default().extend(items);
        }
        if is_stopped() {
            return None;
        }
        let (items, is_full) = in_order(done.into_values().flatten().collect(), most);
        let what = if is_cut || is_full { CUT } else { 0 };
        (has_more || what != 0 || items != first).then_some((items, what))
    }
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::{items, root};
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// An index that has read a folder, as it is when the app runs.
    fn index(kept: &Path, root: &Path, is_sure: bool) -> Everywhere {
        let all = Everywhere::new(kept.to_path_buf());
        all.load(&[root.to_path_buf()]);
        let roots = all.names.read().unwrap().roots().to_vec();
        walk::walk(&all.names, roots, &|| true, &|| ());
        all.is_ready.store(true, Ordering::Relaxed);
        all.is_sure.store(is_sure, Ordering::Relaxed);
        all
    }

    fn walked(path: &Path, query: &Query, shows_hidden: bool, most: usize) -> (Vec<Item>, u32) {
        scan::search(path, query, shows_hidden, most, &AtomicBool::new(false), &|_, _| {}).unwrap()
    }

    /// The first answer, and what it was in the end.
    fn found(all: &Everywhere, path: &Path, query: &Query, shows_hidden: bool) -> ((Vec<Item>, u32), (Vec<Item>, u32)) {
        let First { items, what, later } = all.search_below(path, query, shows_hidden, 50_000, &|| false).unwrap();
        let end = later.and_then(|later| later.finish(&|| false)).unwrap_or((items.clone(), what));
        ((items, what), end)
    }

    fn write(path: PathBuf, size: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; size]).unwrap();
    }

    fn words(words: &str) -> Query {
        Query { words: words.into(), ..Query::default() }
    }

    fn queries() -> Vec<Query> {
        let of = |words: &str, change: &dyn Fn(&mut Query)| {
            let mut query = self::words(words);
            change(&mut query);
            query
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as f64;
        vec![
            words("part"),
            words("PART 1"),
            words("für"),
            words("GRÖ"),
            words("*.stp"),
            words("gr?ße*"),
            words("new"),
            words("folder"),
            words("nobody has this"),
            of("", &|query| query.extensions = vec!["prt".into(), "pdf".into()]),
            of("", &|query| query.min_size = Some(40.0)),
            of("part", &|query| query.max_size = Some(10.0)),
            of("", &|query| query.is_folders_only = true),
            of("1", &|query| query.is_folders_only = true),
            of("part", &|query| query.since = Some(now - 3_600_000.0)),
            of("part", &|query| query.until = Some(now - 3_600_000.0)),
            of("link", &|_| ()),
            words(""),
        ]
    }

    /// Some thousand files in a few hundred folders, with all that is special about files.
    fn make(root: &Path, other: &Path) {
        let kinds = ["stp", "prt.3", "PDF", "txt", "ipt"];
        let mut seed = 7u64;
        let mut next = |most: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % most
        };
        let mut folders = vec![root.to_path_buf()];
        for n in 0..250 {
            let above = folders[next(folders.len() as u64) as usize].clone();
            let name = match n % 9 {
                0 => format!("Größe {n}"),
                1 => format!("~$hidden {n}"),
                _ => format!("Folder {n}"),
            };
            folders.push(above.join(name));
            fs::create_dir(folders.last().unwrap()).unwrap();
        }
        for n in 0..4_000 {
            let folder = &folders[next(folders.len() as u64) as usize];
            let name = match n % 11 {
                0 => format!("~$part {n}"),
                1 => format!("Teil für {n}"),
                2 => format!("GRÖSSE {n}"),
                _ => format!("Part {n}"),
            };
            fs::write(folder.join(format!("{name}.{}", kinds[next(5) as usize])), vec![b'x'; next(60) as usize]).unwrap();
        }
        write(other.join("part behind a link.stp"), 5);
        link(other, &root.join("link to a folder"));
        // The second one can be in the first one.
        hide(&folders[12]);
        hide(&folders[3]);
    }

    #[cfg(windows)]
    fn link(target: &Path, link: &Path) {
        // Unlike other links, everybody may make this one.
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(target).output().unwrap();
        assert!(made.status.success());
        // And this one not.
        let _ = std::os::windows::fs::symlink_file(target.join("part behind a link.stp"), link.with_file_name("link to a file.stp"));
    }

    #[cfg(not(windows))]
    fn link(target: &Path, link: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
        std::os::unix::fs::symlink(target.join("part behind a link.stp"), link.with_file_name("link to a file.stp")).unwrap();
    }

    #[cfg(windows)]
    fn hide(path: &Path) {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        assert!(unsafe { windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(wide.as_ptr(), 2) } != 0);
    }

    #[cfg(not(windows))]
    fn hide(path: &Path) {
        fs::rename(path, path.with_file_name(format!(".{}", folders::name_of(path)))).unwrap();
    }

    /// Folders to search in: all, one with many below it, a hidden one, and one without any.
    fn places(root: &Path) -> Vec<PathBuf> {
        let all = walked(root, &Query { is_folders_only: true, ..Query::default() }, true, 50_000).0;
        let hidden = all.iter().find(|item| item.flags & HIDDEN != 0).unwrap();
        let usual = all.iter().filter(|item| item.flags & (HIDDEN | LINK) == 0);
        let first = usual.clone().min_by_key(|item| item.name.len()).unwrap();
        let last = usual.max_by_key(|item| item.name.len()).unwrap();
        std::iter::once(root.to_path_buf()).chain([first, last, hidden].map(|item| root.join(&item.name))).collect()
    }

    #[test]
    fn finds_the_same_as_going_through_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        // Not the form that `canonicalize` has on Windows, which no folder of the app has.
        let root = if cfg!(windows) { folder.path().to_path_buf() } else { root }.join("disk");
        fs::create_dir(&root).unwrap();
        make(&root, &folder.path().join("other"));
        let all = index(&folder.path().join("kept"), &root, true);
        for place in places(&root) {
            for query in queries() {
                for shows_hidden in [false, true] {
                    let right = walked(&place, &query, shows_hidden, 50_000);
                    let First { items, what, later } = all.search_below(&place, &query, shows_hidden, 50_000, &|| false).unwrap();
                    let about = || format!("{place:?} {query:?} {shows_hidden}");
                    // The disk may be busy, and then the rest follows.
                    if what == 0 {
                        assert!((items, what) == right, "{}", about());
                        assert!(later.unwrap().finish(&|| false).is_none(), "{}", about());
                    } else {
                        assert!(later.unwrap().finish(&|| false).unwrap() == right, "{}", about());
                    }
                }
            }
        }

        // And now all sorts of changes that nobody told of.
        let usual = |query: &str| -> Vec<PathBuf> {
            let items = walked(&root, &words(query), false, 50_000).0;
            items.into_iter().filter(|item| item.flags & LINK == 0).map(|item| root.join(item.name)).collect()
        };
        for (n, file) in usual("part *.stp").into_iter().enumerate() {
            match n % 7 {
                0 => fs::remove_file(file).unwrap(),
                1 => fs::rename(&file, file.with_file_name(format!("new name of part {n}.stp"))).unwrap(),
                2 => fs::write(file, vec![b'y'; 55]).unwrap(),
                _ => {}
            }
        }
        let mut folders = usual("folder 1*");
        // The deepest first, so that the others are still there.
        folders.sort_by_key(|folder| std::cmp::Reverse(folder.components().count()));
        for (n, folder) in folders.into_iter().enumerate() {
            match n % 6 {
                0 => fs::remove_dir_all(folder).unwrap(),
                1 => fs::rename(&folder, root.join(format!("new folder {n}"))).unwrap(),
                2 => write(folder.join("new/deep/part 1 that is new.stp"), 44),
                3 => fs::rename(&folder, folder.with_file_name(folders::name_of(&folder).to_uppercase())).unwrap(),
                _ => {}
            }
        }
        for place in places(&root).into_iter().filter(|place| all.names.read().unwrap().folder_of(place).is_some()) {
            for query in queries() {
                for shows_hidden in [false, true] {
                    let right = walked(&place, &query, shows_hidden, 50_000);
                    let (_, end) = found(&all, &place, &query, shows_hidden);
                    let names = |found: &(Vec<Item>, u32)| found.0.iter().map(|item| item.name.clone()).collect::<Vec<_>>();
                    assert_eq!(names(&end), names(&right), "{place:?} {query:?} {shows_hidden}");
                    assert!(end == right, "{place:?} {query:?} {shows_hidden}");
                }
            }
        }
    }

    #[test]
    fn says_when_there_is_more_than_is_wanted() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("disk");
        (0..30).for_each(|n| write(root.join(format!("{}/part {n}.stp", n % 3)), n));
        let all = index(&folder.path().join("kept"), &root, true);
        let of = |query: &Query, most: usize| {
            let First { items, what, later } = all.search_below(&root, query, false, most, &|| false).unwrap();
            (items.len(), what, later.is_some())
        };
        assert_eq!((of(&words("part"), 10), of(&words("part"), 30)), ((10, CUT, false), (30, 0, true)));
        let large = Query { min_size: Some(20.0), ..Query::default() };
        assert_eq!((of(&large, 9), of(&large, 10)), ((9, CUT, false), (10, 0, true)));
        // What came since then is counted, too.
        write(root.join("3/part 99.stp"), 1);
        let later = all.search_below(&root, &words("part"), false, 30, &|| false).unwrap().later.unwrap();
        let (items, what) = later.finish(&|| false).unwrap();
        assert_eq!((items.len(), what), (30, CUT));
        let later = all.search_below(&root, &words("part"), false, 40, &|| false).unwrap().later.unwrap();
        assert!(later.finish(&|| true).is_none());
    }

    #[test]
    fn knows_when_it_cannot_tell() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("disk");
        for n in 0..FEW_FOLDERS + 10 {
            fs::create_dir_all(root.join(format!("all/{n}"))).unwrap();
        }
        write(root.join("all/3/part.stp"), 1);
        let all = index(&folder.path().join("kept"), &root, false);
        let has_answer = |path: &Path| all.search_below(path, &words("part"), false, 100, &|| false).is_some();
        // While it is not sure, it only tells what it can compare with the disk.
        assert!(!has_answer(&root) && has_answer(&root.join("all/3")));
        all.is_sure.store(true, Ordering::Relaxed);
        assert!(has_answer(&root) && !has_answer(&root.join("gone")) && !has_answer(folder.path()));

        // What was heard a moment ago and is not in the names yet.
        let new = root.join("all/77/part 2.stp");
        write(new.clone(), 1);
        write(root.join("all/78/new/part 3.stp"), 1);
        fs::remove_file(root.join("all/3/part.stp")).unwrap();
        let names = |items: &[Item]| items.iter().map(|item| folders::name_of(Path::new(&item.name))).collect::<Vec<_>>();
        assert!(names(&found(&all, &root, &words("part"), false).0 .0).is_empty());
        all.news.tell(|heard| heard.paths.extend([new, root.join("all/78/new")]));
        let (first, end) = found(&all, &root, &words("part"), false);
        assert_eq!((names(&first.0), first.1), (vec!["part 2.stp".to_string()], MORE));
        assert_eq!((names(&end.0), end.1), (vec!["part 2.stp".to_string(), "part 3.stp".into()], 0));
        // Also while it is being looked up.
        drop(all.news.wait(Duration::ZERO));
        assert_eq!(names(&found(&all, &root, &words("part"), false).0 .0), ["part 2.stp"]);

        all.news.tell(|heard| heard.is_lost = true);
        assert!(!has_answer(&root) && has_answer(&root.join("all/3")));
        all.is_ready.store(false, Ordering::Relaxed);
        assert!(!has_answer(&root.join("all/3")));
    }

    #[test]
    fn looks_into_what_the_names_leave_out() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("disk");
        let left_out = if cfg!(windows) { "Windows/WinSxS" } else { "System" };
        write(root.join(left_out).join("deep/part 1.stp"), 1);
        write(root.join("part 2.stp"), 1);
        let all = index(&folder.path().join("kept"), &root, true);
        let (first, end) = found(&all, &root, &words("part"), false);
        assert_eq!((first.0.len(), first.1), (1, MORE));
        assert!(end == walked(&root, &words("part"), false, 100) && end.0.len() == 2);
        assert!(all.search_below(&root.join(left_out), &words("part"), false, 100, &|| false).is_none());
    }

    /// Only the names, as so many files would take minutes to make.
    #[test]
    fn is_quick_with_many_names() {
        let mut names = Names::default();
        names.set_roots(&[root()]);
        let top = names.roots()[0];
        let halves = names.fill(top, 1, &items(&["left/", "right/"])).come;
        let folders: Vec<(String, u8)> = (0..1_500).map(|i| (format!("folder {i}"), FOLDER)).collect();
        for (side, half) in halves.iter().enumerate() {
            for (place, folder) in names.fill(*half, 1, &folders).come.into_iter().enumerate() {
                let files: Vec<(String, u8)> = (0..100).map(|i| (format!("Drawing {side}-{place}-{i} of the machine.sldprt"), 0)).collect();
                names.fill(folder, 1, &files);
            }
        }
        assert_eq!(names.len(), 303_003);
        for (text, folder, wanted) in [("drawing 1-77-5", halves[1], 1), ("drawing 1-77-5", halves[0], 0), ("machine", halves[0], 110), ("machine", top, 110), ("drawing 1-77-50", top, 1), ("nobody", top, 0)] {
            let query = words(text);
            let hunt = Hunt::new(&query);
            let started = Instant::now();
            let plan = plan(&names, folder, &hunt, false, 10_000, &[], false, &|| false).unwrap();
            let time = started.elapsed();
            println!("{text} in {}: {time:?}", names.folder_path(folder));
            // With a hundred files in each folder, no more are needed for the 10,000 that are shown.
            let count = plan.places.iter().filter(|place| place.is_whole || !place.names.is_empty()).count();
            assert_eq!((count, plan.is_cut), (wanted, wanted == 110), "{text}");
            // Without the help of the compiler, and beside other tests.
            assert!(time.as_millis() < 6_000, "{text}: {time:?}");
        }
    }
}
