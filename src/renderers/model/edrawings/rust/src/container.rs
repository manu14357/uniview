//! The ZIP container of an eDrawings file. The model is in the entry `eModel`.

use std::borrow::Cow;

use miniz_oxide::inflate::decompress_to_vec_with_limit;

use crate::ReadError;

pub const STREAM_START: &[u8] = b";; HSF V";
/// What one entry may unpack to.
const LARGEST: usize = 1 << 29;
const DIRECTORY_END: &[u8] = b"PK\x05\x06";
const DIRECTORY_ENTRY: &[u8] = b"PK\x01\x02";
const LOCAL_ENTRY: &[u8] = b"PK\x03\x04";

pub(crate) fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_le_bytes([bytes[0], bytes[1]])))
}

pub(crate) fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

/// The HOOPS stream of the file, which early versions wrote without a container.
pub fn model(data: &[u8]) -> Result<Cow<'_, [u8]>, ReadError> {
    if data.starts_with(STREAM_START) {
        return Ok(Cow::Borrowed(data));
    }
    let other = ReadError::new("This file is not an eDrawings file, or it is damaged.");
    let Some(entry) = find(data, b"eModel") else { return Err(other) };
    if entry.flags & 1 != 0 {
        return Err(ReadError::new("This eDrawings file is protected with a password, so it cannot be shown."));
    }
    let stream = entry.unpack().ok_or_else(|| ReadError::new("This eDrawings file is damaged: its model cannot be unpacked."))?;
    if !stream.starts_with(STREAM_START) {
        return Err(other);
    }
    Ok(stream)
}

struct Entry<'a> {
    flags: usize,
    method: usize,
    size: usize,
    packed: &'a [u8],
}

impl<'a> Entry<'a> {
    fn unpack(&self) -> Option<Cow<'a, [u8]>> {
        match self.method {
            0 => Some(Cow::Borrowed(self.packed)),
            8 => decompress_to_vec_with_limit(self.packed, self.size.min(LARGEST)).ok().map(Cow::Owned),
            _ => None,
        }
    }
}

fn find<'a>(data: &'a [u8], name: &[u8]) -> Option<Entry<'a>> {
    // A comment of up to 64 KB can follow the end record.
    let from = data.len().saturating_sub(22 + 0xffff);
    let end = from + data[from..].windows(4).rposition(|w| w == DIRECTORY_END)?;
    let count = u16_at(data, end + 10)?;
    let directory = end.checked_sub(u32_at(data, end + 12)?)?;
    // Some files have a header before the ZIP part; offsets do not count it.
    let start = directory.checked_sub(u32_at(data, end + 16)?)?;
    let mut at = directory;
    for _ in 0..count {
        if !data.get(at..)?.starts_with(DIRECTORY_ENTRY) {
            return None;
        }
        let name_length = u16_at(data, at + 28)?;
        if data.get(at + 46..at + 46 + name_length)? == name {
            let local = start.checked_add(u32_at(data, at + 42)?)?;
            if !data.get(local..)?.starts_with(LOCAL_ENTRY) {
                return None;
            }
            let body = local + 30 + u16_at(data, local + 26)? + u16_at(data, local + 28)?;
            return Some(Entry {
                flags: u16_at(data, at + 8)?,
                method: u16_at(data, at + 10)?,
                size: u32_at(data, at + 24)?,
                packed: data.get(body..body.checked_add(u32_at(data, at + 20)?)?)?,
            });
        }
        at += 46 + name_length + u16_at(data, at + 30)? + u16_at(data, at + 32)?;
    }
    None
}
