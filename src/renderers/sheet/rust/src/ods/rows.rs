//! One table of an OpenDocument file. Rows and cells are nearly all of the
//! text, so their tags are looked at directly; only what is inside of a cell
//! that is more than plain text is read as XML.

use std::cell::RefCell;
use std::rc::Rc;

use uniview_opc::relationships::is_safe_link;
use uniview_opc::xml::{unescape, Start};

use crate::book::Book;
use crate::drawing::{Anchor, Content, Corner, Drawing, Offset, Picture};
use crate::formula::error_code;
use crate::grid::{Cell, Range, RowFormat, Run, Value, MAX_COLS, MAX_ROWS, NO_XF};
use crate::sheet::{Columns, Comment, Filter, Link, RowReader, Sheet};
use crate::tags::{flag, integer, number, Attributes};
use crate::xlsx::elements::iso_date;

use super::cell::{self, Frame};
use super::places::excel_place;
use super::scan::{self, Tag};
use super::styles::Sheets;
use super::conditional;

/// Bytes of text, or cells, that are read in one go: about a millisecond's worth.
const PIECE: usize = 256 << 10;
const CELLS: usize = 20_000;

/// Rows that are said to repeat are written out up to this many cells in a sheet.
const MOST_REPEATED: usize = 4_000_000;

/// More empty cells next to each other than this fill the rest of the sheet.
const MANY: u32 = 256;

/// What all tables of a document share.
#[derive(Default)]
pub struct Shared {
    pub styles: Sheets,
    /// Names of the parts with pictures, by the number drawings use.
    pub images: Vec<String>,
}

pub struct Rows {
    text: Rc<String>,
    at: usize,
    end: usize,
    shared: Rc<RefCell<Shared>>,
    filters: Vec<Filter>,
    row: u32,
    repeated: usize,
}

/// The attributes of a cell that are needed.
#[derive(Default)]
struct Head<'a> {
    kind: &'a [u8],
    value: &'a [u8],
    text: Option<&'a [u8]>,
    style: Option<&'a [u8]>,
    is_error: bool,
    repeated: u32,
    spanned: (u32, u32),
}

impl Rows {
    /// Read what comes before the rows of the table in `place`.
    pub fn new(text: Rc<String>, place: std::ops::Range<usize>, shared: Rc<RefCell<Shared>>, filters: Vec<Filter>, sheet: &mut Sheet, book: &mut Book) -> Rows {
        let mut rows = Rows { text, at: place.start, end: place.end, shared, filters, row: 0, repeated: 0 };
        sheet.pixel_widths = true;
        sheet.merges_look_alike = true;
        while rows.peek().is_some_and(|tag| tag.name(&rows.text) != "table-row") && rows.step(sheet, book) {}
        sheet.sort_columns();
        rows
    }

    fn peek(&self) -> Option<Tag> {
        scan::tag(&self.text, self.at, self.end)
    }

    /// Read the next element. False at the end of the table.
    fn step(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let Some(tag) = self.peek() else { return false };
        self.at = tag.end;
        if tag.closing {
            return true;
        }
        let text = self.text.clone();
        match tag.name(&text) {
            "table-column" => self.columns(tag.attributes(&text), sheet, book),
            "table-row" => self.row(tag, &text, sheet, book),
            "shapes" => {
                self.at = scan::element_end(&text, &tag, self.end);
                for frame in cell::read(&text[tag.start..self.at]).frames {
                    let [x, y, width, height] = frame.place;
                    self.picture(frame, Anchor::Fixed(x, y, width, height), sheet);
                }
            }
            "conditional-formats" => {
                self.at = scan::element_end(&text, &tag, self.end);
                conditional::read(&text[tag.start..self.at], &mut self.shared.borrow_mut().styles, sheet, &mut book.styles);
            }
            "forms" | "named-expressions" | "table-source" | "scenario" | "dde-source" => {
                self.at = scan::element_end(&text, &tag, self.end);
            }
            _ => {}
        }
        true
    }

    fn columns(&mut self, attributes: Attributes, sheet: &mut Sheet, book: &mut Book) {
        let mut shared = self.shared.borrow_mut();
        let first = sheet.columns.last().map_or(0, |last| last.last + 1);
        let (mut width, mut hidden, mut xf, mut count) = (None, false, NO_XF, 1);
        for (name, value) in attributes {
            match local(name) {
                b"style-name" => width = shared.styles.columns.get(&*decoded(value)).copied(),
                b"default-cell-style-name" => xf = shared.styles.xf(&decoded(value), &mut book.styles),
                b"visibility" => hidden = value != b"visible",
                b"number-columns-repeated" => count = integer(value).unwrap_or(1).max(1),
                _ => {}
            }
        }
        if first < MAX_COLS {
            // Older programs had 1,024 columns; the rest looks like the last ones.
            let last = first.saturating_add(count - 1);
            let last = if last >= 1023 { MAX_COLS - 1 } else { last };
            sheet.columns.push(Columns { first, last, width, hidden, xf });
        }
    }

    fn row(&mut self, tag: Tag, text: &str, sheet: &mut Sheet, book: &mut Book) {
        let (mut format, mut count, mut usual) = (RowFormat::default(), 1, None);
        for (name, value) in tag.attributes(text) {
            match local(name) {
                b"style-name" => format.height = self.shared.borrow().styles.rows.get(&*decoded(value)).copied(),
                b"default-cell-style-name" => usual = Some(self.shared.borrow_mut().styles.xf(&decoded(value), &mut book.styles)),
                b"visibility" => format.hidden = value != b"visible",
                b"number-rows-repeated" => count = integer(value).unwrap_or(1).clamp(1, MAX_ROWS),
                _ => {}
            }
        }
        let (mut cells, mut col) = (Vec::new(), 0u32);
        while !tag.empty {
            let Some(tag) = self.peek() else { break };
            self.at = tag.end;
            match (tag.closing, tag.name(text)) {
                (true, "table-row") => break,
                (false, "table-cell" | "covered-table-cell") => {
                    let head = head(tag.attributes(text));
                    let repeated = head.repeated.clamp(1, MAX_COLS);
                    let own = head.style.map(|name| self.shared.borrow_mut().styles.xf(&decoded(name), &mut book.styles));
                    let xf = own.or(usual).unwrap_or_else(|| sheet.empty_xf(NO_XF, col));
                    let value = self.cell(&head, &tag, text, (self.row, col, xf), sheet, book);
                    if tag.name(text) == "table-cell" && head.spanned != (1, 1) {
                        let (rows, cols) = head.spanned;
                        let area = Range { r0: self.row, c0: col, r1: self.row.saturating_add(rows - 1), c1: col.saturating_add(cols - 1) };
                        sheet.merges.extend(area.checked());
                    }
                    if value != Value::Blank || (own.or(usual).is_some() && repeated <= MANY) {
                        let cols = (col..col.saturating_add(repeated)).take_while(|col| *col < MAX_COLS);
                        cells.extend(cols.map(|col| Cell::new(col, xf, value)));
                    } else if col == 0 && own.is_some() {
                        format.xf = xf;
                    }
                    col = col.saturating_add(repeated);
                }
                _ => {}
            }
        }
        self.store(cells, format, count, sheet);
        self.row = self.row.saturating_add(count);
    }

    /// Put a row into the sheet, as often as it is repeated.
    fn store(&mut self, cells: Vec<Cell>, format: RowFormat, count: u32, sheet: &mut Sheet) {
        let is_last = self.row.saturating_add(count) >= MAX_ROWS - 1;
        let is_blank = cells.iter().all(Cell::is_blank);
        if is_blank && is_last && count > MANY {
            // The rest of the sheet, which has no need to be written out.
            sheet.default_height = format.height;
            sheet.rest_hidden = format.hidden;
            return;
        }
        let room = (MOST_REPEATED - self.repeated) / cells.len().max(1);
        let count = if count == 1 { 1 } else { count.min(u32::try_from(room).unwrap_or(u32::MAX)) };
        if count > 1 {
            self.repeated += cells.len() * count as usize;
        }
        for row in (self.row..self.row.saturating_add(count)).take_while(|row| *row < MAX_ROWS) {
            if format != RowFormat::default() {
                sheet.grid.format_row(row, format);
            }
            for cell in &cells {
                sheet.grid.push(row, *cell);
            }
        }
    }

    /// The value of a cell; what else is in it goes to the sheet.
    fn cell(&mut self, head: &Head, tag: &Tag, text: &str, (row, col, xf): (u32, u32, u32), sheet: &mut Sheet, book: &mut Book) -> Value {
        let value = known_value(head, book);
        if tag.empty {
            return value.unwrap_or_else(|| head.text.map_or(Value::Blank, |text| Value::Own(sheet.strings.push(&decoded(text)))));
        }
        if let Some((inside, end)) = scan::plain_cell(&text[..self.end], self.at) {
            self.at = end;
            return value.unwrap_or_else(|| written(&unescape(inside, false), head, sheet));
        }
        self.at = scan::element_end(text, tag, self.end);
        let content = cell::read(&text[tag.start..self.at]);
        sheet.links.extend(content.link.as_deref().and_then(|link| link_to(link, Range::cell(row, col))));
        sheet.comments.extend(content.note.map(|note| Comment { row, col, author: note.author, text: note.text }));
        for frame in content.frames {
            let [x, y, width, height] = frame.place;
            let corner = Corner { col, x: Offset::Pixels(x), row, y: Offset::Pixels(y) };
            self.picture(frame, Anchor::Sized(corner, width, height), sheet);
        }
        match value {
            Some(value) => value,
            None if content.text.is_empty() && head.kind.is_empty() => Value::Blank,
            None if content.styles.is_empty() => written(&content.text, head, sheet),
            None => {
                let shared = self.shared.borrow();
                let mut runs = vec![Run { start: 0, font: NO_XF }];
                for (start, style) in &content.styles {
                    let font = style.as_ref().map_or(NO_XF, |name| shared.styles.font(name, xf, &mut book.styles));
                    runs.push(Run { start: *start as u32, font });
                }
                // Of several that begin at the same place, the last one counts.
                runs.reverse();
                runs.dedup_by_key(|run| run.start);
                runs.reverse();
                runs.retain(|run| (run.start as usize) < content.text.len());
                Value::Own(sheet.strings.push_rich(&content.text, runs))
            }
        }
    }

    fn picture(&self, frame: Frame, anchor: Anchor, sheet: &mut Sheet) {
        let images = &mut self.shared.borrow_mut().images;
        let image = images.iter().position(|known| *known == frame.image).unwrap_or_else(|| {
            images.push(frame.image);
            images.len() - 1
        });
        let picture = Picture { image: image as u32, opacity: 1.0, alt: frame.alt, ..Picture::default() };
        sheet.drawings.push(Drawing { anchor, content: Content::Picture(picture) });
    }
}

impl RowReader for Rows {
    fn read(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let (stop, cells) = (self.at + PIECE, sheet.grid.cell_count() + CELLS);
        while self.at < stop && sheet.grid.cell_count() < cells {
            if !self.step(sheet, book) {
                sheet.filters.append(&mut self.filters);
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

pub fn decoded(value: &[u8]) -> std::borrow::Cow<'_, str> {
    unescape(std::str::from_utf8(value).unwrap_or_default(), true)
}

fn head(attributes: Attributes) -> Head {
    let mut head = Head { repeated: 1, spanned: (1, 1), ..Head::default() };
    for (name, value) in attributes {
        match local(name) {
            b"value-type" if value == b"error" => head.is_error = true,
            b"value-type" => head.kind = value,
            b"value" | b"date-value" | b"time-value" | b"boolean-value" => head.value = value,
            b"string-value" => head.text = Some(value),
            b"style-name" => head.style = Some(value),
            b"number-columns-repeated" => head.repeated = integer(value).unwrap_or(1),
            b"number-columns-spanned" => head.spanned.1 = integer(value).unwrap_or(1).max(1),
            b"number-rows-spanned" => head.spanned.0 = integer(value).unwrap_or(1).max(1),
            _ => {}
        }
    }
    head
}

/// A value that the attributes give. `None` when the text of the cell is needed.
fn known_value(head: &Head, book: &Book) -> Option<Value> {
    if head.is_error {
        return None;
    }
    match head.kind {
        b"float" | b"percentage" | b"currency" => number(head.value).map(Value::Number),
        b"boolean" => Some(Value::Bool(flag(head.value))),
        b"date" => {
            let serial = iso_date(std::str::from_utf8(head.value).ok()?, book.date1904)?;
            // Before March 1900 the days have other numbers, so the text is shown.
            (serial > 60.0 || book.date1904).then_some(Value::Number(serial))
        }
        b"time" => duration(std::str::from_utf8(head.value).ok()?).map(Value::Number),
        _ => None,
    }
}

fn written(text: &str, head: &Head, sheet: &mut Sheet) -> Value {
    match error_code(text).filter(|_| head.is_error) {
        Some(code) => Value::Error(code),
        None => Value::Own(sheet.strings.push(text)),
    }
}

/// `PT34H12M05.5S` in days.
fn duration(text: &str) -> Option<f64> {
    let (sign, text) = text.strip_prefix('-').map_or((1.0, text), |text| (-1.0, text));
    let (mut days, mut number, mut in_time) = (0.0, String::new(), false);
    for c in text.strip_prefix('P')?.chars() {
        let unit = match c {
            'T' => {
                in_time = true;
                continue;
            }
            '0'..='9' | '.' => {
                number.push(c);
                continue;
            }
            ',' => {
                number.push('.');
                continue;
            }
            'D' => 1.0,
            'H' => 24.0,
            'M' if in_time => 1440.0,
            'S' => 86_400.0,
            _ => return None,
        };
        days += std::mem::take(&mut number).parse::<f64>().ok()? / unit;
    }
    Some(sign * days)
}

fn link_to(href: &str, range: Range) -> Option<Link> {
    let (address, place) = match href.strip_prefix('#') {
        Some(place) => (None, Some(excel_place(place))),
        None => (Some(href.to_string()).filter(|href| is_safe_link(href)), None),
    };
    (address.is_some() || place.is_some()).then_some(Link { range, address, place, tooltip: String::new() })
}

/// An attribute of an element that was read as XML.
pub fn attribute(tag: &Start, name: &str) -> String {
    tag.attr_any(name).unwrap_or_default().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration("PT12H00M00S"), Some(0.5));
        assert_eq!(duration("-P1DT6H"), Some(-1.25));
        assert_eq!(duration("PT00H00M43.2S"), Some(0.0005));
        assert_eq!([duration("12:00"), duration("P1M"), duration("PTxS")], [None; 3]);
    }

    #[test]
    fn links_are_checked() {
        let link = |href| link_to(href, Range::cell(0, 0)).map(|link| (link.address, link.place));
        assert_eq!(link("https://example.com/"), Some((Some("https://example.com/".into()), None)));
        assert_eq!(link("#$Two.A1:.B2"), Some((None, Some("'Two'!A1:B2".into()))));
        assert_eq!([link("file:///x"), link("javascript:alert(1)")], [None, None]);
    }
}
