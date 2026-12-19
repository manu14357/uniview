//! Formulas as `.xls` and `.xlsb` store them: tokens in the order of a
//! calculator that takes its operators last.

use super::{At, Expr, Op, Val};

/// Tokens of the two kinds of file differ in the size of coordinates and texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// Excel 5 to 2003.
    Xls { biff8: bool },
    Xlsb,
}

struct Bytes<'a> {
    data: &'a [u8],
}

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.data.split_at_checked(n)?;
        self.data = rest;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn f64(&mut self) -> Option<f64> {
        self.take(8)?.try_into().ok().map(f64::from_le_bytes)
    }
}

/// Deepest tree that is built; Excel allows 64 levels.
const MAX_DEPTH: usize = 80;

/// Functions by their number in the files; only those known here.
const FUNCTIONS: &[(u16, &str, usize)] = &[
    (2, "ISNA", 1), (3, "ISERROR", 1), (10, "NA", 0), (15, "SIN", 1), (20, "SQRT", 1), (24, "ABS", 1), (25, "INT", 1),
    (26, "SIGN", 1), (27, "ROUND", 2), (31, "MID", 3), (32, "LEN", 1), (33, "VALUE", 1), (34, "TRUE", 0), (35, "FALSE", 0),
    (38, "NOT", 1), (39, "MOD", 2), (48, "TEXT", 2), (65, "DATE", 3), (67, "DAY", 1), (68, "MONTH", 1), (69, "YEAR", 1),
    (71, "HOUR", 1), (72, "MINUTE", 1), (73, "SECOND", 1), (74, "NOW", 0), (76, "ROWS", 1), (77, "COLUMNS", 1),
    (105, "ISREF", 1), (112, "LOWER", 1), (113, "UPPER", 1), (117, "EXACT", 2), (118, "TRIM", 1), (126, "ISERR", 1),
    (127, "ISTEXT", 1), (128, "ISNUMBER", 1), (129, "ISBLANK", 1), (130, "T", 1), (131, "N", 1), (190, "ISNONTEXT", 1),
    (198, "ISLOGICAL", 1), (221, "TODAY", 0), (285, "FLOOR", 2), (288, "CEILING", 2), (325, "LARGE", 2), (326, "SMALL", 2),
    (328, "PERCENTILE", 2), (346, "COUNTIF", 2), (347, "COUNTBLANK", 1),
    // With any number of arguments.
    (0, "COUNT", 99), (1, "IF", 99), (4, "SUM", 99), (5, "AVERAGE", 99), (6, "MIN", 99), (7, "MAX", 99), (8, "ROW", 99),
    (9, "COLUMN", 99), (12, "STDEV", 99), (36, "AND", 99), (37, "OR", 99), (64, "MATCH", 99), (70, "WEEKDAY", 99),
    (82, "SEARCH", 99), (115, "LEFT", 99), (116, "RIGHT", 99), (124, "FIND", 99), (169, "COUNTA", 99), (183, "PRODUCT", 99),
    (193, "STDEVP", 99), (197, "TRUNC", 99), (216, "RANK", 99), (227, "MEDIAN", 99), (336, "CONCATENATE", 99),
    (345, "SUMIF", 99), (480, "IFERROR", 2), (481, "COUNTIFS", 99), (482, "SUMIFS", 99), (483, "AVERAGEIF", 99),
    (484, "AVERAGEIFS", 99),
];

/// Read a formula that is written for the cell at `row`, `col`. `None` when it
/// uses something that is not known here.
pub fn from_tokens(data: &[u8], dialect: Dialect, row: u32, col: u32) -> Option<Expr> {
    let mut b = Bytes { data };
    let mut stack: Vec<(Expr, usize)> = Vec::new();
    while let Some(token) = b.u8() {
        // The class of a token (reference, value, array) does not matter here.
        let token = if token >= 0x60 { token - 0x40 } else if token >= 0x40 { token - 0x20 } else { token };
        let op = match token {
            0x03 => Some(Op::Add),
            0x04 => Some(Op::Subtract),
            0x05 => Some(Op::Multiply),
            0x06 => Some(Op::Divide),
            0x07 => Some(Op::Power),
            0x08 => Some(Op::Join),
            0x09 => Some(Op::Less),
            0x0A => Some(Op::LessOrEqual),
            0x0B => Some(Op::Equal),
            0x0C => Some(Op::GreaterOrEqual),
            0x0D => Some(Op::Greater),
            0x0E => Some(Op::NotEqual),
            _ => None,
        };
        if let Some(op) = op {
            let (b, a) = (stack.pop()?, stack.pop()?);
            let depth = a.1.max(b.1) + 1;
            stack.push((Expr::Binary(op, Box::new(a.0), Box::new(b.0)), depth));
        } else {
            let value = |v: Val| (Expr::Value(v), 0);
            let next = match token {
                0x12 | 0x15 => continue, // plus sign, brackets
                0x13 => stack.pop().map(|(e, d)| (Expr::Negate(Box::new(e)), d + 1))?,
                0x14 => stack.pop().map(|(e, d)| (Expr::Percent(Box::new(e)), d + 1))?,
                0x16 => value(Val::Empty),
                0x17 => value(Val::Text(string(&mut b, dialect)?)),
                0x19 => {
                    // Spaces, and hints for a faster calculation.
                    let kind = b.u8()?;
                    let data = b.u16()?;
                    if kind & 0x04 != 0 {
                        b.take((usize::from(data) + 1) * 2)?;
                    }
                    if kind & 0x10 != 0 {
                        let sum = stack.pop()?;
                        stack.push((Expr::Call("SUM".into(), vec![sum.0]), sum.1 + 1));
                    }
                    continue;
                }
                0x1C => value(Val::Error(b.u8()?)),
                0x1D => value(Val::Bool(b.u8()? != 0)),
                0x1E => value(Val::Number(f64::from(b.u16()?))),
                0x1F => value(Val::Number(b.f64()?)),
                0x21 | 0x22 => {
                    let fixed = if token == 0x22 { Some(b.u8()? & 0x7F) } else { None };
                    let id = b.u16()? & 0x7FFF;
                    let (_, name, usual) = FUNCTIONS.iter().find(|(n, ..)| *n == id)?;
                    let count = fixed.map_or(*usual, usize::from);
                    let args = stack.split_off(stack.len().checked_sub(count)?);
                    let depth = args.iter().map(|a| a.1).max().unwrap_or(0) + 1;
                    (Expr::Call(name.to_string(), args.into_iter().map(|a| a.0).collect()), depth)
                }
                0x24 | 0x2C => {
                    let (r, c) = corner(&mut b, dialect, token == 0x2C, row, col)?;
                    (Expr::Area { r0: r, c0: c, r1: r, c1: c }, 0)
                }
                0x25 | 0x2D => (area(&mut b, dialect, token == 0x2D, row, col)?, 0),
                _ => return None,
            };
            stack.push(next);
        }
        if stack.last().is_some_and(|(_, depth)| *depth > MAX_DEPTH) || stack.len() > 1000 {
            return None;
        }
    }
    let (expr, _) = stack.pop()?;
    stack.is_empty().then_some(expr)
}

fn string(b: &mut Bytes, dialect: Dialect) -> Option<String> {
    let (count, wide) = match dialect {
        Dialect::Xlsb => (usize::from(b.u16()?), true),
        Dialect::Xls { biff8: true } => (usize::from(b.u8()?), b.u8()? & 1 != 0),
        Dialect::Xls { biff8: false } => (usize::from(b.u8()?), false),
    };
    let bytes = b.take(if wide { count * 2 } else { count })?;
    Some(match wide {
        true => String::from_utf16_lossy(&bytes.chunks_exact(2).map(|u| u16::from_le_bytes([u[0], u[1]])).collect::<Vec<_>>()),
        false => bytes.iter().map(|&b| uniview_opc::xml::western(b)).collect(),
    })
}

/// A row as stored, and the column with the two flags that say what is relative.
fn stored_row(b: &mut Bytes, dialect: Dialect) -> Option<u32> {
    match dialect {
        Dialect::Xlsb => b.u32(),
        _ => b.u16().map(u32::from),
    }
}

fn corner(b: &mut Bytes, dialect: Dialect, offsets: bool, row: u32, col: u32) -> Option<(At, At)> {
    let r = stored_row(b, dialect)?;
    if let Dialect::Xls { biff8: false } = dialect {
        // The flags are in the row, and the column is a single byte.
        let c = b.u8()?;
        return Some(place(r & 0x3FFF, u32::from(c), r & 0x8000 != 0, r & 0x4000 != 0, offsets, dialect, row, col));
    }
    let c = b.u16()?;
    Some(place(r, u32::from(c & 0x3FFF), c & 0x8000 != 0, c & 0x4000 != 0, offsets, dialect, row, col))
}

fn area(b: &mut Bytes, dialect: Dialect, offsets: bool, row: u32, col: u32) -> Option<Expr> {
    let (ra, rb) = (stored_row(b, dialect)?, stored_row(b, dialect)?);
    let ((r0, c0), (r1, c1)) = if let Dialect::Xls { biff8: false } = dialect {
        let (ca, cb) = (u32::from(b.u8()?), u32::from(b.u8()?));
        let at = |r: u32, c: u32| place(r & 0x3FFF, c, r & 0x8000 != 0, r & 0x4000 != 0, offsets, dialect, row, col);
        (at(ra, ca), at(rb, cb))
    } else {
        let (ca, cb) = (u32::from(b.u16()?), u32::from(b.u16()?));
        let at = |r: u32, c: u32| place(r, c & 0x3FFF, c & 0x8000 != 0, c & 0x4000 != 0, offsets, dialect, row, col);
        (at(ra, ca), at(rb, cb))
    };
    Some(Expr::Area { r0, c0, r1, c1 })
}

/// `offsets`: relative coordinates are stored as a distance, which wraps at the
/// edge of the sheet, and not as the place seen from the formula's own cell.
#[allow(clippy::too_many_arguments)]
fn place(r: u32, c: u32, row_moves: bool, col_moves: bool, offsets: bool, dialect: Dialect, row: u32, col: u32) -> (At, At) {
    let (rows, cols) = match dialect {
        Dialect::Xlsb => (1 << 20, 1 << 14),
        Dialect::Xls { biff8: true } => (1 << 16, 1 << 8),
        Dialect::Xls { biff8: false } => (1 << 14, 1 << 8),
    };
    let signed = |v: u32, size: i32| if v as i32 >= size / 2 { v as i32 - size } else { v as i32 };
    let at = |v: u32, moves: bool, own: u32, size: i32| match (moves, offsets) {
        (false, _) => At { value: v as i32, relative: false },
        (true, true) => At { value: signed(v, size), relative: true },
        (true, false) => At { value: v as i32 - own as i32, relative: true },
    };
    (at(r, row_moves, row, rows), at(c, col_moves, col, cols))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XLS: Dialect = Dialect::Xls { biff8: true };

    #[test]
    fn compares_a_neighbour() {
        // $A1 > 5, written for B1.
        let data = [0x44, 0, 0, 0, 0x80, 0x1E, 5, 0, 0x0D];
        let expr = from_tokens(&data, XLS, 0, 1).unwrap();
        assert_eq!(expr, crate::formula::parse("$A1>5", 0, 1).unwrap());
    }

    #[test]
    fn functions_and_texts() {
        // AND(A1="x", ISBLANK(B1)) for A1
        let data = [
            0x44, 0, 0, 0, 0xC0, 0x17, 1, 0, b'x', 0x0B, // A1="x"
            0x44, 0, 0, 1, 0xC0, 0x41, 129, 0, // ISBLANK(B1)
            0x42, 2, 36, 0, // AND of 2
        ];
        let expr = from_tokens(&data, XLS, 0, 0).unwrap();
        assert_eq!(expr, crate::formula::parse("AND(A1=\"x\",ISBLANK(B1))", 0, 0).unwrap());
    }

    #[test]
    fn offsets_wrap() {
        // One row up and one column to the left, as a shared formula stores it.
        let expr = from_tokens(&[0x2C, 0xFF, 0xFF, 0xFF, 0xC0], XLS, 9, 9).unwrap();
        assert_eq!(expr, crate::formula::parse("I9", 9, 9).unwrap());
    }

    #[test]
    fn broken_tokens_are_refused() {
        for data in [&[0x0D][..], &[0x1E, 5], &[0x17, 200, 0, 1], &[0x42, 9, 36, 0], &[0x1E, 1, 0, 0x1E, 1, 0], &[], &[0x01, 0, 0, 0, 0]] {
            assert!(from_tokens(data, XLS, 0, 0).is_none());
        }
        let deep: Vec<u8> = [0x1E, 1, 0].into_iter().chain(std::iter::repeat_n(0x13, 5000)).collect();
        assert!(from_tokens(&deep, XLS, 0, 0).is_none());
    }
}
