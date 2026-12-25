//! The line types of Inventor.

/// Continuous. The numbers of the others follow it in the order of ISO 128-20.
pub const CONTINUOUS: u32 = 28100;

/// Stands for the width of a line whose dashes do not depend on it, in centimetres.
pub const UNSCALED: f64 = 0.038;

/// Dashes, and gaps below zero, in widths of the line.
const DASH: f64 = 12.0;
const LONG: f64 = 24.0;
const SHORT: f64 = 6.0;
const DOT: f64 = 0.5;
const GAP: f64 = -3.0;
const SPACE: f64 = -18.0;

/// The dashes of a line type; none for a continuous line and for those that
/// the file has to describe.
pub fn dashes(kind: u32) -> &'static [f64] {
    match kind.wrapping_sub(CONTINUOUS) {
        1 => &[DASH, GAP],
        2 => &[DASH, SPACE],
        3 => &[LONG, GAP, DOT, GAP],
        4 => &[LONG, GAP, DOT, GAP, DOT, GAP],
        5 => &[LONG, GAP, DOT, GAP, DOT, GAP, DOT, GAP],
        6 => &[DOT, GAP],
        7 => &[LONG, GAP, SHORT, GAP],
        8 => &[LONG, GAP, SHORT, GAP, SHORT, GAP],
        9 => &[DASH, GAP, DOT, GAP],
        10 => &[DASH, GAP, DASH, GAP, DOT, GAP],
        11 => &[DASH, GAP, DOT, GAP, DOT, GAP],
        12 => &[DASH, GAP, DASH, GAP, DOT, GAP, DOT, GAP],
        13 => &[DASH, GAP, DOT, GAP, DOT, GAP, DOT, GAP],
        14 => &[DASH, GAP, DASH, GAP, DOT, GAP, DOT, GAP, DOT, GAP],
        _ => &[],
    }
}

/// Where the dashes start on a line of this length, and how much they are
/// stretched: Inventor lets a line begin and end with half of the first dash.
/// `None` for a line that is too short for a gap.
pub fn fit(dashes: &[f64], length: f64) -> Option<(f64, f64)> {
    let period: f64 = dashes.iter().map(|dash| dash.abs()).sum();
    let count = (length / period).round();
    (count >= 1.0).then(|| (dashes[0].abs() / 2.0, length / (count * period)))
}
