//! The packed values that the sections of a Creo file are made of.
//!
//! A table states the names of its fields in its first row only. Names and
//! marks between values do not change how values are read, so they are skipped
//! and every row is read alike.

use std::f64::consts::PI;

/// What a whole number field holds when it states nothing.
pub const NONE: u32 = u32::MAX;

/// No list of a real file is longer.
const LONGEST: usize = 1 << 22;

#[derive(Clone)]
pub struct Values<'a> {
    pub data: &'a [u8],
    pub at: usize,
    /// The last field name that was skipped.
    pub name: &'a [u8],
}

impl<'a> Values<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at, name: b"" }
    }

    pub fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }

    pub fn byte(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.at += 1;
        Some(byte)
    }

    pub fn expect(&mut self, byte: u8) -> Option<()> {
        (self.byte()? == byte).then_some(())
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = *self.data.get(self.at..)?.first_chunk()?;
        self.at += N;
        Some(bytes)
    }

    /// Skips field names and marks of the structure up to the next value.
    pub fn skip(&mut self) -> Option<()> {
        loop {
            match self.peek() {
                Some(0xe0) => {
                    let start = self.at + 2;
                    let length = self.data.get(start..)?.iter().take(256).position(|b| *b == 0)?;
                    self.name = &self.data[start..start + length];
                    self.at = start + length + 1;
                }
                Some(0xf7) => {
                    self.at += 1;
                    self.int()?;
                }
                Some(0xf0..=0xf4 | 0xfb) => self.at += 1,
                _ => return Some(()),
            }
        }
    }

    pub fn int(&mut self) -> Option<u32> {
        let first = self.byte()?;
        Some(match first {
            0x00..=0x7f => u32::from(first),
            0x80..=0xbf => u32::from(first & 0x3f) << 8 | u32::from(self.byte()?),
            0xc0..=0xdf => {
                let [high, low] = self.bytes()?;
                u32::from_be_bytes([0, first & 0x1f, high, low])
            }
            0xeb => u32::from_be_bytes(self.bytes()?),
            0xf6 => NONE,
            _ => return None,
        })
    }

    /// Like `int`, and skips what comes before it.
    pub fn next_int(&mut self) -> Option<u32> {
        self.skip()?;
        self.int()
    }

    pub fn next_byte(&mut self) -> Option<u8> {
        self.skip()?;
        self.byte()
    }

    /// The length a list states, or else `last`: a list that is as long as the
    /// one in the row before does not state it.
    pub fn count(&mut self, last: usize) -> Option<usize> {
        self.skip()?;
        let count = match self.peek()? {
            0xf8 | 0xfc => {
                self.at += 1;
                self.int()? as usize
            }
            0xf9 => {
                self.at += 1;
                let count = self.int()?;
                self.int()?; // numbers per entry
                count as usize
            }
            _ => last,
        };
        (count <= LONGEST).then_some(count)
    }

    /// The number of rows in a table.
    pub fn rows(&mut self) -> Option<usize> {
        self.skip()?;
        // A number may come before it.
        if self.peek()? != 0xf8 {
            self.int()?;
        }
        self.skip()?;
        if self.peek()? != 0xf8 {
            return None;
        }
        self.count(0)
    }

    /// Two whole numbers, of which the second may repeat the first.
    pub fn pair(&mut self) -> Option<[u32; 2]> {
        self.count(0)?;
        let first = self.next_int()?;
        if self.peek()? == 0xe4 {
            self.at += 1;
            return Some([first; 2]);
        }
        Some([first, self.next_int()?])
    }

    /// Text up to the next zero, or none.
    pub fn text(&mut self) -> Option<String> {
        self.skip()?;
        let rest = self.data.get(self.at..)?;
        if rest.first() == Some(&0xe1) {
            self.at += 1;
            return Some(String::new());
        }
        let length = rest.iter().take(1024).position(|b| *b == 0)?;
        self.at += length + 1;
        Some(String::from_utf8_lossy(&rest[..length]).into_owned())
    }

    pub fn list<const N: usize>(&mut self) -> Option<[f64; N]> {
        self.count(0)?;
        let mut list = [0.0; N];
        self.fill(&mut list, Self::number)?;
        Some(list)
    }

    /// A list of numbers of half the size, as lists for the screen have them.
    pub fn singles(&mut self, count: usize) -> Option<Vec<f32>> {
        if count > LONGEST {
            return None;
        }
        let mut list = vec![0.0; count];
        self.fill(&mut list, Self::single)?;
        Some(list)
    }

    /// A list of whole numbers.
    pub fn ints(&mut self, count: usize) -> Option<Vec<u32>> {
        if count > LONGEST {
            return None;
        }
        let mut list = vec![0; count];
        self.fill(&mut list, Self::int)?;
        Some(list)
    }

    pub fn numbers(&mut self, count: usize) -> Option<Vec<f64>> {
        self.skip()?;
        // One byte can repeat a number many times, but not from nothing.
        if count > LONGEST || (count > 0 && self.at >= self.data.len()) {
            return None;
        }
        let mut list = vec![0.0; count];
        self.fill(&mut list, Self::number)?;
        Some(list)
    }

    pub fn points(&mut self, count: usize) -> Option<Vec<[f64; 3]>> {
        let numbers = self.numbers(count.checked_mul(3)?)?;
        Some(numbers.as_chunks().0.to_vec())
    }

    fn fill<T: Copy>(&mut self, list: &mut [T], read: fn(&mut Self) -> Option<T>) -> Option<()> {
        let mut done = 0;
        while done < list.len() {
            let repeats = match self.peek()? {
                mark @ 0xe4..=0xe6 => {
                    self.at += 1;
                    usize::from(mark - 0xe3)
                }
                0xe7 => {
                    self.at += 1;
                    self.int()? as usize
                }
                _ => {
                    list[done] = read(self)?;
                    done += 1;
                    continue;
                }
            };
            let value = *list.get(done.checked_sub(1)?)?;
            list.get_mut(done..done.checked_add(repeats)?)?.fill(value);
            done += repeats;
        }
        Some(())
    }

    /// A number of four bytes, shortened in the manner of [`Values::number`].
    /// Found by what fits: normals have the length 1, and the corners of a flat
    /// face lie in one plane.
    fn single(&mut self) -> Option<f32> {
        /// The first two bytes of common numbers from 0x50 on, and of those
        /// below 0 from 0xa4 on.
        const ABOVE: [u16; 78] = [
            0x3c75, 0x3cf5, 0x3d2d, 0x3d4c, 0x3d56, 0x3d57, 0x3d61, 0x3d78, 0x3d79, 0x3d7f, 0x3d80, 0x3d83, 0x3d86, 0x3d87, 0x3d89, 0x3d8a,
            0x3df1, 0x3dff, 0x3e00, 0x3e1d, 0x3e20, 0x3e21, 0x3e3b, 0x3e46, 0x3e80, 0x3e84, 0x3ea6, 0x3eae, 0x3ec6, 0x3f08, 0x3f0a, 0x3f0b,
            0x3f0c, 0x3f0d, 0x3f0e, 0x3f0f, 0x3f10, 0x3f17, 0x3f21, 0x3f57, 0x3f80, 0x3f94, 0x3f95, 0x3f98, 0x3f9a, 0x3fa1, 0x3fa2, 0x3fa3,
            0x3fa4, 0x3fa5, 0x3fae, 0x3faf, 0x3fb0, 0x3fb4, 0x3fb6, 0x3fb7, 0x3fb8, 0x3fb9, 0x3fbb, 0x3fc9, 0x3fca, 0x3fd0, 0x3fd2, 0x3fea,
            0x3ff4, 0x4000, 0x4004, 0x4006, 0x4007, 0x400a, 0x400d, 0x401b, 0x4020, 0x4023, 0x4037, 0x403f, 0x4049, 0x4050,
        ];
        const BELOW: [u16; 60] = [
            0xbc75, 0xbcf5, 0xbd23, 0xbd56, 0xbd57, 0xbd61, 0xbd70, 0xbd75, 0xbd78, 0xbd79, 0xbd7f, 0xbd80, 0xbd83, 0xbd86, 0xbd87, 0xbd89,
            0xbd8a, 0xbdff, 0xbe00, 0xbe16, 0xbe20, 0xbe46, 0xbe48, 0xbe72, 0xbe80, 0xbe84, 0xbeb2, 0xbecf, 0xbee4, 0xbeea, 0xbeee, 0xbef5,
            0xbf0a, 0xbf1c, 0xbf20, 0xbf27, 0xbf32, 0xbf46, 0xbf60, 0xbf66, 0xbf7a, 0xbf80, 0xbf85, 0xbf8a, 0xbf8e, 0xbf95, 0xbf98, 0xbf9a,
            0xbf9e, 0xbfa2, 0xbfa5, 0xbfb2, 0xbfbb, 0xbfc9, 0xbfcc, 0xbfd8, 0xc01a, 0xc01b, 0xc087, 0xc089,
        ];
        let first = self.byte()?;
        let value = match first {
            0x00 => 0.0,
            0x09 => 0.25,
            0x0b => 1.0,
            0x20 => -0.25,
            0x27 => -0.98,
            0x28 => -1.0,
            0x30..=0x4f => {
                let head = if first < 0x40 { first + 0x07 } else { first + 0x77 };
                let [a, b, c] = self.bytes()?;
                f32::from_be_bytes([head, a, b, c])
            }
            0x50..=0xdf => {
                let (heads, at): (&[u16], _) = if first < 0xa4 { (&ABOVE, first - 0x50) } else { (&BELOW, first - 0xa4) };
                let [a, b] = heads.get(usize::from(at))?.to_be_bytes();
                let [c, d] = self.bytes()?;
                f32::from_be_bytes([a, b, c, d])
            }
            0xea | 0xee => {
                let [a, b, c] = self.bytes()?;
                f32::from_be_bytes([a, b, c, 0])
            }
            0xeb => f32::from_be_bytes(self.bytes()?),
            _ => return None,
        };
        value.is_finite().then_some(value)
    }

    pub fn number(&mut self) -> Option<f64> {
        let first = self.byte()?;
        let value = match first {
            // A common number whose last bytes differ.
            0x00..=0x02 => {
                let mut bytes = common(self.byte()?)?.to_be_bytes();
                let start = 7 - usize::from(first);
                for byte in &mut bytes[start..] {
                    *byte = self.byte()?;
                }
                f64::from_be_bytes(bytes)
            }
            0x03..=0x18 => common(first)?,
            // The first byte of the number, and how the others are shortened.
            0x19..=0x4a => {
                const HEADS: [u8; 10] = [0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0xbc, 0xbd, 0xbe, 0xbf, 0xc0];
                let (head, form) = (HEADS[usize::from(first - 0x19) / 5], (first - 0x19) % 5);
                let mut bytes = [0; 8];
                bytes[0] = head;
                match form {
                    0 => bytes[1..].copy_from_slice(&self.bytes::<7>()?),
                    1 => {
                        let [second, rest] = self.bytes()?;
                        bytes[1..].fill(rest);
                        bytes[1] = second;
                    }
                    2 => bytes[1..3].copy_from_slice(&self.bytes::<2>()?),
                    3 => bytes[1..4].copy_from_slice(&self.bytes::<3>()?),
                    _ => bytes[1..7].copy_from_slice(&self.bytes::<6>()?),
                }
                f64::from_be_bytes(bytes)
            }
            // One byte for the first two, as these are the common ones.
            0x4b..=0xdf => {
                let code = u16::from(first);
                let head = match first {
                    0x4b => 0x3fb0,
                    0x4c => 0x3fb1,
                    0x4d => 0x3fb5,
                    0x4e..=0x53 => 0x3f72 + code,
                    0x54..=0x57 => 0x3f73 + code,
                    0x58..=0x59 => 0x3f74 + code,
                    0x5a..=0xa3 => 0x3f75 + code,
                    0xa4 => 0xbfc0,
                    0xa5..=0xa6 => 0xbf2b + code,
                    0xa7..=0xb2 => 0xbf2c + code,
                    0xb3..=0xcf => 0xbf2d + code,
                    0xd0..=0xdc => 0xbf2e + code,
                    0xdd => 0xc00c,
                    0xde => 0xc010,
                    _ => 0xc011,
                };
                let mut bytes = [0; 8];
                bytes[..2].copy_from_slice(&head.to_be_bytes());
                bytes[2..].copy_from_slice(&self.bytes::<6>()?);
                f64::from_be_bytes(bytes)
            }
            0xea..=0xee => {
                let length = [3, 4, 7, 8, 3][usize::from(first - 0xea)];
                let mut bytes = [0; 8];
                bytes[..length].copy_from_slice(self.data.get(self.at..self.at + length)?);
                self.at += length;
                f64::from_be_bytes(bytes)
            }
            _ => return None,
        };
        value.is_finite().then_some(value)
    }
}

fn common(code: u8) -> Option<f64> {
    Some(match code {
        0x03 => 0.125,
        0x04 => 1.0 - f64::EPSILON / 2.0,
        0x07 => 0.001,
        0x09 => 0.005,
        0x0a => 0.01,
        0x0b => 0.06,
        0x0c => 0.1,
        0x0d => 0.25,
        0x0e => 0.5,
        0x0f => 1.0,
        0x10 => -1.0,
        0x11 => PI,
        0x12 => PI / 2.0,
        0x13 => 2.0 * PI,
        0x14 => 1.5 * PI,
        0x15 => -PI,
        0x16 => -PI / 2.0,
        0x17 => -2.0 * PI,
        0x18 => 0.0,
        _ => return None,
    })
}
