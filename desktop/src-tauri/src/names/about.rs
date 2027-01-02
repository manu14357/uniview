//! What the index does not know of the files that are shown: their sizes and times. Each one is asked for on the disk,
//! and who is not there any more is found out by that, too.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rayon::prelude::*;

use super::hunt::Hunt;
use crate::folders::{self, Entry};
use crate::item::{Item, FOLDER, HIDDEN, LINK, ONLINE, READ_ONLY};

/// A disk that sleeps does not hold up the names: after this time they come without sizes and times.
const PATIENCE: Duration = Duration::from_millis(120);
/// When the size or the time is asked for, more files have to be looked at than are shown.
const LONGER: Duration = Duration::from_millis(1500);
/// So many at a time.
const PART: usize = 256;

pub struct Hit {
    pub path: String,
    pub flags: u8,
}

#[derive(Default)]
pub struct Read {
    pub entries: Vec<Entry>,
    /// These are not there any more.
    pub gone: Vec<PathBuf>,
    /// Not all of them were looked at.
    pub is_cut: bool,
}

enum Look {
    Is(Entry),
    Gone(PathBuf),
    NotWanted,
    /// There was no time for it.
    Late,
}

fn entry(hit: &Hit, item: Item) -> Entry {
    let path = PathBuf::from(&hit.path);
    let has = |flag: u8| (hit.flags | item.flags) & flag != 0;
    Entry {
        name: folders::name_of(&path),
        is_folder: has(FOLDER),
        size: item.size,
        modified: item.modified,
        created: (item.created > 0).then_some(item.created),
        is_hidden: has(HIDDEN),
        is_link: has(LINK),
        is_read_only: has(READ_ONLY),
        is_online: has(ONLINE),
        path,
    }
}

fn look(hit: &Hit, hunt: &Hunt, end: Instant) -> Look {
    // Without numbers the page asks for them once the file is on the screen.
    let unknown = || if hunt.has_conditions { Look::Late } else { Look::Is(entry(hit, Item::default())) };
    if Instant::now() > end {
        return unknown();
    }
    match fs::symlink_metadata(&hit.path) {
        Ok(about) => {
            let mut item = folders::described(String::new(), &about);
            item.flags |= hit.flags & FOLDER;
            if hunt.has_rest(&item) { Look::Is(entry(hit, item)) } else { Look::NotWanted }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Look::Gone(hit.path.clone().into()),
        Err(_) => unknown(),
    }
}

/// The first `most` of these that are wanted, in the same order.
pub fn read(hits: &[Hit], hunt: &Hunt, most: usize, is_stopped: &(dyn Fn() -> bool + Sync)) -> Read {
    let end = Instant::now() + if hunt.has_conditions { LONGER } else { PATIENCE };
    let mut all = Read::default();
    let mut looked = 0;
    for part in hits.chunks(PART) {
        if all.entries.len() >= most || is_stopped() || (hunt.has_conditions && Instant::now() > end) {
            break;
        }
        looked += part.len();
        let looks: Vec<Look> = part.par_iter().map(|hit| look(hit, hunt, end)).collect();
        for look in looks {
            match look {
                Look::Is(entry) => all.entries.push(entry),
                Look::Gone(path) => all.gone.push(path),
                Look::NotWanted => {}
                Look::Late => all.is_cut = true,
            }
        }
    }
    all.is_cut |= looked < hits.len() || all.entries.len() > most;
    all.entries.truncate(most);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Query;

    #[test]
    fn reads_what_is_shown_and_finds_what_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let hit = |name: &str, flags: u8| Hit { path: folder.path().join(name).to_string_lossy().into_owned(), flags };
        fs::write(folder.path().join("small.txt"), "12").unwrap();
        fs::write(folder.path().join("large.txt"), "1234567").unwrap();
        fs::create_dir(folder.path().join("sub")).unwrap();
        let hits = [hit("small.txt", 0), hit("gone.txt", 0), hit("sub", FOLDER), hit("large.txt", 0)];
        let query = Query::default();
        let read_all = read(&hits, &Hunt::new(&query), 10, &|| false);
        let sizes: Vec<(&str, u64)> = read_all.entries.iter().map(|entry| (entry.name.as_str(), entry.size)).collect();
        assert_eq!(sizes, [("small.txt", 2), ("sub", 0), ("large.txt", 7)]);
        assert!(read_all.entries[1].is_folder && read_all.entries[0].modified > 0 && !read_all.is_cut);
        assert_eq!(read_all.gone, [folder.path().join("gone.txt")]);

        let query = Query { min_size: Some(5.0), ..Query::default() };
        let large = read(&hits, &Hunt::new(&query), 10, &|| false);
        assert_eq!(large.entries.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>(), ["large.txt"]);
        let query = Query::default();
        let first = read(&hits, &Hunt::new(&query), 1, &|| false);
        assert!(first.entries.len() == 1 && first.is_cut);
    }
}
