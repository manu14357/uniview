//! The container: sectors, their chains, and the directory tree.

use std::borrow::Cow;

use crate::Error;

const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const HEADER: usize = 512;
/// Sector numbers from here on have a special meaning; none of them is a sector.
const MAX_SECTOR: u32 = 0xffff_fffa;
const NONE: u32 = 0xffff_ffff;
const MINI_SECTOR: usize = 64;
/// Smaller streams are kept in the mini stream.
const MINI_CUTOFF: u64 = 4096;
const DIR_ENTRY: usize = 128;
/// Far more than any document has; a file that claims more is not read further.
const MAX_ENTRIES: usize = 1 << 20;

/// Number of the root entry, whose children are the top of the tree.
pub const ROOT: u32 = 0;

/// Whether the bytes start like a compound file.
pub fn is_compound_file(data: &[u8]) -> bool {
    data.starts_with(&SIGNATURE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A folder.
    Storage,
    /// A file.
    Stream,
}

/// A storage or stream of the directory tree.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    /// Class id of a storage: the program that made an embedded object.
    pub class_id: [u8; 16],
    /// Last change as a Windows file time (100 ns since 1601), 0 when unknown.
    pub modified: u64,
    /// Bytes of a stream as the directory says; a damaged file may have fewer.
    pub size: u64,
    /// Numbers of the entries in a storage, in the order of the file's tree:
    /// shorter names first, then by name.
    pub children: Vec<u32>,
    start: u32,
}

/// An opened compound file. Opening reads only the directory and the table of
/// sectors; streams are read when asked for.
pub struct CompoundFile<D> {
    data: D,
    sector_shift: u32,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    /// Sectors of the mini stream, in order.
    mini_sectors: Vec<u32>,
    mini_size: usize,
    entries: Vec<Option<Entry>>,
}

impl<D: AsRef<[u8]>> CompoundFile<D> {
    pub fn open(data: D) -> Result<Self, Error> {
        let bytes = data.as_ref();
        if bytes.is_empty() {
            return Err(Error::Damaged("The file is empty."));
        }
        if !is_compound_file(bytes) {
            return Err(Error::Damaged("This is not an Office or Outlook file of the old kind."));
        }
        if bytes.len() < HEADER {
            return Err(Error::Damaged("The file is cut off: not even its first block is complete."));
        }
        let word = |at: usize| u32_at(bytes, at).unwrap_or(0);
        // The sector size is 512 bytes in version 3 and 4096 in version 4.
        // A nonsense value is put right by the version.
        let sector_shift = match u16_at(bytes, 30) {
            Some(shift @ (9 | 12)) => shift as u32,
            _ if u16_at(bytes, 26) == Some(4) => 12,
            _ => 9,
        };
        let sectors = Sectors { data: bytes, shift: sector_shift };
        let fat = read_fat(&sectors, word(44), word(68));
        let mut mini_fat = Vec::new();
        for sector in chain(&fat, word(60), sectors.count()) {
            mini_fat.extend(sectors.words(sector));
        }
        let (entries, mini_start, mini_size) = read_directory(&sectors, &fat, word(48))?;
        let mini_sectors = chain(&fat, mini_start, sectors.count());
        let mini_size = (mini_size.min(usize::MAX as u64) as usize).min(mini_sectors.len() << sector_shift);
        Ok(CompoundFile { sector_shift, fat, mini_fat, mini_sectors, mini_size, entries, data })
    }

    /// The bytes of the whole file.
    pub fn data(&self) -> &[u8] {
        self.data.as_ref()
    }

    pub fn entry(&self, id: u32) -> Option<&Entry> {
        self.entries.get(id as usize)?.as_ref()
    }

    /// The entries in a storage; [`ROOT`] for the top of the tree.
    pub fn children(&self, id: u32) -> impl Iterator<Item = (u32, &Entry)> + '_ {
        let ids = self.entry(id).map_or(&[][..], |entry| &entry.children);
        ids.iter().filter_map(|&child| Some((child, self.entry(child)?)))
    }

    /// Find an entry in a storage by name. Case does not matter, as in Windows.
    pub fn child(&self, id: u32, name: &str) -> Option<u32> {
        self.children(id).find(|(_, entry)| same_name(&entry.name, name)).map(|(child, _)| child)
    }

    /// Find an entry by its path from the root, such as `ObjectPool/_123/Contents`.
    pub fn find(&self, path: &str) -> Option<u32> {
        path.split('/').filter(|name| !name.is_empty()).try_fold(ROOT, |id, name| self.child(id, name))
    }

    pub fn has(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    /// Read a stream by its path. See [`CompoundFile::read_entry`].
    pub fn read(&self, path: &str) -> Result<Cow<'_, [u8]>, Error> {
        let id = self.find(path).ok_or_else(|| Error::Missing(path.to_owned()))?;
        Ok(self.read_entry(id))
    }

    /// Read a whole stream. Costs nothing when it lies in one piece in the
    /// file. Of a damaged stream, the part that can still be found is given.
    pub fn read_entry(&self, id: u32) -> Cow<'_, [u8]> {
        self.read_range(id, 0, usize::MAX)
    }

    /// Read `length` bytes of a stream from `offset`, or as many as it has.
    pub fn read_range(&self, id: u32, offset: usize, length: usize) -> Cow<'_, [u8]> {
        let Some(entry) = self.entry(id).filter(|entry| entry.kind == EntryKind::Stream) else {
            return Cow::Borrowed(&[]);
        };
        let size = entry.size.min(self.data().len() as u64) as usize;
        let end = offset.saturating_add(length).min(size);
        if offset >= end {
            return Cow::Borrowed(&[]);
        }
        let mut pieces = Pieces { whole: self.data(), range: None, owned: Vec::new() };
        let mini = entry.size < MINI_CUTOFF;
        let (table, unit) =
            if mini { (&self.mini_fat, MINI_SECTOR) } else { (&self.fat, 1usize << self.sector_shift) };
        let mut sector = entry.start;
        let mut at = 0;
        // A chain without an end stops at the size, which is at most the file's.
        while at < end && sector < MAX_SECTOR {
            let from = offset.max(at) - at;
            let to = (end - at).min(unit);
            if from < to {
                let Some(start) = self.locate(sector, mini) else { break };
                if !pieces.push(start + from, to - from) {
                    break;
                }
            }
            at += unit;
            match table.get(sector as usize) {
                Some(&next) => sector = next,
                None => break,
            }
        }
        pieces.finish()
    }

    /// Where a sector of a stream starts in the file.
    fn locate(&self, sector: u32, mini: bool) -> Option<usize> {
        let in_file = |sector: u32| (sector as usize).checked_add(1)?.checked_mul(1 << self.sector_shift);
        if !mini {
            return in_file(sector).filter(|&at| at < self.data().len());
        }
        let at = (sector as usize).checked_mul(MINI_SECTOR)?;
        if at >= self.mini_size {
            return None;
        }
        let inside = at & ((1 << self.sector_shift) - 1);
        Some(in_file(*self.mini_sectors.get(at >> self.sector_shift)?)? + inside)
    }
}

/// Collects a stream, without a copy as long as its pieces follow each other.
struct Pieces<'a> {
    whole: &'a [u8],
    range: Option<(usize, usize)>,
    owned: Vec<u8>,
}

impl<'a> Pieces<'a> {
    /// Add a part of the file; false when the file ends inside it.
    fn push(&mut self, start: usize, length: usize) -> bool {
        let end = (start + length).min(self.whole.len());
        if start >= end {
            return false;
        }
        match &mut self.range {
            None => self.range = Some((start, end)),
            Some((_, to)) if *to == start => *to = end,
            Some((from, to)) => {
                self.owned.extend_from_slice(&self.whole[*from..*to]);
                (*from, *to) = (start, end);
            }
        }
        end - start == length
    }

    fn finish(mut self) -> Cow<'a, [u8]> {
        let last = self.range.map_or(&[][..], |(from, to)| &self.whole[from..to]);
        if self.owned.is_empty() {
            return Cow::Borrowed(last);
        }
        self.owned.extend_from_slice(last);
        Cow::Owned(self.owned)
    }
}

/// The file cut in sectors; number 0 comes after the header's.
struct Sectors<'a> {
    data: &'a [u8],
    shift: u32,
}

impl<'a> Sectors<'a> {
    /// Sectors in the file, the last one perhaps cut off.
    fn count(&self) -> usize {
        self.data.len().saturating_sub(1) >> self.shift
    }

    /// The bytes of a sector: fewer at the end of a file that was cut off.
    fn get(&self, sector: u32) -> &'a [u8] {
        let start = (sector as usize).saturating_add(1).checked_mul(1 << self.shift).unwrap_or(usize::MAX);
        let end = start.saturating_add(1 << self.shift).min(self.data.len());
        self.data.get(start..end).unwrap_or(&[])
    }

    fn words(&self, sector: u32) -> impl Iterator<Item = u32> + 'a {
        self.get(sector).chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// The sectors of a chain, at most `limit` and none twice.
fn chain(table: &[u32], start: u32, limit: usize) -> Vec<u32> {
    let mut sectors = Vec::new();
    let mut seen = Seen::new(limit);
    let mut sector = start;
    while (sector as usize) < limit && seen.insert(sector) {
        sectors.push(sector);
        match table.get(sector as usize) {
            Some(&next) => sector = next,
            None => break,
        }
    }
    sectors
}

/// A set of numbers below a limit.
struct Seen(Vec<u64>);

impl Seen {
    fn new(limit: usize) -> Self {
        Seen(vec![0; limit / 64 + 1])
    }

    /// False when the number was there already or is too large.
    fn insert(&mut self, value: u32) -> bool {
        let Some(word) = self.0.get_mut(value as usize / 64) else { return false };
        let bit = 1u64 << (value % 64);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }
}

/// The table that says which sector follows which. Its own sectors are listed
/// in the header, and for large files in a chain of further lists.
fn read_fat(sectors: &Sectors, declared: u32, mut list: u32) -> Vec<u32> {
    let count = sectors.count();
    let per_sector = (1usize << sectors.shift) / 4;
    let mut places: Vec<u32> = (0..109).filter_map(|i| u32_at(sectors.data, 76 + i * 4)).collect();
    let mut seen = Seen::new(count);
    while (list as usize) < count && seen.insert(list) {
        let words: Vec<u32> = sectors.words(list).collect();
        places.extend(words.iter().take(per_sector - 1));
        list = words.get(per_sector - 1).copied().unwrap_or(NONE);
    }
    // Trust the list over the number in the header when they disagree, but no
    // table can be larger than one entry for every sector of the file.
    let most = count / per_sector + 1;
    let mut fat = Vec::with_capacity((declared as usize).clamp(1, most) * per_sector);
    for &sector in places.iter().filter(|&&sector| sector < MAX_SECTOR).take(most) {
        let before = fat.len();
        fat.extend(sectors.words(sector));
        // Keep the places of the others when one is cut off or missing.
        fat.resize(before + per_sector, NONE);
    }
    fat
}

type Directory = (Vec<Option<Entry>>, u32, u64);

/// The directory tree, and where the mini stream is.
fn read_directory(sectors: &Sectors, fat: &[u32], start: u32) -> Result<Directory, Error> {
    let mut entries: Vec<Option<Entry>> = Vec::new();
    let mut links: Vec<[u32; 3]> = Vec::new();
    let version_3 = sectors.shift == 9;
    for sector in chain(fat, start, sectors.count()) {
        for raw in sectors.get(sector).chunks_exact(DIR_ENTRY) {
            if entries.len() >= MAX_ENTRIES {
                break;
            }
            let (entry, link) = read_entry(raw, version_3);
            entries.push(entry);
            links.push(link);
        }
    }
    let Some(root) = entries.first_mut().and_then(Option::as_mut) else {
        return Err(Error::Damaged("The file is damaged: its table of contents cannot be found."));
    };
    root.kind = EntryKind::Storage;
    let (mini_start, mini_size) = (root.start, root.size);

    // Every storage points at the top of a binary tree of its children.
    let mut seen = Seen::new(entries.len());
    seen.insert(ROOT);
    let mut broken = false;
    let mut storages = vec![ROOT];
    while let Some(storage) = storages.pop() {
        let mut children = Vec::new();
        let mut path: Vec<u32> = Vec::new();
        let mut next = links[storage as usize][2];
        loop {
            while next != NONE {
                let known = entries.get(next as usize).is_some_and(Option::is_some);
                if !known || !seen.insert(next) {
                    broken = true;
                    break;
                }
                path.push(next);
                next = links[next as usize][0];
            }
            let Some(entry) = path.pop() else { break };
            children.push(entry);
            if entries[entry as usize].as_ref().is_some_and(|e| e.kind == EntryKind::Storage) {
                storages.push(entry);
            }
            next = links[entry as usize][1];
        }
        if let Some(entry) = &mut entries[storage as usize] {
            entry.children = children;
        }
    }
    if broken {
        // Parts of the tree are cut off: show what nobody points at on top.
        let lost: Vec<u32> =
            (1..entries.len() as u32).filter(|&id| entries[id as usize].is_some() && seen.insert(id)).collect();
        if let Some(root) = &mut entries[0] {
            root.children.extend(lost);
        }
    }
    Ok((entries, mini_start, mini_size))
}

/// An entry and its links: left and right sibling, and first child.
fn read_entry(raw: &[u8], version_3: bool) -> (Option<Entry>, [u32; 3]) {
    let word = |at: usize| u32_at(raw, at).unwrap_or(NONE);
    let long = |at: usize| word(at) as u64 | (word(at + 4) as u64) << 32;
    let links = [word(68), word(72), word(76)];
    let kind = match raw[66] {
        1 | 5 => EntryKind::Storage,
        2 => EntryKind::Stream,
        _ => return (None, links),
    };
    // The stored length of the name is sometimes wrong, its closing zero never.
    let units = raw[..64].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&unit| unit != 0);
    let name = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
    let mut class_id = [0; 16];
    class_id.copy_from_slice(&raw[80..96]);
    let entry = Entry {
        name,
        kind,
        class_id,
        modified: long(108),
        // Old writers left rubbish in the upper half, which version 3 does not use.
        size: if version_3 { word(120) as u64 } else { long(120) },
        children: Vec::new(),
        start: word(116),
    };
    (Some(entry), links)
}

fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.chars().flat_map(char::to_uppercase).eq(b.chars().flat_map(char::to_uppercase))
}

pub(crate) fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

pub(crate) fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
