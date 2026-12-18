//! The two containers of NX: compound files up to NX 11 or 12, and after that
//! one of its own that starts with `SPLMSSTR`.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::bytes::{u32_at, u64_at};
use crate::compound::Compound;

const SIGNATURE: &[u8] = b"SPLMSSTR";
const HEADER: usize = 25;
const PREFIX: &str = "/Root/";

pub enum Container<'a> {
    Compound(Compound<'a>),
    Streams(HashMap<&'a str, &'a [u8]>),
}

impl<'a> Container<'a> {
    /// `None` when the file is of another kind.
    pub fn open(data: &'a [u8]) -> Option<Self> {
        if data.starts_with(SIGNATURE) {
            return Some(Self::Streams(streams(data)));
        }
        let file = Compound::open(data)?;
        // SolidWorks, Inventor and Solid Edge write compound files too.
        file.contains("UG_PART/UG_PART").then_some(Self::Compound(file))
    }

    pub fn stream(&self, path: &str) -> Option<Cow<'a, [u8]>> {
        match self {
            Self::Compound(file) => file.stream(path),
            Self::Streams(streams) => streams.get(path).map(|s| Cow::Borrowed(*s)),
        }
    }
}

/// The streams by path. There are two lists of them, one after the header and
/// one at the end, where NX adds what is not needed to load a part.
fn streams(data: &[u8]) -> HashMap<&str, &[u8]> {
    let mut streams = HashMap::new();
    read_list(data, HEADER, b"HEADER", &mut streams);
    let footer = u64_at(data, 17).map_or(u64::MAX, |v| v & 0xffff_ffff_ffff);
    if let Ok(footer) = usize::try_from(footer) {
        read_list(data, footer, b"FOOTER", &mut streams);
    }
    streams
}

fn read_list<'a>(data: &'a [u8], at: usize, title: &[u8], streams: &mut HashMap<&'a str, &'a [u8]>) -> Option<()> {
    data.get(at..)?.starts_with(title).then_some(())?;
    let mut at = at + title.len();
    let count = u32_at(data, at)?;
    at += 4;
    for _ in 0..count {
        let name_end = at.checked_add(4)?.checked_add(u32_at(data, at)? as usize)?;
        let name = data.get(at + 4..name_end)?;
        let (start, length) = (u64_at(data, name_end)?, u64_at(data, name_end + 8)?);
        at = name_end + 16;
        // Folders are in the list as well; their numbers mean something else
        // and can be too large for memory addresses.
        let place = |number: Option<u64>| number.and_then(|n| usize::try_from(n).ok()).unwrap_or(usize::MAX);
        let range = place(Some(start))..place(start.checked_add(length));
        let Some(stream) = data.get(range).filter(|s| !s.is_empty()) else { continue };
        if let Some(name) = std::str::from_utf8(name).ok().and_then(|n| n.strip_prefix(PREFIX)) {
            streams.insert(name, stream);
        }
    }
    Some(())
}
