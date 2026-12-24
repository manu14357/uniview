//! The pictures of a drawing: logos, the shading of views, and the one that
//! shows what is in the file before it is opened.

use crate::bytes::u32_at;
use crate::compound::Compound;
use crate::png;

const PNG: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

/// The files of all pictures by their number. Older drawings have them as
/// Windows embeds a picture in a document.
pub fn files(file: &Compound) -> Vec<(u32, Vec<u8>)> {
    const FILE: &str = "RefdFile_";
    const EMBEDDED: &str = "Embedding ";
    const CONTENT: &str = "\u{1}Ole10Native";
    let pictures = file.entries().filter_map(|entry| {
        if let Some(number) = entry.name.strip_prefix(FILE) {
            return Some((number.parse().ok()?, file.stream(entry)?.into_owned()));
        }
        let number = entry.folder.strip_prefix(EMBEDDED).filter(|_| entry.name == CONTENT)?;
        // Its length is in front of it.
        Some((number.parse().ok()?, file.stream(entry)?.get(4..)?.to_vec()))
    });
    pictures.collect()
}

/// Whether a browser can show the file.
pub fn is_known(file: &[u8]) -> bool {
    [&PNG[..], b"BM", b"\xff\xd8\xff", b"GIF8"].iter().any(|start| file.starts_with(start))
}

/// The picture among the properties of a document, which is a PNG file.
pub fn preview(properties: &[u8]) -> Option<Vec<u8>> {
    let start = properties.windows(PNG.len()).position(|bytes| bytes == PNG)?;
    let mut end = start + PNG.len();
    // Up to the last of its parts, which has no content.
    loop {
        let length = u32::from_be_bytes(*properties.get(end..)?.first_chunk()?) as usize;
        let is_last = properties.get(end + 4..)?.starts_with(b"IEND");
        end = end.checked_add(length)?.checked_add(12)?;
        if is_last {
            return properties.get(start..end).map(<[u8]>::to_vec);
        }
    }
}

/// Width and height of a PNG file.
pub fn size(file: &[u8]) -> Option<[u32; 2]> {
    let number = |at: usize| file.get(at..)?.first_chunk().map(|b| u32::from_be_bytes(*b));
    let size = [number(16)?, number(20)?];
    (file.starts_with(&PNG) && size.iter().all(|side| (1..100_000).contains(side))).then_some(size)
}

/// The shading of a view as a PNG file. It is stored as rows of colours from
/// the bottom up, with a byte in front of them.
pub fn shading(record: &[u8]) -> Option<Vec<u8>> {
    const HEAD: usize = 17;
    let (height, width) = (u32_at(record, 8)? as usize, u32_at(record, 12)? as usize);
    let row = width.checked_mul(4).filter(|row| *row > 0)?;
    let pixels = record.get(HEAD..)?.get(..row.checked_mul(height).filter(|size| *size > 0)?)?;
    Some(png::file(width as u32, height as u32, pixels.chunks_exact(row).rev()))
}
