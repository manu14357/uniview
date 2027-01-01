//! The file that keeps the names until the app is started again. It can be thrown away at any time.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use super::table::Names;

/// At the beginning of the file. Another version of the app that keeps the names in another way does not read it.
const KEPT: &[u8; 16] = b"UniView names 1\n";
/// `KEPT`, a check of all that follows, when all of it was read last, and whether that came to its end.
const HEAD: usize = 16 + 8 + 8 + 1;

pub struct Kept {
    pub names: Names,
    /// When all folders were read last, in seconds since 1970.
    pub whole: u64,
    /// The disks were gone through to their end.
    pub is_ready: bool,
}

/// A number that is another one when a byte is another one.
fn check(bytes: &[u8]) -> u64 {
    let mix = |sum: u64, word: u64| (sum.rotate_left(7) ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let words = bytes.chunks_exact(8);
    let rest = words.remainder();
    let sum = words.fold(bytes.len() as u64, |sum, word| mix(sum, u64::from_le_bytes(word.try_into().unwrap_or_default())));
    rest.iter().fold(sum, |sum, byte| mix(sum, u64::from(*byte)))
}

pub fn pack(names: &Names, whole: u64, is_ready: bool) -> Vec<u8> {
    let names = names.to_bytes();
    let mut out = Vec::with_capacity(HEAD + names.len());
    out.extend_from_slice(KEPT);
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(&whole.to_le_bytes());
    out.push(u8::from(is_ready));
    out.extend_from_slice(&names);
    let sum = check(&out[24..]);
    out[16..24].copy_from_slice(&sum.to_le_bytes());
    out
}

/// None if it is damaged, or from another version.
pub fn unpack(bytes: &[u8]) -> Option<Kept> {
    let number = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    if bytes.len() < HEAD || !bytes.starts_with(KEPT) || number(16)? != check(&bytes[24..]) {
        return None;
    }
    Some(Kept { whole: number(24)?, is_ready: bytes[32] == 1, names: Names::from_bytes(&bytes[HEAD..])? })
}

/// The old file stays until the new one is complete.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let next = path.with_extension("new");
    let write = || {
        let mut file = fs::File::create(&next)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&next, path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&next);
    })
}

/// What was kept the last time. A file that is no good is thrown away.
pub fn read(path: &Path) -> Option<Kept> {
    let bytes = fs::read(path).ok()?;
    let kept = unpack(&bytes);
    if kept.is_none() {
        let _ = fs::remove_file(path);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::{paths, small};
    use super::*;

    #[test]
    fn a_damaged_file_is_thrown_away() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("data").join("names.bin");
        let (names, _) = small();
        let bytes = pack(&names, 77, true);
        write(&path, &bytes).unwrap();
        let kept = read(&path).unwrap();
        assert_eq!((kept.whole, kept.is_ready, paths(&kept.names)), (77, true, paths(&names)));
        for at in 0..bytes.len() {
            let mut wrong = bytes.clone();
            wrong[at] ^= 0x10;
            assert!(unpack(&wrong).is_none(), "{at}");
            assert!(unpack(&bytes[..at]).is_none(), "{at}");
        }
        fs::write(&path, &bytes[..bytes.len() - 3]).unwrap();
        assert!(read(&path).is_none() && !path.exists());
        assert!(read(&path).is_none());
    }
}
