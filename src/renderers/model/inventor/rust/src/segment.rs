//! The segments of an Inventor file: lists of typed records, compressed, each
//! in two streams. `M...` describes the records that `B...` holds.

use std::borrow::Cow;
use std::ops::Range;

use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use zune_inflate::{DeflateDecoder, DeflateOptions};

use crate::bytes::{u16_at, u32_at, Reader};
use crate::compound::Compound;

/// No segment comes near this; a damaged one could ask for anything.
const MAX_SIZE: usize = 1 << 30;
/// Up to this version a reference counts only the records that are stored.
const COUNTS_STORED: u8 = 15;
/// After this version a record can have a list of properties at its end.
const NO_PROPERTIES: u8 = 18;

/// The other bit of a block says whether it is stored.
const LENGTH: u32 = 0x7fff_ffff;

/// The first half of the identifier of a record's type.
pub type Kind = u64;

/// A record of another segment. Only drawings are read with these.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Link {
    pub segment: [u8; 16],
    /// The number at the start of the record.
    pub record: (u32, u16),
}

pub struct Segment {
    /// The version of Inventor, 12 for 2008 and 30 for 2026.
    pub version: u8,
    #[allow(dead_code)]
    pub id: [u8; 16],
    /// What its records refer to by a number, counted from 1.
    #[allow(dead_code)]
    pub links: Vec<Link>,
    data: Vec<u8>,
    records: Vec<(Kind, Range<usize>)>,
}

impl Segment {
    /// The first segment whose name starts with one of `names`, and which.
    pub fn find(file: &Compound, names: &[&str]) -> Option<(usize, Option<Self>)> {
        let mut found = None;
        for entry in file.entries().filter(|entry| entry.name.starts_with('M')) {
            let Some(description) = file.stream(entry) else { continue };
            let Some(header) = Header::read(&description) else { continue };
            if let Some(which) = names.iter().position(|name| header.name.starts_with(name)) {
                let records = format!("B{}", &entry.name[1..]);
                let segment = file.entry(&records).and_then(|entry| header.open(&file.stream(entry)?));
                if segment.is_some() {
                    return Some((which, segment));
                }
                found = Some((which, None));
            }
        }
        found
    }

    /// The type and the bytes of every record.
    pub fn records(&self) -> impl Iterator<Item = (Kind, &[u8])> {
        self.records.iter().map(|(kind, range)| (*kind, &self.data[range.clone()]))
    }

    /// The record that a reference in the data means. The highest bit of one
    /// says that the record belongs to the one that refers to it.
    pub fn record(&self, reference: u32) -> Option<(Kind, &[u8])> {
        let index = (reference & 0x7fff_ffff).checked_sub(1)?;
        let (kind, range) = self.records.get(index as usize)?;
        Some((*kind, &self.data[range.clone()]))
    }
}

/// The segments whose name `is_wanted`, with their names.
#[allow(dead_code)]
pub fn named(file: &Compound, is_wanted: impl Fn(&str) -> bool) -> Vec<(String, Segment)> {
    let descriptions = file.entries().filter(|entry| entry.name.starts_with('M'));
    let segments = descriptions.filter_map(|entry| {
        let description = file.stream(entry)?;
        let header = Header::read(&description).filter(|header| is_wanted(&header.name))?;
        let segment = header.open(&stream(file, &format!("B{}", &entry.name[1..]))?)?;
        Some((header.name, segment))
    });
    segments.collect()
}

struct Header<'a> {
    name: String,
    version: u8,
    id: [u8; 16],
    /// How it is compressed, and the rest of the stream.
    body: (u8, &'a [u8]),
}

impl<'a> Header<'a> {
    fn read(stream: &'a [u8]) -> Option<Self> {
        let mut reader = Reader::new(stream, 0);
        let title = reader.count()?;
        reader.take(title)?.starts_with(b"RSe Meta").then_some(())?;
        let format = reader.u16()?;
        let version = reader.take(16)?[10];
        let name = reader.text()?;
        let id = *reader.take(16)?.first_chunk()?;
        reader.take(12)?;
        for _ in 0..2 {
            // When it was saved, as text.
            if format <= 5 {
                reader.u32()?;
            }
            let length = reader.count()?;
            reader.take(length)?;
        }
        Some(Self { name, version, id, body: (reader.u8()?, &stream[reader.at..]) })
    }

    fn open(&self, stream: &[u8]) -> Option<Segment> {
        let tables = unpack(self.body.0, self.body.1, 4 * self.body.1.len())?;

        let mut reader = Reader::new(&tables, 14);
        let mut table = |size: usize| {
            let count = reader.count()?;
            let items = reader.take(count * size)?;
            reader.u32()?;
            Some(items)
        };
        let blocks = table(4)?;
        table(10)?;
        table(28)?;
        let kinds: Vec<Kind> =
            table(28)?.chunks_exact(28).filter_map(|item| item.first_chunk().map(|id| Kind::from_be_bytes(*id))).collect();

        let is_stored = |block: &u32| block >> 31 == 1;
        let stored = || blocks.chunks_exact(4).filter_map(|b| u32_at(b, 0)).filter(is_stored);
        // Each record has a number on both sides, and most have a byte more.
        let size = stored().fold(64, |sum: usize, block| sum.saturating_add((block & LENGTH) as usize + 9));
        let data = unpack(*stream.get(17)?, &stream[18..], size)?;
        let mut records = Vec::with_capacity(blocks.len() / 4);
        let mut reader = Reader::new(&data, 0);
        for block in blocks.chunks_exact(4) {
            let block = u32_at(block, 0)?;
            if !is_stored(&block) {
                if self.version > COUNTS_STORED {
                    records.push((0, 0..0));
                }
                continue;
            }
            let length = (block & LENGTH) as usize;
            // What is missing at the end of a damaged file is left out.
            let Some(selector) = reader.u32() else { break };
            let start = reader.at;
            if reader.take(length).is_none() || reader.u32().is_none() {
                break;
            }
            let page = (selector >> 8 & 0xff) as usize;
            let kind = kinds.get((page * 256 + (selector & 0xff) as usize).wrapping_sub(256));
            records.push((kind.copied().unwrap_or_default(), start..start + length));
            if self.version > NO_PROPERTIES && skip_properties(&mut reader).is_none() {
                break;
            }
        }
        let is_lost = records.is_empty() && stored().next().is_some();
        let links = links(&tables).unwrap_or_default();
        (!is_lost).then_some(Segment { version: self.version, id: self.id, links, data, records })
    }
}

/// The references to other segments. They are in the last of the tables, which
/// each have their length behind them, before a list of a fixed length.
fn links(tables: &[u8]) -> Option<Vec<Link>> {
    const LAST: usize = 4 + 18 * 4 + 16;
    let mut end = tables.len().checked_sub(LAST)?;
    let mut before = || {
        let length = u32_at(tables, end.checked_sub(4)?)? as usize;
        let table = tables.get((end - 4).checked_sub(length)?..end - 4)?;
        end -= 4 + length;
        Some(table)
    };
    let (records, _, targets, segments) = (before()?, before()?, before()?, before()?);
    // Each names a target and the record in it, a target names a segment, and
    // that one comes with the identifier of the file.
    let segments: Vec<[u8; 16]> = segments.get(4..)?.chunks_exact(32).filter_map(|item| item.first_chunk().copied()).collect();
    let segment = |item: &[u8]| segments.get(usize::from(u16_at(item, 16)?)).copied();
    let targets: Vec<_> = targets.get(4..)?.chunks_exact(20).map(segment).collect();
    let link = |item: &[u8]| {
        let number = |at| u16_at(item, at).map(u32::from);
        let segment = targets.get(usize::from(u16_at(item, 0)?)).copied().flatten().unwrap_or_default();
        Some(Link { segment, record: (number(2)? | number(4)? << 16, u16_at(item, 6)?) })
    };
    records.get(4..)?.chunks_exact(8).map(link).collect()
}

/// `size` is how long the result should be. No more room than the packed data
/// could fill is made for it.
fn unpack(method: u8, packed: &[u8], size: usize) -> Option<Vec<u8>> {
    /// How much shorter the data can become at best.
    const MOST: usize = 1032;
    let size = size.min(packed.len().saturating_mul(MOST)).min(MAX_SIZE);
    let data = match method {
        1 => {
            let options = DeflateOptions::default().set_size_hint(size).set_limit(MAX_SIZE).set_confirm_checksum(false);
            // What came before any damage can still be read.
            DeflateDecoder::new_with_options(packed, options).decode_zlib().unwrap_or_else(|error| error.data)
        }
        2 => {
            let mut source = packed;
            let mut decoder = FrameDecoder::new();
            decoder.init(&mut source).ok()?;
            let mut data = Vec::with_capacity(size);
            while !decoder.is_finished() && data.len() < MAX_SIZE {
                let is_good = decoder.decode_blocks(&mut source, BlockDecodingStrategy::UptoBlocks(1)).is_ok();
                data.extend(decoder.collect().unwrap_or_default());
                if !is_good {
                    break;
                }
            }
            data.extend(decoder.collect().unwrap_or_default());
            data
        }
        _ => return None,
    };
    Some(data)
}

fn skip_properties(reader: &mut Reader) -> Option<()> {
    if reader.u8()? == 0 {
        return Some(());
    }
    let count = reader.u32()?;
    if count >> 31 == 1 {
        return Some(());
    }
    for _ in 0..count {
        let name = reader.count()?;
        reader.take(name)?;
        let length = match reader.u32()? {
            1 => 3,
            3 | 7 => 4,
            8 | 10 => 6,
            11 => 10,
            14 => {
                reader.u16()?;
                reader.count()?
            }
            _ => return None,
        };
        reader.take(length)?;
    }
    reader.u32()?;
    let references = reader.count()?;
    if references > 0 {
        reader.take(8)?;
    }
    for _ in 0..references {
        let name = reader.count()?;
        reader.take(name + 4)?;
    }
    Some(())
}

/// The bytes of a stream that is there once in the file.
pub fn stream<'a>(file: &Compound<'a>, name: &str) -> Option<Cow<'a, [u8]>> {
    file.stream(file.entry(name)?)
}
