//! The two simplest compressions: PackBits, and ThunderScan for grey scans.

/// Unpack up to `limit` bytes; what was read before the end is kept.
pub fn decode(mut data: &[u8], limit: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some((&count, rest)) = data.split_first() {
        if out.len() >= limit {
            break;
        }
        data = rest;
        match count as i8 {
            count @ 0.. => {
                let (run, rest) = data.split_at((count as usize + 1).min(data.len()));
                out.extend_from_slice(run);
                data = rest;
            }
            -128 => {}
            count => {
                let Some((&byte, rest)) = data.split_first() else { break };
                out.resize(out.len() + 1 + count.unsigned_abs() as usize, byte);
                data = rest;
            }
        }
    }
    out.truncate(limit);
    out
}

/// Rows of 4-bit pixels, each coded as the difference to the one before.
pub fn decode_thunder(data: &[u8], width: usize, rows: usize) -> Vec<u8> {
    let row_bytes = width.div_ceil(2);
    let mut out = Vec::new();
    let mut input = data.iter();
    for _ in 0..rows {
        let mut row = vec![0u8; row_bytes];
        let (mut x, mut last) = (0, 0u8);
        let mut put = |value: u8, x: &mut usize| {
            if *x < width {
                row[*x / 2] |= if (*x).is_multiple_of(2) { value << 4 } else { value };
            }
            *x += 1;
        };
        while x < width {
            let Some(&byte) = input.next() else { return out };
            match byte >> 6 {
                0 => (0..byte & 63).for_each(|_| put(last, &mut x)),
                1 => {
                    for shift in [4, 2, 0] {
                        let change = [0i8, 1, 0, -1][(byte >> shift & 3) as usize];
                        if byte >> shift & 3 != 2 {
                            last = last.wrapping_add_signed(change) & 15;
                            put(last, &mut x);
                        }
                    }
                }
                2 => {
                    for shift in [3, 0] {
                        let code = byte >> shift & 7;
                        if code != 4 {
                            last = last.wrapping_add_signed([0i8, 1, 2, 3, 0, -3, -2, -1][code as usize]) & 15;
                            put(last, &mut x);
                        }
                    }
                }
                _ => {
                    last = byte & 15;
                    put(last, &mut x);
                }
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_runs_and_copies() {
        let packed = [0xfe, 0xaa, 0x02, 0x80, 0x00, 0x2a, 0x80, 0xfd, 0xaa];
        assert_eq!(decode(&packed, 100), [0xaa, 0xaa, 0xaa, 0x80, 0x00, 0x2a, 0xaa, 0xaa, 0xaa, 0xaa]);
        assert_eq!(decode(&packed, 2), [0xaa, 0xaa]);
        assert_eq!(decode(&[5, 1, 2], 100), [1, 2]);
        assert_eq!(decode(&[0xfe], 100), [] as [u8; 0]);
    }
}
