//! The rows of a sheet, whose tags are looked at without reading all as XML.

use std::collections::HashMap;
use std::ops::Range as Span;
use std::rc::Rc;

use uniview_opc::relationships::is_safe_link;
use uniview_opc::xml::unescape;

use crate::book::Book;
use crate::grid::{column_name, Cell, Range, RowFormat, Value, MAX_COLS, MAX_ROWS, NO_XF};
use crate::ods::scan::{self, Tag};
use crate::sheet::{Columns, Filter, Link, RowReader, Sheet};
use crate::tags::{flag, integer, number};

use super::cell;

/// Bytes of text read in one go: about a millisecond's worth.
const PIECE: usize = 256 << 10;

/// Rows that share one `Row` element are written out up to this number.
const MOST_SPANNED: u32 = 100_000;

pub struct Rows {
    text: Rc<String>,
    at: usize,
    end: usize,
    styles: Rc<HashMap<String, u32>>,
    /// The next row and column without a number of their own.
    row: u32,
    col: u32,
}

impl Rows {
    /// Read what comes before the rows of the sheet in `place`.
    pub fn new(text: Rc<String>, place: Span<usize>, styles: Rc<HashMap<String, u32>>, sheet: &mut Sheet, book: &mut Book) -> Rows {
        let mut rows = Rows { text, at: place.start, end: place.end, styles, row: 0, col: 0 };
        while rows.peek().is_some_and(|tag| tag.name(&rows.text) != "Row") && rows.step(sheet, book) {}
        sheet.sort_columns();
        rows
    }

    fn peek(&self) -> Option<Tag> {
        scan::tag(&self.text, self.at, self.end)
    }

    fn xf(&self, id: &[u8]) -> u32 {
        std::str::from_utf8(id).ok().and_then(|id| self.styles.get(id)).copied().unwrap_or(0)
    }

    /// Read the next element. False at the end of the sheet.
    fn step(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let Some(tag) = self.peek() else { return false };
        self.at = tag.end;
        if tag.closing {
            return true;
        }
        let text = self.text.clone();
        match tag.name(&text) {
            "Table" => {
                for (name, value) in tag.attributes(&text) {
                    match local(name) {
                        b"DefaultColumnWidth" => sheet.default_width = pixels(value),
                        b"DefaultRowHeight" => sheet.default_height = points(value),
                        b"ExpandedRowCount" => sheet.claimed_rows = integer(value).unwrap_or(0).min(MAX_ROWS),
                        _ => {}
                    }
                }
            }
            "Column" => self.column(&tag, &text, sheet),
            "Row" => self.row(tag, &text, sheet, book),
            "AutoFilter" => {
                let range = attribute(&text, &tag, "Range").and_then(|range| r1c1(&range));
                sheet.filters.extend(range.map(|range| Filter { range, active: Vec::new(), hidden: Vec::new() }));
            }
            "Names" | "WorksheetOptions" | "PageSetup" | "DataValidation" | "ConditionalFormatting" | "PivotTable" => {
                self.at = scan::element_end(&text, &tag, self.end);
            }
            _ => {}
        }
        true
    }

    fn column(&mut self, tag: &Tag, text: &str, sheet: &mut Sheet) {
        let (mut first, mut span) = (self.col, 0);
        let mut column = Columns { first: 0, last: 0, width: None, hidden: false, xf: NO_XF };
        for (name, value) in tag.attributes(text) {
            match local(name) {
                b"Index" => first = index(value),
                b"Span" => span = integer(value).unwrap_or(0),
                b"Width" => column.width = pixels(value),
                b"Hidden" => column.hidden = flag(value),
                b"StyleID" => column.xf = self.xf(value),
                _ => {}
            }
        }
        if first < MAX_COLS {
            (column.first, column.last) = (first, first.saturating_add(span).min(MAX_COLS - 1));
            self.col = column.last + 1;
            sheet.columns.push(column);
        }
    }

    fn row(&mut self, tag: Tag, text: &str, sheet: &mut Sheet, book: &mut Book) {
        let (mut format, mut span) = (RowFormat::default(), 0);
        for (name, value) in tag.attributes(text) {
            match local(name) {
                b"Index" => self.row = self.row.max(index(value)),
                b"Height" => format.height = points(value),
                b"Hidden" => format.hidden = flag(value),
                b"StyleID" => format.xf = self.xf(value),
                b"Span" => span = integer(value).unwrap_or(0).min(MOST_SPANNED),
                _ => {}
            }
        }
        if format != RowFormat::default() {
            for row in (self.row..=self.row.saturating_add(span)).take_while(|row| *row < MAX_ROWS) {
                sheet.grid.format_row(row, format);
            }
        }
        let mut col = 0;
        while !tag.empty {
            let Some(tag) = self.peek() else { break };
            self.at = tag.end;
            match (tag.closing, tag.name(text)) {
                (true, "Row") => break,
                (true, _) => {}
                (false, name) => {
                    self.at = scan::element_end(text, &tag, self.end);
                    if name == "Cell" {
                        col = self.cell(&tag, text, col, format.xf, sheet, book);
                    }
                }
            }
        }
        self.row = self.row.saturating_add(span).saturating_add(1);
    }

    /// Read the cell that ends where the reader is; gives the column after it.
    fn cell(&mut self, tag: &Tag, text: &str, mut col: u32, row_xf: u32, sheet: &mut Sheet, book: &mut Book) -> u32 {
        let (mut own, mut across, mut down, mut link, mut tooltip) = (None, 0, 0, None, String::new());
        for (name, value) in tag.attributes(text) {
            match local(name) {
                b"Index" => col = col.max(index(value)),
                b"StyleID" => own = Some(self.xf(value)),
                b"MergeAcross" => across = integer(value).unwrap_or(0),
                b"MergeDown" => down = integer(value).unwrap_or(0),
                b"HRef" => link = Some(decoded(value)),
                b"HRefScreenTip" => tooltip = decoded(value),
                _ => {}
            }
        }
        let (row, next) = (self.row, col.saturating_add(across).saturating_add(1));
        if row >= MAX_ROWS || col >= MAX_COLS {
            return next;
        }
        let xf = own.unwrap_or_else(|| sheet.empty_xf(row_xf, col));
        let value = if tag.empty { Value::Blank } else { cell::read(&text[tag.start..self.at], (row, col, xf), sheet, book) };
        if across > 0 || down > 0 {
            let area = Range { r0: row, c0: col, r1: row.saturating_add(down), c1: col.saturating_add(across) };
            sheet.merges.extend(area.checked());
        }
        if let Some(href) = link {
            let range = Range::cell(row, col);
            sheet.links.extend(match href.strip_prefix('#') {
                Some(place) => Some(Link { range, address: None, place: Some(a1(place)), tooltip }),
                None => is_safe_link(&href).then_some(Link { range, address: Some(href), place: None, tooltip }),
            });
        }
        if value != Value::Blank || own.is_some() {
            sheet.grid.push(row, Cell::new(col, xf, value));
        }
        next
    }
}

impl RowReader for Rows {
    fn read(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let stop = self.at + PIECE;
        while self.at < stop {
            if !self.step(sheet, book) {
                return true;
            }
        }
        false
    }
}

/// A name without its prefix.
fn local(name: &[u8]) -> &[u8] {
    &name[memchr::memchr(b':', name).map_or(0, |at| at + 1)..]
}

fn decoded(value: &[u8]) -> String {
    unescape(std::str::from_utf8(value).unwrap_or_default(), true).into_owned()
}

pub fn attribute(text: &str, tag: &Tag, name: &str) -> Option<String> {
    tag.attributes(text).find(|(key, _)| local(key) == name.as_bytes()).map(|(_, value)| decoded(value))
}

/// A row or column that files count from 1.
fn index(value: &[u8]) -> u32 {
    integer(value).unwrap_or(1).saturating_sub(1)
}

fn points(value: &[u8]) -> Option<f32> {
    number(value).filter(|n| (0.0..=10_000.0).contains(n)).map(|n| n as f32)
}

/// Widths are given in points as well.
fn pixels(value: &[u8]) -> Option<f64> {
    points(value).map(|n| f64::from(n) * 96.0 / 72.0)
}

/// A range such as `R1C1:R4C2`.
fn r1c1(text: &str) -> Option<Range> {
    let corner = |text: &str| {
        let (row, col) = text.strip_prefix('R')?.split_once('C')?;
        Some((integer(row.as_bytes())?.checked_sub(1)?, integer(col.as_bytes())?.checked_sub(1)?))
    };
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    let ((r0, c0), (r1, c1)) = (corner(a)?, corner(b)?);
    Range { r0, c0, r1, c1 }.checked()
}

/// `Sheet2!R1C1` as `Sheet2!A1`; places that are written so already stay.
fn a1(place: &str) -> String {
    let (sheet, cells) = place.rsplit_once('!').unwrap_or(("", place));
    let Some(range) = r1c1(cells) else { return place.to_string() };
    let cell = format!("{}{}", column_name(range.c0), range.r0 + 1);
    if sheet.is_empty() { cell } else { format!("{sheet}!{cell}") }
}
