//! The zip archive of a workbook, and large parts of it unpacked piece by piece.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::ops::Range;
use std::rc::Rc;

use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use uniview_opc::xml;
use uniview_opc::zip::Archive;
use uniview_opc::{Package, Relationships, Tree};

/// An archive together with its bytes, so that a sheet can go on being read later.
pub struct Parts {
    bytes: Rc<Vec<u8>>,
    archive: Archive,
    /// The same for the code that draws, which needs bytes of its own.
    package: OnceCell<Option<Package>>,
}

impl Parts {
    pub fn open(bytes: Vec<u8>) -> Option<Parts> {
        let archive = Archive::open(&bytes)?;
        Some(Parts { bytes: Rc::new(bytes), archive, package: OnceCell::new() })
    }

    pub fn package(&self) -> Option<&Package> {
        self.package.get_or_init(|| Package::open(self.bytes.to_vec()).ok()).as_ref()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.archive.names()
    }

    pub fn contains(&self, part: &str) -> bool {
        self.archive.contains(part)
    }

    pub fn read(&self, part: &str) -> Option<Cow<'_, [u8]>> {
        self.archive.read(&self.bytes, part).ok()
    }

    pub fn xml(&self, part: &str) -> Option<Cow<'_, str>> {
        self.read(part).map(xml::decode)
    }

    pub fn tree(&self, part: &str) -> Option<Tree> {
        let tree = Tree::parse(self.xml(part)?);
        tree.root().is_some().then_some(tree)
    }

    pub fn rels(&self, part: &str) -> Relationships {
        let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
        let slash = if folder.is_empty() { "" } else { "/" };
        let text = self.xml(&format!("{folder}{slash}_rels/{name}.rels"));
        text.map(|text| Relationships::parse(&text, part)).unwrap_or_default()
    }

    /// The main part, and the part named in the content types as a fallback.
    pub fn main_part(&self) -> Option<String> {
        let named = self.rels("").first("officeDocument").and_then(|r| r.part()).map(str::to_string);
        if let Some(part) = named.filter(|part| self.contains(part)) {
            return Some(part);
        }
        let usual = |name: &&str| {
            let name = name.to_ascii_lowercase();
            name.ends_with("workbook.xml") || name.ends_with("workbook.bin")
        };
        self.names().find(usual).map(str::to_string)
    }

    /// A part that is unpacked as far as it is needed.
    pub fn feed(&self, part: &str) -> Option<Feed> {
        if let Some(packed) = locate(&self.bytes, part) {
            return Some(Feed {
                data: self.bytes.clone(),
                packed,
                inflater: Some(Box::default()),
                buffer: Vec::new(),
                start: 0,
                given: 0,
                used: 0,
            });
        }
        // Stored as it is, or in an archive that needs more care.
        self.read(part).map(|bytes| Feed::whole(bytes.into_owned()))
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// Where the packed bytes of a deflated part are. `None` for anything unusual.
fn locate(bytes: &[u8], part: &str) -> Option<Range<usize>> {
    let end = memchr::memmem::rfind(bytes, b"PK\x05\x06")?;
    let (count, mut at) = (u16_at(bytes, end + 10)?, u32_at(bytes, end + 16)?);
    for _ in 0..count {
        let entry = bytes.get(at..).filter(|entry| entry.starts_with(b"PK\x01\x02"))?;
        let (name, extra, comment) = (u16_at(entry, 28)?, u16_at(entry, 30)?, u16_at(entry, 32)?);
        if entry.get(46..46 + name)?.eq_ignore_ascii_case(part.as_bytes()) {
            let (flags, method) = (u16_at(entry, 8)?, u16_at(entry, 10)?);
            let (size, local) = (u32_at(entry, 20)?, u32_at(entry, 42)?);
            let header = bytes.get(local..).filter(|header| header.starts_with(b"PK\x03\x04"))?;
            let start = local + 30 + u16_at(header, 26)? + u16_at(header, 28)?;
            let packed = start..start.checked_add(size)?;
            return (method == 8 && flags & 1 == 0 && packed.end <= bytes.len()).then_some(packed);
        }
        at = at.checked_add(46 + name + extra + comment)?;
    }
    None
}

/// Deflate refers back to at most this many bytes.
const HISTORY: usize = 32 << 10;

/// Unpacked in one go.
const STEP: usize = 256 << 10;

/// Nothing is unpacked beyond this: it would not fit into the browser's memory.
const MOST: usize = 3 << 30;

/// Above this, a part that is packed more than a thousand times is a bomb.
const ALWAYS_FINE: usize = 64 << 20;

/// Nobody writes a row or string this long: something is damaged.
const LONGEST: usize = 64 << 20;

/// The bytes of a part from front to back. What was used is dropped, so a part
/// of any size takes little memory.
pub struct Feed {
    data: Rc<Vec<u8>>,
    packed: Range<usize>,
    /// `None` when everything is in `buffer`.
    inflater: Option<Box<DecompressorOxide>>,
    buffer: Vec<u8>,
    /// Bytes before it are used.
    start: usize,
    given: usize,
    /// Bytes used so far.
    used: usize,
}

impl Feed {
    pub fn whole(buffer: Vec<u8>) -> Feed {
        Feed { data: Rc::default(), packed: 0..0, inflater: None, buffer, start: 0, given: 0, used: 0 }
    }

    /// What is there and not used yet.
    pub fn bytes(&self) -> &[u8] {
        &self.buffer[self.start..]
    }

    pub fn advance(&mut self, count: usize) {
        let count = count.min(self.buffer.len() - self.start);
        self.start += count;
        self.used += count;
    }

    /// How far the part is used.
    pub fn position(&self) -> usize {
        self.used
    }

    pub fn is_complete(&self) -> bool {
        self.inflater.is_none()
    }

    /// Unpack some more. False when there is nothing more.
    pub fn more(&mut self) -> bool {
        let Some(inflater) = &mut self.inflater else { return false };
        let used = self.start.saturating_sub(HISTORY);
        if used > STEP {
            self.buffer.drain(..used);
            self.start -= used;
        }
        let at = self.buffer.len();
        self.buffer.resize(at + STEP, 0);
        let input = &self.data[self.packed.clone()];
        let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        let (status, taken, given) = decompress(inflater, input, &mut self.buffer, at, flags);
        self.buffer.truncate(at + given);
        self.packed.start += taken;
        self.given += given;
        let bomb = self.given > ALWAYS_FINE && self.given / 1000 > self.packed.end;
        if status != TINFLStatus::HasMoreOutput || self.given > MOST || bomb {
            self.inflater = None;
        }
        given > 0
    }

    /// Unpack everything that is left.
    pub fn rest(mut self) -> Vec<u8> {
        while self.more() {}
        self.buffer.split_off(self.start)
    }

    /// The next bytes up to and including `end`. `None` when it does not come:
    /// then everything that is left is in [`Feed::bytes`].
    pub fn until(&mut self, end: &memchr::memmem::Finder) -> Option<usize> {
        let mut from = 0;
        loop {
            let bytes = self.bytes();
            if let Some(at) = end.find(&bytes[from..]) {
                return Some(from + at + end.needle().len());
            }
            from = bytes.len().saturating_sub(end.needle().len());
            if from > LONGEST || !self.more() {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_opc::testing::Zip;

    #[test]
    fn large_parts_come_in_pieces() {
        let text: String = (0..200_000).map(|i| format!("<row>{i}</row>")).collect();
        let zip = Zip::default().stored("a.txt", b"hello").deflated("xl/Big.xml", text.as_bytes()).finish();
        let parts = Parts::open(zip).unwrap();
        let mut feed = parts.feed("xl/big.xml").unwrap();
        let end = memchr::memmem::Finder::new("</row>");
        let mut rows = 0;
        while let Some(length) = feed.until(&end) {
            assert_eq!(&feed.bytes()[..length], format!("<row>{rows}</row>").as_bytes());
            feed.advance(length);
            rows += 1;
            assert!(feed.buffer.len() < 4 * STEP);
        }
        assert_eq!(rows, 200_000);
        assert!(feed.is_complete());
        assert_eq!(parts.feed("a.txt").unwrap().rest(), b"hello");
        assert!(parts.feed("missing").is_none());
        assert_eq!(parts.feed("xl/big.xml").unwrap().rest(), text.as_bytes());
    }

    #[test]
    fn a_damaged_part_ends_early() {
        let mut zip = Zip::default().deflated("a", "some words ".repeat(50_000).as_bytes()).finish();
        for b in &mut zip[60..70] {
            *b ^= 0x5A;
        }
        let parts = Parts::open(zip).unwrap();
        if let Some(feed) = parts.feed("a") {
            assert!(feed.rest().len() <= 550_000);
        }
    }
}
