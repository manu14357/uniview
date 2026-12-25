//! Writes PNG files, without making them smaller.

const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

/// A picture from its rows, the upper one first, with four bytes for red,
/// green, blue and opacity.
pub fn file<'a>(width: u32, height: u32, rows: impl Iterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut data = Vec::with_capacity((4 * width as usize + 1) * height as usize);
    for row in rows {
        data.push(0); // stored as it is
        data.extend_from_slice(row);
    }
    let head = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    let mut file = SIGNATURE.to_vec();
    for (name, data) in [(b"IHDR", head), (b"IDAT", stored(&data)), (b"IEND", Vec::new())] {
        file.extend((data.len() as u32).to_be_bytes());
        let start = file.len();
        file.extend(name);
        file.extend(data);
        file.extend(crc(&file[start..]).to_be_bytes());
    }
    file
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
