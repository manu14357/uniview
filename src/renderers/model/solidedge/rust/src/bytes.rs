//! Bounds-checked numbers, text and placements at a place in the file.

use uniview_model::Placement;

/// Solid Edge stores metres.
const MILLIMETRES: f64 = 1000.0;
/// How far a rotation may be off.
const TOLERANCE: f64 = 1e-4;

pub fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..)?.first_chunk().map(|b| u16::from_le_bytes(*b))
}

pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..)?.first_chunk().map(|b| u32::from_le_bytes(*b))
}

pub fn f64_at(data: &[u8], at: usize) -> Option<f64> {
    data.get(at..)?.first_chunk().map(|b| f64::from_le_bytes(*b))
}

/// Where `what` is in `data`, at `from` or after it.
pub fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let first = *what.first()?;
    let mut at = from;
    loop {
        at += data.get(at..)?.iter().position(|b| *b == first)?;
        if data[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
}

/// The name of a file with zeros at its end: two bytes a character, or one in
/// old files. The dot in the name tells them apart: in two bytes one is zero.
pub fn text(data: &[u8]) -> String {
    let end = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    if data[end..].iter().any(|b| *b != 0) {
        utf16(data)
    } else {
        data[..end].iter().map(|b| char::from(*b)).collect()
    }
}

/// Text of two bytes a character, up to its end or a zero.
pub fn utf16(data: &[u8]) -> String {
    let units = data.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|unit| *unit != 0);
    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// A placement of 16 numbers.
pub fn matrix_at(data: &[u8], at: usize) -> Option<Placement> {
    let row = |i: usize| numbers_at(data, at + 32 * i);
    placement([row(0)?, row(1)?, row(2)?], row(3)?)
}

/// A placement of 9 numbers for the rotation and 3 for the shift.
pub fn placement_at(data: &[u8], at: usize) -> Option<Placement> {
    let row = |i: usize| numbers_at(data, at + 24 * i);
    placement([row(0)?, row(1)?, row(2)?], row(3)?)
}

fn numbers_at(data: &[u8], at: usize) -> Option<[f64; 3]> {
    Some([f64_at(data, at)?, f64_at(data, at + 8)?, f64_at(data, at + 16)?])
}

/// `axes` are the directions of the part's axes in the assembly.
fn placement(axes: [[f64; 3]; 3], shift: [f64; 3]) -> Option<Placement> {
    let is_turn = (0..3).all(|i| {
        (0..3).all(|k| {
            let product: f64 = (0..3).map(|c| axes[i][c] * axes[k][c]).sum();
            (product - f64::from(u8::from(i == k))).abs() < TOLERANCE
        })
    });
    let rows = [0, 1, 2].map(|c| [axes[0][c], axes[1][c], axes[2][c], shift[c] * MILLIMETRES]);
    (is_turn && rows.iter().all(|row| row[3].is_finite())).then_some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_bytes() {
        assert_eq!([0, 2, 3, 99].map(|from| find(b"abab", b"ab", from)), [Some(0), Some(2), None, None]);
    }

    #[test]
    fn text_is_found_in_both_widths() {
        assert_eq!(text(b"gear 2.par:2\0"), "gear 2.par:2");
        assert_eq!(text(b"\x7d\x6c.\0p\0\0\0"), "汽.p");
        assert_eq!(text(b"gear\0\0"), "gear");
        assert_eq!(text(&[]), "");
    }

    #[test]
    fn a_placement_has_to_be_a_turn_and_a_shift() {
        let bytes = |n: &[f64]| n.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        // A quarter turn about Z: the part's X points to Y.
        let turn = [0., 1., 0., -1., 0., 0., 0., 0., 1., 0.001, 0.002, 0.003];
        let placement = placement_at(&bytes(&turn), 0).unwrap();
        assert_eq!(placement, [[0., -1., 0., 1.], [1., 0., 0., 2.], [0., 0., 1., 3.]]);
        let mut stretched = turn;
        stretched[1] = 1.5;
        assert_eq!(placement_at(&bytes(&stretched), 0), None);
        let mut endless = turn;
        endless[9] = f64::INFINITY;
        assert_eq!(placement_at(&bytes(&endless), 0), None);
        assert_eq!(placement_at(&bytes(&turn[..11]), 0), None);
    }
}
