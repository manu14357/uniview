//! The streams of a Solid Edge file, which is a compound file (OLE2,
//! "structured storage"). Damage is worked around as far as possible: some
//! programs write folders whose entries are not in the order they should be.

use std::borrow::Cow;

use crate::bytes::{u16_at, u32_at, utf16};

const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];

const MINI_SECTOR: usize = 64;
/// Streams shorter than this are in mini sectors.
const MINI_LIMIT: usize = 4096;
const HEADER_TABLES: usize = 109;
const ENTRY: usize = 128;
/// From here on a number is a mark and not a sector.
const LAST_SECTOR: u32 = 0xffff_fffa;
const STORAGE: u8 = 1;
const STREAM: u8 = 2;

pub(crate) struct Container<'a> {
    data: &'a [u8],
    sector: usize,
    /// The sector after every sector.
    next: Vec<u32>,
    next_mini: Vec<u32>,
    /// The sectors that hold the mini sectors.
    mini_stream: Vec<u32>,
    /// In the order of their paths.
    streams: Vec<Stream>,
}

struct Stream {
    /// For example `PARASOLID/STREAM0.P_B`, in capitals.
    path: String,
    start: u32,
    size: usize,
}

impl<'a> Container<'a> {
    /// `None` when it is not a compound file.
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
        let mut file = Self { data, sector, next: none(), next_mini: none(), mini_stream: none(), streams: Vec::new() };
        for table in file.tables()? {
            file.next.extend(words(file.range(table, 1)));
        }
        file.next_mini = words(&file.read(u32_at(data, 60)?, usize::MAX)).collect();
        let directory = file.read(u32_at(data, 48)?, usize::MAX);
        file.mini_stream = file.chain(u32_at(&directory, 116)?, usize::MAX);
        file.streams = streams(&directory)?;
        Some(file)
    }

    /// The bytes of a stream. What a file that was cut short lacks is left out.
    pub fn stream(&self, path: &str) -> Option<Cow<'a, [u8]>> {
        let path = path.to_uppercase();
        let found = self.streams.binary_search_by(|stream| stream.path.as_str().cmp(&path)).ok()?;
        self.bytes(&self.streams[found])
    }

    /// The streams of a folder with their names, which are in capitals.
    pub fn folder<'s>(&'s self, folder: &'s str) -> impl Iterator<Item = (&'s str, Cow<'a, [u8]>)> + 's {
        let first = self.streams.partition_point(|stream| stream.path.as_str() < folder);
        let names = self.streams[first..].iter().map_while(move |stream| Some((stream.path.strip_prefix(folder)?, stream)));
        names.filter_map(|(name, stream)| Some((name, self.bytes(stream)?)))
    }

    fn bytes(&self, stream: &Stream) -> Option<Cow<'a, [u8]>> {
        if stream.size >= MINI_LIMIT {
            return Some(self.read(stream.start, stream.size));
        }
        let mut at = stream.start;
        let mut bytes = Vec::with_capacity(stream.size + MINI_SECTOR);
        while bytes.len() < stream.size {
            let offset = at as usize * MINI_SECTOR;
            let sector = self.range(*self.mini_stream.get(offset / self.sector)?, 1);
            bytes.extend_from_slice(sector.get(offset % self.sector..)?.get(..MINI_SECTOR)?);
            at = *self.next_mini.get(at as usize)?;
        }
        bytes.truncate(stream.size);
        Some(Cow::Owned(bytes))
    }

    fn range(&self, first: u32, count: usize) -> &'a [u8] {
        let start = (first as usize + 1).saturating_mul(self.sector);
        let end = start.saturating_add(count * self.sector).min(self.data.len());
        self.data.get(start..end).unwrap_or_default()
    }

    /// The sectors of the allocation table. The header has the first of them;
    /// more are in a chain of their own.
    fn tables(&self) -> Option<Vec<u32>> {
        let header = self.data.get(76..)?;
        let mut tables: Vec<u32> = words(header).take(HEADER_TABLES).take_while(|s| *s < LAST_SECTOR).collect();
        let mut next = u32_at(self.data, 68)?;
        let mut lists = 0..self.data.len() / self.sector; // a damaged one can lead back to itself
        while tables.len() >= HEADER_TABLES && next < LAST_SECTOR && tables.len() <= self.data.len() / self.sector && lists.next().is_some() {
            let (more, link) = self.range(next, 1).split_at_checked(self.sector - 4)?;
            tables.extend(words(more).take_while(|s| *s < LAST_SECTOR));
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

fn words(data: &[u8]) -> impl Iterator<Item = u32> + '_ {
    data.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b))
}

/// The entries of a folder are a tree: each names one to its left, one to its
/// right and, for a folder, one in it.
fn streams(directory: &[u8]) -> Option<Vec<Stream>> {
    let entries = directory.as_chunks::<ENTRY>().0;
    let mut streams = Vec::new();
    let mut is_seen = vec![false; entries.len()];
    let mut waiting = vec![(u32_at(entries.first()?, 76)?, String::new())];
    // After the entries that hang together come those that nothing leads to.
    for lost in 0..entries.len() as u32 {
        while let Some((index, folder)) = waiting.pop() {
            let index = index as usize;
            let Some(false) = is_seen.get(index) else { continue };
            is_seen[index] = true;
            let entry = &entries[index];
            let length = usize::from(entry[64]).saturating_sub(2).min(64);
            let mut path = format!("{folder}{}", utf16(&entry[..length])).to_uppercase();
            for side in [68, 72] {
                waiting.push((u32_at(entry, side)?, folder.clone()));
            }
            match entry[66] {
                STREAM => streams.push(Stream { path, start: u32_at(entry, 116)?, size: u32_at(entry, 120)? as usize }),
                STORAGE => {
                    path.push('/');
                    waiting.push((u32_at(entry, 76)?, path));
                }
                _ => {}
            }
        }
        waiting.push((lost + 1, String::new()));
    }
    streams.sort_by(|a, b| a.path.cmp(&b.path));
    Some(streams)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const NONE: u32 = u32::MAX;
    const END: u32 = u32::MAX - 1;
    const SECTOR: usize = 512;
    const SMALL: usize = 64;

    /// A compound file with these streams, each smaller than 4096 bytes.
    pub(crate) fn file(streams: &[(&str, Vec<u8>)]) -> Vec<u8> {
        // Name, kind, children and the bytes of every entry.
        let mut entries: Vec<(String, u8, Vec<usize>, Vec<u8>)> = vec![("Root Entry".into(), 5, vec![], vec![])];
        for (path, bytes) in streams {
            let mut names: Vec<&str> = path.split('/').collect();
            let name = names.pop().unwrap_or_default();
            let folder = names.iter().fold(0, |parent, name| {
                let known = entries[parent].2.iter().copied().find(|child| entries[*child].0 == *name);
                known.unwrap_or_else(|| add(&mut entries, parent, name, 1, &[]))
            });
            add(&mut entries, folder, name, 2, bytes);
        }

        let (mut content, mut chains) = (Vec::new(), Vec::new());
        let starts: Vec<u32> = entries.iter().map(|entry| store(&entry.3, SMALL, &mut content, &mut chains)).collect();
        let next: Vec<u32> = (0..entries.len())
            .map(|i| {
                let siblings = entries.iter().find_map(|e| Some((&e.2, e.2.iter().position(|child| *child == i)?)));
                siblings.and_then(|(all, at)| all.get(at + 1)).map_or(NONE, |next| *next as u32)
            })
            .collect();

        let (mut sectors, mut table) = (Vec::new(), vec![u32::MAX - 2]);
        sectors.resize(SECTOR, 0xff);
        let content_start = store(&content, SECTOR, &mut sectors, &mut table);
        chains.resize(chains.len().next_multiple_of(SECTOR / 4), NONE);
        let chains: Vec<u8> = chains.iter().flat_map(|next| next.to_le_bytes()).collect();
        let chains_start = store(&chains, SECTOR, &mut sectors, &mut table);
        let mut directory = Vec::new();
        for (i, (name, kind, children, bytes)) in entries.iter().enumerate() {
            let mut entry = [0; 128];
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            entry[..units.len()].copy_from_slice(&units);
            entry[64] = units.len() as u8 + 2;
            entry[66] = *kind;
            entry[67] = 1;
            let (start, length) = if i == 0 { (content_start, content.len()) } else { (starts[i], bytes.len()) };
            let child = children.first().map_or(NONE, |child| *child as u32);
            for (at, value) in [(68, NONE), (72, next[i]), (76, child), (116, start), (120, length as u32)] {
                entry[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
            if *kind == 1 {
                entry[116..120].fill(0);
            }
            directory.extend(entry);
        }
        let directory_start = store(&directory, SECTOR, &mut sectors, &mut table);
        assert!(table.len() <= SECTOR / 4, "the test file needs more than one table");
        for (i, next) in table.iter().enumerate() {
            sectors[4 * i..4 * i + 4].copy_from_slice(&next.to_le_bytes());
        }

        let mut file = vec![0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
        file.resize(24, 0);
        file.extend([0x3e, 0, 3, 0, 0xfe, 0xff, 9, 0, 6, 0]);
        file.resize(44, 0);
        let chain_sectors = chains.len().div_ceil(SECTOR) as u32;
        for value in [1, directory_start, 0, 4096, chains_start, chain_sectors, END, 0, 0] {
            file.extend(value.to_le_bytes());
        }
        file.resize(SECTOR, 0xff);
        file.extend(sectors);
        file
    }

    fn add(
        entries: &mut Vec<(String, u8, Vec<usize>, Vec<u8>)>,
        folder: usize,
        name: &str,
        kind: u8,
        bytes: &[u8],
    ) -> usize {
        let index = entries.len();
        entries.push((name.into(), kind, vec![], bytes.to_vec()));
        let mut children = std::mem::take(&mut entries[folder].2);
        children.push(index);
        // The order of a directory: short names first.
        children.sort_by_key(|child| (entries[*child].0.len(), entries[*child].0.to_uppercase()));
        entries[folder].2 = children;
        index
    }

    /// Appends `bytes` in blocks and gives the first one.
    fn store(bytes: &[u8], block: usize, blocks: &mut Vec<u8>, table: &mut Vec<u32>) -> u32 {
        let first = table.len() as u32;
        let count = bytes.len().div_ceil(block) as u32;
        table.extend((1..=count).map(|i| if i == count { END } else { first + i }));
        blocks.extend(bytes);
        blocks.resize(blocks.len().next_multiple_of(block), 0);
        if count == 0 { END } else { first }
    }

    #[test]
    fn gives_the_streams() {
        let bytes = file(&[("A/one", vec![1; 100]), ("two", vec![2; 70]), ("A/three", vec![])]);
        let file = Container::open(&bytes).unwrap();
        assert_eq!(file.stream("two").as_deref(), Some(&[2; 70][..]));
        assert_eq!(file.stream("three"), None);
        assert_eq!(file.stream("a/ONE").map(|bytes| bytes.len()), Some(100));
        assert_eq!(file.folder("A/").map(|(name, _)| name).collect::<Vec<_>>(), ["ONE", "THREE"]);
        assert!(Container::open(b"not a compound file").is_none());
    }

    #[test]
    fn finds_streams_of_a_damaged_directory() {
        let mut bytes = file(&[("one", vec![1; 100]), ("two", vec![2; 70]), ("six", vec![6; 5])]);
        // The entries name each other in a circle, or nothing at all.
        let first = bytes.windows(6).position(|w| w == b"o\0n\0e\0").unwrap();
        for link in [1u32, 77, NONE] {
            bytes[first + 72..][..4].copy_from_slice(&link.to_le_bytes());
            let file = Container::open(&bytes).unwrap();
            let sizes = ["one", "two", "six"].map(|name| file.stream(name).map(|bytes| bytes.len()));
            assert_eq!(sizes, [Some(100), Some(70), Some(5)]);
        }
    }

    #[test]
    fn cut_files_do_no_harm() {
        let bytes = file(&[("A/one", vec![1; 100]), ("two", vec![2; 70])]);
        for end in 0..bytes.len() {
            if let Some(file) = Container::open(&bytes[..end]) {
                file.stream("two");
                assert!(file.folder("A/").count() <= 1);
            }
        }
    }

    /// The table that says where the tables are is empty and names itself as the next one.
    #[test]
    fn ends_with_a_list_that_leads_to_itself() {
        let mut data = vec![0xff; 200 * 512];
        data[..512].fill(0);
        data[..8].copy_from_slice(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
        data[30] = 9;
        data[1020..1024].fill(0);
        Container::open(&data);
    }
}
