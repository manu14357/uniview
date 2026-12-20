//! Fax compression (ITU-T T.4 and T.6), the usual one of scanned drawings. A
//! row is a list of the places where the colour changes; it starts white.

use std::sync::OnceLock;

use crate::fax_codes::{BLACK, LONG, WHITE};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Method {
    /// Rows on their own, each starting on a byte, or on a pair of bytes.
    Plain { word_aligned: bool },
    /// Group 3: with a mark before each row. `mixed` rows may refer to the one above.
    Group3 { mixed: bool },
    /// Group 4: every row refers to the one above.
    Group4,
}

const LONGEST_CODE: u32 = 13;

/// What a code means, by as many bits as the longest has: its length and its run. Length 0: no code.
type Runs = Vec<(u8, u16)>;

fn runs(black: bool) -> &'static Runs {
    static TABLES: [OnceLock<Runs>; 2] = [const { OnceLock::new() }; 2];
    TABLES[black as usize].get_or_init(|| {
        let mut table = vec![(0, 0); 1 << LONGEST_CODE];
        let own = if black { &BLACK } else { &WHITE };
        let of = |i: usize| if i < 64 { i } else { (i - 63) * 64 };
        let long = LONG.iter().enumerate().map(|(i, code)| (code, 1792 + i * 64));
        for (&(length, code), run) in own.iter().enumerate().map(|(i, code)| (code, of(i))).chain(long) {
            let spare = LONGEST_CODE - length as u32;
            let first = (code as usize) << spare;
            table[first..first + (1 << spare)].fill((length, run as u16));
        }
        table
    })
}

struct Bits<'a> {
    data: &'a [u8],
    /// The next bit.
    at: usize,
}

impl Bits<'_> {
    /// The next `count` bits, at most 16; zeros follow the end.
    fn peek(&self, count: u32) -> u32 {
        let byte = self.at / 8;
        let window = match self.data.get(byte..byte + 4) {
            Some(bytes) => u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            None => (0..4).fold(0, |window, i| window << 8 | self.data.get(byte + i).copied().unwrap_or(0) as u32),
        };
        window << (self.at % 8) >> (32 - count)
    }

    fn at_end(&self) -> bool {
        self.at >= self.data.len() * 8
    }

    /// Go past the mark between rows, at least eleven zeros and a one, if it is next.
    fn mark(&mut self) -> bool {
        if self.peek(11) != 0 {
            return false;
        }
        let mut at = self.at + 11;
        while self.data.get(at / 8).is_some_and(|byte| byte >> (7 - at % 8) & 1 == 0) {
            at += 1;
        }
        if at >= self.data.len() * 8 {
            return false;
        }
        self.at = at + 1;
        true
    }

    /// Look for the next mark after an error.
    fn find_mark(&mut self) -> bool {
        while !self.at_end() {
            if self.mark() {
                return true;
            }
            self.at += 1;
        }
        false
    }

    /// The length of a run; `None` where no code is.
    fn run(&mut self, black: bool) -> Option<usize> {
        let mut total = 0;
        let runs = runs(black);
        loop {
            let (length, run) = runs[self.peek(LONGEST_CODE) as usize];
            if length == 0 || self.at_end() {
                return None;
            }
            self.at += length as usize;
            total += run as usize;
            if run < 64 {
                return Some(total);
            }
        }
    }
}

/// The places in a row where the colour changes, the first one to black. Runs
/// without length give two changes at one place; encoders count them when they
/// describe the next row, so they have to stay.
#[derive(Default)]
struct Row(Vec<u32>);

impl Row {
    fn change(&mut self, x: usize) {
        self.0.push(x as u32);
    }

    fn is_black(&self) -> bool {
        self.0.len() % 2 == 1
    }

    /// Write the row as bits, black as 1.
    fn write(&self, width: usize, out: &mut Vec<u8>) {
        let start = out.len();
        out.resize(start + width.div_ceil(8), 0);
        for pair in self.0.chunks(2) {
            let (from, to) = (pair[0] as usize, pair.get(1).map_or(width, |&to| to as usize));
            let row = &mut out[start..];
            let (first, last) = (from / 8, to / 8);
            let (head, tail) = (0xffu8 >> (from % 8), !(0xffu8 >> (to % 8)));
            if from >= to {
                continue;
            }
            if first == last {
                row[first] |= head & tail;
            } else {
                row[first] |= head;
                row[first + 1..last].fill(0xff);
                if tail != 0 {
                    row[last] |= tail;
                }
            }
        }
    }
}

/// A row on its own. `Err` when something in it is no code.
fn read_row(bits: &mut Bits, width: usize, row: &mut Row) -> Result<(), ()> {
    let (mut x, mut black) = (0, false);
    while x < width {
        let run = bits.run(black).ok_or(())?;
        x = (x + run).min(width);
        if x < width {
            row.change(x);
        }
        black = !black;
    }
    Ok(())
}

/// A row described by its differences to the one above.
fn read_row_against(bits: &mut Bits, width: usize, above: &Row, row: &mut Row) -> Result<(), ()> {
    // -1 stands for the white pixel in front of the row.
    let mut x: isize = -1;
    let mut black = false;
    let mut near = 0usize;
    let change_at = |i: usize| above.0.get(i).map_or(width, |&x| x as usize);
    while x < width as isize {
        // The next change of the row above to the other colour than the current one.
        near = near.saturating_sub(2) & !1 | usize::from(black);
        while near < above.0.len() && change_at(near) as isize <= x {
            near += 2;
        }
        let next = change_at(near);
        let offset = match bits.peek(7) {
            0b1000000.. => (1, 0),
            0b0110000..=0b0111111 => (3, 1),
            0b0100000..=0b0101111 => (3, -1),
            0b0010000..=0b0011111 => {
                bits.at += 3;
                let start = x.max(0) as usize;
                let first = (start + bits.run(black).ok_or(())?).min(width);
                let second = (first + bits.run(!black).ok_or(())?).min(width);
                for change in [first, second] {
                    if change < width {
                        row.change(change);
                    }
                }
                x = second as isize;
                if second >= width {
                    break;
                }
                continue;
            }
            0b0001000..=0b0001111 => {
                bits.at += 4;
                x = change_at(near + 1) as isize;
                continue;
            }
            0b0000110 | 0b0000111 => (6, 2),
            0b0000100 | 0b0000101 => (6, -2),
            0b0000011 => (7, 3),
            0b0000010 => (7, -3),
            _ => return Err(()),
        };
        if bits.at_end() {
            return Err(());
        }
        bits.at += offset.0;
        let change = next as isize + offset.1;
        if change < x.max(0) || change > width as isize {
            return Err(());
        }
        if (change as usize) < width {
            row.change(change as usize);
        }
        black = !black;
        x = change;
    }
    Ok(())
}

/// Unpack up to `rows` rows of bits, black as 1. A row that is damaged ends
/// early; the ones after it are found again where the method marks them.
pub fn decode(data: &[u8], method: Method, width: usize, rows: usize) -> Vec<u8> {
    let mut bits = Bits { data, at: 0 };
    let mut out = Vec::new();
    let (mut above, mut row) = (Row::default(), Row::default());
    for _ in 0..rows {
        row.0.clear();
        let mut alone = true;
        match method {
            Method::Group4 => alone = false,
            Method::Group3 { mixed } => {
                let mut marks = 0;
                while bits.mark() {
                    marks += 1;
                    if mixed {
                        alone = bits.peek(1) == 1;
                        bits.at += 1;
                    }
                }
                if marks > 2 {
                    break; // the end of the page is marked by six
                }
            }
            Method::Plain { word_aligned } => {
                let step = if word_aligned { 16 } else { 8 };
                bits.at = bits.at.next_multiple_of(step);
            }
        }
        if bits.at_end() {
            break;
        }
        let result =
            if alone { read_row(&mut bits, width, &mut row) } else { read_row_against(&mut bits, width, &above, &mut row) };
        if result.is_err() {
            let found = matches!(method, Method::Group3 { .. }) && {
                // Keep the mark for the next row.
                let found = bits.find_mark();
                bits.at = bits.at.saturating_sub(12);
                found
            };
            if !found {
                break;
            }
            if row.is_black() {
                row.0.pop();
            }
        }
        row.write(width, &mut out);
        std::mem::swap(&mut above, &mut row);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bits written as text, with spaces where they help.
    fn pack(bits: &str) -> Vec<u8> {
        let bits: Vec<u8> = bits.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
        bits.chunks(8).map(|chunk| chunk.iter().enumerate().fold(0, |byte, (i, bit)| byte | bit << (7 - i))).collect()
    }

    const EOL: &str = "000000000001";

    #[test]
    fn codes_are_unambiguous() {
        for black in [false, true] {
            let own = if black { &BLACK } else { &WHITE };
            let known = runs(black).iter().filter(|code| code.0 > 0).count();
            let room: usize = own.iter().chain(&LONG).map(|&(length, _)| 1 << (LONGEST_CODE - length as u32)).sum();
            assert_eq!(known, room, "no two codes may share a beginning");
            let mut seen: Vec<u16> = runs(black).iter().filter(|code| code.0 > 0).map(|code| code.1).collect();
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), own.len() + LONG.len());
        }
    }

    #[test]
    fn rows_on_their_own() {
        // 4 white, 3 black, 9 white; then 0 white, 16 black.
        let data = pack("1011 10 10100 00000  00110101 0000010111 000000");
        assert_eq!(decode(&data, Method::Plain { word_aligned: false }, 16, 5), [0x0e, 0, 0xff, 0xff]);
    }

    #[test]
    fn long_runs() {
        let data = pack("000000011111 11011 00110101 010"); // 2560 + 64 + 0 white, 1 black
        let row = decode(&data, Method::Plain { word_aligned: false }, 2625, 1);
        assert_eq!((row.len(), row[328], row.iter().filter(|&&b| b != 0).count()), (329, 0x80, 1));
    }

    #[test]
    fn group_3_finds_the_rows_after_a_damaged_one() {
        let good = "1011 10 10100";
        let data = pack(&format!("{EOL}{good}{EOL}1011 000000000 11 {EOL}{good}{}", EOL.repeat(6)));
        assert_eq!(decode(&data, Method::Group3 { mixed: false }, 16, 9), [0x0e, 0, 0, 0, 0x0e, 0]);
        let without_marks = pack(&good.repeat(2));
        assert_eq!(decode(&without_marks, Method::Group3 { mixed: false }, 16, 2), [0x0e, 0, 0x0e, 0]);
    }

    #[test]
    fn group_4_refers_to_the_row_above() {
        // 4 white, 3 black, rest white; the same one to the right; all white; end.
        let data = pack(&format!("001 1011 10 1  011 011 1  0001 1 {EOL}{EOL}"));
        assert_eq!(decode(&data, Method::Group4, 16, 9), [0x0e, 0, 0x07, 0, 0, 0]);
    }

    #[test]
    fn a_run_without_length_still_counts_for_the_next_row() {
        // 4 white, 0 black, 4 white, 2 black; then past the empty run, and the rest the same.
        let data = pack("001 1011 0000110111 001 1011 11 1  0001 1 1 1");
        assert_eq!(decode(&data, Method::Group4, 12, 2), [0x00, 0xc0, 0x00, 0xc0]);
    }

    #[test]
    fn rows_may_start_black_and_end_black() {
        // Black from the first pixel (V0 of nothing is not possible: 0 white, 3 black).
        let data = pack("001 00110101 10 1  1 1 1");
        assert_eq!(decode(&data, Method::Group4, 8, 2), [0xe0, 0xe0]);
    }
}
