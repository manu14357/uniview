//! The unit of length of a file.

use crate::container::{find, Container};
use crate::values::Values;

const INCH: f64 = 25.4;

/// Millimetres per unit, or `None` if the file does not tell.
pub fn read(file: &Container) -> Option<f64> {
    const UNITS: &[u8] = b"\xe0\0unit_arr\0";
    let data = file.section("BasicText")?;
    let mut values = Values::new(&data, find(&data, UNITS)? + UNITS.len());
    // The first unit is that of length, as its number of inches.
    values.rows()?;
    values.skip()?;
    values.expect(0xe2)?;
    values.next_int()?; // kind
    values.skip()?;
    let unit = values.number()? * INCH;
    // A millimetre is stored as 0.03937007874015 inches.
    let unit = (unit * 1e9).round() / 1e9;
    (unit > 0.0).then_some(unit)
}
