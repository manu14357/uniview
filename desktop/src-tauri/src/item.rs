//! A file or folder on its way to the page. A folder can have a hundred
//! thousand of them, so they go as plain bytes and not as text.

use std::path::Path;

pub const FOLDER: u8 = 1;
pub const HIDDEN: u8 = 2;
pub const LINK: u8 = 4;
pub const READ_ONLY: u8 = 8;
/// Its content is only in the cloud: to read it would download it.
pub const ONLINE: u8 = 16;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Item {
    /// In a search, the path from the folder that was searched.
    pub name: String,
    pub size: u64,
    /// In milliseconds since 1970, or 0.
    pub modified: u64,
    pub created: u64,
    pub flags: u8,
}

impl Item {
    pub fn is_folder(&self) -> bool {
        self.flags & FOLDER != 0
    }
}

/// There are more entries than these.
pub const CUT: u32 = 1;
/// They are inside of an archive.
pub const ARCHIVE: u32 = 2;
/// More of them are still looked for. The event `search-more` tells when they are there.
pub const MORE: u32 = 4;

/// Packs a list. All numbers are little-endian:
/// count (u32), what it is (u32, `CUT | ARCHIVE | MORE`), milliseconds that reading took (f64),
/// sizes, times of change, times of creation (`count` f64 each), flags (`count` bytes),
/// length of the path (u32), the path, and the names, each ended by a zero byte; both in UTF-8.
pub fn pack(path: &Path, items: &[Item], what: u32, read_ms: f64) -> Vec<u8> {
    let path = path.to_string_lossy();
    let names: usize = items.iter().map(|item| item.name.len() + 1).sum();
    let mut out = Vec::with_capacity(16 + items.len() * 25 + 4 + path.len() + names);
    out.extend_from_slice(&(items.len() as u32).to_le_bytes());
    out.extend_from_slice(&what.to_le_bytes());
    out.extend_from_slice(&read_ms.to_le_bytes());
    for number in [|item: &Item| item.size, |item: &Item| item.modified, |item: &Item| item.created] {
        items.iter().for_each(|item| out.extend_from_slice(&(number(item) as f64).to_le_bytes()));
    }
    out.extend(items.iter().map(|item| item.flags));
    out.extend_from_slice(&(path.len() as u32).to_le_bytes());
    out.extend_from_slice(path.as_bytes());
    for item in items {
        out.extend_from_slice(item.name.as_bytes());
        out.push(0);
    }
    out
}

/// How long work on files goes on, and who hears of it.
pub trait Progress: Sync {
    /// Waits while it is paused. False when the work is to end.
    fn goes_on(&self) -> bool;
    /// So many more bytes are done.
    fn bytes(&self, count: u64);
    /// This is worked on now.
    fn starts(&self, path: &Path);
    /// One more file is done.
    fn file_done(&self);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_what_the_page_unpacks() {
        let items = [
            Item { name: "Gärten".into(), flags: FOLDER, ..Item::default() },
            Item { name: "a.stp".into(), size: 5_000_000_000, modified: 1_700_000_000_123, created: 7, flags: READ_ONLY },
        ];
        let bytes = pack(Path::new("C:\\x"), &items, CUT, 1.5);
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let f64_at = |at: usize| f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        assert_eq!((u32_at(0), u32_at(4), f64_at(8)), (2, CUT, 1.5));
        assert_eq!((f64_at(16 + 8), f64_at(32 + 8), f64_at(48 + 8)), (5e9, 1_700_000_000_123.0, 7.0));
        assert_eq!(bytes[64..66], [FOLDER, READ_ONLY]);
        assert_eq!(u32_at(66), 4);
        assert_eq!(std::str::from_utf8(&bytes[70..]).unwrap(), "C:\\xGärten\0a.stp\0");
    }
}
