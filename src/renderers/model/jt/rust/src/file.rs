//! The outer layer of a JT file: header, table of contents and segments.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Read;

use crate::bytes::{Fault, Guid, Reader, Result, CUT_SHORT};
use crate::packet::Generation;

const HEADER_TEXT: usize = 80;
const SEGMENT_HEADER: usize = 24;
/// No graph of a real file comes near this size once it is unpacked.
const MAX_UNPACKED: usize = 1 << 30;
const BAD_COMPRESSION: Fault = "compressed data is damaged";

#[derive(Clone, Copy)]
pub struct Entry {
    pub offset: usize,
    pub length: usize,
}

/// One JT document. All offsets in it count from its start.
pub struct Document<'a> {
    data: &'a [u8],
    pub version: String,
    pub generation: Generation,
    entries: HashMap<Guid, Entry>,
    root: Guid,
}

/// The version in "Version 10.5 JT", when the data starts like a JT file.
pub fn version(data: &[u8]) -> Option<(&str, u32)> {
    let text = data.get(..HEADER_TEXT)?.strip_prefix(b"Version ")?;
    let end = text.iter().position(|b| *b == b' ')?;
    if !text[end..].starts_with(b" JT") {
        return None;
    }
    let number = std::str::from_utf8(&text[..end]).ok()?;
    Some((number, number.split('.').next()?.parse().ok()?))
}

impl<'a> Document<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self> {
        let (number, major) = version(data).ok_or("its header is not that of a JT file")?;
        let generation = match major {
            0..=7 => return Err("its version is older than JT 8, which is not supported"),
            8 => Generation::V8,
            9 => Generation::V9,
            _ => Generation::V10,
        };
        let wide = generation == Generation::V10;
        let mut header = Reader::new(&data[HEADER_TEXT..]);
        if header.u8()? != 0 {
            return Err("it is stored in big-endian order, which is not supported");
        }
        header.u32()?;
        let contents = if wide { header.u64()? } else { u64::from(header.u32()?) };
        let root = header.array()?;

        let contents = usize::try_from(contents).ok().and_then(|at| data.get(at..)).ok_or(CUT_SHORT)?;
        let mut reader = Reader::new(contents);
        let count = reader.count(if wide { 32 } else { 28 })?;
        let mut entries = HashMap::with_capacity(count);
        for _ in 0..count {
            let id = reader.array()?;
            let offset = if wide { reader.u64()? } else { u64::from(reader.u32()?) };
            let length = reader.u32()? as usize;
            reader.u32()?;
            entries.insert(id, Entry { offset: usize::try_from(offset).unwrap_or(usize::MAX), length });
        }
        Ok(Self { data, version: number.to_owned(), generation, entries, root })
    }

    /// Where a segment is.
    pub fn entry(&self, id: &Guid) -> Option<Entry> {
        self.entries.get(id).copied()
    }

    /// The same file with only these segments, which are to follow what this
    /// gives in the same order.
    pub fn start_with(&self, segments: &[(Guid, Entry)]) -> Result<Vec<u8>> {
        let graph = self.entry(&self.root).ok_or(CUT_SHORT)?;
        let graph_bytes = graph.offset.checked_add(graph.length).and_then(|end| self.data.get(graph.offset..end)).ok_or(CUT_SHORT)?;
        let wide = self.generation == Generation::V10;
        let (place, entry) = if wide { (8, 32) } else { (4, 28) };
        let number = |out: &mut Vec<u8>, value: usize| out.extend_from_slice(&(value as u64).to_le_bytes()[..place]);
        let contents = HEADER_TEXT + 5 + place + 16;
        let mut at = contents + 4 + entry * (segments.len() + 1);
        let mut out = self.data[..HEADER_TEXT + 5].to_vec();
        number(&mut out, contents);
        out.extend_from_slice(&self.root);
        out.extend_from_slice(&(segments.len() as u32 + 1).to_le_bytes());
        for (id, length) in std::iter::once((&self.root, graph.length)).chain(segments.iter().map(|(id, entry)| (id, entry.length))) {
            out.extend_from_slice(id);
            number(&mut out, at);
            out.extend_from_slice(&(length as u32).to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            at += length;
        }
        out.extend_from_slice(graph_bytes);
        Ok(out)
    }

    /// The segment with the scene graph.
    pub fn graph(&self) -> Result<Cow<'a, [u8]>> {
        unpack(self.segment(&self.root)?)
    }

    /// A segment that is never compressed as a whole: the shapes.
    pub fn segment(&self, id: &Guid) -> Result<&'a [u8]> {
        let entry = self.entries.get(id).ok_or("the table of contents lacks a part of the file")?;
        let end = entry.offset.checked_add(entry.length).ok_or(CUT_SHORT)?;
        self.data.get(entry.offset..end).and_then(|s| s.get(SEGMENT_HEADER..)).ok_or(CUT_SHORT)
    }
}

fn unpack(data: &[u8]) -> Result<Cow<'_, [u8]>> {
    let mut reader = Reader::new(data);
    let flag = reader.u32()?;
    // The length counts the byte that names the algorithm.
    let length = reader.u32()? as usize;
    let algorithm = reader.u8()?;
    let data = reader.take(length.saturating_sub(1).min(reader.left()))?;
    match (flag, algorithm) {
        (2, 2) => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, MAX_UNPACKED).map(Cow::Owned).map_err(|_| BAD_COMPRESSION),
        (3, 3) => unpack_xz(data).map(Cow::Owned),
        (2 | 3, 2..) => Err("it uses an unknown compression"),
        _ => Ok(Cow::Borrowed(data)),
    }
}

/// The LZMA2 data of an XZ file. Siemens writes one block without filters, and
/// so the checksums and the index are of no use here.
fn unpack_xz(data: &[u8]) -> Result<Vec<u8>> {
    const STREAM_HEADER: usize = 12;
    const LZMA2: u8 = 0x21;
    let mut reader = Reader::new(data);
    if !reader.take(STREAM_HEADER)?.starts_with(b"\xfd7zXZ\0") {
        return Err(BAD_COMPRESSION);
    }
    let size = usize::from(reader.u8()?) * 4 + 3;
    let mut header = Reader::new(reader.take(size)?);
    let flags = header.u8()?;
    for _ in 0..(flags >> 6).count_ones() {
        while header.u8()? & 0x80 != 0 {}
    }
    if flags & 3 != 0 || header.u8()? != LZMA2 || header.u8()? != 1 {
        return Err(BAD_COMPRESSION);
    }
    let dictionary = match header.u8()? {
        bits @ 0..=39 => (2 | u32::from(bits) & 1) << (bits / 2 + 11),
        _ => return Err(BAD_COMPRESSION),
    };
    let packed = reader.rest();
    // A dictionary as large as the content is enough; files ask for up to 64 MB.
    let dictionary = dictionary.min(lzma2_size(packed)?.next_multiple_of(16).max(4096) as u32);
    let mut unpacked = Vec::new();
    lzma_rust2::Lzma2Reader::new(packed, dictionary, None)
        .take(MAX_UNPACKED as u64)
        .read_to_end(&mut unpacked)
        .map_err(|_| BAD_COMPRESSION)?;
    Ok(unpacked)
}

/// The size of LZMA2 data once unpacked, from the headers of its chunks.
fn lzma2_size(data: &[u8]) -> Result<usize> {
    let mut reader = Reader::new(data);
    let mut size = 0;
    loop {
        let control = reader.u8()?;
        let high_size = usize::from(reader.clone().array::<2>().map_or(0, u16::from_be_bytes)) + 1;
        match control {
            0 => return Ok(size),
            1 | 2 => {
                reader.take(2)?;
                reader.take(high_size)?;
                size += high_size;
            }
            0x80.. => {
                reader.take(2)?;
                let packed = usize::from(u16::from_be_bytes(reader.array()?)) + 1;
                reader.take(packed + usize::from(control >= 0xc0))?;
                size += (usize::from(control & 0x1f) << 16) + high_size;
            }
            _ => return Err(BAD_COMPRESSION),
        }
        if size > MAX_UNPACKED {
            return Err(BAD_COMPRESSION);
        }
    }
}

/// An element: the kind of object and its data. Those of the graph start with
/// the number of the object.
pub struct Element<'a> {
    pub kind: Guid,
    pub data: Reader<'a>,
}

/// The next element, or `None` at the mark that ends a list of them.
pub fn next_element<'a>(reader: &mut Reader<'a>) -> Result<Option<Element<'a>>> {
    let length = reader.u32()? as usize;
    let mut data = Reader::new(reader.take(length)?);
    let kind = data.array()?;
    if kind == [0xff; 16] {
        return Ok(None);
    }
    data.u8()?;
    Ok(Some(Element { kind, data }))
}
