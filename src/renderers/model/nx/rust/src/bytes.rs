//! Bounds-checked numbers at a place in the file.

pub fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..)?.first_chunk().map(|b| u16::from_le_bytes(*b))
}

pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..)?.first_chunk().map(|b| u32::from_le_bytes(*b))
}

pub fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    data.get(at..)?.first_chunk().map(|b| u64::from_le_bytes(*b))
}

pub fn f64_at(data: &[u8], at: usize) -> Option<f64> {
    data.get(at..)?.first_chunk().map(|b| f64::from_le_bytes(*b))
}

/// Takes a number with a fraction as NX has packed them since version 9. Common
/// ones take one byte. The others are kept four times as large; the first byte
/// then also says in how many bytes: 4, 8, or 8 more.
pub fn packed_float(data: &mut &[u8]) -> Option<f64> {
    const COMMON: [f64; 5] = [0.0, 1.0, 2.0, 0.5, 0.25];
    let first = *data.first()?;
    let mut bytes = [0; 8];
    let length = match first {
        0..=0x1f | 0x80..=0x9f => {
            let value = *COMMON.get(usize::from(first & 0x1f))?;
            *data = &data[1..];
            return Some(if first < 0x80 { value } else { -value });
        }
        0x40..=0x5f | 0xc0..=0xdf => {
            bytes[..4].copy_from_slice(data.get(..4)?);
            bytes[0] -= 0x10;
            4
        }
        0x20..=0x3f | 0xa0..=0xbf => {
            bytes.copy_from_slice(data.get(..8)?);
            bytes[0] += 0x10;
            8
        }
        0x60 => {
            bytes.copy_from_slice(data.get(1..9)?);
            9
        }
        _ => return None,
    };
    *data = &data[length..];
    Some(f64::from_be_bytes(bytes) / 4.0)
}

/// Takes a whole number. What it counts starts at 0 and is kept one higher in
/// the short form; `None` stands for nothing there.
pub fn packed_index(data: &mut &[u8]) -> Option<Option<u32>> {
    let (value, length) = match **data {
        [short @ 0..=0x7f, ..] => (u32::from(short).checked_sub(1), 1),
        [high @ 0x80..=0x8f, low, ..] => (Some(u32::from_be_bytes([0, 0, high & 0xf, low])), 2),
        [0x90 | 0xc0 | 0xf1, high, low, ..] => (Some(u32::from_be_bytes([0, 0, high, low])), 3),
        [top @ 0xa0..=0xaf, high, low, ..] => (Some(u32::from_be_bytes([0, top & 0xf, high, low])), 3),
        _ => return None,
    };
    *data = &data[length..];
    Some(value)
}

/// Where `what` occurs in `data`, from the front. Its first byte should be one
/// that is rare in the data.
pub fn find_all<'a>(data: &'a [u8], what: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let mut at = 0;
    std::iter::from_fn(move || loop {
        let found = at + find_byte(data.get(at..)?, what[0])?;
        at = found + 1;
        if data[found..].starts_with(what) {
            return Some(found);
        }
    })
}

/// Looks at eight bytes at a time, as the data can be many megabytes.
fn find_byte(data: &[u8], byte: u8) -> Option<usize> {
    const LOW: u64 = u64::from_ne_bytes([0x01; 8]);
    const HIGH: u64 = u64::from_ne_bytes([0x80; 8]);
    let wanted = u64::from_ne_bytes([byte; 8]);
    // Bytes that are the wanted one become 0, and only then is the result not 0.
    let without = data.chunks_exact(8).take_while(|chunk| {
        let rest = u64_at(chunk, 0).unwrap_or_default() ^ wanted;
        rest.wrapping_sub(LOW) & !rest & HIGH == 0
    });
    let start = without.count() * 8;
    Some(start + data[start..].iter().position(|b| *b == byte)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_packed_floats() {
        let cases: [(&[u8], f64); 6] = [
            (&[0x03], 0.5),
            (&[0x81], -1.0),
            (&[0x50, 0x10, 0, 0], 1.0),
            (&[0xd0, 0x40, 0, 0], -8.0),
            (&[0x2f, 0xc9, 0x99, 0x99, 0x99, 0x99, 0x99, 0x9a], 0.05),
            (&[0x60, 0x40, 0x28, 0, 0, 0, 0, 0, 0], 3.0),
        ];
        for (mut data, value) in cases {
            assert_eq!(packed_float(&mut data), Some(value));
            assert!(data.is_empty());
        }
        assert_eq!(packed_float(&mut &[0x1f][..]), None);
        assert_eq!(packed_float(&mut &[0x50, 0x10][..]), None);
    }

    #[test]
    fn reads_packed_numbers() {
        let cases: [(&[u8], Option<u32>); 5] =
            [(&[0], None), (&[1], Some(0)), (&[0x82, 1], Some(0x201)), (&[0x90, 0x12, 0x34], Some(0x1234)), (&[0xa1, 0, 2], Some(0x1_0002))];
        for (mut data, value) in cases {
            assert_eq!(packed_index(&mut data), Some(value));
            assert!(data.is_empty());
        }
        assert_eq!(packed_index(&mut &[0xff][..]), None);
    }

    #[test]
    fn finds_bytes_anywhere() {
        let mut data = vec![7; 40];
        for at in [0, 5, 13, 38] {
            data[at..at + 2].copy_from_slice(&[1, 2]);
        }
        data[39] = 1;
        assert_eq!(find_all(&data, &[1, 2]).collect::<Vec<_>>(), [0, 5, 13]);
    }
}
