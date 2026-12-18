//! ZIP archives, as far as Fusion writes them.

use std::borrow::Cow;
use std::io::Read;

/// No part of a design is larger.
const MOST: usize = 1 << 30;

#[derive(Clone)]
pub struct Entry<'a> {
    pub name: Cow<'a, str>,
    method: u16,
    size: usize,
    data: &'a [u8],
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?)))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The files of an archive, or `None` if it is no archive.
pub fn entries(bytes: &[u8]) -> Option<Vec<Entry<'_>>> {
    let lowest = bytes.len().saturating_sub(65_557);
    let end = (lowest..=bytes.len().checked_sub(22)?).rev().find(|at| bytes[*at..].starts_with(b"PK\x05\x06"))?;
    let (count, mut at) = (u16_at(bytes, end + 10)?, u32_at(bytes, end + 16)?);
    let mut found = Vec::with_capacity(count);
    for _ in 0..count {
        let Some(entry) = entry(bytes, &mut at) else { break };
        if entry.size > 0 {
            found.push(entry);
        }
    }
    (!found.is_empty()).then_some(found)
}

fn entry<'a>(bytes: &'a [u8], at: &mut usize) -> Option<Entry<'a>> {
    let head = bytes.get(*at..)?;
    if !head.starts_with(b"PK\x01\x02") {
        return None;
    }
    let (method, packed, size) = (u16_at(head, 10)? as u16, u32_at(head, 20)?, u32_at(head, 24)?);
    let (name, extra, comment) = (u16_at(head, 28)?, u16_at(head, 30)?, u16_at(head, 32)?);
    let start = u32_at(head, 42)?;
    let name_bytes = head.get(46..46 + name)?;
    *at += 46 + name + extra + comment;
    let start = start + 30 + u16_at(bytes, start + 26)? + u16_at(bytes, start + 28)?;
    Some(Entry { name: String::from_utf8_lossy(name_bytes), method, size, data: bytes.get(start..start.checked_add(packed)?)? })
}

impl<'a> Entry<'a> {
    /// What comes after the last slash.
    pub fn file(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or_default()
    }

    /// What comes between the last two slashes.
    pub fn folder(&self) -> Option<&str> {
        self.name.rsplit('/').nth(1)
    }

    pub fn has_extension(&self, extension: &str) -> bool {
        self.name.rsplit_once('.').is_some_and(|(_, own)| own.eq_ignore_ascii_case(extension))
    }

    pub fn read(&self) -> Option<Cow<'a, [u8]>> {
        match self.method {
            0 => Some(Cow::Borrowed(self.data)),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(self.data, self.size.min(MOST)).ok().map(Cow::Owned),
            93 => {
                let mut data = Vec::new();
                data.try_reserve_exact(self.size.min(MOST).min(self.data.len().saturating_mul(2000))).ok()?;
                let mut source = self.data;
                let decoder = ruzstd::decoding::StreamingDecoder::new(&mut source).ok()?;
                decoder.take(self.size.min(MOST) as u64).read_to_end(&mut data).ok()?;
                Some(Cow::Owned(data))
            }
            _ => None,
        }
    }
}

/// Builds an archive of files that are stored as they are.
#[cfg(test)]
pub fn stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut bytes, mut list) = (Vec::new(), Vec::new());
    let size = |n: usize| (n as u32).to_le_bytes();
    for (name, data) in files {
        let at = bytes.len();
        bytes.extend_from_slice(b"PK\x03\x04");
        bytes.extend_from_slice(&[0; 22]);
        bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&[0; 2]);
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(data);
        list.extend_from_slice(b"PK\x01\x02");
        list.extend_from_slice(&[0; 16]);
        list.extend_from_slice(&size(data.len()));
        list.extend_from_slice(&size(data.len()));
        list.extend_from_slice(&(name.len() as u16).to_le_bytes());
        list.extend_from_slice(&[0; 12]);
        list.extend_from_slice(&size(at));
        list.extend_from_slice(name.as_bytes());
    }
    let start = bytes.len();
    bytes.extend_from_slice(&list);
    bytes.extend_from_slice(b"PK\x05\x06");
    bytes.extend_from_slice(&[0; 6]);
    bytes.extend_from_slice(&(files.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&size(list.len()));
    bytes.extend_from_slice(&size(start));
    bytes.extend_from_slice(&[0; 2]);
    bytes
}
