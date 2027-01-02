//! The two containers of SolidWorks: compound files, and since about 2015 one
//! of its own. That is laid out like a ZIP file, but with other signatures and
//! with the two halves of every byte of a name swapped. Streams are packed: in
//! compound files those with `__ZLB` after their name, before about 2007 `__Zip`.

use std::borrow::Cow;

use zune_inflate::{DeflateDecoder, DeflateOptions};

use crate::bytes::{u16_at, u32_at};
use crate::compound::Compound;
use crate::explode::explode;

/// Offsets in the newer container start after its header.
const HEADER: usize = 8;
const LOCAL_ENTRY: usize = 30;
const CENTRAL_ENTRY: usize = 46;
const END_ENTRY: usize = 22;
const DEFLATE: u16 = 8;
/// Deflate cannot make data more than this many times smaller.
pub const MOST_PACKED: usize = 1032;
const ZLIB_HEADER: usize = 2;
const LARGEST: usize = 1 << 30;
/// What the packed streams of compound files start with.
pub const PACKED: [u8; 16] = [0x23, 0x1d, 0xd5, 0x71, 0xda, 0x81, 0x48, 0xa2, 0xa8, 0x58, 0x98, 0xb2, 0x1b, 0x89, 0xef, 0x99];

pub struct Container<'a> {
    data: &'a [u8],
    streams: Streams<'a>,
}

enum Streams<'a> {
    Compound(Compound<'a>),
    Archive(Vec<Member>),
}

/// A stream as it is in the file.
pub enum Packed<'a> {
    Not(Cow<'a, [u8]>),
    /// See [`frame`].
    Frames(Cow<'a, [u8]>),
    /// With its size after unpacking.
    Deflate(&'a [u8], usize),
}

struct Member {
    name: String,
    method: u16,
    start: usize,
    packed: usize,
    size: usize,
}

impl<'a> Container<'a> {
    /// `None` when the file is of another kind.
    pub fn open(data: &'a [u8]) -> Option<Self> {
        let streams = match Compound::open(data) {
            Some(file) => Streams::Compound(file),
            None => Streams::Archive(members(data)?),
        };
        let file = Self { data, streams };
        let is_solidworks = file.names().any(|name| name.starts_with("_MO_VERSION_") || name.starts_with("ModelStamps"));
        is_solidworks.then_some(file)
    }

    /// The names of streams without their folders, and those of the folders.
    pub fn names(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        match &self.streams {
            Streams::Compound(file) => Box::new(file.entries().map(|entry| &*entry.name)),
            Streams::Archive(members) => Box::new(members.iter().flat_map(|member| member.name.split('/'))),
        }
    }

    /// Bytes in the file.
    pub fn size(&self) -> usize {
        self.data.len()
    }

    /// Whether this is a drawing, which has streams of its own.
    pub fn is_drawing(&self) -> bool {
        self.names().any(|name| name.starts_with("DrawingViews") || name.starts_with("SheetPreview"))
    }

    /// The version of the display data: 1000 for each SolidWorks version,
    /// starting in the 1990s. 9000 is SolidWorks 2016.
    pub fn display_version(&self) -> Option<u32> {
        self.names().find_map(|name| name.strip_prefix("_DL_VERSION_")?.parse().ok())
    }

    pub fn stream(&self, folder: &str, name: &str) -> Option<Cow<'a, [u8]>> {
        match self.packed(folder, name)? {
            Packed::Not(data) => Some(data),
            Packed::Frames(packed) => unpack_frames(&packed).map(Cow::Owned),
            Packed::Deflate(packed, size) => unpack(packed, size).map(Cow::Owned),
        }
    }

    /// A stream of an object in a compound file. Several objects have streams
    /// with the same name, so one from another folder will not do.
    pub fn stream_of(&self, object: &str, name: &str) -> Option<Cow<'a, [u8]>> {
        let Streams::Compound(file) = &self.streams else { return None };
        file.stream(file.entries().find(|entry| entry.folder == object && entry.name == name)?)
    }

    pub fn packed(&self, folder: &str, name: &str) -> Option<Packed<'a>> {
        match &self.streams {
            Streams::Compound(file) => {
                let packed = file.entry_in(folder, &format!("{name}__ZLB"));
                let Some(entry) = packed else {
                    if let Some(entry) = file.entry_in(folder, &format!("{name}__Zip")) {
                        return explode(&file.stream(entry)?).map(|data| Packed::Not(data.into()));
                    }
                    return file.stream(file.entry_in(folder, name)?).map(Packed::Not);
                };
                Some(Packed::Frames(match file.stream(entry)? {
                    Cow::Borrowed(data) => data.strip_prefix(&PACKED)?.into(),
                    Cow::Owned(mut data) if data.starts_with(&PACKED) => {
                        data.drain(..PACKED.len());
                        data.into()
                    }
                    Cow::Owned(_) => return None,
                }))
            }
            Streams::Archive(members) => {
                let is_wanted = |member: &&Member| member.name.split_once('/') == Some((folder, name));
                let member = members.iter().find(is_wanted)?;
                let packed = self.data.get(member.start..)?;
                let packed = &packed[..member.packed.min(packed.len())];
                if member.method != DEFLATE {
                    return Some(Packed::Not(packed.into()));
                }
                Some(Packed::Deflate(packed, member.size))
            }
        }
    }
}

/// What a version of the display data is called.
pub fn version_name(version: u32) -> String {
    match version {
        5000..40000 => format!("SolidWorks {}", version / 1000 + 2007),
        4700..5000 => "SolidWorks 2011".into(),
        4400..4700 => "SolidWorks 2010".into(),
        4100..4400 => "SolidWorks 2009".into(),
        3800..4100 => "SolidWorks 2008".into(),
        _ => "SolidWorks".into(),
    }
}

fn unpack(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    if size > packed.len().saturating_mul(MOST_PACKED).min(LARGEST) {
        return None;
    }
    // The decoder is faster with some space after the end.
    const SPARE: usize = 1024;
    let options = DeflateOptions::default().set_size_hint(size + SPARE).set_limit(size + SPARE);
    let data = DeflateDecoder::new_with_options(packed, options).decode_deflate().ok()?;
    (data.len() <= size).then_some(data)
}

/// What follows the mark of packed data: frames of up to a megabyte, each with
/// its size before and after packing. Gives the size and the packed data of the
/// one at `at`, and where the next one is.
pub fn frame(data: &[u8], at: usize) -> Option<(usize, &[u8], usize)> {
    let (size, packed) = (u32_at(data, at)? as usize, u32_at(data, at + 4)? as usize);
    let end = (at + 8).checked_add(packed).filter(|_| packed > 0)?;
    Some((size, data.get(at + 8..end)?, end))
}

pub fn unpack_frame(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    // The checksum is not looked at: what it would find shows up in the data.
    unpack(packed.get(ZLIB_HEADER..)?, size)
}

/// Unpacks all frames. The Parasolid data in a file is packed the same way.
pub fn unpack_frames(packed: &[u8]) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut at = 0;
    while let Some((size, packed, next)) = frame(packed, at).filter(|_| data.len() <= LARGEST) {
        let frame = unpack_frame(packed, size)?;
        if data.is_empty() {
            data = frame;
        } else {
            data.extend_from_slice(&frame);
        }
        at = next;
    }
    Some(data)
}

/// The list at the end of the newer container. Its signatures differ from file
/// to file, so it is found by its numbers; there can be other data after it.
fn members(data: &[u8]) -> Option<Vec<Member>> {
    let is_end = |at: usize| {
        let number = |offset| u16_at(data, at + offset);
        let count = number(10)?;
        if number(4)? != 0 || number(6)? != 0 || count == 0 || number(8)? != count {
            return None;
        }
        let (size, start) = (u32_at(data, at + 12)? as usize, u32_at(data, at + 16)? as usize);
        let start = start.checked_add(HEADER)?;
        (start.checked_add(size)? == at).then_some((start, count))
    };
    let (mut at, count) = (0..(data.len() + 1).checked_sub(END_ENTRY)?).rev().find_map(is_end)?;
    let mut members = Vec::with_capacity(count.into());
    for _ in 0..count {
        let entry = data.get(at..)?;
        let length = |offset| u16_at(entry, offset).map(usize::from);
        let size = |offset| u32_at(entry, offset).map(|n| n as usize);
        let name = entry.get(CENTRAL_ENTRY..CENTRAL_ENTRY + length(28)?)?;
        at += CENTRAL_ENTRY + name.len() + length(30)? + length(32)?;
        let local = size(42)?.checked_add(HEADER)?;
        let Some((names, extra)) = u16_at(data, local.saturating_add(26)).zip(u16_at(data, local.saturating_add(28))) else { continue };
        members.push(Member {
            name: String::from_utf8_lossy(&name.iter().map(|b| b.rotate_left(4)).collect::<Vec<_>>()).into_owned(),
            method: u16_at(entry, 10)?,
            start: local + LOCAL_ENTRY + usize::from(names) + usize::from(extra),
            packed: size(20)?,
            size: size(24)?,
        });
    }
    Some(members)
}
