//! The names of millions of files with little memory: one long text with all of them, and a few numbers for each.
//! The files of a folder are mostly side by side, so a folder only has to know where they begin.

use std::collections::HashMap;
use std::path::{Component, Path, MAIN_SEPARATOR, MAIN_SEPARATOR_STR};

use crate::item::{FOLDER, HIDDEN, LINK};

/// Beside the flags of `item`: it is not there any more, and its name only still takes room.
pub const GONE: u8 = 0x80;
/// Above the root of a disk.
pub const NOTHING: u32 = u32::MAX;
/// Places in the text are kept in 32 bits.
const MOST_TEXT: usize = u32::MAX as usize - 1;
/// From so many names that are gone on, it can be worth it to make a new table.
const MANY_GONE: usize = 10_000;

/// Folders of the system that nobody searches, from the root of a disk on and in small letters.
/// On macOS other disks are in `Volumes`, and a network drive could be one of them.
#[cfg(windows)]
const LEFT_OUT: &[&str] = &[
    "$recycle.bin", "system volume information", "$windows.~bt", "$windows.~ws", "$winreagent", "windows/winsxs", "windows/servicing",
];
#[cfg(not(windows))]
const LEFT_OUT: &[&str] = &[
    "system", "volumes", "network", "dev", "proc", "sys", "cores", "net", "private/var", ".spotlight-v100", ".fseventsd", ".documentrevisions-v100",
    ".temporaryitems", ".trashes", ".vol", ".mobilebackups",
];

#[derive(Debug, Clone)]
pub struct Folder {
    /// When something in it changed last, as it was right before it was read: in nanoseconds since 1970,
    /// or 0 when it was not read yet.
    pub modified: u64,
    pub name: u32,
    pub parent: u32,
    /// The names that are in it and side by side. Those that came later are in `Names::later`.
    first: u32,
    count: u32,
    /// How many folders are above it.
    depth: u16,
    /// It or a folder above it is hidden.
    is_hidden: bool,
    /// What is in it is left out.
    pub is_closed: bool,
}

pub struct Names {
    /// All names, each ended by a zero byte.
    text: Vec<u8>,
    /// Where each name begins, and at last where the next one will.
    starts: Vec<u32>,
    /// The folder that each is in.
    parents: Vec<u32>,
    flags: Vec<u8>,
    /// In the order of their names.
    folders: Vec<Folder>,
    roots: Vec<u32>,
    /// What came into a folder after it was read.
    later: HashMap<u32, Vec<u32>>,
    gone: usize,
    gone_folders: usize,
    /// How many names came and went since this was set to 0.
    pub changes: usize,
}

/// Folders that came into a folder, and those that are gone from it. What was in the latter is still there:
/// they get a new place by `adopt`, or an end by `strike`.
#[derive(Debug, Default)]
pub struct Change {
    pub come: Vec<u32>,
    pub gone: Vec<u32>,
}

/// A name in a folder as it is given, and one that only differs in large and small letters.
struct Child {
    exact: Option<u32>,
    alike: Option<u32>,
}

/// More room in small steps: doubling would waste half of the memory.
fn grow<T>(list: &mut Vec<T>, more: usize) {
    if list.capacity() - list.len() < more {
        list.reserve_exact(more.max(list.len() / 8).max(1024));
    }
}

fn is_same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || (!a.is_ascii() && a.to_lowercase() == b.to_lowercase())
}

/// A folder that can be looked into: links can lead back.
fn is_open(flags: u8) -> bool {
    flags & (FOLDER | LINK | GONE) == FOLDER
}

impl Default for Names {
    fn default() -> Self {
        Self {
            text: Vec::new(),
            starts: vec![0],
            parents: Vec::new(),
            flags: Vec::new(),
            folders: Vec::new(),
            roots: Vec::new(),
            later: HashMap::new(),
            gone: 0,
            gone_folders: 0,
            changes: 0,
        }
    }
}

// ── Looking ────────────────────────────────────────────────────────────────

impl Names {
    /// The names that are there.
    pub fn len(&self) -> usize {
        self.flags.len() - self.gone
    }

    pub fn folder_count(&self) -> usize {
        self.folders.len() - self.gone_folders
    }

    /// The numbers that names have, with those that are gone.
    pub fn slots(&self) -> usize {
        self.flags.len()
    }

    /// What it takes in memory, without the little that `later` has.
    pub fn bytes(&self) -> usize {
        self.text.capacity() + (self.starts.capacity() + self.parents.capacity()) * 4 + self.flags.capacity() + self.folders.capacity() * std::mem::size_of::<Folder>()
    }

    pub fn text(&self) -> &[u8] {
        &self.text
    }

    pub fn start(&self, at: usize) -> usize {
        self.starts[at] as usize
    }

    pub fn name_bytes(&self, at: usize) -> &[u8] {
        &self.text[self.start(at)..self.start(at + 1) - 1]
    }

    pub fn name(&self, at: u32) -> &str {
        std::str::from_utf8(self.name_bytes(at as usize)).unwrap_or_default()
    }

    /// A drive, which has no folder above.
    pub fn is_root(&self, at: usize) -> bool {
        self.parents[at] == NOTHING
    }

    pub fn flags(&self, at: usize) -> u8 {
        self.flags[at]
    }

    pub fn folder(&self, folder: u32) -> &Folder {
        &self.folders[folder as usize]
    }

    pub fn roots(&self) -> &[u32] {
        &self.roots
    }

    /// How many folders are above a name, and whether it is in a hidden place.
    pub fn place(&self, at: usize) -> (u16, bool) {
        let is_hidden = self.flags[at] & HIDDEN != 0;
        self.folders.get(self.parents[at] as usize).map_or((0, is_hidden), |above| (above.depth.saturating_add(1), is_hidden || above.is_hidden))
    }

    pub fn path(&self, at: u32) -> String {
        let mut pieces = vec![self.name(at)];
        let mut above = self.parents[at as usize];
        while let Some(folder) = self.folders.get(above as usize) {
            pieces.push(self.name(folder.name));
            above = folder.parent;
        }
        let mut path = String::with_capacity(pieces.iter().map(|piece| piece.len() + 1).sum());
        for piece in pieces.iter().rev() {
            // The root of a disk ends with a separator already.
            if !path.is_empty() && !path.ends_with(MAIN_SEPARATOR) {
                path.push(MAIN_SEPARATOR);
            }
            path.push_str(piece);
        }
        path
    }

    pub fn folder_path(&self, folder: u32) -> String {
        self.path(self.folder(folder).name)
    }

    /// What is in a folder now.
    fn children(&self, folder: u32) -> impl Iterator<Item = u32> + '_ {
        let Folder { first, count, .. } = *self.folder(folder);
        let later = self.later.get(&folder).into_iter().flatten().copied();
        (first..first + count).chain(later).filter(move |at| self.flags[*at as usize] & GONE == 0)
    }

    /// The folder that has this name. None for files and links.
    fn folder_at(&self, at: u32) -> Option<u32> {
        if self.flags[at as usize] & (FOLDER | LINK) != FOLDER {
            return None;
        }
        self.folders.binary_search_by_key(&at, |folder| folder.name).ok().map(|found| found as u32)
    }

    pub fn is_there(&self, folder: u32) -> bool {
        self.flags[self.folder(folder).name as usize] & GONE == 0
    }

    /// The folder with this name in another one.
    pub fn folder_named(&self, folder: u32, name: &str) -> Option<u32> {
        self.child(folder, name).exact.and_then(|at| self.folder_at(at))
    }

    /// The folders in a folder that can be looked into, with their names.
    pub fn folders_in(&self, folder: u32) -> Vec<(u32, String)> {
        let open = self.children(folder).filter_map(|at| self.folder_at(at)).filter(|below| !self.folder(*below).is_closed);
        open.map(|below| (below, self.name(self.folder(below).name).to_string())).collect()
    }

    /// The folders that were found and not yet read. Of those inside of each other only the outer ones, which lead to the others.
    pub fn unread(&self) -> Vec<u32> {
        let has_time = |folder: u32| self.folders.get(folder as usize).is_none_or(|above| above.modified != 0);
        let is_unread = |folder: &Folder| folder.modified == 0 && !folder.is_closed && self.flags[folder.name as usize] & GONE == 0 && has_time(folder.parent);
        self.folders.iter().zip(0..).filter(|(folder, _)| is_unread(folder)).map(|(_, at)| at).collect()
    }

    fn child(&self, folder: u32, name: &str) -> Child {
        let mut alike = None;
        for at in self.children(folder) {
            let own = self.name_bytes(at as usize);
            if own == name.as_bytes() {
                return Child { exact: Some(at), alike: None };
            }
            // Large and small letters can differ in length, but not those of ASCII.
            if alike.is_none() && (own.len() == name.len() || !name.is_ascii()) && is_same(self.name(at), name) {
                alike = Some(at);
            }
        }
        Child { exact: None, alike }
    }

    /// Where a path that changed has its place: the last folder above it that is known, and what is missing in that one.
    /// That is the name of the path itself, or of a folder above it that is new. None when it is left out.
    pub fn belongs(&self, path: &Path) -> Option<(u32, String)> {
        let below = |root: &u32| Some((*root, path.strip_prefix(self.name(self.folder(*root).name)).ok()?));
        let (mut folder, rest) = self.roots.iter().filter_map(below).min_by_key(|(_, rest)| rest.as_os_str().len())?;
        let mut pieces = rest.components().filter_map(|piece| match piece {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        });
        let mut name = pieces.next()?;
        loop {
            if self.folder(folder).is_closed {
                return None;
            }
            let Some(next) = pieces.next() else { return Some((folder, name)) };
            let Child { exact, alike } = self.child(folder, &name);
            let Some(known) = exact.or(alike) else { return Some((folder, name)) };
            // What is behind a link, or in a file that is a folder now.
            let Some(below) = self.folder_at(known) else { return Some((folder, name)) };
            folder = below;
            name = next;
        }
    }
}

/// What is below a folder.
pub struct Below {
    /// For each folder of the table whether it is that one or below it.
    marks: Vec<u8>,
    /// How many these are.
    pub count: usize,
    /// Folders below it whose files are not in the table.
    pub closed: Vec<u32>,
}

const NOT_KNOWN: u8 = 0;
const INSIDE: u8 = 1;
const OUTSIDE: u8 = 2;

impl Below {
    pub fn has(&self, folder: u32) -> bool {
        self.marks.get(folder as usize) == Some(&INSIDE)
    }

    pub fn folders(&self) -> impl Iterator<Item = u32> + '_ {
        (0..).zip(&self.marks).filter(|(_, mark)| **mark == INSIDE).map(|(folder, _)| folder)
    }
}

impl Names {
    /// The folder at a path. None if it is not known, left out, or behind a link.
    pub fn folder_of(&self, path: &Path) -> Option<u32> {
        let is_root = |root: &&u32| path == Path::new(self.name(self.folder(**root).name));
        let found = match self.roots.iter().find(is_root) {
            Some(root) => *root,
            None => {
                let (above, name) = self.belongs(path)?;
                // For something deeper in a folder that is not known, this is the name of that one.
                if *name != *path.file_name()?.to_string_lossy() || Path::new(&self.folder_path(above)).components().count() + 1 != path.components().count() {
                    return None;
                }
                let Child { exact, alike } = self.child(above, &name);
                self.folder_at(exact.or(alike)?)?
            }
        };
        (!self.folder(found).is_closed && self.is_there(found)).then_some(found)
    }

    /// Marks all folders below one, in one go over the folders. Hidden ones are only looked for from that one on:
    /// it can be in a hidden place itself.
    pub fn below(&self, top: u32, shows_hidden: bool) -> Below {
        let mut marks = vec![NOT_KNOWN; self.folders.len()];
        let mut closed = Vec::new();
        let mut count = 1;
        marks[top as usize] = INSIDE;
        // The way up from a folder, until one of which it is known.
        let mut way = Vec::new();
        for start in 0..self.folders.len() as u32 {
            let mut at = start;
            let mut mark = loop {
                match marks.get(at as usize) {
                    None => break OUTSIDE,
                    Some(&NOT_KNOWN) => {
                        way.push(at);
                        at = self.folder(at).parent;
                    }
                    Some(known) => break *known,
                }
            };
            while let Some(at) = way.pop() {
                let own = self.folder(at);
                let flags = self.flags[own.name as usize];
                if mark == INSIDE && (flags & GONE != 0 || (flags & HIDDEN != 0 && !shows_hidden)) {
                    mark = OUTSIDE;
                }
                if mark == INSIDE && own.is_closed {
                    closed.push(at);
                    mark = OUTSIDE;
                }
                count += usize::from(mark == INSIDE);
                marks[at as usize] = mark;
            }
        }
        Below { marks, count, closed }
    }

    pub fn parent(&self, at: usize) -> u32 {
        self.parents[at]
    }

    /// The path of a folder from one above it on. Empty for that one itself.
    pub fn path_below(&self, folder: u32, top: u32) -> String {
        let mut pieces = Vec::new();
        let mut at = folder;
        while let Some(own) = self.folders.get(at as usize).filter(|_| at != top) {
            pieces.push(self.name(own.name));
            at = own.parent;
        }
        pieces.reverse();
        pieces.join(MAIN_SEPARATOR_STR)
    }

    /// The names of all folders in a folder, also of those that are left out.
    pub fn names_of_folders(&self, folder: u32) -> Vec<String> {
        self.children(folder).filter(|at| is_open(self.flags[*at as usize])).map(|at| self.name(at).to_string()).collect()
    }

    /// How many names were in a folder when it was read.
    pub fn count_in(&self, folder: u32) -> usize {
        self.folder(folder).count as usize
    }
}

// ── Changing ───────────────────────────────────────────────────────────────

impl Names {
    /// Adds a name, and gives the number of the folder if it is one.
    fn push(&mut self, name: &str, parent: u32, flags: u8) -> Option<u32> {
        if name.is_empty() || self.text.len() + name.len() > MOST_TEXT {
            return None;
        }
        let at = self.flags.len() as u32;
        grow(&mut self.text, name.len() + 1);
        self.text.extend_from_slice(name.as_bytes());
        self.text.push(0);
        grow(&mut self.starts, 1);
        self.starts.push(self.text.len() as u32);
        grow(&mut self.parents, 1);
        self.parents.push(parent);
        grow(&mut self.flags, 1);
        self.flags.push(flags & (FOLDER | HIDDEN | LINK));
        self.changes += 1;
        if !is_open(flags) {
            return None;
        }
        let is_hidden = flags & HIDDEN != 0;
        let (depth, is_hidden) = self.folders.get(parent as usize).map_or((0, is_hidden), |above| (above.depth.saturating_add(1), is_hidden || above.is_hidden));
        let is_closed = self.is_left_out(name, parent, depth);
        grow(&mut self.folders, 1);
        self.folders.push(Folder { modified: 0, name: at, parent, first: 0, count: 0, depth, is_hidden, is_closed });
        Some(self.folders.len() as u32 - 1)
    }

    fn is_left_out(&self, name: &str, parent: u32, depth: u16) -> bool {
        let small = name.to_lowercase();
        match depth {
            1 => LEFT_OUT.contains(&small.as_str()),
            2 => LEFT_OUT.contains(&format!("{}/{small}", self.name(self.folder(parent).name).to_lowercase()).as_str()),
            _ => false,
        }
    }

    /// Adds a name to a folder that was read before.
    fn add(&mut self, folder: u32, name: &str, flags: u8) -> Option<u32> {
        let at = self.flags.len();
        let made = self.push(name, folder, flags);
        if self.flags.len() > at {
            self.later.entry(folder).or_default().push(at as u32);
        }
        made
    }

    /// Takes a name away, and gives the number of the folder if it was one.
    fn drop_name(&mut self, at: u32) -> Option<u32> {
        let folder = self.folder_at(at);
        self.flags[at as usize] |= GONE;
        self.gone += 1;
        self.gone_folders += usize::from(folder.is_some());
        self.changes += 1;
        folder
    }

    /// Takes the flags that a name has now. False if it is a file now and was a folder, or the other way round.
    fn refresh(&mut self, at: u32, flags: u8) -> bool {
        let before = self.flags[at as usize];
        let flags = flags & (FOLDER | HIDDEN | LINK);
        if (before ^ flags) & (FOLDER | LINK) != 0 {
            return false;
        }
        if before != flags {
            self.flags[at as usize] = flags;
            self.changes += 1;
            if let Some(folder) = self.folder_at(at) {
                self.settle(folder);
            }
        }
        true
    }

    /// Takes what was read in a folder. `modified`: its time right before that.
    pub fn fill(&mut self, folder: u32, modified: u64, items: &[(String, u8)]) -> Change {
        let mut change = Change::default();
        let first = self.flags.len() as u32;
        let own = &mut self.folders[folder as usize];
        own.modified = modified;
        if own.count == 0 && !self.later.contains_key(&folder) {
            own.first = first;
            for (name, flags) in items {
                change.come.extend(self.push(name, folder, *flags));
            }
            self.folders[folder as usize].count = self.flags.len() as u32 - first;
            return change;
        }
        let mut wanted: HashMap<&str, u8> = items.iter().map(|(name, flags)| (name.as_str(), *flags)).collect();
        let before: Vec<u32> = self.children(folder).collect();
        for at in before {
            let flags = wanted.get(self.name(at)).copied();
            if flags.is_some_and(|flags| self.refresh(at, flags)) {
                wanted.remove(self.name(at));
            } else {
                change.gone.extend(self.drop_name(at));
            }
        }
        for (name, flags) in items {
            if wanted.remove(name.as_str()).is_some() {
                change.come.extend(self.add(folder, name, *flags));
            }
        }
        change
    }

    /// Takes what some names in a folder are now, or that they are gone. None, and nothing is changed, when the whole folder
    /// has to be read: with another name that is the same in small letters, it is not known which of the two is there.
    pub fn set(&mut self, folder: u32, seen: &[(String, Option<u8>)]) -> Option<Change> {
        let known: Vec<Child> = seen.iter().map(|(name, _)| self.child(folder, name)).collect();
        if known.iter().zip(seen).any(|(child, (_, now))| now.is_some() && child.exact.is_none() && child.alike.is_some()) {
            return None;
        }
        let mut change = Change::default();
        for (Child { exact, .. }, (name, now)) in known.into_iter().zip(seen) {
            let is_kept = exact.is_some_and(|at| now.is_some_and(|flags| self.refresh(at, flags)));
            if is_kept {
                continue;
            }
            if let Some(at) = exact {
                change.gone.extend(self.drop_name(at));
            }
            if let Some(flags) = now {
                change.come.extend(self.add(folder, name, *flags));
            }
        }
        Some(change)
    }

    /// Ends all that was in a folder that is gone.
    pub fn strike(&mut self, folder: u32) {
        let mut waiting = vec![folder];
        while let Some(folder) = waiting.pop() {
            let below: Vec<u32> = self.children(folder).collect();
            for at in below {
                waiting.extend(self.drop_name(at));
            }
            self.empty(folder);
        }
    }

    fn empty(&mut self, folder: u32) {
        let own = &mut self.folders[folder as usize];
        (own.first, own.count, own.modified) = (0, 0, 0);
        self.later.remove(&folder);
    }

    /// Gives what was in a folder that is gone to a new one: it has another name or place now.
    pub fn adopt(&mut self, from: u32, to: u32) {
        let below: Vec<u32> = self.children(from).collect();
        for at in below {
            self.parents[at as usize] = to;
            if let Some(folder) = self.folder_at(at) {
                self.folders[folder as usize].parent = to;
            }
        }
        let Folder { modified, first, count, .. } = *self.folder(from);
        let own = &mut self.folders[to as usize];
        (own.modified, own.first, own.count) = (modified, first, count);
        if let Some(later) = self.later.remove(&from) {
            self.later.insert(to, later);
        }
        self.empty(from);
        self.settle(to);
    }

    /// Says anew how deep a folder and all below it are, and whether they are hidden.
    fn settle(&mut self, folder: u32) {
        let mut waiting = vec![folder];
        while let Some(at) = waiting.pop() {
            let Folder { name, parent, .. } = *self.folder(at);
            let (depth, is_hidden) = self.place(name as usize);
            let is_closed = self.is_left_out(self.name(name), parent, depth);
            let own = &mut self.folders[at as usize];
            (own.depth, own.is_hidden, own.is_closed) = (depth, is_hidden, is_closed);
            let below: Vec<u32> = self.children(at).filter_map(|at| self.folder_at(at)).collect();
            waiting.extend(below);
        }
    }

    /// Leaves only these disks, and adds those that are new. True if there is one.
    pub fn set_roots(&mut self, wanted: &[String]) -> bool {
        let before = std::mem::take(&mut self.roots);
        for root in before {
            let name = self.folder(root).name;
            if wanted.iter().any(|wanted| wanted == self.name(name)) {
                self.roots.push(root);
            } else {
                self.drop_name(name);
                self.strike(root);
            }
        }
        let known: Vec<String> = self.roots.iter().map(|root| self.name(self.folder(*root).name).to_string()).collect();
        let added: Vec<&String> = wanted.iter().filter(|root| !known.contains(root)).collect();
        for root in &added {
            let made = self.push(root, NOTHING, FOLDER);
            self.roots.extend(made);
        }
        !added.is_empty()
    }

    /// Forgets when the folders were read, so that all of them are read again. Their names stay until then.
    pub fn mark_unread(&mut self) {
        self.folders.iter_mut().for_each(|folder| folder.modified = 0);
    }

    pub fn needs_repacking(&self) -> bool {
        self.gone > MANY_GONE && self.gone * 4 > self.flags.len()
    }

    /// A new table without the names that are gone, where the files of each folder are side by side again.
    pub fn repacked(&self) -> Self {
        let mut new = Self::default();
        new.text.reserve_exact(self.text.len() - self.text.len() / 8);
        // The folders get their new numbers in this order.
        let mut order = Vec::with_capacity(self.folder_count());
        for root in &self.roots {
            let made = new.push(self.name(self.folder(*root).name), NOTHING, FOLDER);
            new.roots.extend(made);
            order.push(*root);
        }
        let mut next = 0;
        while let Some(folder) = order.get(next).copied() {
            let first = new.flags.len() as u32;
            for at in self.children(folder) {
                if new.push(self.name(at), next as u32, self.flags[at as usize]).is_some() {
                    order.extend(self.folder_at(at));
                }
            }
            let own = &mut new.folders[next];
            (own.modified, own.first, own.count) = (self.folder(folder).modified, first, new.flags.len() as u32 - first);
            next += 1;
        }
        new.changes = self.changes;
        new
    }
}

// ── As bytes, for a file ───────────────────────────────────────────────────

/// Goes through the bytes of a file, and gives None at its end.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(taken)
    }

    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn time(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// The flags, the name, and a zero byte.
    fn named(&mut self) -> Option<(u8, &'a str)> {
        let flags = self.take(1)?[0];
        let length = memchr::memchr(0, self.bytes.get(self.at..)?)?;
        let name = std::str::from_utf8(self.take(length)?).ok()?;
        self.at += 1;
        Some((flags, name))
    }
}

impl Names {
    /// The roots, and then for each folder its time and what is in it. The folders come in the order in which they are
    /// named before, so none has to say which one it is. All numbers are little-endian.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.text.len() + self.flags.len() + self.folders.len() * 12 + 64);
        let add = |out: &mut Vec<u8>, at: u32| {
            out.push(self.flags[at as usize]);
            out.extend_from_slice(self.name_bytes(at as usize));
            out.push(0);
        };
        out.extend_from_slice(&(self.roots.len() as u32).to_le_bytes());
        self.roots.iter().for_each(|root| add(&mut out, self.folder(*root).name));
        let mut order = self.roots.clone();
        let mut next = 0;
        while let Some(folder) = order.get(next).copied() {
            next += 1;
            out.extend_from_slice(&self.folder(folder).modified.to_le_bytes());
            let place = out.len();
            out.extend_from_slice(&[0; 4]);
            let mut count = 0u32;
            for at in self.children(folder) {
                add(&mut out, at);
                order.extend(self.folder_at(at));
                count += 1;
            }
            out[place..place + 4].copy_from_slice(&count.to_le_bytes());
        }
        out
    }

    /// None if these are not the bytes that `to_bytes` gave.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader { bytes, at: 0 };
        let mut names = Self::default();
        names.text.reserve_exact(bytes.len() - bytes.len() / 16);
        for _ in 0..reader.number()? {
            let (flags, name) = reader.named()?;
            let root = names.push(name, NOTHING, flags)?;
            names.roots.push(root);
        }
        let mut next = 0;
        while next < names.folders.len() {
            let modified = reader.time()?;
            let first = names.flags.len() as u32;
            for _ in 0..reader.number()? {
                let (flags, name) = reader.named()?;
                names.push(name, next as u32, flags);
            }
            let own = &mut names.folders[next];
            (own.modified, own.first, own.count) = (modified, first, names.flags.len() as u32 - first);
            next += 1;
        }
        names.changes = 0;
        (reader.at == bytes.len()).then_some(names)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn items(names: &[&str]) -> Vec<(String, u8)> {
        names.iter().map(|name| name.strip_suffix('/').map_or((name.to_string(), 0), |name| (name.to_string(), FOLDER))).collect()
    }

    pub fn root() -> String {
        if cfg!(windows) { "X:\\".into() } else { "/".into() }
    }

    /// A path in the root of the tests, with `/` in it.
    pub fn at(path: &str) -> String {
        format!("{}{}", root(), path.replace('/', std::path::MAIN_SEPARATOR_STR))
    }

    pub fn paths(names: &Names) -> Vec<String> {
        let mut paths: Vec<String> = (0..names.slots() as u32).filter(|at| names.flags[*at as usize] & GONE == 0).map(|at| names.path(at)).collect();
        paths.sort();
        assert_eq!(paths.len(), names.len());
        paths
    }

    /// `a/b/one.txt`, `a/b/two.txt`, `a/three.txt`, `c/`, and the numbers of `a`, `c` and `b`.
    pub fn small() -> (Names, [u32; 3]) {
        let mut names = Names::default();
        assert!(names.set_roots(&[root()]));
        let root = names.roots()[0];
        let [a, c] = names.fill(root, 1, &items(&["a/", "c/"])).come[..] else { panic!() };
        let [b] = names.fill(a, 2, &items(&["b/", "three.txt"])).come[..] else { panic!() };
        names.fill(b, 3, &items(&["one.txt", "two.txt"]));
        names.fill(c, 4, &[]);
        (names, [a, c, b])
    }

    #[test]
    fn knows_the_paths() {
        let (names, [a, ..]) = small();
        assert_eq!(paths(&names), [root(), at("a"), at("a/b"), at("a/b/one.txt"), at("a/b/two.txt"), at("a/three.txt"), at("c")]);
        assert_eq!((names.len(), names.folder_count(), names.folder_path(a)), (7, 4, at("a")));
        assert!(names.unread().is_empty());
    }

    #[test]
    fn takes_what_changed_in_a_folder() {
        let (mut names, [a, _, b]) = small();
        let change = names.fill(a, 5, &items(&["three.txt", "new/", "b"]));
        assert_eq!((change.come.len(), &change.gone), (1, &vec![b]));
        names.strike(b);
        assert_eq!(paths(&names), [root(), at("a"), at("a/b"), at("a/new"), at("a/three.txt"), at("c")]);
        assert_eq!(names.unread(), change.come);
        // The same again changes nothing.
        let before = names.changes;
        let again = names.fill(a, 6, &items(&["three.txt", "new/", "b"]));
        assert!(again.come.is_empty() && again.gone.is_empty() && names.changes == before);
    }

    #[test]
    fn takes_single_names() {
        let (mut names, [a, _, b]) = small();
        let change = names.set(b, &[("one.txt".into(), None), ("four.txt".into(), Some(0)), ("nobody".into(), None)]).unwrap();
        assert!(change.come.is_empty() && change.gone.is_empty());
        assert_eq!(paths(&names)[3..5], [at("a/b/four.txt"), at("a/b/two.txt")]);
        assert!(names.set(a, &[("THREE.txt".into(), Some(0))]).is_none());
        assert_eq!(names.set(a, &[("b".into(), None)]).unwrap().gone, [b]);
    }

    #[test]
    fn a_renamed_folder_keeps_what_is_in_it() {
        let (mut names, [a, c, b]) = small();
        let change = names.set(a, &[("b".into(), None)]).unwrap();
        let moved = names.set(c, &[("deep".into(), Some(FOLDER | HIDDEN))]).unwrap().come[0];
        names.adopt(change.gone[0], moved);
        names.strike(b);
        assert_eq!(paths(&names), [root(), at("a"), at("a/three.txt"), at("c"), at("c/deep"), at("c/deep/one.txt"), at("c/deep/two.txt")]);
        let one = (0..names.slots()).find(|at| names.name(*at as u32) == "one.txt").unwrap();
        assert_eq!(names.place(one), (3, true));
        assert_eq!(names.belongs(Path::new(&at("c/deep/five.txt"))), Some((moved, "five.txt".into())));
    }

    #[test]
    fn finds_the_place_of_a_path() {
        let (mut names, [a, _, b]) = small();
        let of = |names: &Names, path: &str| names.belongs(Path::new(&at(path)));
        assert_eq!(of(&names, "a/b/new.txt"), Some((b, "new.txt".into())));
        assert_eq!(of(&names, "A/b"), Some((a, "b".into())));
        // A folder that is not known yet is what is new.
        assert_eq!(of(&names, "a/x/y/z.txt"), Some((a, "x".into())));
        assert_eq!(of(&names, ""), None);
        assert_eq!(names.belongs(Path::new("elsewhere")), None);
        let left_out = if cfg!(windows) { "$Recycle.Bin" } else { ".Trashes" };
        let root = names.roots()[0];
        names.set(root, &[(left_out.into(), Some(FOLDER))]);
        assert_eq!(of(&names, &format!("{left_out}/x")), None);
        assert!(names.unread().is_empty());
    }

    #[test]
    fn marks_what_is_below_a_folder() {
        let (mut names, [a, c, b]) = small();
        let root = names.roots()[0];
        assert_eq!(names.folder_of(Path::new(&at("a/b"))), Some(b));
        assert_eq!(names.folder_of(Path::new(&at(""))), Some(root));
        assert_eq!(names.folder_of(Path::new(&at("a/x"))), None);
        assert_eq!(names.folder_of(Path::new(&at("a/x/b"))), None);
        assert_eq!(names.folder_of(Path::new(&at("a/three.txt"))), None);
        let all = names.below(root, false);
        assert_eq!((all.count, all.folders().count()), (4, 4));
        let below = names.below(a, false);
        assert!(below.has(a) && below.has(b) && !below.has(c) && !below.has(root) && below.count == 2);
        assert_eq!((names.path_below(b, a), names.path_below(b, root), names.path_below(a, a)), ("b".into(), format!("a{MAIN_SEPARATOR}b"), String::new()));

        // It can have a number behind that of what is in it: a folder with another place.
        let gone = names.set(root, &[("a".into(), None)]).unwrap().gone[0];
        let hidden = names.set(c, &[("new".into(), Some(FOLDER | HIDDEN))]).unwrap().come[0];
        names.adopt(gone, hidden);
        assert_eq!((names.below(root, false).count, names.below(root, true).count), (2, 4));
        // Asked for itself, it shows what is in it.
        assert_eq!(names.below(hidden, false).count, 2);
        let left_out = if cfg!(windows) { "Windows" } else { "System" };
        let closed = names.set(root, &[(left_out.into(), Some(FOLDER))]).unwrap().come[0];
        #[cfg(windows)]
        let closed = names.fill(closed, 1, &items(&["WinSxS/"])).come[0];
        assert_eq!(names.below(root, false).closed, [closed]);
        assert_eq!(names.folder_of(Path::new(&names.folder_path(closed))), None);
    }

    #[test]
    fn is_the_same_after_repacking_and_as_bytes() {
        let (mut names, [a, _, b]) = small();
        names.set(a, &[("three.txt".into(), None), ("Gärten".into(), Some(FOLDER | HIDDEN))]);
        names.fill(b, 9, &items(&["two.txt", "six.txt"]));
        let before = paths(&names);
        let packed = names.repacked();
        assert_eq!(paths(&packed), before);
        assert_eq!((packed.slots(), packed.folder_count()), (before.len(), names.folder_count()));
        let bytes = names.to_bytes();
        let again = Names::from_bytes(&bytes).unwrap();
        assert_eq!(paths(&again), before);
        assert_eq!(again.to_bytes(), packed.to_bytes());
        let b = again.belongs(Path::new(&at("a/b/new"))).unwrap().0;
        assert_eq!(again.folder(b).modified, 9);
        for end in 0..bytes.len() {
            assert!(Names::from_bytes(&bytes[..end]).is_none(), "{end}");
        }
    }

    #[test]
    fn leaves_out_disks_that_are_not_there() {
        let (mut names, _) = small();
        assert!(!names.set_roots(&[root()]));
        let other = if cfg!(windows) { "Y:\\" } else { "/other" }.to_string();
        assert!(names.set_roots(&[other.clone()]));
        assert_eq!(paths(&names), [other]);
        assert_eq!(names.folder_count(), 1);
    }
}
