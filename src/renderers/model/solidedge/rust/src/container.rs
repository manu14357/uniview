//! The streams of a Solid Edge file, which is a compound file.

use std::io::Cursor;

use cadmpeg_container::compound::{CompoundEntry, CompoundSnapshot};
use cadmpeg_core::decode::{DecodeArena, DecodeContext, DecodeDemand, DecodeDepth, DecodePolicy};

pub(crate) struct Container<'c, 'a> {
    ctx: &'c DecodeContext<'a>,
    file: CompoundSnapshot<'a>,
}

impl<'a> Container<'_, 'a> {
    /// Opens the file for `take`; `None` when it is not a compound file.
    pub fn open<T>(bytes: &[u8], take: impl FnOnce(&Container) -> Option<T>) -> Option<T> {
        let arena = DecodeArena::new();
        let policy = DecodePolicy::default();
        let demand = DecodeDemand::at(DecodeDepth::Geometry);
        let (ctx, root) = DecodeContext::read_root(&mut Cursor::new(bytes), &arena, &policy, demand).ok()?;
        let file = CompoundSnapshot::new(&ctx, root).ok()?;
        take(&Container { ctx: &ctx, file })
    }

    pub fn stream(&self, path: &str) -> Option<&'a [u8]> {
        Some(self.file.open(self.ctx, self.file.stream(path)?).ok()?.window())
    }

    /// The streams whose path `wanted` picks.
    pub fn streams<'s>(&'s self, wanted: fn(&str) -> bool) -> impl Iterator<Item = &'a [u8]> + 's {
        self.file.entries().iter().filter_map(move |entry| match entry {
            CompoundEntry::Stream(stream) if wanted(stream.path()) => {
                Some(self.file.open(self.ctx, stream).ok()?.window())
            }
            _ => None,
        })
    }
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
        let found = Container::open(&bytes, |file| {
            assert_eq!(file.stream("two"), Some(&[2; 70][..]));
            assert_eq!(file.stream("three"), None);
            Some((file.stream("A/one")?.len(), file.streams(|path| path.starts_with("A/")).count()))
        });
        assert_eq!(found, Some((100, 2)));
        assert_eq!(Container::open(b"not a compound file", |_| Some(())), None);
    }
}
