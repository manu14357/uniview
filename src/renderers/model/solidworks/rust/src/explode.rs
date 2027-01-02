//! Unpacks the streams that SolidWorks wrote before about 2007 (`…__Zip`, and
//! the Parasolid data of that time). They are in the format of the PKWARE Data
//! Compression Library: after two bytes, which tell how literals are written
//! and how long distances are, come literals and copies of earlier data.

/// The number of bits of every code, one after the other: how many codes more
/// than one have it (in the upper half of a byte), and the bits.
const LITERALS: &[u8] = &[
    11, 124, 8, 7, 28, 7, 188, 13, 76, 4, 10, 8, 12, 10, 12, 10, 8, 23, 8, 9, 7, 6, 7, 8, 7, 6, 55, 8, 23, 24, 12, 11, 7, 9, 11, 12, 6, 7, 22, 5,
    7, 24, 6, 11, 9, 6, 7, 22, 7, 11, 38, 7, 9, 8, 25, 11, 8, 11, 9, 12, 8, 12, 5, 38, 5, 38, 5, 11, 7, 5, 6, 21, 6, 10, 53, 8, 7, 24, 10, 27,
    44, 253, 253, 253, 252, 252, 252, 13, 12, 45, 12, 45, 12, 61, 12, 45, 44, 173,
];
const LENGTHS: &[u8] = &[2, 35, 36, 53, 38, 23];
const DISTANCES: &[u8] = &[2, 20, 53, 230, 247, 151, 248];
/// How long a copy is, and how many bits follow that are added to it.
const COPIES: [(usize, u32); 16] =
    [(3, 0), (2, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 1), (12, 2), (16, 3), (24, 4), (40, 5), (72, 6), (136, 7), (264, 8)];
/// A copy of this length stands for the end.
const END: usize = 519;
const LONGEST_CODE: usize = 13;
const LARGEST: usize = 1 << 30;

/// Whether the data can be packed this way.
pub fn is_packed(data: &[u8]) -> bool {
    matches!(data, [0 | 1, 4..=6, ..])
}

/// `None` when the data is damaged or of another kind.
pub fn explode(data: &[u8]) -> Option<Vec<u8>> {
    let [literals @ (0 | 1), distance_bits @ 4..=6, packed @ ..] = data else { return None };
    let (literal, length, distance) = (Codes::new(LITERALS), Codes::new(LENGTHS), Codes::new(DISTANCES));
    let mut bits = Bits { data: packed, at: 0 };
    let mut out = Vec::with_capacity(packed.len().saturating_mul(4).min(LARGEST));
    while out.len() <= LARGEST {
        if bits.take(1)? == 0 {
            out.push(if *literals == 1 { literal.next(&mut bits)? } else { bits.take(8)? as u8 });
            continue;
        }
        let (base, more) = COPIES[usize::from(length.next(&mut bits)?)];
        let length = base + bits.take(more)? as usize;
        if length == END {
            return Some(out);
        }
        let low = if length == 2 { 2 } else { u32::from(*distance_bits) };
        let back = (usize::from(distance.next(&mut bits)?) << low) + bits.take(low)? as usize + 1;
        let from = out.len().checked_sub(back)?;
        if back >= length {
            out.extend_from_within(from..from + length);
        } else {
            // The copy goes on with what it has written itself.
            (from..from + length).for_each(|at| out.push(out[at]));
        }
    }
    None
}

/// The lowest bit of a byte comes first.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// The next bits without taking them; zeros after the end.
    fn peek(&self) -> u32 {
        let byte = |i: usize| u32::from(self.data.get(self.at / 8 + i).copied().unwrap_or(0));
        (byte(0) | byte(1) << 8 | byte(2) << 16) >> (self.at % 8)
    }

    fn skip(&mut self, count: u32) -> Option<()> {
        self.at += count as usize;
        (self.at <= self.data.len() * 8).then_some(())
    }

    fn take(&mut self, count: u32) -> Option<u32> {
        let bits = self.peek() & ((1 << count) - 1);
        self.skip(count)?;
        Some(bits)
    }
}

/// For all that the next bits can be, which code it is and how long that is.
struct Codes(Vec<(u8, u8)>);

impl Codes {
    /// The codes count up from the shortest to the longest. In the file their
    /// bits are turned around: the highest is first, and each is the opposite.
    fn new(runs: &[u8]) -> Self {
        let lengths: Vec<usize> = runs.iter().flat_map(|run| std::iter::repeat_n(usize::from(run & 15), usize::from(run >> 4) + 1)).collect();
        let mut table = vec![(0, 0); 1 << LONGEST_CODE];
        let mut code = 0_u32;
        for bits in 1..=LONGEST_CODE {
            for (symbol, _) in lengths.iter().enumerate().filter(|(_, length)| **length == bits) {
                let start = (!code & ((1 << bits) - 1)).reverse_bits() >> (32 - bits);
                table[start as usize..].iter_mut().step_by(1 << bits).for_each(|entry| *entry = (symbol as u8, bits as u8));
                code += 1;
            }
            code <<= 1;
        }
        Self(table)
    }

    fn next(&self, bits: &mut Bits) -> Option<u8> {
        let (symbol, length) = self.0[bits.peek() as usize & ((1 << LONGEST_CODE) - 1)];
        bits.skip(length.into()).filter(|()| length > 0)?;
        Some(symbol)
    }
}

/// Data in this format that is not made smaller.
#[cfg(test)]
pub fn literals(data: &[u8]) -> Vec<u8> {
    let bits = |value: u32, count: u32| (0..count).map(move |i| value >> i & 1 == 1);
    let literals = data.iter().flat_map(|byte| bits(u32::from(*byte) << 1, 9));
    // The last code for a length has seven bits, all zero.
    let all: Vec<bool> = literals.chain(bits(1, 8)).chain(bits(0xff, 8)).collect();
    let bytes = all.chunks(8).map(|bits| bits.iter().enumerate().map(|(i, bit)| u8::from(*bit) << i).sum());
    [0, 6].into_iter().chain(bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example of the published description of the format.
    const AIAIAIAIAIAIA: [u8; 8] = [0x00, 0x04, 0x82, 0x24, 0x25, 0x8f, 0x80, 0x7f];

    #[test]
    fn unpacks_literals_and_copies() {
        assert_eq!(explode(&AIAIAIAIAIAIA).unwrap(), b"AIAIAIAIAIAIA");
        assert_eq!(explode(&literals(b"sketch")).unwrap(), b"sketch");
        // Literals with codes of their own: the code of a space has four bits, all set.
        assert_eq!(Codes::new(LITERALS).0[0b1111], (b' ', 4));
    }

    #[test]
    fn all_bits_stand_for_a_code() {
        for runs in [LITERALS, LENGTHS, DISTANCES] {
            assert!(Codes::new(runs).0.iter().all(|(_, length)| *length > 0));
        }
    }

    #[test]
    fn ends_on_damaged_data() {
        for end in 0..AIAIAIAIAIAIA.len() {
            assert_eq!(explode(&AIAIAIAIAIAIA[..end]), None);
        }
        assert_eq!(explode(&[1, 6, 0xff, 0xff, 0xff, 0x00]), None);
        assert_eq!(explode(b"PK\x03\x04"), None);
    }
}
