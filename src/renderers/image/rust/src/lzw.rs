//! LZW, as TIFF writes it since version 5 and as it was before.

const CLEAR: usize = 256;
const END: usize = 257;

/// Unpack up to `limit` bytes; what was read before an error is kept.
pub fn decode(data: &[u8], limit: usize) -> Vec<u8> {
    // Before version 5 the bits were in the other order: the first code, always
    // 256, then starts with a zero byte.
    if matches!(data, [0, second, ..] if second & 1 == 1) {
        decode_codes::<true>(data, limit)
    } else {
        decode_codes::<false>(data, limit)
    }
}

fn decode_codes<const OLD: bool>(data: &[u8], limit: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    // Every entry is a piece of what was written before: where it starts and its length.
    let mut entries = [(0u32, 0u16); 4096];
    let mut next = END + 1;
    let mut width = 9;
    let mut previous: Option<(u32, u16)> = None;
    let (mut held, mut bits) = (0u64, 0u32);
    let mut input = data.iter();
    while out.len() < limit {
        while bits < width {
            let Some(&byte) = input.next() else { return out };
            if OLD {
                held |= (byte as u64) << bits;
            } else {
                held = held << 8 | byte as u64;
            }
            bits += 8;
        }
        bits -= width;
        let code = if OLD {
            let code = held & ((1 << width) - 1);
            held >>= width;
            code
        } else {
            held >> bits & ((1 << width) - 1)
        } as usize;
        match code {
            CLEAR => {
                (next, width, previous) = (END + 1, 9, None);
                continue;
            }
            END => break,
            _ => {}
        }
        let start = out.len() as u32;
        let length = if code < CLEAR {
            out.push(code as u8);
            1
        } else {
            // The entry about to be made is the last one with its first byte again.
            let (from, length) = match previous {
                Some((from, length)) if code == next => (from, length + 1),
                Some(_) if code < next => entries[code],
                _ => return out,
            };
            let (from, end) = (from as usize, from as usize + length as usize);
            if end <= out.len() {
                out.extend_from_within(from..end);
            } else {
                for i in from..end {
                    out.push(out[i]);
                }
            }
            length
        };
        if let Some((from, length)) = previous {
            if next < entries.len() {
                entries[next] = (from, length + 1);
                next += 1;
            }
        }
        previous = Some((start, length));
        // The new way changes the width one code early.
        width = match next + usize::from(!OLD) {
            ..=511 => 9,
            512..=1023 => 10,
            1024..=2047 => 11,
            _ => 12,
        };
    }
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_the_example_of_the_specification() {
        let packed = [0x80, 0x01, 0xe0, 0x40, 0x80, 0x44, 0x08, 0x0c, 0x06, 0x80, 0x80];
        assert_eq!(decode(&packed, 100), [7, 7, 7, 8, 8, 7, 7, 6, 6]);
        assert_eq!(decode(&packed, 4), [7, 7, 7, 8]);
        assert_eq!(decode(&packed[..6], 100), [7, 7, 7, 8, 8]);
    }

    #[test]
    fn an_impossible_code_ends_it() {
        assert_eq!(decode(&[0x80, 0x7f, 0xff], 100), [] as [u8; 0]);
        assert_eq!(decode(&[], 100), [] as [u8; 0]);
    }
}
