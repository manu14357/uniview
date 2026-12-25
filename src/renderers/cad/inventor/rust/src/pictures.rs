//! The pictures of a drawing: logos, the shading of views, and the one that
//! shows what is in the file before it is opened.

use crate::bytes::u32_at;
use crate::compound::Compound;
use crate::png;

const BMP_HEADER: usize = 14;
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

/// The picture among the properties of a document. It is a PNG file, or in
/// drawings of 2010 and before a bitmap without the header of a file.
pub fn preview(properties: &[u8]) -> Option<Vec<u8>> {
    png_in(properties).or_else(|| bitmap_in(properties))
}

fn bitmap_in(properties: &[u8]) -> Option<Vec<u8>> {
    const HEADER: usize = 40;
    const LARGEST: u32 = 4096;
    let (bitmap, width, height) = (0..properties.len()).map(|at| &properties[at..]).find_map(|bitmap| {
        let number = |i: usize| u32_at(bitmap, 4 * i);
        // One plane of 24 bits that are not packed.
        let is_plain = number(0)? == HEADER as u32 && number(3)? == 1 | 24 << 16 && number(4)? == 0;
        let (width, height) = (number(1)?, number(2)?);
        let fits = [width, height].iter().all(|side| (1..LARGEST).contains(side));
        (is_plain && fits).then_some((bitmap, width, height))
    })?;
    let row = (3 * width as usize).next_multiple_of(4);
    let bitmap = bitmap.get(..HEADER + row * height as usize)?;
    let mut file = b"BM".to_vec();
    for value in [BMP_HEADER + bitmap.len(), 0, BMP_HEADER + HEADER] {
        file.extend((value as u32).to_le_bytes());
    }
    file.extend(bitmap);
    Some(file)
}

fn png_in(properties: &[u8]) -> Option<Vec<u8>> {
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

/// Width and height of a preview.
pub fn size(file: &[u8]) -> Option<[u32; 2]> {
    let number = |at: usize| file.get(at..)?.first_chunk().map(|b| u32::from_be_bytes(*b));
    let size = if file.starts_with(b"BM") {
        [u32_at(file, BMP_HEADER + 4)?, u32_at(file, BMP_HEADER + 8)?]
    } else {
        [number(16)?, number(20)?]
    };
    size.iter().all(|side| (1..100_000).contains(side)).then_some(size)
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
