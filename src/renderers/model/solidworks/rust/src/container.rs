//! The two containers of SolidWorks: compound files, and since about 2015 one
//! of its own. That is laid out like a ZIP file, but with other signatures and
//! with the two halves of every byte of a name swapped.

use std::borrow::Cow;

use zune_inflate::{DeflateDecoder, DeflateOptions};

use crate::bytes::{u16_at, u32_at};
use crate::compound::Compound;

/// Offsets in the newer container start after its header.
const HEADER: usize = 8;
const LOCAL_ENTRY: usize = 30;
const CENTRAL_ENTRY: usize = 46;
const END_ENTRY: usize = 22;
const DEFLATE: u16 = 8;
/// Deflate cannot make data more than this many times smaller.
const MOST_PACKED: usize = 1032;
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
        match &self.streams {
            Streams::Compound(file) => {
                let packed = file.entry_in(folder, &format!("{name}__ZLB"));
                let Some(entry) = packed else { return file.stream(file.entry_in(folder, name)?) };
                unpack_frames(file.stream(entry)?.strip_prefix(&PACKED)?).map(Cow::Owned)
            }
            Streams::Archive(members) => {
                let is_wanted = |member: &&Member| member.name.split_once('/') == Some((folder, name));
                let member = members.iter().find(is_wanted)?;
                let packed = self.data.get(member.start..)?;
                let packed = &packed[..member.packed.min(packed.len())];
                if member.method != DEFLATE {
                    return Some(Cow::Borrowed(packed));
                }
                unpack(packed, member.size).map(Cow::Owned)
            }
        }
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

/// Unpacks what follows the mark of packed data: frames of up to a megabyte,
/// each with its size before and after packing. The Parasolid data in a file
/// is packed the same way.
pub fn unpack_frames(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    while let (Some(size), Some(packed)) = (u32_at(rest, 0), u32_at(rest, 4)) {
        let Some((frame, next)) = rest[8..].split_at_checked(packed as usize) else { break };
        if packed == 0 || data.len() > LARGEST {
            break;
        }
        // The checksum is not looked at: what it would find shows up in the data.
        let frame = unpack(frame.get(ZLIB_HEADER..)?, size as usize)?;
        if data.is_empty() {
            data = frame;
        } else {
            data.extend_from_slice(&frame);
        }
        rest = next;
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
