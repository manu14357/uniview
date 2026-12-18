//! How binary USD files press their data: LZ4 blocks, and rows of integers
//! stored as differences of one, two or four bytes.

use crate::bytes;

/// The most one array may take once it is unpacked.
const MOST: usize = 1 << 30;

/// Undoes the LZ4 wrapping; the result is never longer than `most`.
pub fn unpack(data: &[u8], most: usize) -> Option<Vec<u8>> {
    if most > MOST {
        return None;
    }
    let (&pieces, rest) = data.split_first()?;
    // A byte of LZ4 stands for at most 255, so the sizes of a file are checked
    // before memory is taken for them.
    let mut out = Vec::with_capacity(most.min(data.len().saturating_mul(255)));
    if pieces == 0 {
        block(rest, &mut out, most)?;
    } else {
        let mut at = 0;
        for _ in 0..pieces {
            let length = bytes::u32(rest, at)? as usize;
            let end = (at + 4).checked_add(length)?;
            block(rest.get(at + 4..end)?, &mut out, most)?;
            at = end;
        }
    }
    Some(out)
}

/// One LZ4 block.
fn block(data: &[u8], out: &mut Vec<u8>, most: usize) -> Option<()> {
    let start = out.len();
    let mut at = 0;
    let more = |at: &mut usize, mut length: usize| {
        loop {
            let byte = *data.get(*at)?;
            *at += 1;
            length += usize::from(byte);
            if byte < 255 {
                return Some(length);
            }
        }
    };
    while at < data.len() {
        let token = data[at];
        at += 1;
        let mut literals = usize::from(token >> 4);
        if literals == 15 {
            literals = more(&mut at, literals)?;
        }
        if literals > 0 {
            if literals > most - out.len() {
                return None;
            }
            out.extend_from_slice(data.get(at..at.checked_add(literals)?)?);
            at += literals;
        }
        if at == data.len() {
            break; // the last sequence has no match
        }
        let distance = usize::from(bytes::u16(data, at)?);
        at += 2;
        let mut length = usize::from(token & 15);
        if length == 15 {
            length = more(&mut at, length)?;
        }
        length += 4;
        if distance == 0 || distance > out.len() - start || length > most - out.len() {
            return None;
        }
        let mut from = out.len() - distance;
        // A match may run into what it writes: the copied part then repeats.
        while length > 0 {
            let step = length.min(out.len() - from);
            out.extend_from_within(from..from + step);
            from += step;
            length -= step;
        }
    }
    Some(())
}

/// The most bytes `count` integers of `width` bytes take before LZ4.
fn coded_size(count: usize, width: usize) -> Option<usize> {
    count.checked_mul(width)?.checked_add(count.div_ceil(4))?.checked_add(width)
}

/// 32-bit integers; unsigned ones keep their bits.
pub fn integers(data: &[u8], count: usize) -> Option<Vec<i32>> {
    if count == 0 {
        return Some(Vec::new());
    }
    let coded = unpack(data, coded_size(count, 4)?)?;
    let usual = bytes::u32(&coded, 0)? as i32;
    let (codes, mut values) = coded.get(4..)?.split_at_checked(count.div_ceil(4))?;
    let mut out = Vec::with_capacity(count);
    let mut sum = 0i32;
    for code in codes {
        for k in 0..4 {
            if out.len() == count {
                break;
            }
            let step = match code >> (2 * k) & 3 {
                0 => usual,
                1 => {
                    let (value, rest) = values.split_first_chunk::<1>()?;
                    values = rest;
                    i32::from(i8::from_le_bytes(*value))
                }
                2 => {
                    let (value, rest) = values.split_first_chunk::<2>()?;
                    values = rest;
                    i32::from(i16::from_le_bytes(*value))
                }
                _ => {
                    let (value, rest) = values.split_first_chunk::<4>()?;
                    values = rest;
                    i32::from_le_bytes(*value)
                }
            };
            sum = sum.wrapping_add(step);
            out.push(sum);
        }
    }
    Some(out)
}

/// 64-bit integers.
pub fn long_integers(data: &[u8], count: usize) -> Option<Vec<i64>> {
    if count == 0 {
        return Some(Vec::new());
    }
    let coded = unpack(data, coded_size(count, 8)?)?;
    let usual = bytes::u64(&coded, 0)? as i64;
    let mut at = 8 + count.div_ceil(4);
    let mut sum = 0i64;
    (0..count)
        .map(|i| {
            let (step, width) = match coded.get(8 + i / 4)? >> (2 * (i % 4)) & 3 {
                0 => (usual, 0),
                1 => (i64::from(i16::from_le_bytes(bytes::array(&coded, at)?)), 2),
                2 => (i64::from(i32::from_le_bytes(bytes::array(&coded, at)?)), 4),
                _ => (i64::from_le_bytes(bytes::array(&coded, at)?), 8),
            };
            at += width;
            sum = sum.wrapping_add(step);
            Some(sum)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_literals_and_repeats() {
        // "ab", then 10 bytes from 2 back, then "x".
        let block = [0, 0x26, b'a', b'b', 2, 0, 0x10, b'x'];
        assert_eq!(unpack(&block, 100).unwrap(), b"ababababababx");
        assert!(unpack(&block, 5).is_none(), "longer than it may be");
        assert!(unpack(&[0, 0x26, b'a', b'b', 9, 0], 100).is_none(), "from before the start");
        assert!(unpack(&[0, 0xF0, 255, 255], 100).is_none() && unpack(&[], 4).is_none());
    }

    #[test]
    fn adds_up_differences() {
        // Usual step 3, then one, two and four bytes.
        let coded = [3, 0, 0, 0, 0b11_10_01_00, 0xFF, 0xE8, 3, 0x40, 0x42, 0x0F, 0];
        let mut pressed = vec![0, (coded.len() as u8) << 4];
        pressed.extend(coded);
        assert_eq!(integers(&pressed, 4).unwrap(), [3, 2, 1002, 1_001_002]);
        assert!(integers(&pressed, 9).is_none());
        assert!(integers(&pressed, usize::MAX).is_none());
    }
}
