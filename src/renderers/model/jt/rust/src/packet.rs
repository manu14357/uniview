//! The integer codecs of JT ("Int32 compressed data packet"). Version 8, 9 and
//! 10 of the format each have their own layout around the same few codecs.

use crate::bytes::{Fault, Reader, Result, CUT_SHORT};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Generation {
    V8,
    V9,
    V10,
}

/// A packet may hold packets; the format allows eight levels.
const MAX_DEPTH: u32 = 8;
const BAD_PACKET: Fault = "a compressed list is damaged";
const UNKNOWN_CODEC: Fault = "a list uses a compression that is not supported";

const NULL: u8 = 0;
const BIT_LENGTH: u8 = 1;
const ARITHMETIC: u8 = 3;
const CHOPPER: u8 = 4;
const MOVE_TO_FRONT: u8 = 5;

/// How many values a packet may claim: some codecs store a value in less than
/// a bit, so the size of the data is no limit by itself.
fn check_count(reader: &Reader, count: usize) -> Result<()> {
    if count > reader.left().saturating_mul(64).clamp(1 << 20, 1 << 26) { Err(BAD_PACKET) } else { Ok(()) }
}

pub fn read(reader: &mut Reader, generation: Generation) -> Result<Vec<i32>> {
    nested(reader, generation, false, 0)
}

/// The packet in the attributes of version 10: its rare values are a plain
/// list and not another packet.
pub fn read_in_attribute(reader: &mut Reader) -> Result<Vec<i32>> {
    nested(reader, Generation::V10, true, 0)
}

/// A packet of differences between neighbours. The first four are values.
pub fn read_lag1(reader: &mut Reader, generation: Generation) -> Result<Vec<i32>> {
    let mut values = read(reader, generation)?;
    let mut last = values.get(3).copied().unwrap_or(0);
    for value in values.iter_mut().skip(4) {
        last = last.wrapping_add(*value);
        *value = last;
    }
    Ok(values)
}

/// Differences to the value that continues the last step.
pub fn undo_stride1(values: &mut [i32]) {
    for i in 4..values.len() {
        let (a, b) = (values[i - 1], values[i - 2]);
        values[i] = values[i].wrapping_add(a.wrapping_add(a.wrapping_sub(b)));
    }
}

/// Differences to what a triangle strip that goes on would use next.
pub fn undo_strip_index(values: &mut [i32]) {
    for i in 4..values.len() {
        let (b, d) = (values[i - 2], values[i - 4]);
        let step = b.wrapping_sub(d);
        let step = if (-7..8).contains(&step) { step } else { 2 };
        values[i] = values[i].wrapping_add(b.wrapping_add(step));
    }
}

fn nested(reader: &mut Reader, generation: Generation, plain_rare: bool, depth: u32) -> Result<Vec<i32>> {
    if depth > MAX_DEPTH {
        return Err(BAD_PACKET);
    }
    if generation == Generation::V8 {
        return first_generation(reader, depth);
    }
    let count = reader.u32()? as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    check_count(reader, count)?;
    let values = match reader.u8()? {
        NULL => {
            let (text, _) = code_text(reader)?;
            Reader::new(text).word_array(count)?
        }
        BIT_LENGTH => {
            let (text, bits) = code_text(reader)?;
            bit_length(text, bits, count, generation)?
        }
        ARITHMETIC => {
            let (text, bits) = code_text(reader)?;
            let table = if generation == Generation::V9 { Table::second(reader)? } else { Table::third(reader)? };
            // Version 10 leaves the rare values out when the table has no escape.
            let rare = match generation == Generation::V9 || table.entries.iter().any(|e| e.rare) {
                true if plain_rare => reader.words()?,
                true => nested(reader, generation, plain_rare, depth + 1)?,
                false => Vec::new(),
            };
            // Without code text nothing was worth a symbol.
            if bits == 0 { rare } else { arithmetic(text, &table, count, rare)? }
        }
        CHOPPER => {
            let chopped = u32::from(reader.u8()?);
            if chopped == 0 {
                nested(reader, generation, plain_rare, depth + 1)?
            } else {
                let bias = reader.i32()?;
                let span = u32::from(reader.u8()?);
                let shift = span.checked_sub(chopped).filter(|s| *s < 32).ok_or(BAD_PACKET)?;
                let high = nested(reader, generation, plain_rare, depth + 1)?;
                let low = nested(reader, generation, plain_rare, depth + 1)?;
                if high.len() != low.len() {
                    return Err(BAD_PACKET);
                }
                high.into_iter().zip(low).map(|(h, l)| (l | h << shift).wrapping_add(bias)).collect()
            }
        }
        MOVE_TO_FRONT if generation == Generation::V10 => {
            let values = nested(reader, generation, plain_rare, depth + 1)?;
            let offsets = nested(reader, generation, plain_rare, depth + 1)?;
            move_to_front(&values, &offsets)?
        }
        _ => return Err(UNKNOWN_CODEC),
    };
    if values.len() == count { Ok(values) } else { Err(BAD_PACKET) }
}

/// Huffman codes (2) are left out: the code of a value depends on an order the
/// format does not define, and so numbers could be wrong without a sign of it.
fn first_generation(reader: &mut Reader, depth: u32) -> Result<Vec<i32>> {
    let codec = reader.u8()?;
    if codec == NULL {
        return reader.words();
    }
    if codec != BIT_LENGTH && codec != ARITHMETIC {
        return Err(UNKNOWN_CODEC);
    }
    let (mut table, mut rare) = (None, Vec::new());
    if codec == ARITHMETIC {
        table = Some(Table::first(reader)?);
        if reader.u32()? > 0 {
            rare = nested(reader, Generation::V8, false, depth + 1)?;
        }
    }
    let bits = reader.u32()? as usize;
    let count = reader.u32()? as usize;
    check_count(reader, count)?;
    let words = reader.count(4)?;
    let text = reader.take(words * 4)?;
    if bits > text.len() * 8 {
        return Err(CUT_SHORT);
    }
    let values = match table {
        None => prefixed_bit_length(text, bits, count)?,
        Some(_) if bits == 0 => rare,
        Some(table) => arithmetic(text, &table, count, rare)?,
    };
    if values.len() == count { Ok(values) } else { Err(BAD_PACKET) }
}

/// The packed bits of a packet and how many of them count.
fn code_text<'a>(reader: &mut Reader<'a>) -> Result<(&'a [u8], usize)> {
    let bits = reader.u32()? as usize;
    Ok((reader.take(bits.div_ceil(32) * 4)?, bits))
}

/// Takes bits from the top of little-endian 32-bit words. Reads zeros after
/// the end; `used` tells how far it went.
struct Bits<'a> {
    words: std::slice::ChunksExact<'a, u8>,
    buffer: u64,
    filled: u32,
    used: usize,
}

impl<'a> Bits<'a> {
    fn new(text: &'a [u8]) -> Self {
        Self { words: text.chunks_exact(4), buffer: 0, filled: 0, used: 0 }
    }

    /// Up to 32 bits.
    #[inline]
    fn get(&mut self, count: u32) -> u32 {
        if self.filled < count {
            let word = self.words.next().map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            self.buffer |= u64::from(word) << (32 - self.filled);
            self.filled += 32;
        }
        let value = (self.buffer >> 32 >> (32 - count)) as u32;
        self.buffer <<= count;
        self.filled -= count;
        self.used += count as usize;
        value
    }

    #[inline]
    fn signed(&mut self, count: u32) -> i32 {
        sign_extend(self.get(count), count)
    }

    /// A number in groups of four bits, each with a bit that says whether
    /// there are more.
    fn nibbles(&mut self) -> i32 {
        let (mut value, mut width) = (0, 0);
        while width < 32 {
            value |= self.get(4) << width;
            width += 4;
            if self.get(1) == 0 {
                break;
            }
        }
        sign_extend(value, width)
    }
}

#[inline]
fn sign_extend(value: u32, bits: u32) -> i32 {
    if bits == 0 { 0 } else { (value << (32 - bits)) as i32 >> (32 - bits) }
}

fn bit_length(text: &[u8], end: usize, count: usize, generation: Generation) -> Result<Vec<i32>> {
    let mut bits = Bits::new(text);
    let mut values = Vec::with_capacity(count);
    let old = generation == Generation::V9;
    if bits.get(1) == 0 {
        let (min, max) = if old {
            let (a, b) = (bits.get(6), bits.get(6));
            if a > 32 || b > 32 {
                return Err(BAD_PACKET);
            }
            (bits.signed(a), bits.signed(b))
        } else {
            (bits.nibbles(), bits.nibbles())
        };
        let width = 32 - (max.wrapping_sub(min) as u32).leading_zeros();
        if count.saturating_mul(width as usize) > end {
            return Err(BAD_PACKET);
        }
        values.extend((0..count).map(|_| min.wrapping_add(bits.get(width) as i32)));
        return Ok(values);
    }
    let (mean, step_bits, run_bits) = if old { (bits.signed(32), bits.get(3), bits.get(3)) } else { (bits.nibbles(), 4, 4) };
    if step_bits == 0 {
        return Err(BAD_PACKET);
    }
    let (low, high) = (-(1 << (step_bits - 1)), (1 << (step_bits - 1)) - 1);
    let mut width = 0;
    while values.len() < count {
        loop {
            let step = bits.signed(step_bits);
            width += step;
            if step != low && step != high {
                break;
            }
            if bits.used > end {
                return Err(BAD_PACKET);
            }
        }
        let run = bits.get(run_bits);
        if !(0..=32).contains(&width) || bits.used > end {
            return Err(BAD_PACKET);
        }
        values.extend((0..run).map(|_| bits.signed(width as u32).wrapping_add(mean)));
    }
    Ok(values)
}

/// Version 8: a prefix before each value says how its width differs.
fn prefixed_bit_length(text: &[u8], end: usize, count: usize) -> Result<Vec<i32>> {
    const STEP: i32 = 2;
    let mut bits = Bits::new(text);
    let mut values = Vec::with_capacity(count);
    let mut width = 0;
    while values.len() < count {
        if bits.used >= end {
            return Err(BAD_PACKET);
        }
        if bits.get(1) == 1 {
            let wider = bits.get(1);
            loop {
                width += if wider == 1 { STEP } else { -STEP };
                if bits.get(1) != wider {
                    break;
                }
                if bits.used > end {
                    return Err(BAD_PACKET);
                }
            }
        }
        if !(0..=32).contains(&width) {
            return Err(BAD_PACKET);
        }
        values.push(bits.signed(width as u32));
    }
    Ok(values)
}

struct Entry {
    /// Stands for a value too rare for an entry of its own.
    rare: bool,
    count: u32,
    value: i32,
}

/// How often each of the frequent values occurs.
struct Table {
    entries: Vec<Entry>,
}

/// Bits of a table: from the top of each byte.
struct TableBits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl TableBits<'_> {
    fn get(&mut self, count: u32) -> Result<u32> {
        let mut value = 0u64;
        let mut left = count;
        while left > 0 {
            let byte = *self.bytes.get(self.at / 8).ok_or(CUT_SHORT)?;
            let free = 8 - (self.at % 8) as u32;
            let part = left.min(free);
            value = value << part | u64::from(byte) >> (free - part) & ((1 << part) - 1);
            self.at += part as usize;
            left -= part;
        }
        Ok(value as u32)
    }
}

impl Table {
    fn first(reader: &mut Reader) -> Result<Self> {
        if reader.u8()? != 1 {
            return Err(BAD_PACKET);
        }
        let mut bits = TableBits { bytes: reader.rest(), at: 0 };
        let length = bits.get(32)?;
        let widths = [bits.get(6)?, bits.get(6)?, bits.get(6)?, bits.get(6)?];
        Self::entries(reader, bits, length, widths, 0)
    }

    fn second(reader: &mut Reader) -> Result<Self> {
        let mut bits = TableBits { bytes: reader.rest(), at: 0 };
        let length = bits.get(16)?;
        let widths = [bits.get(6)?, bits.get(6)?, bits.get(6)?, 0];
        Self::entries(reader, bits, length, widths, 0)
    }

    fn third(reader: &mut Reader) -> Result<Self> {
        let mut bits = TableBits { bytes: reader.rest(), at: 0 };
        let length = bits.get(16)?;
        let widths = [1, bits.get(6)?, bits.get(7)?, 0];
        Self::entries(reader, bits, length, widths, 1)
    }

    /// `widths` are the bits of the symbol, the count, the value and a field
    /// without use; `escape` is the symbol that stands for rare values.
    fn entries(reader: &mut Reader, mut bits: TableBits, length: u32, widths: [u32; 4], escape: u32) -> Result<Self> {
        let width: u32 = widths.iter().sum();
        if widths.iter().any(|w| *w > 32) || u64::from(length) * u64::from(width.max(1)) > 8 * bits.bytes.len() as u64 {
            return Err(BAD_PACKET);
        }
        let min = bits.get(32)? as i32;
        let mut entries = Vec::with_capacity(length as usize);
        for _ in 0..length {
            let [symbol, count, value, _] = widths.map(|width| bits.get(width));
            entries.push(Entry { rare: symbol? == escape, count: count?, value: min.wrapping_add(value? as i32) });
        }
        reader.take(bits.at.div_ceil(8))?;
        Ok(Self { entries })
    }
}

/// A table laid out for the arithmetic decoder.
struct Lookup {
    /// Where each entry starts as a part of the whole, in units of 2^-32 and
    /// rounded up. Multiplied by a 16-bit range it is as good as a division.
    starts: Vec<u64>,
    /// The entry of every count.
    entry_at: Vec<u16>,
}

impl Lookup {
    fn new(table: &Table) -> Result<Self> {
        let mut sums = Vec::with_capacity(table.entries.len() + 1);
        let mut entry_at = Vec::new();
        sums.push(0);
        for (index, entry) in table.entries.iter().enumerate() {
            let total = entry_at.len().saturating_add(entry.count as usize);
            if total > 0xffff {
                return Err(BAD_PACKET);
            }
            entry_at.resize(total, index as u16);
            sums.push(total as u64);
        }
        let total = entry_at.len() as u64;
        if total == 0 {
            return Err(BAD_PACKET);
        }
        Ok(Self { starts: sums.into_iter().map(|sum| (sum << 32).div_ceil(total)).collect(), entry_at })
    }
}

fn arithmetic(text: &[u8], table: &Table, count: usize, rare: Vec<i32>) -> Result<Vec<i32>> {
    let lookup = Lookup::new(table)?;
    let total = lookup.entry_at.len() as u32;
    let mut values = Vec::with_capacity(count);
    let mut rare = rare.into_iter();
    let mut bits = Bits::new(text);
    let (mut low, mut high, mut code) = (0u32, 0xffff_u32, bits.get(16));
    let usual = table.entries.iter().enumerate().max_by_key(|(_, entry)| entry.count).map_or(0, |(index, _)| index);
    for _ in 0..count {
        let range = high - low + 1;
        let place = |index: usize| (u64::from(range) * lookup.starts[index] >> 32) as u32;
        // The code lies in the range unless the data is damaged.
        let offset = code.wrapping_sub(low);
        let (mut index, mut start, mut end) = (usual, place(usual), place(usual + 1));
        // Many lists are nearly all one value, and to see that is faster than
        // the division.
        if offset < start || offset >= end {
            let count = offset.wrapping_add(1).wrapping_mul(total).wrapping_sub(1) / range;
            index = usize::from(*lookup.entry_at.get(count as usize).ok_or(BAD_PACKET)?);
            (start, end) = (place(index), place(index + 1));
        }
        let next = low + end;
        low += start;
        if next <= low {
            return Err(BAD_PACKET);
        }
        high = next - 1;

        // Drop the leading bits that low and high share.
        let same = (((low ^ high) << 16) | 0x8000).leading_zeros();
        low = low << same & 0xffff;
        high = high << same & 0xffff | ((1 << same) - 1);
        // With low 01.. and high 10.. drop the bits after the first.
        let close = ((low & !high) << 17).leading_ones();
        code = (code << (same + close) | bits.get(same + close)) & 0xffff;
        if close > 0 {
            low = low << close & 0x7fff;
            high = high << close & 0xffff | 0x8000 | ((1 << close) - 1);
            code ^= 0x8000;
        }

        let entry = &table.entries[index];
        values.push(if entry.rare { rare.next().ok_or(BAD_PACKET)? } else { entry.value });
    }
    Ok(values)
}

/// New values come from `values`; one of the last 16 is named by its place and
/// moves to the front.
fn move_to_front(values: &[i32], offsets: &[i32]) -> Result<Vec<i32>> {
    const WINDOW: usize = 16;
    let mut window = [0; WINDOW];
    let mut filled = 0;
    let mut fresh = values.iter();
    let mut result = Vec::with_capacity(offsets.len());
    for offset in offsets {
        let place = if *offset < 0 {
            window[WINDOW - 1] = *fresh.next().ok_or(BAD_PACKET)?;
            filled = (filled + 1).min(WINDOW);
            WINDOW - 1
        } else if (*offset as usize) < filled {
            *offset as usize
        } else {
            return Err(BAD_PACKET);
        };
        let value = window[place];
        window.copy_within(..place, 1);
        window[0] = value;
        result.push(value);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bits from the top of each number, as words or as bytes.
    #[derive(Default)]
    struct Writer(Vec<bool>);

    impl Writer {
        fn put(&mut self, value: i64, bits: u32) -> &mut Self {
            self.0.extend((0..bits).rev().map(|i| value >> i & 1 == 1));
            self
        }

        fn bytes(&self) -> Vec<u8> {
            self.0.chunks(8).map(|c| c.iter().enumerate().fold(0, |byte, (i, bit)| byte | u8::from(*bit) << (7 - i))).collect()
        }

        /// The number of bits and the words.
        fn code_text(&self) -> Vec<u8> {
            let mut bytes = self.bytes();
            bytes.resize(bytes.len().next_multiple_of(4), 0);
            bytes.chunks_exact_mut(4).for_each(<[u8]>::reverse);
            [(self.0.len() as u32).to_le_bytes().to_vec(), bytes].concat()
        }
    }

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn packet(count: usize, codec: u8, rest: &[&[u8]]) -> Vec<u8> {
        [&(count as u32).to_le_bytes()[..], &[codec], &rest.concat()].concat()
    }

    fn plain(values: &[i32]) -> Vec<u8> {
        packet(values.len(), NULL, &[&(32 * values.len() as u32).to_le_bytes(), &words(values)])
    }

    #[track_caller]
    fn check(data: &[u8], generation: Generation, expected: &[i32]) {
        let mut reader = Reader::new(data);
        assert_eq!(read(&mut reader, generation).unwrap(), expected);
        assert_eq!(reader.left(), 0, "bytes are left over");
        // Cut short anywhere it is an error, or ends before the cut.
        for end in 0..data.len() {
            assert!(read(&mut Reader::new(&data[..end]), generation).is_err());
        }
    }

    /// The encoder for [`arithmetic`]: each symbol is an index into `counts`.
    fn encode(symbols: &[usize], counts: &[u32]) -> Writer {
        let total: u32 = counts.iter().sum();
        let (mut low, mut high, mut pending) = (0u32, 0xffff_u32, 0);
        let mut bits = Writer::default();
        let put = |bits: &mut Writer, bit: bool, pending: &mut u32| {
            bits.0.push(bit);
            bits.0.extend((0..std::mem::take(pending)).map(|_| !bit));
        };
        for symbol in symbols {
            let start: u32 = counts[..*symbol].iter().sum();
            let range = high - low + 1;
            high = low + range * (start + counts[*symbol]) / total - 1;
            low += range * start / total;
            loop {
                if (low ^ high) & 0x8000 == 0 {
                    put(&mut bits, high & 0x8000 != 0, &mut pending);
                } else if low & 0x4000 != 0 && high & 0x4000 == 0 {
                    pending += 1;
                    low &= 0x3fff;
                    high |= 0x4000;
                } else {
                    break;
                }
                low = low << 1 & 0xffff;
                high = high << 1 & 0xffff | 1;
            }
        }
        pending += 1;
        put(&mut bits, low & 0x4000 != 0, &mut pending);
        bits.put(0, 16);
        bits
    }

    /// Numbers that look random but are the same every time.
    fn numbers() -> impl Iterator<Item = u32> {
        std::iter::successors(Some(1u32), |x| Some(x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223))).map(|x| x >> 8)
    }

    #[test]
    fn reads_plain_lists() {
        check(&plain(&[3, -1, i32::MAX]), Generation::V9, &[3, -1, i32::MAX]);
        check(&0u32.to_le_bytes(), Generation::V10, &[]);
        check(&[&[NULL][..], &words(&[2, 7, -7])].concat(), Generation::V8, &[7, -7]);
    }

    #[test]
    fn reads_values_of_one_width() {
        let mut old = Writer::default();
        old.put(0, 1).put(3, 6).put(4, 6).put(-3, 3).put(5, 4);
        let mut new = Writer::default();
        // -3 in one group of four bits, and 5 in one.
        new.put(0, 1).put(0b1101, 4).put(0, 1).put(5, 4).put(0, 1);
        for (bits, generation) in [(&mut old, Generation::V9), (&mut new, Generation::V10)] {
            for value in [-3, 5, 0, 1] {
                bits.put(value + 3, 4);
            }
            check(&packet(4, BIT_LENGTH, &[&bits.code_text()]), generation, &[-3, 5, 0, 1]);
        }
        // A long number takes several groups, the lowest first.
        let mut same = Writer::default();
        for _ in 0..2 {
            same.put(0b0100, 4).put(1, 1).put(0b0011, 4).put(0, 1);
        }
        same.0.insert(0, false);
        check(&packet(3, BIT_LENGTH, &[&same.code_text()]), Generation::V10, &[0x34; 3]);
    }

    #[test]
    fn reads_values_in_runs_of_one_width() {
        let mut old = Writer::default();
        old.put(1, 1).put(100, 32).put(3, 3).put(3, 3);
        // Steps of 3 and -4 do not end a change of the width.
        old.put(3, 3).put(1, 3).put(2, 3).put(-8, 4).put(7, 4);
        old.put(-4, 3).put(1, 3).put(1, 3).put(-1, 1);
        check(&packet(3, BIT_LENGTH, &[&old.code_text()]), Generation::V9, &[92, 107, 99]);
        let mut new = Writer::default();
        new.put(1, 1).put(2, 4).put(0, 1).put(5, 4).put(2, 4).put(15, 5).put(-16, 5);
        check(&packet(2, BIT_LENGTH, &[&new.code_text()]), Generation::V10, &[17, -14]);
    }

    #[test]
    fn reads_widths_in_prefixes() {
        let mut bits = Writer::default();
        // As before, 4 bits wider, 2 bits narrower.
        bits.put(0, 1).put(0b1110, 4).put(-8, 4).put(0, 1).put(7, 4).put(0b101, 3).put(1, 2);
        let text = bits.code_text();
        let data = [&[BIT_LENGTH][..], &text[..4], &words(&[4, 1]), &text[4..]].concat();
        check(&data, Generation::V8, &[0, -8, 7, 1]);
    }

    #[test]
    fn reads_arithmetic_codes() {
        let values = [10, -4, 300, 11, 12];
        for counts in [vec![5, 1, 2], vec![1], vec![40_000, 1, 9_000, 300], vec![1, 30_000, 1, 30_000, 1]] {
            let total: u32 = counts.iter().sum();
            let symbols: Vec<usize> = numbers().take(5000).map(|x| counts.iter().scan(x % total, |left, c| if *left < *c { None } else { *left -= c; Some(()) }).count()).collect();
            let text = encode(&symbols, &counts).code_text();
            let expected: Vec<i32> = symbols.iter().map(|s| values[*s]).collect();

            let mut table = Writer::default();
            table.put(counts.len() as i64, 16).put(16, 6).put(9, 7).put(-4, 32);
            for (count, value) in counts.iter().zip(values) {
                table.put(0, 1).put(i64::from(*count), 16).put(i64::from(value) + 4, 9);
            }
            let data = packet(symbols.len(), ARITHMETIC, &[&text, &table.bytes()]);
            let mut reader = Reader::new(&data);
            assert_eq!(read(&mut reader, Generation::V10).unwrap(), expected);
            assert_eq!(reader.left(), 0);
        }
    }

    #[test]
    fn reads_rare_values_of_arithmetic_codes() {
        let (symbols, counts) = ([0, 1, 1, 0, 1, 1], [2, 4]);
        let expected = [-900, 6, 6, 800, 6, 6];
        let text = encode(&symbols, &counts).code_text();
        // The symbol of a rare value is 0, but 1 in version 10.
        let table = |length_bits: u32, widths: &[(i64, u32)], escape: i64| {
            let mut table = Writer::default();
            table.put(2, length_bits);
            for (width, bits) in widths {
                table.put(*width, *bits);
            }
            table.put(6, 32).put(escape, 1).put(2, 3).put(0, 1).put(1 - escape, 1).put(4, 3).put(0, 1);
            table.bytes()
        };
        let rare = plain(&[-900, 800]);
        let third = table(16, &[(3, 6), (1, 7)], 1);
        check(&packet(6, ARITHMETIC, &[&text, &table(16, &[(1, 6), (3, 6), (1, 6)], 0), &rare]), Generation::V9, &expected);
        check(&packet(6, ARITHMETIC, &[&text, &third, &rare]), Generation::V10, &expected);

        let first = table(32, &[(1, 6), (3, 6), (1, 6), (0, 6)], 0);
        let rare = [&[NULL][..], &words(&[2, -900, 800])].concat();
        let (bits, code) = text.split_at(4);
        let data = [&[ARITHMETIC, 1], &first[..], &words(&[2]), &rare, bits, &words(&[6, code.len() as i32 / 4]), code].concat();
        check(&data, Generation::V8, &expected);

        let data = packet(6, ARITHMETIC, &[&text, &third, &words(&[2, -900, 800])]);
        assert_eq!(read_in_attribute(&mut Reader::new(&data)).unwrap(), expected);
    }

    #[test]
    fn joins_chopped_values() {
        // 12 bits, of which the upper 4 are apart, and a bias.
        let data = packet(2, CHOPPER, &[&[4], &words(&[-100]), &[12], &plain(&[0xa, 0]), &plain(&[0xbc, 7])]);
        check(&data, Generation::V9, &[0xabc - 100, 7 - 100]);
        check(&packet(1, CHOPPER, &[&[0], &plain(&[5])]), Generation::V10, &[5]);
        let uneven = packet(2, CHOPPER, &[&[4], &words(&[0]), &[12], &plain(&[1, 2]), &plain(&[3])]);
        assert!(read(&mut Reader::new(&uneven), Generation::V9).is_err());
    }

    #[test]
    fn finds_values_used_before() {
        let data = packet(6, MOVE_TO_FRONT, &[&plain(&[7, 8, 9]), &plain(&[-1, -1, 1, 0, -1, 2])]);
        check(&data, Generation::V10, &[7, 8, 7, 7, 9, 8]);
        assert!(move_to_front(&[7], &[-1, 1]).is_err());
        assert!(move_to_front(&[7], &[-1, -1]).is_err());
        // The oldest of 16 makes room for a new one.
        let fresh: Vec<i32> = (0..17).collect();
        let offsets = [vec![-1; 17], vec![15, 15]].concat();
        assert_eq!(move_to_front(&fresh, &offsets).unwrap()[17..], [1, 2]);
    }

    #[test]
    fn undoes_predictions() {
        let data = plain(&[5, 6, 7, 8, 1, 1, -3]);
        assert_eq!(read_lag1(&mut Reader::new(&data), Generation::V9).unwrap(), [5, 6, 7, 8, 9, 10, 7]);
        let mut steps = [0, 3, 6, 9, 0, 1];
        undo_stride1(&mut steps);
        assert_eq!(steps, [0, 3, 6, 9, 12, 16]);
        let mut strip = [0, 1, 2, 3, 0, 5, 0];
        undo_strip_index(&mut strip);
        assert_eq!(strip, [0, 1, 2, 3, 4, 10, 6]);
    }

    #[test]
    fn refuses_damaged_packets() {
        let refused = |data: &[u8]| read(&mut Reader::new(data), Generation::V10).is_err();
        assert!(refused(&packet(u32::MAX as usize, BIT_LENGTH, &[&[0; 16]])));
        assert!(refused(&packet(u32::MAX as usize, NULL, &[&[0xff; 16]])));
        assert!(refused(&packet(1, 9, &[&[0; 16]])));
        assert!(read(&mut Reader::new(&[2; 64]), Generation::V8).is_err());
        // A table without entries, and one that claims more than there is.
        assert!(refused(&packet(1, ARITHMETIC, &[&words(&[32, 0]), &[0; 16]])));
        assert!(refused(&packet(1, ARITHMETIC, &[&words(&[32, 0]), &[0xff; 16]])));
        // Packets in packets without an end.
        let nest: Vec<u8> = (0..5000).flat_map(|_| [1, 0, 0, 0, CHOPPER, 0]).collect();
        assert!(refused(&nest));
    }
}
