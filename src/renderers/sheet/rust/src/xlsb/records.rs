//! The records that every part of `.xlsb` is made of: a number, a length and
//! the data. Both numbers take as many bytes as they need.

use crate::bytes::{utf16, Bytes};
use crate::grid::Range;

/// No record of a spreadsheet is nearly as long.
const LONGEST: usize = 64 << 20;

/// The next record of `b`. `None` at the end and where the data is cut.
pub fn next<'a>(b: &mut Bytes<'a>) -> Option<(u16, Bytes<'a>)> {
    let mut id = u16::from(b.u8()?);
    if id & 0x80 != 0 {
        id = id & 0x7F | u16::from(b.u8()? & 0x7F) << 7;
    }
    let mut length = 0;
    for i in 0..4 {
        let byte = b.u8()?;
        length |= usize::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            break;
        }
    }
    if length > LONGEST {
        return None;
    }
    Some((id, Bytes(b.take(length)?)))
}

/// All records of a part.
pub fn records(data: &[u8]) -> impl Iterator<Item = (u16, Bytes<'_>)> {
    let mut rest = Bytes(data);
    std::iter::from_fn(move || next(&mut rest))
}

/// A text; a missing one is empty.
pub fn text(b: &mut Bytes) -> Option<String> {
    match b.u32()? {
        u32::MAX => Some(String::new()),
        count => b.take((count as usize).checked_mul(2)?).map(utf16),
    }
}

pub fn range(b: &mut Bytes) -> Option<Range> {
    let (r0, r1, c0, c1) = (b.u32()?, b.u32()?, b.u32()?, b.u32()?);
    Range { r0, c0, r1, c1 }.checked()
}

/// The tokens of a formula, without the data that some of them have behind.
pub fn formula<'a>(b: &mut Bytes<'a>) -> Option<&'a [u8]> {
    let length = b.u32()? as usize;
    let tokens = b.take(length)?;
    let length = b.u32()? as usize;
    b.take(length)?;
    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_the_bytes_they_need() {
        let mut data = vec![0x05, 1, 9, 0x9C, 0x01, 0x80, 0x01];
        data.extend([7; 128]);
        data.extend([0x05, 3, 0]);
        let found: Vec<(u16, usize)> = records(&data).map(|(id, b)| (id, b.0.len())).collect();
        assert_eq!(found, [(5, 1), (0x9C, 128)], "the last record is cut");
        assert_eq!(records(&[0x05, 0xFF, 0xFF, 0xFF, 0x7F]).count(), 0);
    }

    #[test]
    fn texts() {
        assert_eq!(text(&mut Bytes(&[2, 0, 0, 0, b'a', 0, 0xAC, 0x20])).as_deref(), Some("a€"));
        assert_eq!(text(&mut Bytes(&[0xFF; 4])).as_deref(), Some(""));
        assert_eq!(text(&mut Bytes(&[9, 0, 0, 0, b'a', 0])), None);
    }
}
