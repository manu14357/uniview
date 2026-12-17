//! Compound files (OLE2, "structured storage"), as far as it takes to read a
//! few streams by their path.

use std::borrow::Cow;

use crate::bytes::{u16_at, u32_at};

pub const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];

const MINI_SECTOR: usize = 64;
/// Streams shorter than this are in mini sectors.
const MINI_LIMIT: usize = 4096;
const HEADER_FATS: usize = 109;
const DIRECTORY_ENTRY: usize = 128;
/// From here on a number is a mark and not a sector.
const LAST_SECTOR: u32 = 0xffff_fffa;
const NO_ENTRY: u32 = 0xffff_ffff;

const STORAGE: u8 = 1;
const STREAM: u8 = 2;

pub struct Compound<'a> {
    data: &'a [u8],
    sector: usize,
    /// The sectors of the allocation table, in order.
    fats: Vec<u32>,
    mini_fats: Vec<u32>,
    directory: Vec<u32>,
    /// The sectors that hold the mini sectors.
    mini_stream: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Entry {
    kind: u8,
    left: u32,
    right: u32,
    child: u32,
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
        let mut file = Self { data, sector, fats: Vec::new(), mini_fats: Vec::new(), directory: Vec::new(), mini_stream: Vec::new() };
        file.fats = file.read_fats()?;
        file.directory = file.chain(u32_at(data, 48)?, usize::MAX)?;
        file.mini_fats = file.chain(u32_at(data, 60)?, usize::MAX)?;
        let root = file.entry(0)?;
        file.mini_stream = file.chain(root.start, root.size)?;
        Some(file)
    }

    /// Whether there is a stream with this path.
    pub fn contains(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    fn find(&self, path: &str) -> Option<Entry> {
        let folder = self.entry(0)?;
        let entry = path.split('/').try_fold(folder, |entry, name| self.child(&entry, name))?;
        (entry.kind == STREAM).then_some(entry)
    }

    /// The bytes of a stream such as `UG_PART/JT`. They are only copied when
    /// they are in pieces. What a file that was cut short lacks is left out.
    pub fn stream(&self, path: &str) -> Option<Cow<'a, [u8]>> {
        let entry = self.find(path)?;
        if entry.size >= MINI_LIMIT {
            let sectors = self.chain(entry.start, entry.size)?;
            return Some(self.join(sectors.iter().map(|s| self.offset(*s)), self.sector, entry.size));
        }
        let mut at = entry.start;
        let mut places = Vec::new();
        for _ in 0..entry.size.div_ceil(MINI_SECTOR) {
            let offset = at as usize * MINI_SECTOR;
            let sector = *self.mini_stream.get(offset / self.sector)?;
            places.push(self.offset(sector) + offset % self.sector);
            at = self.link(&self.mini_fats, at)?;
        }
        Some(self.join(places.into_iter(), MINI_SECTOR, entry.size))
    }

    fn offset(&self, sector: u32) -> usize {
        (sector as usize + 1) * self.sector
    }

    /// The table of sectors after the given one, which is itself in sectors.
    fn link(&self, table: &[u32], index: u32) -> Option<u32> {
        let numbers = self.sector / 4;
        let part = *table.get(index as usize / numbers)?;
        u32_at(self.data, self.offset(part) + index as usize % numbers * 4)
    }

    fn read_fats(&self) -> Option<Vec<u32>> {
        let count = self.data.len() / self.sector;
        let numbers = self.sector / 4;
        let mut fats: Vec<u32> = (0..HEADER_FATS).map_while(|i| u32_at(self.data, 76 + 4 * i)).take_while(|s| *s < LAST_SECTOR).collect();
        // More of them are in a chain of their own.
        let mut next = u32_at(self.data, 68)?;
        while fats.len() >= HEADER_FATS && next < LAST_SECTOR {
            let at = self.offset(next);
            fats.extend((0..numbers - 1).map_while(|i| u32_at(self.data, at + 4 * i)).take_while(|s| *s < LAST_SECTOR));
            next = u32_at(self.data, at + 4 * (numbers - 1))?;
            if fats.len() > count {
                return None;
            }
        }
        Some(fats)
    }

    /// The sectors from `start` on that hold `size` bytes, or all of them.
    fn chain(&self, start: u32, size: usize) -> Option<Vec<u32>> {
        let mut sectors = Vec::new();
        let mut at = start;
        while at < LAST_SECTOR && sectors.len() * self.sector < size {
            if sectors.len() * self.sector > self.data.len() {
                return None;
            }
            sectors.push(at);
            at = self.link(&self.fats, at)?;
        }
        Some(sectors)
    }

    fn join(&self, places: impl Iterator<Item = usize> + Clone, length: usize, size: usize) -> Cow<'a, [u8]> {
        let piece = |start: usize, length: usize| {
            let end = start.saturating_add(length).min(self.data.len());
            self.data.get(start..end).unwrap_or_default()
        };
        let first = places.clone().next().unwrap_or_default();
        if places.clone().enumerate().all(|(i, place)| place == first + i * length) {
            let length = size.min(places.count() * length);
            return Cow::Borrowed(piece(first, length));
        }
        let mut bytes = Vec::with_capacity(places.clone().count() * length);
        places.for_each(|place| bytes.extend_from_slice(piece(place, length)));
        bytes.truncate(size);
        Cow::Owned(bytes)
    }

    fn entry(&self, index: u32) -> Option<Entry> {
        self.raw_entry(index).map(|(entry, _)| entry)
    }

    fn raw_entry(&self, index: u32) -> Option<(Entry, &'a [u8])> {
        let at = (index as usize).checked_mul(DIRECTORY_ENTRY)?;
        let start = self.offset(*self.directory.get(at / self.sector)?) + at % self.sector;
        let raw = self.data.get(start..start + DIRECTORY_ENTRY)?;
        let number = |at| u32_at(raw, at);
        let length = usize::from(u16_at(raw, 64)?).saturating_sub(2).min(64);
        let entry =
            Entry { kind: raw[66], left: number(68)?, right: number(72)?, child: number(76)?, start: number(116)?, size: number(120)? as usize };
        Some((entry, &raw[..length]))
    }

    fn child(&self, parent: &Entry, name: &str) -> Option<Entry> {
        let mut left = self.directory.len() * self.sector / DIRECTORY_ENTRY;
        let mut waiting = vec![parent.child];
        while let Some(index) = waiting.pop() {
            if index == NO_ENTRY {
                continue;
            }
            left = left.checked_sub(1)?;
            let Some((entry, raw)) = self.raw_entry(index) else { continue };
            let units = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
            if matches!(entry.kind, STORAGE | STREAM) && units.eq(name.encode_utf16()) {
                return Some(entry);
            }
            waiting.extend([entry.left, entry.right]);
        }
        None
    }
}
