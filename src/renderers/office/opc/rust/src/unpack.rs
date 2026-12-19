//! Compressed data outside of zip files: `.emz`, `.wmz` and `.svgz` pictures
//! are in gzip, and those of a `.ppt` in zlib.

use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

/// Nothing is unpacked further than this: a small file can claim to be huge.
const MOST: usize = 64 << 20;

/// Unpack up to the end, or to the place where the data is damaged or too much.
fn inflate(mut data: &[u8], flags: u32) -> Vec<u8> {
    let flags = flags | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let mut state = Box::<DecompressorOxide>::default();
    let mut out = vec![0; data.len().saturating_mul(4).clamp(1024, MOST)];
    let mut length = 0;
    loop {
        let (status, taken, given) = decompress(&mut state, data, &mut out, length, flags);
        length += given;
        data = data.get(taken..).unwrap_or(&[]);
        if status != TINFLStatus::HasMoreOutput || out.len() >= MOST {
            break;
        }
        out.resize((out.len() * 2).min(MOST), 0);
    }
    out.truncate(length);
    out
}

pub fn is_gzip(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1F, 0x8B, 8])
}

/// Unpack a gzip file; a part of one gives a part of its content.
pub fn gunzip(bytes: &[u8]) -> Option<Vec<u8>> {
    if !is_gzip(bytes) {
        return None;
    }
    let flags = *bytes.get(3)?;
    let mut rest = bytes.get(10..)?;
    if flags & 4 != 0 {
        let length = u16::from_le_bytes([*rest.first()?, *rest.get(1)?]);
        rest = rest.get(2 + usize::from(length)..)?;
    }
    // A file name and a comment, each up to a zero.
    for flag in [8, 16] {
        if flags & flag != 0 {
            let end = rest.iter().position(|byte| *byte == 0)?;
            rest = &rest[end + 1..];
        }
    }
    if flags & 2 != 0 {
        rest = rest.get(2..)?;
    }
    Some(inflate(rest, 0))
}

/// Unpack zlib data.
pub fn unzlib(bytes: &[u8]) -> Vec<u8> {
    inflate(bytes, inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Random;
    use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};

    fn gzip(flags: u8, extra: &[u8], content: &[u8]) -> Vec<u8> {
        [&[0x1F, 0x8B, 8, flags, 0, 0, 0, 0, 0, 3], extra, &compress_to_vec(content, 6), &[0; 8]].concat()
    }

    #[test]
    fn unpacks_gzip_with_every_kind_of_header() {
        let content = b"drawing commands ".repeat(50);
        let all = [&[3, 0, 1, 2, 3][..], b"name.emf\0", b"a comment\0", &[9, 9]].concat();
        for (flags, extra) in [(0, &b""[..]), (4, &[1, 0, 7]), (8, b"name.emf\0"), (2, &[1, 2]), (4 | 8 | 16 | 2, &all)] {
            assert_eq!(gunzip(&gzip(flags, extra, &content)).unwrap(), content, "{flags}");
        }
        assert!(gunzip(b"PK\x03\x04").is_none() && gunzip(b"").is_none() && gunzip(&[0x1F, 0x8B, 8]).is_none());
    }

    #[test]
    fn gives_what_is_left_of_damaged_data() {
        let content: Vec<u8> = (0..60_000u32).flat_map(|i| (i * i).to_le_bytes()).collect();
        let packed = compress_to_vec_zlib(&content, 6);
        assert_eq!(unzlib(&packed), content);
        let half = unzlib(&packed[..packed.len() / 2]);
        assert!(!half.is_empty() && content.starts_with(&half));
        let whole = gzip(8, b"x\0", &content[..4000]);
        let mut random = Random(5);
        for _ in 0..2000 {
            let damaged = random.damaged(&whole);
            gunzip(&damaged);
            unzlib(&damaged);
        }
    }

    #[test]
    fn stops_unpacking_a_bomb() {
        let bomb = compress_to_vec_zlib(&vec![0; MOST + (8 << 20)], 1);
        assert!(bomb.len() < 1 << 20 && unzlib(&bomb).len() <= MOST);
    }
}
