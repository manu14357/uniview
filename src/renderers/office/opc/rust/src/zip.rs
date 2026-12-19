//! The zip archive: its directory, and parts inflated one at a time.
//!
//! The directory is trusted where it makes sense and nowhere else: writers get
//! sizes, offsets and checksums wrong, and an archive that was cut off has no
//! directory at all and is then read from its local headers.

use std::borrow::Cow;
use std::collections::HashMap;

use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

/// No part may be larger; wasm has 4 GB for everything.
const MOST_BYTES: usize = 768 << 20;
/// A part may be this large however well it is packed.
const ALWAYS_FINE: usize = 64 << 20;
/// Above [`ALWAYS_FINE`], more than this many times its packed size is a bomb.
/// Spreadsheets of empty cells reach about 100.
const MOST_RATIO: usize = 400;
/// More directory entries than any document has.
const MOST_ENTRIES: usize = 1 << 20;

/// Why a part cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartError {
    Missing,
    /// Encrypted with a zip password (not how Office protects files).
    Encrypted,
    /// Packed with something other than "stored" and "deflate".
    Method(u16),
    /// Unpacks to more than any document needs.
    TooLarge,
    Damaged,
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    method: u16,
    encrypted: bool,
    /// Packed size; `None` when only the packed data itself says where it ends.
    packed: Option<usize>,
    /// What the directory claims; a hint for the first allocation.
    size: usize,
    /// Where the local header starts.
    header: usize,
}

/// The directory of an archive. It does not hold the bytes: every method that
/// reads takes them, so that the owner can keep them where it wants.
#[derive(Clone, Debug, Default)]
pub struct Archive {
    entries: Vec<Entry>,
    /// Lower-case names; Office compares part names without case.
    by_name: HashMap<String, usize>,
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?)))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn u64_at(data: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u64::from_le_bytes(data.get(at..at.checked_add(8)?)?.try_into().ok()?)).ok()
}

/// The form names are compared in: `/` between folders, none in front, lower case.
pub fn normal_name(name: &str) -> String {
    let name = name.trim_start_matches(['/', '\\']);
    name.chars().map(|c| if c == '\\' { '/' } else { c.to_ascii_lowercase() }).collect()
}

impl Archive {
    /// Read the directory. `None` if these bytes are no zip archive at all.
    pub fn open(bytes: &[u8]) -> Option<Self> {
        let entries = match directory(bytes) {
            Some(entries) if !entries.is_empty() => entries,
            _ => local_headers(bytes),
        };
        if entries.is_empty() {
            return None;
        }
        let mut by_name = HashMap::with_capacity(entries.len());
        for (i, entry) in entries.iter().enumerate() {
            by_name.entry(normal_name(&entry.name)).or_insert(i);
        }
        Some(Self { entries, by_name })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The names of all files, as written but with `/` between folders.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    fn find(&self, name: &str) -> Option<&Entry> {
        let name = normal_name(name);
        let at = self.by_name.get(&name).or_else(|| {
            // Relationships escape what the archive may have written as it is.
            name.contains('%').then(|| self.by_name.get(&percent_decoded(&name))).flatten()
        })?;
        self.entries.get(*at)
    }

    /// The size the directory claims for an unpacked part. Only a hint.
    pub fn claimed_size(&self, name: &str) -> Option<usize> {
        self.find(name).map(|entry| entry.size)
    }

    /// Unpack one part. A part that is cut off or damaged gives what could be
    /// unpacked, as long as that is something.
    pub fn read<'b>(&self, bytes: &'b [u8], name: &str) -> Result<Cow<'b, [u8]>, PartError> {
        let entry = self.find(name).ok_or(PartError::Missing)?;
        let data = packed(bytes, entry)?;
        match entry.method {
            0 => Ok(Cow::Borrowed(data)),
            _ => inflate(data, entry.size).map(Cow::Owned),
        }
    }

    /// Unpack one part piece by piece, to show the start of a very large part
    /// before all of it is unpacked.
    pub fn stream<'b>(&self, bytes: &'b [u8], name: &str) -> Result<PartStream<'b>, PartError> {
        let entry = self.find(name).ok_or(PartError::Missing)?;
        Ok(PartStream {
            data: packed(bytes, entry)?,
            at: 0,
            given: 0,
            inflater: (entry.method != 0).then(|| Box::new(Inflater::default())),
            done: false,
        })
    }
}

fn percent_decoded(name: &str) -> String {
    let (bytes, mut out, mut i) = (name.as_bytes(), Vec::with_capacity(name.len()), 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| name.get(i + 1..i + 3)).flatten();
        match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte.to_ascii_lowercase());
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The packed bytes of an entry, found through its local header.
fn packed<'b>(bytes: &'b [u8], entry: &Entry) -> Result<&'b [u8], PartError> {
    if entry.encrypted {
        return Err(PartError::Encrypted);
    }
    if !matches!(entry.method, 0 | 8) {
        return Err(PartError::Method(entry.method));
    }
    let local = bytes.get(entry.header..).filter(|local| local.starts_with(b"PK\x03\x04")).ok_or(PartError::Damaged)?;
    let name = u16_at(local, 26).ok_or(PartError::Damaged)?;
    let extra = u16_at(local, 28).ok_or(PartError::Damaged)?;
    // A local header may claim lengths that the directory does not support.
    let start = 30 + name + extra;
    let data = local.get(start..).ok_or(PartError::Damaged)?;
    Ok(match entry.packed {
        Some(size) => &data[..size.min(data.len())],
        None => data,
    })
}

fn limit(packed: usize) -> usize {
    packed.saturating_mul(MOST_RATIO).clamp(ALWAYS_FINE, MOST_BYTES)
}

fn inflate(data: &[u8], claimed: usize) -> Result<Vec<u8>, PartError> {
    let most = limit(data.len());
    // Deflate packs no better than 1032 to 1, so a larger claim is wrong.
    let hint = claimed.min(data.len().saturating_mul(1032)).min(most);
    let mut out = vec![0; if hint == 0 { data.len().saturating_mul(4).clamp(256, most) } else { hint }];
    let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let mut state = DecompressorOxide::new();
    let (mut read, mut written) = (0, 0);
    loop {
        let (status, taken, given) = decompress(&mut state, data.get(read..).unwrap_or(&[]), &mut out, written, flags);
        read += taken;
        written += given;
        match status {
            TINFLStatus::HasMoreOutput if out.len() >= most => return Err(PartError::TooLarge),
            TINFLStatus::HasMoreOutput => out.resize(out.len().saturating_mul(2).clamp(256, most), 0),
            TINFLStatus::Done => break,
            _ if written > 0 => break, // damaged or cut off: what there is
            _ => return Err(PartError::Damaged),
        }
    }
    out.truncate(written);
    Ok(out)
}

struct Inflater {
    state: DecompressorOxide,
    window: Vec<u8>,
    at: usize,
}

impl Default for Inflater {
    fn default() -> Self {
        Self { state: DecompressorOxide::new(), window: vec![0; WINDOW], at: 0 }
    }
}

/// A power of two, at least the 32 KB deflate may refer back to.
const WINDOW: usize = 128 << 10;

/// A part being unpacked; see [`Archive::stream`].
pub struct PartStream<'b> {
    data: &'b [u8],
    at: usize,
    given: usize,
    inflater: Option<Box<Inflater>>,
    done: bool,
}

impl PartStream<'_> {
    /// Append the next 1 to 128 KB to `out`. `false` at the end of the part, or
    /// where it is damaged.
    pub fn read_more(&mut self, out: &mut Vec<u8>) -> bool {
        if self.done {
            return false;
        }
        let Some(inflater) = &mut self.inflater else {
            out.extend_from_slice(self.data);
            self.done = true;
            return !self.data.is_empty();
        };
        let rest = self.data.get(self.at..).unwrap_or(&[]);
        let (status, taken, given) = decompress(&mut inflater.state, rest, &mut inflater.window, inflater.at, 0);
        out.extend_from_slice(&inflater.window[inflater.at..inflater.at + given]);
        self.at += taken;
        self.given += given;
        inflater.at = (inflater.at + given) & (WINDOW - 1);
        self.done = status != TINFLStatus::HasMoreOutput || self.given >= limit(self.data.len());
        given > 0
    }
}

/// The central directory, or `None` when there is none that makes sense.
fn directory(bytes: &[u8]) -> Option<Vec<Entry>> {
    let lowest = bytes.len().saturating_sub(65_557 + 1024); // and some bytes after the end
    let tail = &bytes[lowest..];
    let end = memchr::memmem::rfind(tail, b"PK\x05\x06")? + lowest;
    let mut count = u16_at(bytes, end + 10)?;
    let mut size = u32_at(bytes, end + 12)?;
    let mut start = u32_at(bytes, end + 16)?;
    let mut after = end; // where the directory should end
    if let Some((at, zip64)) = zip64_end(bytes, end) {
        (count, size, start) = zip64;
        after = at;
    }
    let found = |at: usize| bytes.get(at..).is_some_and(|rest| rest.starts_with(b"PK\x01\x02"));
    // Bytes in front of the archive shift every offset in it.
    let real = after.checked_sub(size).filter(|real| found(*real));
    let shift = match real {
        Some(real) if real != start => real as i64 - start as i64,
        _ => 0,
    };
    let shifted = |at: usize| usize::try_from(i64::try_from(at).ok()? + shift).ok();
    let mut at = shifted(start).filter(|at| found(*at))?;
    let mut entries = Vec::with_capacity(count.min(4096));
    // The count is wrong in archives with more than 65,535 files, so read on
    // for as long as there are entries.
    while entries.len() < MOST_ENTRIES && found(at) {
        let Some((mut entry, next)) = directory_entry(bytes, at) else { break };
        at = next;
        let Some(header) = shifted(entry.header) else { continue };
        entry.header = header;
        if !entry.name.ends_with('/') {
            entries.push(entry);
        }
    }
    Some(entries)
}

/// Position of the zip64 end record, and the count, size and start in it.
fn zip64_end(bytes: &[u8], end: usize) -> Option<(usize, (usize, usize, usize))> {
    let locator = end.checked_sub(20)?;
    if !bytes.get(locator..)?.starts_with(b"PK\x06\x07") {
        return None;
    }
    let is_record = |at: &usize| bytes.get(*at..).is_some_and(|rest| rest.starts_with(b"PK\x06\x06"));
    let at = u64_at(bytes, locator + 8).filter(is_record).or_else(|| locator.checked_sub(56).filter(is_record))?;
    Some((at, (u64_at(bytes, at + 32)?, u64_at(bytes, at + 40)?, u64_at(bytes, at + 48)?)))
}

/// The entry at `at` and the position of the next one.
fn directory_entry(bytes: &[u8], at: usize) -> Option<(Entry, usize)> {
    let head = bytes.get(at..)?;
    let (flags, method) = (u16_at(head, 8)?, u16_at(head, 10)? as u16);
    let (mut packed, mut size, mut header) = (u32_at(head, 20)?, u32_at(head, 24)?, u32_at(head, 42)?);
    let (name_length, extra_length, comment) = (u16_at(head, 28)?, u16_at(head, 30)?, u16_at(head, 32)?);
    let name = head.get(46..46 + name_length)?;
    let mut extra = head.get(46 + name_length..46 + name_length + extra_length).unwrap_or(&[]);
    while let (Some(id), Some(length)) = (u16_at(extra, 0), u16_at(extra, 2)) {
        if id == 1 {
            // Zip64 sizes are there only for the fields that are full.
            let mut field = 4;
            for value in [&mut size, &mut packed, &mut header] {
                if *value == 0xFFFF_FFFF {
                    *value = u64_at(extra, field)?;
                    field += 8;
                }
            }
        }
        extra = extra.get(4 + length..).unwrap_or(&[]);
    }
    let entry = Entry {
        name: entry_name(name),
        method,
        encrypted: flags & 1 != 0,
        // Some writers put the sizes after the data and forget the directory.
        packed: (packed > 0 || size == 0).then_some(packed),
        size,
        header,
    };
    Some((entry, at + 46 + name_length + extra_length + comment))
}

/// UTF-8 in practice; anything else is kept recognisable.
fn entry_name(name: &[u8]) -> String {
    String::from_utf8_lossy(name).trim_start_matches(['/', '\\']).replace('\\', "/")
}

/// The files of an archive without a directory, from their local headers.
fn local_headers(bytes: &[u8]) -> Vec<Entry> {
    let (mut entries, mut at) = (Vec::new(), 0);
    while entries.len() < MOST_ENTRIES {
        let Some(next) = bytes.get(at..).and_then(|rest| memchr::memmem::find(rest, b"PK\x03\x04")) else { break };
        at += next;
        let Some((entry, end)) = local_entry(bytes, at) else {
            at += 4;
            continue;
        };
        if !entry.name.is_empty() && !entry.name.ends_with('/') {
            entries.push(entry);
        }
        at = end;
    }
    entries
}

fn local_entry(bytes: &[u8], at: usize) -> Option<(Entry, usize)> {
    let head = bytes.get(at..)?;
    let (flags, method) = (u16_at(head, 6)?, u16_at(head, 8)? as u16);
    let (packed, size) = (u32_at(head, 18)?, u32_at(head, 22)?);
    let (name_length, extra) = (u16_at(head, 26)?, u16_at(head, 28)?);
    let name = head.get(30..30 + name_length)?;
    let start = at + 30 + name_length + extra;
    let known = flags & 8 == 0 && packed != 0xFFFF_FFFF;
    let entry = Entry {
        name: entry_name(name),
        method,
        encrypted: flags & 1 != 0,
        packed: known.then_some(packed),
        size: if known { size } else { 0 },
        header: at,
    };
    Some((entry, if known { start.saturating_add(packed) } else { start }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{zip, Zip};

    fn text(archive: &Archive, bytes: &[u8], name: &str) -> String {
        String::from_utf8(archive.read(bytes, name).unwrap().into_owned()).unwrap()
    }

    #[test]
    fn reads_stored_and_deflated_files() {
        let long = "abc ".repeat(1000);
        let bytes = Zip::default().stored("a.txt", b"hello").deflated("b/C.txt", long.as_bytes()).finish();
        let archive = Archive::open(&bytes).unwrap();
        assert_eq!(archive.names().collect::<Vec<_>>(), ["a.txt", "b/C.txt"]);
        assert_eq!(text(&archive, &bytes, "a.txt"), "hello");
        assert_eq!(text(&archive, &bytes, "/B/c.TXT"), long);
        assert_eq!(archive.read(&bytes, "c").unwrap_err(), PartError::Missing);
    }

    #[test]
    fn takes_backslashes_and_escaped_names() {
        let bytes = zip(&[("\\xl\\my sheet.xml", "1")]);
        let archive = Archive::open(&bytes).unwrap();
        assert_eq!(text(&archive, &bytes, "xl/my sheet.xml"), "1");
        assert_eq!(text(&archive, &bytes, "xl/my%20sheet.xml"), "1");
    }

    #[test]
    fn reads_an_archive_behind_other_bytes() {
        let mut bytes = b"MZ some program".to_vec();
        bytes.extend(zip(&[("a", "one"), ("b", "two")]));
        let archive = Archive::open(&bytes).unwrap();
        assert_eq!(text(&archive, &bytes, "b"), "two");
    }

    #[test]
    fn reads_what_is_left_of_a_cut_off_archive() {
        let words = "many words ".repeat(50);
        let bytes = Zip::default().deflated("a", words.as_bytes()).described("b", b"second").stored("c", &[7; 400]).finish();
        let cut = &bytes[..bytes.len() - 300];
        let archive = Archive::open(cut).unwrap();
        assert_eq!(text(&archive, cut, "a"), words);
        assert_eq!(text(&archive, cut, "b"), "second");
        assert!(archive.read(cut, "c").unwrap().len() < 400);
    }

    #[test]
    fn sizes_may_come_after_the_data() {
        let bytes = Zip::default().described("a", b"one").described("b", b"two").finish();
        let archive = Archive::open(&bytes).unwrap();
        assert_eq!(text(&archive, &bytes, "a") + &text(&archive, &bytes, "b"), "onetwo");
    }

    #[test]
    fn reads_zip64() {
        let bytes = Zip::default().stored("a", b"one").deflated("b", b"two").finish_zip64();
        let archive = Archive::open(&bytes).unwrap();
        assert_eq!(text(&archive, &bytes, "a") + &text(&archive, &bytes, "b"), "onetwo");
    }

    #[test]
    fn refuses_passwords_bombs_and_unknown_methods() {
        let mut bytes = zip(&[("a", "one")]);
        let directory = memchr::memmem::find(&bytes, b"PK\x01\x02").unwrap();
        bytes[directory + 8] = 1;
        assert_eq!(Archive::open(&bytes).unwrap().read(&bytes, "a").unwrap_err(), PartError::Encrypted);
        bytes[directory + 8] = 0;
        bytes[directory + 10] = 12;
        assert_eq!(Archive::open(&bytes).unwrap().read(&bytes, "a").unwrap_err(), PartError::Method(12));

        let bomb = Zip::default().deflated("bomb", &vec![0; ALWAYS_FINE + 1]).finish();
        let archive = Archive::open(&bomb).unwrap();
        assert_eq!(archive.read(&bomb, "bomb").unwrap_err(), PartError::TooLarge);
        let (mut stream, mut out) = (archive.stream(&bomb, "bomb").unwrap(), Vec::new());
        while stream.read_more(&mut out) {}
        assert!(out.len() <= ALWAYS_FINE + WINDOW);
    }

    #[test]
    fn a_stream_gives_the_same_bytes() {
        let data: Vec<u8> = (0..500_000u32).map(|i| (i.wrapping_mul(i) >> 7) as u8).collect();
        let bytes = Zip::default().deflated("a", &data).stored("b", &data).stored("empty", b"").finish();
        let archive = Archive::open(&bytes).unwrap();
        for (name, want) in [("a", &data[..]), ("b", &data[..]), ("empty", &[])] {
            let (mut stream, mut out) = (archive.stream(&bytes, name).unwrap(), Vec::new());
            while stream.read_more(&mut out) {}
            assert!(out == want, "{name}");
        }
    }

    #[test]
    fn wrong_sizes_in_the_directory_do_not_matter() {
        let words = "many words ".repeat(50);
        let mut bytes = Zip::default().deflated("a", words.as_bytes()).finish();
        let directory = memchr::memmem::find(&bytes, b"PK\x01\x02").unwrap();
        for claim in [0u32, 1, 100, u32::MAX - 1] {
            bytes[directory + 24..directory + 28].copy_from_slice(&claim.to_le_bytes());
            assert_eq!(text(&Archive::open(&bytes).unwrap(), &bytes, "a"), words);
        }
    }

    #[test]
    fn other_files_are_no_archive() {
        for bytes in [&b""[..], b"PK", b"PK\x05\x06", b"hello world", &[0; 100]] {
            assert!(Archive::open(bytes).is_none());
        }
    }
}
