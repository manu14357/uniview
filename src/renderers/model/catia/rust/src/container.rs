//! The container of every CATIA V5 file: named streams, each cut into pieces
//! that lie anywhere in the file. One stream of a part is such a container
//! itself, with what the part shows on screen.

use std::borrow::Cow;

use crate::bytes::u32_be;

const MAGIC: &[u8] = b"V5_CFV2\0";
const DIRECTORY: &[u8] = b"CATIA_V5 CB0001\0";
/// Bytes of a stream's entry before its list of pieces.
const ENTRY: usize = 0x54;
const PIECE: usize = 20;

pub struct Container<'a> {
    data: Cow<'a, [u8]>,
    streams: Vec<Stream>,
}

struct Stream {
    name: String,
    length: usize,
    /// Where each piece starts, and how long it is.
    pieces: Vec<(usize, usize)>,
}

impl<'a> Container<'a> {
    pub fn open(data: impl Into<Cow<'a, [u8]>>) -> Option<Self> {
        let data = data.into();
        let file = &*data;
        if !file.starts_with(MAGIC) {
            return None;
        }
        let start = u32_be(file, MAGIC.len())? as usize;
        let length = u32_be(file, MAGIC.len() + 4)? as usize;
        let directory = file.get(start..start.saturating_add(length).min(file.len()))?;
        if !directory.starts_with(DIRECTORY) {
            return None;
        }
        // What lies between the entries is not the same in all versions, and so
        // an entry is known by its pieces, which must add up.
        let mut streams = Vec::new();
        let mut at = DIRECTORY.len();
        while at + ENTRY <= directory.len() {
            match read_entry(file.len(), directory, at) {
                Some(stream) => {
                    at += ENTRY + stream.pieces.len() * PIECE;
                    streams.push(stream);
                }
                None => at += 1,
            }
        }
        Some(Self { data, streams })
    }

    /// The containers in streams.
    pub fn inner(&self) -> impl Iterator<Item = Container<'_>> {
        let starts_one = |stream: &&Stream| self.data[stream.pieces[0].0..].starts_with(MAGIC);
        self.streams.iter().filter(starts_one).filter_map(|stream| Container::open(self.join(stream)))
    }

    /// The longest stream of this name.
    pub fn stream(&self, name: &str) -> Option<Cow<'_, [u8]>> {
        let stream = self.streams.iter().filter(|stream| stream.name == name).max_by_key(|stream| stream.length)?;
        Some(self.join(stream))
    }

    pub fn all_streams(&self) -> impl Iterator<Item = Cow<'_, [u8]>> {
        self.streams.iter().map(|stream| self.join(stream))
    }

    fn join(&self, stream: &Stream) -> Cow<'_, [u8]> {
        let piece = |(start, length): (usize, usize)| &self.data[start..start + length];
        let first = stream.pieces[0].0;
        let mut end = first;
        let in_one = stream.pieces.iter().all(|(start, length)| {
            let follows = *start == end;
            end = start + length;
            follows
        });
        if in_one {
            return Cow::Borrowed(&self.data[first..end]);
        }
        let mut data = Vec::with_capacity(stream.length);
        stream.pieces.iter().for_each(|place| data.extend_from_slice(piece(*place)));
        Cow::Owned(data)
    }
}

fn read_entry(file_length: usize, directory: &[u8], at: usize) -> Option<Stream> {
    let count = u32_be(directory, at + 0x50)? as usize;
    if count == 0 || count > (directory.len() - at) / PIECE {
        return None;
    }
    let length = u32_be(directory, at + 0xc)? as usize;
    // Pieces may not overlap in an honest file; without this a small file could
    // ask for any amount of memory.
    if length > file_length {
        return None;
    }
    let mut pieces = Vec::new();
    let mut end = 0;
    for entry in directory.get(at + ENTRY..)?.get(..count * PIECE)?.chunks_exact(PIECE) {
        let value = |i: usize| u32_be(entry, i * 4).map(|value| value as usize);
        let (start, size) = (value(0)?, value(1)?);
        let fits = start.checked_add(size).is_some_and(|end| end <= file_length);
        if size == 0 || value(2)? != size || value(3)? != end || !fits {
            return None;
        }
        pieces.push((start, size));
        end += size;
    }
    (end == length).then(|| Stream { name: read_name(directory, at), length, pieces })
}

/// The name ends in front of the entry; the oldest versions keep it inside.
fn read_name(directory: &[u8], at: usize) -> String {
    let letter = |pair: &[u8]| matches!(pair, [b' '..=b'~', 0]).then(|| char::from(pair[0]));
    let before = &directory[..at.saturating_sub(3)];
    let name: String = before.rchunks_exact(2).map_while(letter).collect();
    if name.is_empty() {
        return directory[at + 0x10..at + 0x50].chunks_exact(2).map_while(letter).collect();
    }
    name.chars().rev().collect()
}
