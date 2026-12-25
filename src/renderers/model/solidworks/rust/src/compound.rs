//! Compound files (OLE2, "structured storage"), as far as it takes to read
//! streams by their name. Most streams of SolidWorks that matter here have
//! names of their own; for the others the folder counts, too.

use std::borrow::Cow;

use crate::bytes::{u16_at, u32_at, utf16};

const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];

const MINI_SECTOR: usize = 64;
/// Streams shorter than this are in mini sectors.
const MINI_LIMIT: usize = 4096;
const HEADER_TABLES: usize = 109;
const DIRECTORY_ENTRY: usize = 128;
/// From here on a number is a mark and not a sector.
const LAST_SECTOR: u32 = 0xffff_fffa;
const ROOT: u8 = 5;
const FOLDER: u8 = 1;
/// The mark of no entry in the tree of the directory.
const NO_ENTRY: u32 = u32::MAX;

pub struct Compound<'a> {
    data: &'a [u8],
    sector: usize,
    /// The sector after every sector.
    next: Vec<u32>,
    next_mini: Vec<u32>,
    /// The sectors that hold the mini sectors.
    mini_stream: Vec<u32>,
    entries: Vec<Entry>,
}

/// A stream or a folder.
pub struct Entry {
    pub name: String,
    /// The name of the folder it is in; empty at the top.
    pub folder: String,
    start: u32,
    size: usize,
}

impl<'a> Compound<'a> {
    pub fn open(data: &'a [u8]) -> Option<Self> {
        if !data.starts_with(&SIGNATURE) {
            return None;
        }
        let sector = match u16_at(data, 30)? {
            9 => 512,
            12 => 4096,
            _ => return None,
        };
        let none = Vec::new;
        let mut file = Self { data, sector, next: none(), next_mini: none(), mini_stream: none(), entries: Vec::new() };
        for table in file.tables()? {
            file.next.extend(file.sector_at(table).chunks_exact(4).filter_map(|b| u32_at(b, 0)));
        }
        let mini = file.read(u32_at(data, 60)?, usize::MAX);
        file.next_mini = mini.chunks_exact(4).filter_map(|b| u32_at(b, 0)).collect();

        let directory = file.read(u32_at(data, 48)?, usize::MAX);
        let root = directory.get(..DIRECTORY_ENTRY)?;
        file.mini_stream = file.chain(u32_at(root, 116)?, usize::MAX);
        let raws: Vec<&[u8]> = directory.chunks_exact(DIRECTORY_ENTRY).collect();
        let folders = folders(&raws);
        for (raw, folder) in raws.iter().zip(folders).filter(|(raw, _)| !matches!(raw[66], 0 | ROOT)) {
            let length = usize::from(u16_at(raw, 64)?).saturating_sub(2).min(64);
            let name = utf16(&raw[..length]);
            file.entries.push(Entry { name, folder: folder.unwrap_or_default(), start: u32_at(raw, 116)?, size: u32_at(raw, 120)? as usize });
        }
        Some(file)
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    /// The entry with this name in this folder, or else in any other.
    pub fn entry_in(&self, folder: &str, name: &str) -> Option<&Entry> {
        let mut named = self.entries.iter().filter(|entry| entry.name == name);
        named.clone().find(|entry| entry.folder == folder).or_else(|| named.next())
    }

    /// The bytes of a stream. They are only copied when they are in pieces.
    /// What a file that was cut short lacks is left out.
    pub fn stream(&self, entry: &Entry) -> Option<Cow<'a, [u8]>> {
        if entry.size >= MINI_LIMIT {
            return Some(self.read(entry.start, entry.size));
        }
        let mut at = entry.start;
        let mut bytes = Vec::with_capacity(entry.size + MINI_SECTOR);
        while bytes.len() < entry.size {
            let offset = at as usize * MINI_SECTOR;
            let sector = self.sector_at(*self.mini_stream.get(offset / self.sector)?);
            bytes.extend_from_slice(sector.get(offset % self.sector..)?.get(..MINI_SECTOR)?);
            at = *self.next_mini.get(at as usize)?;
        }
        bytes.truncate(entry.size);
        Some(Cow::Owned(bytes))
    }

    fn sector_at(&self, sector: u32) -> &'a [u8] {
        self.range(sector, 1)
    }

    fn range(&self, first: u32, count: usize) -> &'a [u8] {
        let start = (first as usize + 1).saturating_mul(self.sector);
        let end = start.saturating_add(count * self.sector).min(self.data.len());
        self.data.get(start..end).unwrap_or_default()
    }

    /// The sectors of the allocation table. The header has the first of them;
    /// more are in a chain of their own.
    fn tables(&self) -> Option<Vec<u32>> {
        let mut tables: Vec<u32> = (0..HEADER_TABLES).map_while(|i| u32_at(self.data, 76 + 4 * i)).take_while(|s| *s < LAST_SECTOR).collect();
        let mut next = u32_at(self.data, 68)?;
        let mut lists = 0..self.data.len() / self.sector; // a damaged one can lead back to itself
        while tables.len() >= HEADER_TABLES && next < LAST_SECTOR && tables.len() <= self.data.len() / self.sector && lists.next().is_some() {
            let (more, link) = self.sector_at(next).split_at_checked(self.sector - 4)?;
            tables.extend(more.chunks_exact(4).filter_map(|b| u32_at(b, 0)).take_while(|s| *s < LAST_SECTOR));
            next = u32_at(link, 0)?;
        }
        Some(tables)
    }

    /// The sectors from `start` on that hold `size` bytes, or all of them.
    fn chain(&self, start: u32, size: usize) -> Vec<u32> {
        let limit = size.div_ceil(self.sector).min(self.next.len());
        let mut sectors = Vec::new();
        let mut at = start;
        while at < LAST_SECTOR && sectors.len() < limit {
            sectors.push(at);
            let Some(next) = self.next.get(at as usize) else { break };
            at = *next;
        }
        sectors
    }

    fn read(&self, start: u32, size: usize) -> Cow<'a, [u8]> {
        let sectors = self.chain(start, size);
        let runs = || sectors.chunk_by(|a, b| a.checked_add(1) == Some(*b)).map(|run| self.range(run[0], run.len()));
        if let (Some(run), None) = (runs().next(), runs().nth(1)) {
            return Cow::Borrowed(&run[..size.min(run.len())]);
        }
        let mut bytes = Vec::with_capacity(sectors.len() * self.sector);
        runs().for_each(|run| bytes.extend_from_slice(run));
        bytes.truncate(size);
        Cow::Owned(bytes)
    }
}

/// The name of the folder each entry of the directory is in. A folder holds
/// a tree of entries, with its first one in the folder's entry.
fn folders(raws: &[&[u8]]) -> Vec<Option<String>> {
    let mut folders: Vec<Option<String>> = vec![None; raws.len()];
    let link = |entry: usize, at: usize| u32_at(raws[entry], at).filter(|link| *link != NO_ENTRY).map(|link| link as usize);
    let mut stack: Vec<(usize, String)> = raws.first().and_then(|_| link(0, 76)).map(|first| (first, String::new())).into_iter().collect();
    // Every entry is visited once at most, also in a damaged tree with loops.
    while let Some((entry, folder)) = stack.pop() {
        let Some(slot @ None) = folders.get_mut(entry) else { continue };
        let raw = raws[entry];
        *slot = Some(folder.clone());
        stack.extend([68, 72].into_iter().filter_map(|at| link(entry, at)).map(|next| (next, folder.clone())));
        if raw[66] == FOLDER {
            let length = u16_at(raw, 64).map_or(0, |n| usize::from(n).saturating_sub(2).min(64));
            stack.extend(link(entry, 76).map(|first| (first, utf16(&raw[..length]))));
        }
    }
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table that says where the tables are is empty and names itself as the next one.
    #[test]
    fn ends_with_a_list_that_leads_to_itself() {
        let mut data = vec![0xff; 200 * 512];
        data[..512].fill(0);
        data[..8].copy_from_slice(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
        data[30] = 9;
        data[1020..1024].fill(0);
        Compound::open(&data);
    }
}
