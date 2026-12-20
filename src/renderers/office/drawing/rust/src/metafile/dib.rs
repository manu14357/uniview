//! Bitmaps inside metafiles, as files that browsers can show.

use super::Data;

/// What comes before the rows of a bitmap: its header, masks and colours.
fn head_length(dib: Data) -> usize {
    let header = dib.u32(0) as usize;
    if header == 12 {
        let bits = dib.u16(10);
        return 12 + if bits <= 8 { 3 << bits } else { 0 };
    }
    let (bits, compression, used) = (dib.u16(14), dib.u32(16), dib.u32(32) as usize);
    let masks = if compression == 3 && header == 40 { 12 } else { 0 };
    let colors = if used == 0 && bits <= 8 { 1 << bits } else { used.min(256) };
    header.saturating_add(masks + colors * 4)
}

/// A bitmap whose rows follow its header.
pub fn packed(dib: &[u8], with_alpha: bool) -> Option<Vec<u8>> {
    let head = head_length(Data(dib));
    file(dib.get(..head)?, &dib[head..], with_alpha)
}

/// A file from a header with its colours, and the rows. `with_alpha`: the
/// fourth byte of each pixel says how opaque it is.
pub fn file(head: &[u8], rows: &[u8], with_alpha: bool) -> Option<Vec<u8>> {
    let info = Data(head);
    let header = info.u32(0) as usize;
    if rows.is_empty() || header < 12 || head.len() < header {
        return None;
    }
    if header >= 40 {
        if matches!(info.u32(16), 4 | 5) {
            return Some(rows.to_vec()); // a whole JPEG or PNG file
        }
        if with_alpha && info.u16(14) == 32 {
            return Some(with_opacity(info, rows));
        }
    }
    let start = 14 + head.len();
    let mut file = b"BM".to_vec();
    file.extend(((start + rows.len()) as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend((start as u32).to_le_bytes());
    file.extend(head);
    file.extend(rows);
    Some(file)
}

/// Browsers read the opacity only if a longer header says where it is. Windows
/// stores the colours already multiplied with it.
fn with_opacity(info: Data, rows: &[u8]) -> Vec<u8> {
    const HEADER: u32 = 108;
    let start = 14 + HEADER;
    let mut file = b"BM".to_vec();
    file.extend((start + rows.len() as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend(start.to_le_bytes());
    file.extend(HEADER.to_le_bytes());
    file.extend(info.part(4, 8)); // width and height
    file.extend([1, 0, 32, 0, 3, 0, 0, 0]);
    file.extend([0; 20]);
    for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000, 0x5769_6E20] {
        file.extend(mask.to_le_bytes());
    }
    file.extend([0; 48]);
    for pixel in rows.chunks_exact(4) {
        let alpha = u32::from(pixel[3]).max(1);
        let whole = |c: u8| (u32::from(c) * 255 / alpha).min(255) as u8;
        file.extend([whole(pixel[0]), whole(pixel[1]), whole(pixel[2]), pixel[3]]);
    }
    file
}

/// Width and height in pixels.
pub fn size(head: &[u8]) -> (f32, f32) {
    let info = Data(head);
    if info.u32(0) == 12 {
        return (f32::from(info.u16(4)), f32::from(info.u16(6)));
    }
    (info.i32(4).unsigned_abs() as f32, info.i32(8).unsigned_abs() as f32)
}
