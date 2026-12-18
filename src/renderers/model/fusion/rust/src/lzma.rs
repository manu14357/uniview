//! Unpacks LZMA data without a header, as the meshes in designs have it.

/// Literals depend on the upper three bits of the byte before, and other
/// things on the lowest two bits of the position.
const LITERAL_BITS: u32 = 3;
const POSITION_MASK: usize = 3;
const EVEN: u16 = 1024;

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    range: u32,
    code: u32,
}

impl Bits<'_> {
    fn fill(&mut self) -> Option<()> {
        if self.range < 1 << 24 {
            self.range <<= 8;
            self.code = self.code << 8 | u32::from(*self.data.get(self.at)?);
            self.at += 1;
        }
        Some(())
    }

    fn bit(&mut self, chance: &mut u16) -> Option<usize> {
        let bound = (self.range >> 11) * u32::from(*chance);
        let bit = self.code >= bound;
        if bit {
            self.range -= bound;
            self.code -= bound;
            *chance -= *chance >> 5;
        } else {
            self.range = bound;
            *chance += (2048 - *chance) >> 5;
        }
        self.fill()?;
        Some(usize::from(bit))
    }

    fn tree(&mut self, chances: &mut [u16], bits: u32) -> Option<usize> {
        let mut node = 1;
        for _ in 0..bits {
            node = node << 1 | self.bit(&mut chances[node])?;
        }
        Some(node - (1 << bits))
    }

    fn backwards(&mut self, chances: &mut [u16], bits: u32) -> Option<usize> {
        let (mut node, mut value) = (1, 0);
        for i in 0..bits {
            let bit = self.bit(&mut chances[node])?;
            node = node << 1 | bit;
            value |= bit << i;
        }
        Some(value)
    }

    fn plain(&mut self, bits: u32) -> Option<usize> {
        let mut value = 0;
        for _ in 0..bits {
            self.range >>= 1;
            let bit = self.code >= self.range;
            if bit {
                self.code -= self.range;
            }
            value = value << 1 | usize::from(bit);
            self.fill()?;
        }
        Some(value)
    }
}

struct Lengths {
    choice: [u16; 2],
    short: [[u16; 8]; 4],
    middle: [[u16; 8]; 4],
    long: [u16; 256],
}

impl Lengths {
    const NEW: Self = Self { choice: [EVEN; 2], short: [[EVEN; 8]; 4], middle: [[EVEN; 8]; 4], long: [EVEN; 256] };

    fn read(&mut self, bits: &mut Bits, place: usize) -> Option<usize> {
        Some(if bits.bit(&mut self.choice[0])? == 0 {
            2 + bits.tree(&mut self.short[place], 3)?
        } else if bits.bit(&mut self.choice[1])? == 0 {
            10 + bits.tree(&mut self.middle[place], 3)?
        } else {
            18 + bits.tree(&mut self.long, 8)?
        })
    }
}

/// `size` is the length of the result. `None` for damaged data.
pub fn unpack(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let code = u32::from_be_bytes(data.get(1..5)?.try_into().ok()?);
    let mut bits = Bits { data, at: 5, range: u32::MAX, code };
    let mut out: Vec<u8> = Vec::new();
    // One byte of packed data gives some thousands at most.
    out.try_reserve_exact(size.min(data.len().saturating_mul(8000))).ok()?;
    let mut literals = vec![[EVEN; 0x300]; 1 << LITERAL_BITS];
    let mut is_match = [[EVEN; 4]; 12];
    let mut is_repeat = [[EVEN; 12]; 4];
    let mut is_long_repeat = [[EVEN; 4]; 12];
    let mut slots = [[EVEN; 64]; 4];
    let mut near = [[EVEN; 32]; 14];
    let mut align = [EVEN; 16];
    let (mut lengths, mut repeat_lengths) = (Lengths::NEW, Lengths::NEW);
    let mut state = 0;
    let mut last = [1usize; 4];
    while out.len() < size {
        let place = out.len() & POSITION_MASK;
        if bits.bit(&mut is_match[state][place])? == 0 {
            let before = out.last().copied().unwrap_or(0);
            let chances = &mut literals[usize::from(before >> (8 - LITERAL_BITS))];
            let mut node = 1;
            if state >= 7 {
                let mut other = usize::from(*out.get(out.len().checked_sub(last[0])?)?);
                while node < 0x100 {
                    other <<= 1;
                    let expected = other & 0x100;
                    let bit = bits.bit(&mut chances[0x100 + expected + node])?;
                    node = node << 1 | bit;
                    if bit << 8 != expected {
                        break;
                    }
                }
            }
            while node < 0x100 {
                node = node << 1 | bits.bit(&mut chances[node])?;
            }
            out.push(node as u8);
            state = [0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 4, 5][state];
            continue;
        }
        let length;
        if bits.bit(&mut is_repeat[0][state])? == 0 {
            length = lengths.read(&mut bits, place)?;
            last = [0, last[0], last[1], last[2]];
            let slot = bits.tree(&mut slots[(length - 2).min(3)], 6)?;
            let distance = if slot < 4 {
                slot
            } else {
                let count = (slot >> 1) as u32 - 1;
                let high = (2 | slot & 1) << count;
                if slot < 14 {
                    high + bits.backwards(&mut near[slot], count)?
                } else {
                    high + (bits.plain(count - 4)? << 4) + bits.backwards(&mut align, 4)?
                }
            };
            last[0] = distance.checked_add(1)?;
            state = if state < 7 { 7 } else { 10 };
        } else {
            if bits.bit(&mut is_repeat[1][state])? == 0 {
                if bits.bit(&mut is_long_repeat[state][place])? == 0 {
                    out.push(*out.get(out.len().checked_sub(last[0])?)?);
                    state = if state < 7 { 9 } else { 11 };
                    continue;
                }
            } else if bits.bit(&mut is_repeat[2][state])? == 0 {
                last.swap(0, 1);
            } else if bits.bit(&mut is_repeat[3][state])? == 0 {
                last = [last[2], last[0], last[1], last[3]];
            } else {
                last = [last[3], last[0], last[1], last[2]];
            }
            length = repeat_lengths.read(&mut bits, place)?;
            state = if state < 7 { 8 } else { 11 };
        }
        let from = out.len().checked_sub(last[0])?;
        for i in from..from + length.min(size - out.len()) {
            out.push(out[i]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::unpack;

    /// Python's `lzma` packed this text with the settings of the meshes.
    const PACKED: [u8; 99] = [
        0x00, 0x23, 0x1d, 0x4a, 0x66, 0xab, 0x6f, 0x14, 0x3d, 0xc3, 0x2f, 0x9f, 0x36, 0x2e, 0x71, 0xa0, 0x56, 0x36, 0xcd, 0x3e, 0x27, 0x1c,
        0xb7, 0x57, 0x35, 0x7f, 0xf7, 0xa4, 0x28, 0xac, 0x13, 0xfc, 0x1d, 0xd9, 0xd5, 0x5b, 0x6a, 0x0f, 0x28, 0x0a, 0xc5, 0x28, 0x56, 0xab,
        0x82, 0x14, 0xdf, 0x62, 0x9c, 0xcf, 0x7f, 0xa4, 0xc6, 0x53, 0x3c, 0x72, 0x07, 0x80, 0x66, 0xfa, 0xa5, 0x7d, 0x0a, 0x6c, 0x8a, 0x65,
        0xc6, 0x39, 0x53, 0xcf, 0xa0, 0xf7, 0xc6, 0x22, 0x12, 0x1b, 0x84, 0xee, 0x71, 0x7d, 0xff, 0x68, 0xb8, 0xbb, 0xda, 0x8f, 0xaa, 0x27,
        0x76, 0x30, 0xfd, 0x31, 0x36, 0xab, 0x1f, 0xfc, 0x20, 0x84, 0x40,
    ];

    fn text() -> Vec<u8> {
        let mut text = b"Fusion keeps its meshes small. Fusion keeps its meshes small, and smaller still: ".to_vec();
        (0..3).for_each(|_| text.extend(0..40u8));
        text
    }

    #[test]
    fn unpacks() {
        assert_eq!(unpack(&PACKED, 201), Some(text()));
    }

    #[test]
    fn survives_damage() {
        for cut in 0..PACKED.len() {
            let found = unpack(&PACKED[..cut], 201);
            assert!(found.is_none_or(|found| found.len() == 201));
        }
        for at in 0..PACKED.len() {
            let mut broken = PACKED;
            broken[at] ^= 0x5a;
            drop(unpack(&broken, 100_000));
        }
    }
}
