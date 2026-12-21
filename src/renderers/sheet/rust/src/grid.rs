//! The cells of a sheet, 16 bytes each, in rows. Files give them in order;
//! those that do not are sorted in.

/// Excel's limits. Files that claim more are cut.
pub const MAX_ROWS: u32 = 1_048_576;
/// A text file can have more rows than a spreadsheet.
pub const MAX_TEXT_ROWS: u32 = 100_000_000;
pub const MAX_COLS: u32 = 16_384;

/// No format of its own.
pub const NO_XF: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Blank,
    Number(f64),
    Bool(bool),
    /// An error code as in `.xls`: 0x07 is `#DIV/0!`.
    Error(u8),
    /// A string of the workbook's table.
    Shared(u32),
    /// A string of this sheet's own table.
    Own(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Tag {
    Blank,
    Number,
    Bool,
    Error,
    Shared,
    Own,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub col: u16,
    tag: Tag,
    pub xf: u32,
    bits: u64,
}

impl Cell {
    pub fn new(col: u32, xf: u32, value: Value) -> Cell {
        let (tag, bits) = match value {
            Value::Blank => (Tag::Blank, 0),
            Value::Number(v) => (Tag::Number, v.to_bits()),
            Value::Bool(v) => (Tag::Bool, u64::from(v)),
            Value::Error(v) => (Tag::Error, u64::from(v)),
            Value::Shared(v) => (Tag::Shared, u64::from(v)),
            Value::Own(v) => (Tag::Own, u64::from(v)),
        };
        Cell { col: col as u16, tag, xf, bits }
    }

    pub fn value(&self) -> Value {
        match self.tag {
            Tag::Blank => Value::Blank,
            Tag::Number => Value::Number(f64::from_bits(self.bits)),
            Tag::Bool => Value::Bool(self.bits != 0),
            Tag::Error => Value::Error(self.bits as u8),
            Tag::Shared => Value::Shared(self.bits as u32),
            Tag::Own => Value::Own(self.bits as u32),
        }
    }

    pub fn is_blank(&self) -> bool {
        self.tag == Tag::Blank
    }
}

/// What a file says about a row besides its cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowFormat {
    /// In points; `None` when the row is as high as its text needs.
    pub height: Option<f32>,
    pub hidden: bool,
    /// Format of the cells the file does not list, or [`NO_XF`].
    pub xf: u32,
}

impl Default for RowFormat {
    fn default() -> Self {
        RowFormat { height: None, hidden: false, xf: NO_XF }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub index: u32,
    start: u32,
    len: u32,
    pub format: RowFormat,
}

#[derive(Debug, Default)]
pub struct Grid {
    rows: Vec<Row>,
    cells: Vec<Cell>,
    /// Columns up to the last one with something in it.
    pub cols: u32,
    /// The row that was written to last.
    current: usize,
}

impl Grid {
    /// The row at `index`, made if it is not there. `None` beyond the limits.
    fn row_at(&mut self, index: u32) -> Option<usize> {
        if self.rows.get(self.current).is_some_and(|row| row.index == index) {
            return Some(self.current);
        }
        if index >= MAX_ROWS {
            return None;
        }
        let at = match self.rows.last() {
            Some(last) if last.index >= index => self.rows.binary_search_by_key(&index, |row| row.index),
            _ => Err(self.rows.len()),
        };
        self.current = at.unwrap_or_else(|at| {
            self.rows.insert(at, Row { index, start: 0, len: 0, format: RowFormat::default() });
            at
        });
        Some(self.current)
    }

    pub fn format_row(&mut self, index: u32, format: RowFormat) {
        if let Some(at) = self.row_at(index) {
            self.rows[at].format = format;
        }
    }

    pub fn push(&mut self, row: u32, cell: Cell) {
        if u32::from(cell.col) >= MAX_COLS {
            return;
        }
        let Some(at) = self.row_at(row) else { return };
        let end = self.cells.len() as u32;
        let row = &mut self.rows[at];
        if row.len == 0 {
            row.start = end;
        } else if row.start + row.len != end {
            // Other rows were written since: move this one behind them.
            let (start, len) = (row.start as usize, row.len as usize);
            row.start = end;
            self.cells.extend_from_within(start..start + len);
        }
        let row = &mut self.rows[at];
        let cells = &self.cells[row.start as usize..];
        if cells.last().is_none_or(|last| last.col < cell.col) {
            self.cells.push(cell);
            row.len += 1;
        } else {
            match cells.binary_search_by_key(&cell.col, |c| c.col) {
                Ok(i) => self.cells[row.start as usize + i] = cell, // the last one counts
                Err(i) => {
                    self.cells.insert(row.start as usize + i, cell);
                    row.len += 1;
                }
            }
        }
        if !cell.is_blank() {
            self.cols = self.cols.max(u32::from(cell.col) + 1);
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The rows from `from` up to but not including `to`.
    pub fn rows_between(&self, from: u32, to: u32) -> &[Row] {
        let a = self.rows.partition_point(|row| row.index < from);
        let b = self.rows.partition_point(|row| row.index < to);
        &self.rows[a..b.max(a)]
    }

    pub fn row(&self, index: u32) -> Option<&Row> {
        self.rows.binary_search_by_key(&index, |row| row.index).ok().map(|at| &self.rows[at])
    }

    pub fn cells(&self, row: &Row) -> &[Cell] {
        &self.cells[row.start as usize..(row.start + row.len) as usize]
    }

    pub fn cell(&self, row: u32, col: u32) -> Option<&Cell> {
        let cells = self.cells(self.row(row)?);
        cells.binary_search_by_key(&col, |c| u32::from(c.col)).ok().map(|at| &cells[at])
    }

    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// Rows up to the last one with a value in it.
    pub fn used_rows(&self) -> u32 {
        self.rows.iter().rev().find(|row| self.cells(row).iter().any(|c| !c.is_blank())).map_or(0, |row| row.index + 1)
    }
}

/// Texts one after the other, found by their number.
#[derive(Debug, Default)]
pub struct Strings {
    text: String,
    ends: Vec<u32>,
    /// The formats within a text: where each starts (in bytes) and its font.
    runs: std::collections::HashMap<u32, Vec<Run>>,
}

/// From `start` on, a text is written in `font`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub start: u32,
    /// A number in the workbook's list of fonts, or [`NO_XF`] for the font of the cell.
    pub font: u32,
}

impl Strings {
    pub fn push(&mut self, text: &str) -> u32 {
        // A text beyond 4 GB is left out; no browser has room for it.
        if self.text.len() + text.len() < u32::MAX as usize {
            self.text.push_str(text);
        }
        self.ends.push(self.text.len() as u32);
        self.ends.len() as u32 - 1
    }

    pub fn push_rich(&mut self, text: &str, runs: Vec<Run>) -> u32 {
        let at = self.push(text);
        if runs.iter().any(|run| run.font != NO_XF) {
            self.runs.insert(at, runs);
        }
        at
    }

    pub fn len(&self) -> u32 {
        self.ends.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn get(&self, at: u32) -> &str {
        let at = at as usize;
        let start = if at == 0 { 0 } else { self.ends.get(at - 1).copied().unwrap_or(0) };
        self.ends.get(at).and_then(|&end| self.text.get(start as usize..end as usize)).unwrap_or("")
    }

    pub fn runs(&self, at: u32) -> &[Run] {
        self.runs.get(&at).map_or(&[], Vec::as_slice)
    }
}

/// A rectangle of cells; both ends belong to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

impl Range {
    pub fn cell(r: u32, c: u32) -> Range {
        Range { r0: r, c0: c, r1: r, c1: c }
    }

    /// Cut to the limits of a sheet; `None` when it is outside of them or upside down.
    pub fn checked(self) -> Option<Range> {
        self.within(MAX_ROWS)
    }

    /// The same for a sheet of so many rows.
    pub fn within(self, rows: u32) -> Option<Range> {
        let cut = Range { r1: self.r1.min(rows - 1), c1: self.c1.min(MAX_COLS - 1), ..self };
        (cut.r0 <= cut.r1 && cut.c0 <= cut.c1).then_some(cut)
    }

    pub fn contains(&self, r: u32, c: u32) -> bool {
        (self.r0..=self.r1).contains(&r) && (self.c0..=self.c1).contains(&c)
    }

    pub fn meets(&self, other: &Range) -> bool {
        self.r0 <= other.r1 && other.r0 <= self.r1 && self.c0 <= other.c1 && other.c0 <= self.c1
    }

    /// `A1`, `$B$2:C9`, `A:C` (whole columns) or `3:5` (whole rows).
    pub fn parse(text: &str) -> Option<Range> {
        let (a, b) = text.split_once(':').unwrap_or((text, text));
        let (a, b) = (Corner::parse(a)?, Corner::parse(b)?);
        let range = Range {
            r0: a.row.unwrap_or(0).min(b.row.unwrap_or(0)),
            c0: a.col.unwrap_or(0).min(b.col.unwrap_or(0)),
            r1: a.row.unwrap_or(MAX_ROWS - 1).max(b.row.unwrap_or(MAX_ROWS - 1)),
            c1: a.col.unwrap_or(MAX_COLS - 1).max(b.col.unwrap_or(MAX_COLS - 1)),
        };
        range.checked()
    }

    /// Such as `A1:C9`.
    pub fn a1(&self) -> String {
        format!("{}{}:{}{}", column_name(self.c0), self.r0 + 1, column_name(self.c1), self.r1 + 1)
    }

    /// The ranges of a list such as `A1:B2 D4`.
    pub fn parse_list(text: &str) -> Vec<Range> {
        text.split([' ', ',']).filter_map(Range::parse).collect()
    }
}

struct Corner {
    row: Option<u32>,
    col: Option<u32>,
}

impl Corner {
    fn parse(text: &str) -> Option<Corner> {
        let text = text.trim();
        let text = text.strip_prefix('$').unwrap_or(text);
        let letters = text.bytes().take_while(u8::is_ascii_alphabetic).count();
        if letters > 3 {
            return None;
        }
        let digits = text[letters..].strip_prefix('$').unwrap_or(&text[letters..]);
        let col = text[..letters].bytes().fold(0, |n, b| n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1);
        let row = match digits {
            "" => None,
            _ if digits.bytes().all(|b| b.is_ascii_digit()) => Some(digits.parse::<u32>().ok()?.checked_sub(1)?),
            _ => return None,
        };
        (letters > 0 || row.is_some()).then_some(Corner { row, col: col.checked_sub(1) })
    }
}

/// `A` for 0, `AA` for 26.
pub fn column_name(col: u32) -> String {
    let mut name = Vec::new();
    let mut n = col + 1;
    while n > 0 {
        name.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    name.iter().rev().map(|&b| b as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(col: u32, v: f64) -> Cell {
        Cell::new(col, 0, Value::Number(v))
    }

    fn values(grid: &Grid, row: u32) -> Vec<(u16, f64)> {
        let cells = grid.row(row).map_or(&[][..], |row| grid.cells(row));
        cells.iter().map(|c| (c.col, if let Value::Number(v) = c.value() { v } else { f64::NAN })).collect()
    }

    #[test]
    fn cells_are_small() {
        assert_eq!(std::mem::size_of::<Cell>(), 16);
    }

    #[test]
    fn rows_and_cells_in_any_order() {
        let mut grid = Grid::default();
        for (r, c, v) in [(5, 1, 1.0), (5, 3, 2.0), (2, 0, 3.0), (5, 2, 4.0), (5, 1, 5.0), (2, 4, 6.0), (9, 0, 7.0)] {
            grid.push(r, number(c, v));
        }
        assert_eq!(values(&grid, 5), [(1, 5.0), (2, 4.0), (3, 2.0)]);
        assert_eq!(values(&grid, 2), [(0, 3.0), (4, 6.0)]);
        assert_eq!(values(&grid, 9), [(0, 7.0)]);
        assert_eq!(grid.rows().iter().map(|r| r.index).collect::<Vec<_>>(), [2, 5, 9]);
        assert_eq!(grid.rows_between(3, 9).len(), 1);
        assert_eq!(grid.used_rows(), 10);
        assert!(grid.cell(5, 0).is_none() && grid.cell(5, 3).is_some());
    }

    #[test]
    fn nothing_beyond_the_limits() {
        let mut grid = Grid::default();
        grid.push(MAX_ROWS, number(0, 1.0));
        grid.push(0, number(MAX_COLS, 1.0));
        grid.format_row(u32::MAX, RowFormat::default());
        assert_eq!(grid.cell_count(), 0);
    }

    #[test]
    fn ranges() {
        assert_eq!(Range::parse("B3"), Some(Range::cell(2, 1)));
        assert_eq!(Range::parse("$A$1:$C$2"), Some(Range { r0: 0, c0: 0, r1: 1, c1: 2 }));
        assert_eq!(Range::parse("C2:A1"), Some(Range { r0: 0, c0: 0, r1: 1, c1: 2 }));
        assert_eq!(Range::parse("B:C"), Some(Range { r0: 0, c0: 1, r1: MAX_ROWS - 1, c1: 2 }));
        assert_eq!(Range::parse("2:3"), Some(Range { r0: 1, c0: 0, r1: 2, c1: MAX_COLS - 1 }));
        assert_eq!(Range::parse("A1:XFD1048576").map(|r| r.c1), Some(MAX_COLS - 1));
        for bad in ["", "1A", "A0", "ABCD1", "A1:", "Sheet1!A1", "A99999999999"] {
            assert_eq!(Range::parse(bad), None, "{bad}");
        }
        assert_eq!(Range::parse_list("A1 B2:C3").len(), 2);
        assert_eq!([0, 25, 26, 701, 702, 16383].map(column_name), ["A", "Z", "AA", "ZZ", "AAA", "XFD"]);
    }

    #[test]
    fn strings_by_number() {
        let mut strings = Strings::default();
        strings.push("a");
        strings.push("");
        strings.push_rich("日本", vec![Run { start: 0, font: 3 }]);
        assert_eq!([0, 1, 2, 3].map(|i| strings.get(i)), ["a", "", "日本", ""]);
        assert_eq!(strings.runs(2).len(), 1);
        assert!(strings.runs(0).is_empty());
    }
}
