//! The structure of a TIFF file: directories of tags that point to values.

use crate::DAMAGED;

/// More directories than any real document has pages.
const MAX_DIRECTORIES: usize = 20_000;
const MAX_ENTRIES: usize = 4096;

/// The numbers of the tags that are read.
pub mod tag {
    pub const SUBFILE_TYPE: u16 = 254;
    pub const WIDTH: u16 = 256;
    pub const HEIGHT: u16 = 257;
    pub const BITS: u16 = 258;
    pub const COMPRESSION: u16 = 259;
    pub const PHOTOMETRIC: u16 = 262;
    pub const FILL_ORDER: u16 = 266;
    pub const DESCRIPTION: u16 = 270;
    pub const STRIP_OFFSETS: u16 = 273;
    pub const ORIENTATION: u16 = 274;
    pub const SAMPLES: u16 = 277;
    pub const ROWS_PER_STRIP: u16 = 278;
    pub const STRIP_SIZES: u16 = 279;
    pub const MAX_VALUE: u16 = 281;
    pub const X_RESOLUTION: u16 = 282;
    pub const Y_RESOLUTION: u16 = 283;
    pub const PLANAR: u16 = 284;
    pub const FAX3_OPTIONS: u16 = 292;
    pub const ARTIST: u16 = 315;
    pub const PREDICTOR: u16 = 317;
    pub const COLOR_MAP: u16 = 320;
    pub const TILE_WIDTH: u16 = 322;
    pub const TILE_HEIGHT: u16 = 323;
    pub const TILE_OFFSETS: u16 = 324;
    pub const TILE_SIZES: u16 = 325;
    pub const SUB_DIRECTORIES: u16 = 330;
    pub const EXTRA_SAMPLES: u16 = 338;
    pub const SAMPLE_FORMAT: u16 = 339;
    pub const SMALLEST: u16 = 340;
    pub const LARGEST: u16 = 341;
    pub const JPEG_TABLES: u16 = 347;
    pub const OLD_JPEG_STREAM: u16 = 513;
    pub const OLD_JPEG_STREAM_SIZE: u16 = 514;
    pub const OLD_JPEG_RESTART: u16 = 515;
    pub const OLD_JPEG_QUANTIZATION: u16 = 519;
    pub const OLD_JPEG_DC: u16 = 520;
    pub const OLD_JPEG_AC: u16 = 521;
    pub const YCBCR_COEFFICIENTS: u16 = 529;
    pub const YCBCR_SUBSAMPLING: u16 = 530;
    pub const REFERENCE_BLACK_WHITE: u16 = 532;
    pub const NO_DATA: u16 = 42113;
}

/// The bytes of a file and how its numbers are written.
pub struct Tiff {
    pub data: Vec<u8>,
    pub big_endian: bool,
    /// BigTIFF, with offsets of 64 bits.
    big: bool,
}

struct Entry {
    tag: u16,
    kind: u16,
    count: usize,
    at: usize,
}

/// The tags of one image.
pub struct Directory {
    entries: Vec<Entry>,
}

/// Bytes of a value of this type; 0 for a type that does not exist.
fn size_of(kind: u16) -> usize {
    match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 | 16..=18 => 8,
        _ => 0,
    }
}

impl Tiff {
    /// Read the header and the directories that follow each other.
    pub fn open(data: Vec<u8>) -> Result<(Tiff, Vec<Directory>), String> {
        if data.is_empty() {
            return Err("[empty] This file is empty.".into());
        }
        let big_endian = match data.get(..2) {
            Some(b"II") => false,
            Some(b"MM") => true,
            Some(b"EP") => return Err("[unsupported] This is a Microsoft Document Imaging file (MDI), not a TIFF image.".into()),
            _ => return Err("[damaged] This file is not a TIFF image.".into()),
        };
        let mut tiff = Tiff { data, big_endian, big: false };
        tiff.big = match tiff.number(2, 2) {
            Some(43) => true,
            Some(0x55 | 0x4f52 | 0x5352) => return Err("[unsupported] This is a camera's raw photo, not a TIFF image.".into()),
            _ => false, // 42; a few programs wrote others
        };
        let first = if tiff.big { tiff.number(8, 8) } else { tiff.number(4, 4) };
        let mut next = first.unwrap_or(0) as usize;
        let mut seen = Vec::new();
        let mut directories = Vec::new();
        while next != 0 && directories.len() < MAX_DIRECTORIES && !seen.contains(&next) {
            seen.push(next);
            let Some((directory, after)) = tiff.directory(next) else { break };
            directories.push(directory);
            next = after;
        }
        if directories.is_empty() {
            return Err(DAMAGED.into());
        }
        Ok((tiff, directories))
    }

    /// The directory at an offset, and where the next one is.
    pub fn directory(&self, at: usize) -> Option<(Directory, usize)> {
        let (count_size, entry_size, offset_size) = if self.big { (8, 20, 8) } else { (2, 12, 4) };
        let count = self.number(at, count_size)? as usize;
        let start = at.checked_add(count_size)?;
        if count == 0 || count > MAX_ENTRIES {
            return None;
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let at = start + i * entry_size;
            let (Some(tag), Some(kind)) = (self.number(at, 2), self.number(at + 2, 2)) else { break };
            let Some(count) = self.number(at + 4, offset_size) else { break };
            let value = at + 4 + offset_size;
            let size = size_of(kind as u16);
            let Some(bytes) = (count as usize).checked_mul(size).filter(|&bytes| bytes > 0) else { continue };
            let at = if bytes <= offset_size { value } else { self.number(value, offset_size).unwrap_or(u64::MAX) as usize };
            let available = self.data.len().saturating_sub(at) / size;
            entries.push(Entry { tag: tag as u16, kind: kind as u16, count: (count as usize).min(available), at });
        }
        let next = self.number(start + count * entry_size, offset_size).unwrap_or(0) as usize;
        Some((Directory { entries }, next))
    }

    /// A whole number of 1 to 8 bytes.
    pub fn number(&self, at: usize, size: usize) -> Option<u64> {
        let bytes = self.data.get(at..at.checked_add(size)?)?;
        Some(number(bytes, self.big_endian))
    }

    /// Up to `size` bytes, as far as the file has them.
    pub fn bytes(&self, at: usize, size: usize) -> &[u8] {
        let end = at.saturating_add(size).min(self.data.len());
        self.data.get(at..end).unwrap_or(&[])
    }

    fn float(&self, kind: u16, at: usize) -> Option<f64> {
        Some(match kind {
            5 => self.number(at, 4)? as f64 / self.number(at + 4, 4)? as f64,
            6 => self.number(at, 1)? as i8 as f64,
            8 => self.number(at, 2)? as i16 as f64,
            9 => self.number(at, 4)? as i32 as f64,
            10 => self.number(at, 4)? as i32 as f64 / self.number(at + 4, 4)? as i32 as f64,
            11 => f32::from_bits(self.number(at, 4)? as u32) as f64,
            12 => f64::from_bits(self.number(at, 8)?),
            17 => self.number(at, 8)? as i64 as f64,
            _ => self.number(at, size_of(kind))? as f64,
        })
    }
}

pub fn number(bytes: &[u8], big_endian: bool) -> u64 {
    if big_endian {
        bytes.iter().fold(0, |value, &byte| value << 8 | byte as u64)
    } else {
        bytes.iter().rev().fold(0, |value, &byte| value << 8 | byte as u64)
    }
}

impl Directory {
    fn entry(&self, tag: u16) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.tag == tag && entry.count > 0)
    }

    pub fn has(&self, tag: u16) -> bool {
        self.entry(tag).is_some()
    }

    /// The whole numbers of a tag, at most `most` of them.
    pub fn numbers(&self, tiff: &Tiff, tag: u16, most: usize) -> Vec<u64> {
        let Some(entry) = self.entry(tag) else { return Vec::new() };
        let size = size_of(entry.kind);
        (0..entry.count.min(most))
            .map_while(|i| match entry.kind {
                1 | 3 | 4 | 7 | 13 | 16 | 18 => tiff.number(entry.at + i * size, size),
                _ => tiff.float(entry.kind, entry.at + i * size).map(|value| value as u64),
            })
            .collect()
    }

    pub fn number(&self, tiff: &Tiff, tag: u16) -> Option<usize> {
        self.numbers(tiff, tag, 1).first().map(|&value| value as usize)
    }

    pub fn floats(&self, tiff: &Tiff, tag: u16, most: usize) -> Vec<f64> {
        let Some(entry) = self.entry(tag) else { return Vec::new() };
        let size = size_of(entry.kind);
        (0..entry.count.min(most)).map_while(|i| tiff.float(entry.kind, entry.at + i * size)).collect()
    }

    pub fn bytes<'a>(&self, tiff: &'a Tiff, tag: u16) -> &'a [u8] {
        self.entry(tag).map_or(&[], |entry| tiff.bytes(entry.at, entry.count.saturating_mul(size_of(entry.kind))))
    }

    /// A text without the zero at its end; empty when there is none.
    pub fn text(&self, tiff: &Tiff, tag: u16) -> String {
        let bytes = self.bytes(tiff, tag).split(|&byte| byte == 0).next().unwrap_or(&[]);
        String::from_utf8_lossy(bytes.get(..bytes.len().min(2000)).unwrap_or(&[])).trim().to_owned()
    }
}
