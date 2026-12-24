//! Pictures in a drawing: logos and the like, and those SolidWorks keeps to
//! show what is in the file before it is opened.

use uniview_solidworks::bytes::{find, u16_at, u32_at};
use uniview_solidworks::compound::Compound;

const OLE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const BMP_HEADER: usize = 14;
/// Colour masks that follow a header that says so.
const MASKS: u32 = 3;
/// Longest side of a sheet in metres.
const LARGEST: f64 = 100.0;

pub struct Picture {
    /// Left, bottom, right and top, in metres on the sheet.
    pub corners: [f64; 4],
    /// A picture file.
    pub file: Vec<u8>,
}

/// The pictures of all sheets. Those in a format that only other programs can
/// show are left out, but counted: their place is empty.
pub fn embedded(data: &[u8]) -> Vec<Option<Picture>> {
    let mut pictures = Vec::new();
    let mut at = 0;
    while let Some(start) = find(data, &OLE, at, data.len()) {
        let Some(end) = end_of_compound(&data[start..]).map(|length| start + length) else { break };
        let file = Compound::open(&data[start..end.min(data.len())]).and_then(|file| bitmap(&file));
        // Two bytes, then the corners at the top left and the bottom right.
        let number = |i: usize| data.get(end + 2 + 8 * i..)?.first_chunk().map(|b| f64::from_le_bytes(*b));
        let corners = [number(0), number(4), number(3), number(1)];
        let picture = file.zip(corners.into_iter().collect::<Option<Vec<_>>>()).and_then(|(file, c)| {
            let corners = [c[0].min(c[2]), c[1].min(c[3]), c[0].max(c[2]), c[1].max(c[3])];
            let is_place = corners.iter().all(|v| v.abs() < LARGEST) && corners[2] > corners[0] && corners[3] > corners[1];
            is_place.then_some(Picture { corners, file })
        });
        pictures.push(picture);
        at = end;
    }
    pictures
}

fn bitmap(file: &Compound) -> Option<Vec<u8>> {
    let stream = |name| file.stream(file.entry_in("", name)?);
    let data = stream("CONTENTS").or_else(|| Some(stream("\u{1}Ole10Native")?.get(4..)?.to_vec().into()))?;
    let length = (u32_at(&data, 2)? as usize).clamp(BMP_HEADER, data.len());
    data.starts_with(b"BM").then(|| data[..length].to_vec())
}

/// The length of a compound file at the start of other data: its sectors up to
/// the last one in use.
fn end_of_compound(data: &[u8]) -> Option<usize> {
    let sector = 1usize << u16_at(data, 30).filter(|size| matches!(size, 9 | 12))?;
    let tables = u32_at(data, 44)?.min(109);
    let mut last = 0;
    for table in 0..tables as usize {
        let at = (u32_at(data, 76 + 4 * table)? as usize).checked_add(1)?.checked_mul(sector)?;
        let entries = data.get(at..)?.get(..sector)?.chunks_exact(4);
        if let Some(used) = entries.enumerate().filter(|(_, entry)| **entry != [0xff; 4]).map(|(i, _)| i).last() {
            last = last.max(table * sector / 4 + used);
        }
    }
    Some((last + 2) * sector)
}

/// The preview of old files: a Windows bitmap without the header of a file.
pub fn preview(data: &[u8]) -> Option<Vec<u8>> {
    let bitmap = data.get(4..)?;
    let header = u32_at(bitmap, 0).filter(|size| (40..=124).contains(size))?;
    let (bits, packing) = (u16_at(bitmap, 14)?, u32_at(bitmap, 16)?);
    let colors = match u32_at(bitmap, 32)? {
        0 if bits <= 8 => 1 << bits,
        count => count.min(256),
    };
    let masks = if packing == MASKS && header == 40 { 12 } else { 0 };
    let mut file = b"BM".to_vec();
    file.extend((BMP_HEADER as u32 + bitmap.len() as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend((BMP_HEADER as u32 + header + masks + 4 * colors).to_le_bytes());
    file.extend(bitmap);
    Some(file)
}

/// Width and height of a PNG or BMP file.
pub fn size(file: &[u8]) -> Option<[u32; 2]> {
    let size = if file.starts_with(b"\x89PNG") {
        let number = |at: usize| file.get(at..)?.first_chunk().map(|b| u32::from_be_bytes(*b));
        [number(16)?, number(20)?]
    } else if file.starts_with(b"BM") {
        [u32_at(file, 18)?, (u32_at(file, 22)? as i32).unsigned_abs()]
    } else {
        return None;
    };
    size.iter().all(|side| (1..100_000).contains(side)).then_some(size)
}
