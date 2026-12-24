//! The pictures of a drawing: logos, the shading of views, and the one that
//! shows what is in the file before it is opened.

use crate::bytes::u32_at;
use crate::compound::Compound;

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
    let mut rows = Vec::with_capacity(pixels.len() + height);
    for row in pixels.chunks_exact(row).rev() {
        rows.push(0); // stored as it is
        rows.extend_from_slice(row);
    }
    let head = [&(width as u32).to_be_bytes()[..], &(height as u32).to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    let mut file = PNG.to_vec();
    for (name, data) in [(b"IHDR", head), (b"IDAT", stored(&rows)), (b"IEND", Vec::new())] {
        file.extend((data.len() as u32).to_be_bytes());
        let start = file.len();
        file.extend(name);
        file.extend(data);
        file.extend(crc(&file[start..]).to_be_bytes());
    }
    Some(file)
}

/// Zlib data that is not made smaller.
fn stored(data: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 65_535;
    let mut out = Vec::with_capacity(data.len() + data.len() / BLOCK * 5 + 16);
    out.extend([0x78, 0x01]);
    let mut blocks = data.chunks(BLOCK).peekable();
    while let Some(block) = blocks.next() {
        out.push(u8::from(blocks.peek().is_none()));
        out.extend((block.len() as u16).to_le_bytes());
        out.extend((!(block.len() as u16)).to_le_bytes());
        out.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    // So many can be added before the sums are too large.
    for part in data.chunks(5552) {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        (a, b) = (a % 65_521, b % 65_521);
    }
    out.extend((b << 16 | a).to_be_bytes());
    out
}

fn crc(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut value = i as u32;
            let mut bit = 0;
            while bit < 8 {
                value = if value & 1 == 1 { 0xedb8_8320 ^ value >> 1 } else { value >> 1 };
                bit += 1;
            }
            table[i] = value;
            i += 1;
        }
        table
    };
    !data.iter().fold(!0, |crc, byte| TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ crc >> 8)
}
