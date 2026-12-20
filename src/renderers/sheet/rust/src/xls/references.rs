//! Formulas that are nothing but references to cells: of names, and of charts.

use crate::book::Book;
use crate::bytes::Bytes;
use crate::grid::Range;

/// What the references of a workbook are made of.
#[derive(Debug, Default)]
pub struct References {
    /// First sheet of each place that formulas can refer to.
    pub sheets: Vec<u16>,
    pub biff8: bool,
}

/// Cells that a chart shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    /// Such as `'Sheet 1'!A1:B2`.
    pub text: String,
    pub count: usize,
}

impl References {
    /// The sheet and range of a formula that is a single reference.
    pub fn place(&self, formula: &[u8]) -> Option<(usize, Range)> {
        self.next(&mut Bytes(formula))
    }

    /// The reference in front of what is left of a formula.
    fn next(&self, b: &mut Bytes) -> Option<(usize, Range)> {
        let is_area = match b.u8()? & 0x1F {
            0x1A => false,
            0x1B => true,
            _ => return None,
        };
        let sheet = if self.biff8 {
            *self.sheets.get(usize::from(b.u16()?))?
        } else {
            b.take(10)?;
            let first = b.u16()?;
            b.u16()?;
            first
        };
        let row_bits = if self.biff8 { 0xFFFF } else { 0x3FFF };
        let r0 = u32::from(b.u16()? & row_bits);
        let r1 = if is_area { u32::from(b.u16()? & row_bits) } else { r0 };
        let mut col = || Some(if self.biff8 { u32::from(b.u16()? & 0xFF) } else { u32::from(b.u8()?) });
        let c0 = col()?;
        let c1 = if is_area { col()? } else { c0 };
        Some((sheet.into(), Range { r0, c0, r1, c1 }.checked()?))
    }

    /// The cells of a formula that puts one or several references together.
    pub fn write(&self, formula: &[u8], book: &Book) -> Option<Cells> {
        let (mut b, mut places, mut count) = (Bytes(formula), Vec::new(), 0);
        while let Some(&token) = b.0.first() {
            match token {
                // Several areas, the parentheses around them, and the size of all.
                0x10 | 0x15 => drop(b.take(1)?),
                0x29 | 0x49 | 0x69 => drop(b.take(3)?),
                0x26 | 0x46 | 0x66 => drop(b.take(7)?),
                _ => {
                    let (sheet, range) = self.next(&mut b)?;
                    let name = book.sheets.get(sheet)?.name.replace('\'', "''");
                    count += (range.r1 - range.r0 + 1) as usize * (range.c1 - range.c0 + 1) as usize;
                    places.push(format!("'{name}'!{}", range.a1()));
                }
            }
        }
        (!places.is_empty()).then(|| Cells { text: places.join(","), count })
    }
}
