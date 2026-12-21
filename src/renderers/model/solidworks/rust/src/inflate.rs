//! Unpacks deflate data (RFC 1951) a stretch at a time. The decoder used
//! elsewhere is as fast, but only gives all of the data at once.

/// Bits that are looked up at once; longer codes go on in a second table.
const LITERAL_BITS: u32 = 11;
const DISTANCE_BITS: u32 = 9;
/// The longest match. One can start right before the end that was asked for.
const LONGEST: usize = 258;
/// Matches are copied in pieces of this size, and may write one piece too many.
const PIECE: usize = 8;
/// So much more room than asked for is needed for the data.
pub const ROOM: usize = LONGEST + PIECE;
/// A match takes no more bits than this, with both its codes.
const MOST_BITS: u32 = 48;

// An entry of a table has in its low byte how many bits it takes in all. The
// next one has how many of these are the code, or the bits of a second table.
// The upper half is a literal, the start of a length or distance, or the place
// of the second table. An entry of 0 is for a code that does not exist.
const LITERAL: u32 = 1 << 31;
const SECOND: u32 = 1 << 15;
const END: u32 = 1 << 14;

const LENGTHS: [(u16, u8); 29] = [
    (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 1), (13, 1), (15, 1), (17, 1), (19, 2), (23, 2), (27, 2),
    (31, 2), (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4), (115, 4), (131, 5), (163, 5), (195, 5), (227, 5), (258, 0),
];
/// In which order the lengths of the codes for code lengths are written.
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn literal_entry(symbol: usize) -> u32 {
    match symbol {
        0..256 => LITERAL | (symbol as u32) << 16,
        256 => END,
        _ => LENGTHS.get(symbol - 257).map_or(0, |(start, extra)| u32::from(*start) << 16 | u32::from(*extra)),
    }
}

fn distance_entry(symbol: usize) -> u32 {
    let extra = (symbol as u32 / 2).saturating_sub(1);
    match symbol {
        0..4 => (symbol as u32 + 1) << 16,
        4..30 => (((2 + symbol as u32 % 2) << extra) + 1) << 16 | extra,
        _ => 0,
    }
}

/// Makes the tables for codes of these lengths. `None` when there are too many.
fn build(table: &mut Vec<u32>, lengths: &[u8], bits: u32, entry: fn(usize) -> u32) -> Option<()> {
    let mut counts = [0u32; 16];
    lengths.iter().for_each(|length| counts[usize::from(*length)] += 1);
    counts[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0;
    for length in 1..16 {
        code = (code + counts[length - 1]) << 1;
        next[length] = code;
        if code + counts[length] > 1 << length {
            return None;
        }
    }
    let first = 1usize << bits;
    table.clear();
    table.resize(first, 0);
    let codes = lengths.iter().enumerate().filter(|(_, length)| **length > 0).map(|(symbol, length)| {
        let (length, next) = (u32::from(*length), &mut next[usize::from(*length)]);
        let code = next.reverse_bits() >> (32 - length);
        *next += 1;
        (symbol, length, code as usize)
    });
    let mut long = Vec::new();
    for (symbol, length, code) in codes {
        if length > bits {
            let bits = &mut table[code & (first - 1)];
            *bits = (*bits).max(length);
            long.push((symbol, length, code));
            continue;
        }
        match entry(symbol) {
            0 => {}
            entry => table[code..first].iter_mut().step_by(1 << length).for_each(|slot| *slot = entry + length + (length << 8)),
        }
    }
    for (symbol, length, code) in long {
        let start = &mut table[code & (first - 1)];
        if *start & SECOND == 0 {
            let more = *start - bits;
            *start = SECOND | more << 8;
            let at = table.len();
            table.resize(at + (1 << more), 0);
            table[code & (first - 1)] |= (at as u32) << 16;
        }
        let second = table[code & (first - 1)];
        let (at, size) = ((second >> 16) as usize, 1usize << (second >> 8 & 0xf));
        match entry(symbol) {
            0 => {}
            entry => table[at + (code >> bits)..at + size].iter_mut().step_by(1 << (length - bits)).for_each(|slot| *slot = entry + length + (length << 8)),
        }
    }
    Some(())
}

#[derive(Clone, Copy, PartialEq)]
enum Block {
    Start,
    Stored(usize),
    Codes,
    End,
}

pub struct Inflate<'a> {
    packed: &'a [u8],
    at: usize,
    /// The next bits. Above `count` there can be some that are read again.
    bits: u64,
    count: u32,
    block: Block,
    is_last: bool,
    literals: Vec<u32>,
    distances: Vec<u32>,
}

impl<'a> Inflate<'a> {
    pub fn new(packed: &'a [u8]) -> Self {
        Self { packed, at: 0, bits: 0, count: 0, block: Block::Start, is_last: false, literals: Vec::new(), distances: Vec::new() }
    }

    pub fn is_done(&self) -> bool {
        self.block == Block::End
    }

    /// Adds to the first `from` bytes of `data`, up to `end` or a little more,
    /// or to where the packed data ends. `data` has to have [`ROOM`] after `end`,
    /// and the last 32 KB from before. Gives where the new data ends, or `None`
    /// when the packed data is damaged.
    pub fn go_on(&mut self, data: &mut [u8], from: usize, end: usize) -> Option<usize> {
        let mut to = from;
        while to < end {
            match self.block {
                Block::End => break,
                Block::Start if self.is_last => self.block = Block::End,
                Block::Start => self.start()?,
                Block::Stored(left) => {
                    let size = left.min(end - to);
                    data[to..to + size].copy_from_slice(self.packed.get(self.at..self.at + size)?);
                    self.at += size;
                    to += size;
                    self.block = if size == left { Block::Start } else { Block::Stored(left - size) };
                }
                Block::Codes => to = self.codes(data, to, end)?,
            }
        }
        // The end can be right here.
        while self.block == Block::Start && self.is_last {
            self.block = Block::End;
        }
        Some(to)
    }

    fn refill(&mut self) {
        if let Some(next) = self.packed.get(self.at..).and_then(|rest| rest.first_chunk()) {
            self.bits |= u64::from_le_bytes(*next) << self.count;
            self.at += (63 - self.count as usize) >> 3;
            self.count |= 56;
            return;
        }
        while self.count <= 56 {
            let Some(byte) = self.packed.get(self.at) else { break };
            self.bits |= u64::from(*byte) << self.count;
            self.at += 1;
            self.count += 8;
        }
    }

    fn take(&mut self, count: u32) -> Option<usize> {
        if self.count < count {
            self.refill();
        }
        self.count = self.count.checked_sub(count)?;
        let value = self.bits & ((1 << count) - 1);
        self.bits >>= count;
        Some(value as usize)
    }

    fn start(&mut self) -> Option<()> {
        self.is_last = self.take(1)? == 1;
        self.block = match self.take(2)? {
            0 => {
                // Whole bytes that were taken already go back.
                self.at -= (self.count / 8) as usize;
                (self.bits, self.count) = (0, 0);
                let [a, b, c, d] = *self.packed.get(self.at..)?.first_chunk()?;
                self.at += 4;
                let size = u16::from_le_bytes([a, b]);
                (size == !u16::from_le_bytes([c, d])).then_some(Block::Stored(size.into()))?
            }
            1 => {
                let mut lengths = [8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                build(&mut self.literals, &lengths, LITERAL_BITS, literal_entry)?;
                build(&mut self.distances, &[5; 32], DISTANCE_BITS, distance_entry)?;
                Block::Codes
            }
            2 => {
                self.read_codes()?;
                Block::Codes
            }
            _ => return None,
        };
        Some(())
    }

    fn read_codes(&mut self) -> Option<()> {
        let literals = self.take(5)? + 257;
        let distances = self.take(5)? + 1;
        let count = self.take(4)? + 4;
        let mut own = [0; 19];
        for at in &ORDER[..count] {
            own[*at] = self.take(3)? as u8;
        }
        // The lengths of the codes are packed with a code as well.
        const BITS: u32 = 7;
        build(&mut self.distances, &own, BITS, |symbol| LITERAL | (symbol as u32) << 16)?;
        let mut lengths = [0u8; 288 + 32];
        let all = literals + distances;
        let mut at = 0;
        while at < all {
            self.refill();
            let entry = self.distances[(self.bits & ((1 << BITS) - 1)) as usize];
            self.take((entry != 0).then_some(entry & 0xff)?)?;
            let (value, times) = match entry >> 16 & 0xff {
                16 => (*lengths.get(at.checked_sub(1)?)?, 3 + self.take(2)?),
                17 => (0, 3 + self.take(3)?),
                18 => (0, 11 + self.take(7)?),
                length => (length as u8, 1),
            };
            lengths[..all].get_mut(at..at + times)?.fill(value);
            at += times;
        }
        let (literals, distances) = lengths[..all].split_at(literals);
        build(&mut self.literals, literals, LITERAL_BITS, literal_entry)?;
        build(&mut self.distances, distances, DISTANCE_BITS, distance_entry)
    }

    /// Reads codes up to the end of the block or of what was asked for.
    fn codes(&mut self, data: &mut [u8], mut to: usize, end: usize) -> Option<usize> {
        let literals: &[u32; 1 << LITERAL_BITS] = self.literals.first_chunk()?;
        let distances: &[u32; 1 << DISTANCE_BITS] = self.distances.first_chunk()?;
        let data = &mut data[..end + ROOM];
        let (packed, mut at, mut bits, mut count) = (self.packed, self.at, self.bits, self.count);
        let mut block = Block::Codes;
        while to < end {
            if count < MOST_BITS {
                if let Some(next) = packed.get(at..).and_then(|rest| rest.first_chunk()) {
                    bits |= u64::from_le_bytes(*next) << count;
                    at += (63 - count as usize) >> 3;
                    count |= 56;
                } else {
                    while let Some(byte) = packed.get(at).filter(|_| count <= 56) {
                        bits |= u64::from(*byte) << count;
                        at += 1;
                        count += 8;
                    }
                }
            }
            let mut entry = literals[bits as usize & (literals.len() - 1)];
            if entry & (LITERAL | SECOND) == SECOND {
                let more = (bits >> LITERAL_BITS) as usize & ((1 << (entry >> 8 & 0xf)) - 1);
                entry = self.literals[(entry >> 16) as usize + more];
            }
            let took = entry & 0xff;
            if entry == 0 || took > count {
                return None;
            }
            let before = bits;
            bits >>= took;
            count -= took;
            if entry & LITERAL != 0 {
                data[to] = (entry >> 16) as u8;
                to += 1;
                continue;
            }
            if entry & END != 0 {
                block = Block::Start;
                break;
            }
            let value = |entry: u32, bits: u64| (entry >> 16) as usize + ((bits & ((1 << (entry & 0xff)) - 1)) >> (entry >> 8 & 0xf)) as usize;
            let length = value(entry, before);
            let mut entry = distances[bits as usize & (distances.len() - 1)];
            if entry & SECOND != 0 {
                let more = (bits >> DISTANCE_BITS) as usize & ((1 << (entry >> 8 & 0xf)) - 1);
                entry = self.distances[(entry >> 16) as usize + more];
            }
            let took = entry & 0xff;
            if entry == 0 || took > count {
                return None;
            }
            let distance = value(entry, bits);
            bits >>= took;
            count -= took;
            let from = to.checked_sub(distance)?;
            let stop = to + length;
            if distance >= PIECE {
                let mut from = from;
                while to < stop {
                    let piece: [u8; PIECE] = *data[from..].first_chunk()?;
                    *data[to..].first_chunk_mut()? = piece;
                    from += PIECE;
                    to += PIECE;
                }
            } else if distance == 1 {
                let byte = data[from];
                data[to..stop].fill(byte);
            } else {
                for at in to..stop {
                    data[at] = data[at - distance];
                }
            }
            to = stop;
        }
        (self.at, self.bits, self.count, self.block) = (at, bits, count, block);
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unpacks in stretches of `step` bytes, keeping only the last 32 KB.
    fn unpack(packed: &[u8], step: usize) -> Option<Vec<u8>> {
        let (mut inflate, mut all) = (Inflate::new(packed), Vec::new());
        let mut data = vec![0; (1 << 15) + step + LONGEST + ROOM];
        let mut to = 0;
        while !inflate.is_done() {
            let kept = to.min(1 << 15);
            data.copy_within(to - kept..to, 0);
            to = inflate.go_on(&mut data, kept, kept + step)?;
            all.extend_from_slice(&data[kept..to]);
        }
        Some(all)
    }

    fn samples() -> Vec<Vec<u8>> {
        let mut random = 1u32;
        let mut next = move || {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random
        };
        vec![
            Vec::new(),
            b"a".to_vec(),
            b"abcabcabcabcabcabcabcabcabcabcabcabcabc".to_vec(),
            vec![0; 100_000],
            (0..100_000).map(|_| next() as u8).collect(),
            (0..30_000).flat_map(|i| (i as f32 * 0.01).sin().to_le_bytes()).collect(),
            // Few common and many rare bytes give long codes.
            (0..200_000).map(|_| (next().leading_zeros() * 9 + next() % 3) as u8).collect(),
            (0..200_000).map(|i| if next() % 50 == 0 { next() as u8 } else { (i / 700) as u8 }).collect(),
        ]
    }

    #[test]
    fn unpacks_all_kinds_of_blocks_in_stretches() {
        for data in samples() {
            for level in [0, 1, 6, 9] {
                let packed = miniz_oxide::deflate::compress_to_vec(&data, level);
                for step in [1000, 1 << 20] {
                    assert!(unpack(&packed, step).as_ref() == Some(&data), "{} bytes, level {level}, {step}", data.len());
                }
            }
        }
        // Codes that are not in the data.
        assert_eq!(unpack(&[0x4b, 0x4c, 0x04, 0x00], 9).as_deref(), Some(&b"aa"[..]));
    }

    #[test]
    fn survives_damaged_data() {
        let data = &samples()[6][..3000];
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let check = |packed: &[u8]| {
            let known = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, 1 << 20).ok();
            let own = unpack(packed, 700).filter(|data| data.len() <= 1 << 20);
            assert!(known.is_none() || own == known);
        };
        for end in 0..packed.len() {
            assert!(unpack(&packed[..end], 700).is_none());
        }
        let mut damaged = packed.clone();
        for at in 0..packed.len() {
            for bit in 0..8 {
                damaged[at] ^= 1 << bit;
                check(&damaged);
                damaged[at] ^= 1 << bit;
            }
        }
    }
}
