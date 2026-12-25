//! Reads the PNG files that SolidWorks keeps of each sheet, in shades of grey.

use uniview_solidworks::bytes::find;
use uniview_solidworks::container::unpack_frame;

const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
/// Longest side of a picture that is read.
const LONGEST: usize = 4096;

/// A picture in shades of grey, the upper row first.
pub struct Grey {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Reads a file with 8 bits for each of red, green and blue.
pub fn read(file: &[u8]) -> Option<Grey> {
    let number = |at: usize| Some(u32::from_be_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    let (width, height) = (number(16)?, number(20)?);
    let size = match file.get(24..29)? {
        [8, 2, 0, 0, 0] => 3,
        [8, 6, 0, 0, 0] => 4,
        _ => return None,
    };
    if !file.starts_with(&SIGNATURE) || !(1..=LONGEST).contains(&width) || !(1..=LONGEST).contains(&height) {
        return None;
    }
    let mut packed = Vec::new();
    let mut at = find(file, b"IDAT", 0, file.len())? - 4;
    while file.get(at + 4..at + 8)? == b"IDAT" {
        let length = number(at)?;
        packed.extend_from_slice(file.get(at + 8..(at + 8).checked_add(length)?)?);
        at += 12 + length;
    }
    let row = size * width;
    let data = unpack_frame(&packed, (row + 1) * height)?;
    let mut pixels = Vec::with_capacity(width * height);
    let mut above = vec![0; row];
    for line in data.chunks_exact(row + 1) {
        let mut now = line[1..].to_vec();
        for i in 0..row {
            let left = if i < size { 0 } else { now[i - size] };
            let corner = if i < size { 0 } else { above[i - size] };
            let guess = match line[0] {
                0 => 0,
                1 => left,
                2 => above[i],
                3 => ((u16::from(left) + u16::from(above[i])) / 2) as u8,
                _ => nearest(left, above[i], corner),
            };
            now[i] = now[i].wrapping_add(guess);
        }
        pixels.extend(now.chunks_exact(size).map(|p| ((u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2])) / 3) as u8));
        above = now;
    }
    (pixels.len() == width * height).then_some(Grey { width, height, pixels })
}

/// The one of three neighbours that is nearest to what they let expect.
fn nearest(left: u8, above: u8, corner: u8) -> u8 {
    let expected = i16::from(left) + i16::from(above) - i16::from(corner);
    [left, above, corner].into_iter().min_by_key(|v| (expected - i16::from(*v)).abs()).unwrap_or(0)
}
