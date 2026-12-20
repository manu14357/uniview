//! The pictures of a document, which its shapes use by their number.

use std::cell::RefCell;

use uniview_opc::unpack::unzlib;

use super::{records, Record};
use crate::data::Data;
use crate::media::{probe, Media, PictureInfo};
use crate::metafile::bitmap_file;

/// A picture of `Media`.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub number: u32,
    pub info: PictureInfo,
    /// The dots, if it is as small as a pattern: the left one in the highest bit.
    pub rows: Option<[u8; 8]>,
}

/// One picture: where its bytes are, and what it is once it was needed.
#[derive(Debug)]
struct Stored {
    /// In the list itself, or else this far into the stream of pictures.
    inside: Option<Vec<u8>>,
    offset: usize,
    found: Option<Option<Found>>,
}

#[derive(Debug, Default)]
pub struct PictureStore {
    pictures: RefCell<Vec<Stored>>,
}

impl PictureStore {
    /// From the content of an `OfficeArtDggContainer`.
    pub fn read(data: Data) -> Self {
        let store = records(data).find(|record| record.kind == 0xF001);
        let pictures = store.iter().flat_map(Record::children).map(|entry| {
            if entry.kind != 0xF007 {
                // The picture without a description of it.
                return Stored { inside: file(entry), offset: 0, found: None };
            }
            let start = 36 + usize::from(entry.data.u8(33));
            let inside = Record::at(entry.data, start).and_then(file);
            Stored { inside, offset: entry.data.u32(28) as usize, found: None }
        });
        Self { pictures: RefCell::new(pictures.collect()) }
    }

    /// The picture with this number (from 1) among those of `media`. `stream`
    /// has the pictures that are not in the list.
    pub fn picture(&self, number: u32, stream: &[u8], media: &Media) -> Option<Found> {
        let mut pictures = self.pictures.borrow_mut();
        let stored = pictures.get_mut((number as usize).checked_sub(1)?)?;
        *stored.found.get_or_insert_with(|| {
            let bytes = stored.inside.take().or_else(|| file(Record::at(Data(stream), stored.offset)?))?;
            let (info, rows) = (probe(&bytes), pattern(Data(&bytes)));
            Some(Found { number: media.bytes(bytes), info, rows })
        })
    }
}

/// The picture in a record as a file of its own.
fn file(record: Record) -> Option<Vec<u8>> {
    let data = record.data;
    // One or two checksums come first.
    let sums = if record.instance & 1 != 0 { 32 } else { 16 };
    match record.kind {
        0xF01A | 0xF01B => {
            let packed = data.part(sums + 34, data.u32(sums + 28) as usize);
            Some(if data.u8(sums + 32) == 0 { unzlib(packed) } else { packed.to_vec() })
        }
        0xF01F => bitmap_file(data.part(sums + 1, data.len())),
        0xF01D | 0xF01E | 0xF029 | 0xF02A => {
            let bytes = data.part(sums + 1, data.len());
            (!bytes.is_empty()).then(|| bytes.to_vec())
        }
        _ => None, // pictures of old Macs
    }
}

/// The dots of a bitmap of 8 by 8 in two colours; the darker one is set.
fn pattern(bitmap: Data) -> Option<[u8; 8]> {
    let head = bitmap.u32(14) as usize;
    let (width, height, bits) = match head {
        12 => (i32::from(bitmap.i16(18)), i32::from(bitmap.i16(20)), bitmap.u16(24)),
        _ => (bitmap.i32(18), bitmap.i32(22), bitmap.u16(28)),
    };
    if !bitmap.0.starts_with(b"BM") || (width, height.abs(), bits) != (8, 8, 1) {
        return None;
    }
    let size = if head == 12 { 3 } else { 4 };
    let brightness = |i: usize| (0..3).map(|c| u32::from(bitmap.u8(14 + head + i * size + c))).sum::<u32>();
    let flip = if brightness(1) < brightness(0) { 0 } else { 0xFF };
    let start = bitmap.u32(10) as usize;
    // The lowest row comes first, unless the height is negative.
    Some(std::array::from_fn(|row| {
        let row = if height > 0 { 7 - row } else { row };
        bitmap.u8(start + row * 4) ^ flip
    }))
}
