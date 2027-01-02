//! Pictures as Windows keeps them on the clipboard, made into PNG files.
//!
//! Any program can have written them: nothing in them is taken for granted.

const NOT_READ: &str = "The picture on the clipboard could not be read. Save it from the program that it comes from.";
/// More would fill the memory: each of them takes up to four bytes.
const MOST_PIXELS: u64 = 250_000_000;

const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";

// How the header says that the colours are written.
const PLAIN: u32 = 0;
const MASKS: u32 = 3;
const MASKS_WITH_ALPHA: u32 = 6;

#[derive(Debug, PartialEq)]
struct Picture {
    width: u32,
    height: u32,
    /// Four bytes for each point, and not three.
    has_alpha: bool,
    /// From the top line to the bottom one.
    pixels: Vec<u8>,
}

fn short(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at.checked_add(2)?)?.try_into().ok().map(|piece| u32::from(u16::from_le_bytes(piece)))
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at.checked_add(4)?)?.try_into().ok().map(u32::from_le_bytes)
}

/// One colour in a pixel, as the bits that it has there.
#[derive(Clone, Copy)]
struct Part {
    mask: u32,
    shift: u32,
    most: u32,
}

impl Part {
    fn new(mask: u32) -> Part {
        let shift = if mask == 0 { 0 } else { mask.trailing_zeros() };
        Part { mask, shift, most: mask >> shift }
    }

    /// From 0 to 255.
    fn of(self, pixel: u32) -> u8 {
        if self.most == 0 {
            return 0;
        }
        let value = u64::from((pixel & self.mask) >> self.shift);
        ((value * 255 + u64::from(self.most) / 2) / u64::from(self.most)) as u8
    }
}

fn read(bytes: &[u8]) -> Option<Picture> {
    let header = number(bytes, 0)? as usize;
    if !(40..=124).contains(&header) {
        return None;
    }
    let width = number(bytes, 4)?;
    let signed_height = number(bytes, 8)? as i32;
    let height = signed_height.unsigned_abs();
    let depth = short(bytes, 14)?;
    let kind = number(bytes, 16)?;
    let colours = number(bytes, 32)? as usize;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MOST_PIXELS {
        return None;
    }
    let (wide, high) = (width as usize, height as usize);
    // Each line is filled up to four bytes.
    let line = (wide * depth as usize).div_ceil(32) * 4;
    let size = line.checked_mul(high)?;

    let mut at = header;
    let masks = match (kind, depth) {
        (PLAIN, 1 | 4 | 8 | 24) => [0; 4],
        (PLAIN, 16) => [0x7C00, 0x03E0, 0x001F, 0],
        (PLAIN, 32) => [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000],
        (MASKS | MASKS_WITH_ALPHA, 16 | 32) => {
            let has_fourth = header >= 56 || (header < 52 && kind == MASKS_WITH_ALPHA);
            let masks = [number(bytes, 40)?, number(bytes, 44)?, number(bytes, 48)?, if has_fourth { number(bytes, 52)? } else { 0 }];
            if header < 52 {
                // They stand behind a header that has no room for them.
                at += if has_fourth { 16 } else { 12 };
            } else if bytes.get(40..52) == bytes.get(header..header + 12) && bytes.len() >= (header + 12).checked_add(size)? {
                // Some programs write them there once more.
                at += 12;
            }
            masks
        }
        _ => return None,
    };
    let entries = match depth {
        1..=8 if colours == 0 => 1 << depth,
        1..=8 => colours.min(1 << depth),
        _ => colours,
    };
    let palette = bytes.get(at..at.checked_add(entries.checked_mul(4)?)?)?;
    at += palette.len();
    let lines = bytes.get(at..at.checked_add(size)?)?;

    let pixel = |row: &[u8], x: usize| match depth {
        16 => short(row, x * 2).unwrap_or(0),
        _ => number(row, x * 4).unwrap_or(0),
    };
    let alpha = Part::new(masks[3]);
    // Many programs leave the fourth byte at zero: that is no picture that cannot be seen.
    let has_alpha = alpha.mask != 0 && {
        let (mut is_used, mut is_partly) = (false, false);
        for row in lines.chunks_exact(line) {
            for x in 0..wide {
                let value = alpha.of(pixel(row, x));
                is_used |= value != 0;
                is_partly |= value != 255;
            }
        }
        is_used && is_partly
    };

    let mut pixels = Vec::new();
    pixels.try_reserve_exact(wide * high * if has_alpha { 4 } else { 3 }).ok()?;
    let colour_parts = [masks[0], masks[1], masks[2]].map(Part::new);
    for y in 0..high {
        // The bottom line is the first one, unless the height is below zero.
        let row = if signed_height < 0 { y } else { high - 1 - y };
        let row = &lines[row * line..][..line];
        for x in 0..wide {
            match depth {
                24 => pixels.extend_from_slice(&[row[x * 3 + 2], row[x * 3 + 1], row[x * 3]]),
                16 | 32 => {
                    let value = pixel(row, x);
                    pixels.extend(colour_parts.map(|part| part.of(value)));
                    if has_alpha {
                        pixels.push(alpha.of(value));
                    }
                }
                _ => {
                    let depth = depth as usize;
                    let bit = x * depth;
                    let place = (row[bit / 8] >> (8 - depth - bit % 8)) as usize & ((1 << depth) - 1);
                    let colour = palette.get(place * 4..place * 4 + 3).unwrap_or(&[0; 3]);
                    pixels.extend_from_slice(&[colour[2], colour[1], colour[0]]);
                }
            }
        }
    }
    Some(Picture { width, height, has_alpha, pixels })
}

fn write(picture: &Picture) -> Result<Vec<u8>, png::EncodingError> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, picture.width, picture.height);
    encoder.set_color(if picture.has_alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Balanced);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&picture.pixels)?;
    writer.finish()?;
    Ok(file)
}

/// A picture of the clipboard (`CF_DIB` or `CF_DIBV5`) as a PNG file.
pub fn to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    read(bytes).and_then(|picture| write(&picture).ok()).ok_or_else(|| NOT_READ.to_string())
}

/// A PNG file that a program put on the clipboard, without what the memory has behind it.
pub fn whole_png(bytes: &[u8]) -> Option<&[u8]> {
    let mut at = PNG_START.len();
    if !bytes.starts_with(PNG_START) || bytes.get(at + 4..at + 8)? != b"IHDR" {
        return None;
    }
    loop {
        let length = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
        let name = bytes.get(at + 4..at + 8)?;
        // The length, the name and the sum are four bytes each.
        at = at.checked_add(length)?.checked_add(12)?;
        if name == b"IEND" {
            return bytes.get(..at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A header of 40 bytes, or a longer one with zeros.
    fn header(length: u32, width: i32, height: i32, depth: u16, kind: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(length.to_le_bytes());
        bytes.extend(width.to_le_bytes());
        bytes.extend(height.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(depth.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.resize(length as usize, 0);
        bytes
    }

    fn with_masks(bytes: &mut Vec<u8>, at: usize, masks: &[u32]) {
        bytes.resize(bytes.len().max(at + masks.len() * 4), 0);
        for (place, mask) in masks.iter().enumerate() {
            bytes[at + place * 4..][..4].copy_from_slice(&mask.to_le_bytes());
        }
    }

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    const WHITE: [u8; 3] = [255; 3];

    #[test]
    fn reads_24_bits_from_the_bottom_up() {
        let mut bytes = header(40, 2, 2, 24, PLAIN);
        // The lower line: blue, white; the upper one: red, green. Each is filled up to 8 bytes.
        bytes.extend([255, 0, 0, 255, 255, 255, 9, 9]);
        bytes.extend([0, 0, 255, 0, 255, 0, 9, 9]);
        let picture = read(&bytes).unwrap();
        assert_eq!((picture.width, picture.height, picture.has_alpha), (2, 2, false));
        assert_eq!(picture.pixels, [RED, GREEN, BLUE, WHITE].concat());
    }

    #[test]
    fn reads_lines_from_the_top_down() {
        let mut bytes = header(40, 1, -2, 24, PLAIN);
        bytes.extend([0, 0, 255, 9, 0, 255, 0, 9]);
        assert_eq!(read(&bytes).unwrap().pixels, [RED, GREEN].concat());
    }

    #[test]
    fn takes_alpha_only_where_it_says_something() {
        let with = |first: u8, second: u8| {
            let mut bytes = header(40, 2, 1, 32, PLAIN);
            bytes.extend([0, 0, 255, first, 0, 255, 0, second]);
            read(&bytes).unwrap()
        };
        for picture in [with(0, 0), with(255, 255)] {
            assert_eq!((picture.has_alpha, picture.pixels), (false, [RED, GREEN].concat()));
        }
        let picture = with(128, 0);
        assert_eq!((picture.has_alpha, picture.pixels), (true, vec![255, 0, 0, 128, 0, 255, 0, 0]));
    }

    #[test]
    fn reads_colours_by_their_masks() {
        // Red and blue are the other way round here.
        let turned = [0xFF, 0xFF00, 0xFF_0000];
        let mut behind = header(40, 1, 1, 32, MASKS);
        with_masks(&mut behind, 40, &turned);
        behind.extend([255, 0, 0, 0]);
        assert_eq!(read(&behind).unwrap().pixels, RED);

        let mut inside = header(124, 1, 1, 32, MASKS);
        with_masks(&mut inside, 40, &[turned[0], turned[1], turned[2], 0xFF00_0000]);
        let mut twice = inside.clone();
        inside.extend([255, 0, 0, 51]);
        assert_eq!(read(&inside).unwrap().pixels, [255, 0, 0, 51]);
        with_masks(&mut twice, 124, &turned);
        twice.extend([255, 0, 0, 51]);
        assert_eq!(read(&twice).unwrap().pixels, [255, 0, 0, 51]);

        let mut small = header(40, 2, 1, 16, MASKS);
        with_masks(&mut small, 40, &[0xF800, 0x07E0, 0x001F]);
        small.extend(0xF800u16.to_le_bytes());
        small.extend(0x07E0u16.to_le_bytes());
        assert_eq!(read(&small).unwrap().pixels, [RED, GREEN].concat());
    }

    #[test]
    fn reads_colours_from_a_list() {
        let mut bytes = header(40, 9, 1, 1, PLAIN);
        bytes.extend([255, 0, 0, 0, 0, 0, 255, 0]);
        bytes.extend([0b1000_0001, 0b1000_0000, 0, 0]);
        let expected: Vec<u8> = [RED, BLUE, BLUE, BLUE, BLUE, BLUE, BLUE, RED, RED].concat();
        assert_eq!(read(&bytes).unwrap().pixels, expected);

        let mut bytes = header(40, 3, 1, 4, PLAIN);
        bytes[32] = 2; // colours in the list
        bytes.extend([255, 0, 0, 0, 0, 0, 255, 0]);
        // The last one is not in the list.
        bytes.extend([0x01, 0x70, 0, 0]);
        assert_eq!(read(&bytes).unwrap().pixels, [BLUE, RED, [0; 3]].concat());
    }

    #[test]
    fn takes_nothing_for_granted() {
        let mut whole = header(40, 2, 2, 32, PLAIN);
        whole.extend([7; 16]);
        assert!(read(&whole).is_some());
        for length in 0..whole.len() {
            assert!(read(&whole[..length]).is_none(), "{length}");
        }
        for (width, height, depth, kind) in [
            (0, 1, 32, PLAIN),
            (1, 0, 32, PLAIN),
            (-1, 1, 32, PLAIN),
            (1, i32::MIN, 32, PLAIN),
            (i32::MAX, i32::MAX, 32, PLAIN),
            (100_000, 100_000, 1, PLAIN),
            (1, 1, 0, PLAIN),
            (1, 1, 7, PLAIN),
            (1, 1, 8, 1),
            (1, 1, 24, MASKS),
        ] {
            let mut bytes = header(40, width, height, depth, kind);
            bytes.resize(4096, 0);
            assert!(read(&bytes).is_none(), "{width} {height} {depth} {kind}");
        }
        let mut many_colours = header(40, 1, 1, 24, PLAIN);
        many_colours[32..36].copy_from_slice(&[255; 4]);
        many_colours.resize(4096, 0);
        assert!(read(&many_colours).is_none());
        assert!(to_png(&[]).unwrap_err().contains("could not be read"));
    }

    #[test]
    fn writes_what_it_read() {
        let mut bytes = header(40, 2, -1, 32, PLAIN);
        bytes.extend([0, 0, 255, 128, 0, 255, 0, 255]);
        let file = to_png(&bytes).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&file)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (2, 1, png::ColorType::Rgba));
        assert_eq!(pixels, [255, 0, 0, 128, 0, 255, 0, 255]);

        // Windows can give more memory than the file needs.
        let mut longer = file.clone();
        longer.extend([0; 11]);
        assert_eq!(whole_png(&longer), Some(&file[..]));
        assert_eq!(whole_png(&file), Some(&file[..]));
        for length in 0..file.len() {
            assert_eq!(whole_png(&file[..length]), None);
        }
    }
}
