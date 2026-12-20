//! The rows of a worksheet. This is nearly all of a large file, so tags are
//! looked at as bytes, and only as far as the cells need it.

use std::borrow::Cow;

use memchr::memchr;
use memchr::memmem::Finder;
use uniview_opc::xml::unescape;
use uniview_opc::Relationships;

use super::elements::{self, iso_date};
use crate::book::Book;
use crate::formula::error_code;
use crate::grid::{Cell, Range, RowFormat, Value, NO_XF};
use crate::parts::Feed;
use crate::sheet::{Link, RowReader, Sheet};
use crate::strings::{excel_escapes, push_item};
use crate::tags::{self, flag, integer, number, reference, Attributes, Names};
use uniview_opc::relationships::is_safe_link;

/// Bytes of XML read in one go: about a millisecond's worth.
const PIECE: usize = 256 << 10;

pub struct Rows {
    feed: Feed,
    names: Names,
    /// The start tag of the sheet: what comes after the rows is read with it.
    root: String,
    rels: Relationships,
    row_end: String,
    /// The row after the last one that was read.
    next_row: u32,
}

impl Rows {
    /// Read what comes before the rows. `None` when there are none.
    pub fn new(feed: Feed, rels: Relationships, sheet: &mut Sheet, book: &mut Book) -> Option<Rows> {
        let mut feed = tags::as_utf8(feed);
        let (root, names) = tags::root(&mut feed)?;
        let data = names.start("sheetData");
        let found = feed.until(&Finder::new(&data));
        let length = found.map_or(feed.bytes().len(), |end| end - data.len());
        let head = format!("{root}{}", String::from_utf8_lossy(&feed.bytes()[..length]));
        sheet.is_chart = root.contains("chartsheet");
        elements::read(&head, &rels, sheet, book);
        feed.advance(length);
        found?;
        let end = feed.until(&Finder::new(">"))?;
        let empty = feed.bytes()[end - 2] == b'/';
        feed.advance(end);
        let row_end = names.end("row");
        let mut rows = Rows { feed, names, root, rels, row_end, next_row: 0 };
        if empty {
            rows.finish(sheet, book);
            return None;
        }
        Some(rows)
    }

    /// What follows the rows: merged cells, conditional formats, links, …
    fn finish(&mut self, sheet: &mut Sheet, book: &mut Book) {
        let rest = std::mem::replace(&mut self.feed, Feed::whole(Vec::new())).rest();
        let tail = format!("{}{}", self.root, String::from_utf8_lossy(&rest));
        elements::read(&tail, &self.rels, sheet, book);
    }

    /// Read the next row. False at the end of the rows.
    fn row(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        loop {
            let Some(at) = memchr(b'<', self.feed.bytes()) else {
                let all = self.feed.bytes().len();
                self.feed.advance(all);
                if !self.feed.more() {
                    return false;
                }
                continue;
            };
            self.feed.advance(at);
            if self.feed.bytes().len() < 64 {
                self.feed.more();
            }
            if self.names.opens(self.feed.bytes(), "row") {
                break;
            }
            if self.names.closes(self.feed.bytes(), "sheetData") {
                return false;
            }
            self.feed.advance(1);
        }
        let Some(tag) = self.feed.until(&Finder::new(">")) else { return false };
        let mut format = RowFormat::default();
        let (mut row, mut own_format) = (self.next_row, false);
        for (name, value) in Attributes::new(&self.feed.bytes()[..tag]) {
            match name {
                b"r" => row = integer(value).and_then(|n| n.checked_sub(1)).unwrap_or(row),
                b"s" => format.xf = integer(value).unwrap_or(NO_XF),
                b"customFormat" => own_format = flag(value),
                b"ht" => format.height = number(value).filter(|h| (0.0..=2000.0).contains(h)).map(|h| h as f32),
                b"hidden" => format.hidden = flag(value),
                _ => {}
            }
        }
        if !own_format {
            format.xf = NO_XF;
        }
        self.next_row = row.saturating_add(1);
        if format != RowFormat::default() {
            sheet.grid.format_row(row, format);
        }
        let empty = self.feed.bytes()[tag - 2] == b'/';
        self.feed.advance(tag);
        if empty {
            return true;
        }
        let end = self.feed.until(&Finder::new(&self.row_end));
        let length = end.unwrap_or(self.feed.bytes().len());
        cells(&self.feed.bytes()[..length], row, &self.names, sheet, book);
        self.feed.advance(length);
        end.is_some()
    }
}

impl RowReader for Rows {
    fn read(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let mut left = PIECE;
        while left > 0 {
            let before = self.feed.position();
            if !self.row(sheet, book) {
                self.finish(sheet, book);
                return true;
            }
            left = left.saturating_sub(self.feed.position() - before);
        }
        false
    }
}

/// How the value of a cell is written.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Number,
    Shared,
    Text,
    Inline,
    Bool,
    Error,
    Date,
}

fn cells(mut text: &[u8], row: u32, names: &Names, sheet: &mut Sheet, book: &mut Book) {
    let mut next_col = 0;
    while let Some(at) = memchr(b'<', text) {
        text = &text[at..];
        if !names.opens(text, "c") {
            text = &text[1..];
            continue;
        }
        let Some(end) = memchr(b'>', text) else { return };
        let (mut col, mut xf, mut kind) = (next_col, 0, Kind::Number);
        for (name, value) in Attributes::new(&text[..=end]) {
            match name {
                b"r" => col = reference(value).map_or(col, |(_, col)| col),
                b"s" => xf = integer(value).unwrap_or(0),
                b"t" => {
                    kind = match value {
                        b"s" => Kind::Shared,
                        b"str" => Kind::Text,
                        b"inlineStr" => Kind::Inline,
                        b"b" => Kind::Bool,
                        b"e" => Kind::Error,
                        b"d" => Kind::Date,
                        _ => Kind::Number,
                    }
                }
                _ => {}
            }
        }
        next_col = col.saturating_add(1);
        let empty = text[end - 1] == b'/';
        text = &text[end + 1..];
        let mut value = Value::Blank;
        while !empty {
            let Some(at) = memchr(b'<', text) else { return };
            text = &text[at..];
            let Some(end) = memchr(b'>', text) else { return };
            let (tag, rest) = text.split_at(end + 1);
            let closed = tag[tag.len() - 2] == b'/';
            if names.closes(tag, "c") {
                text = rest;
                break;
            }
            text = rest;
            if closed {
                continue;
            }
            if names.opens(tag, "v") {
                let (inside, rest) = content(rest);
                text = rest;
                value = read_value(kind, &inside, sheet, book);
            } else if names.opens(tag, "f") {
                let (inside, rest) = content(rest);
                text = rest;
                if let Some(address) = link_formula(&inside) {
                    sheet.links.push(Link { range: Range::cell(row, col), address: Some(address), place: None, tooltip: String::new() });
                }
            } else if names.opens(tag, "is") {
                let end = memchr::memmem::find(rest, names.end("is").as_bytes()).unwrap_or(rest.len());
                let item = format!("<is>{}</is>", String::from_utf8_lossy(&rest[..end]));
                value = Value::Own(push_item(&item, names, &mut sheet.strings, &mut book.styles));
                text = &rest[end..];
            }
        }
        sheet.grid.push(row, Cell::new(col, xf, value));
    }
}

/// The text up to the next tag, and what comes after it.
fn content(text: &[u8]) -> (Cow<'_, [u8]>, &[u8]) {
    if let Some(data) = text.strip_prefix(b"<![CDATA[") {
        let end = memchr::memmem::find(data, b"]]>").unwrap_or(data.len());
        // Escaped here because everything is unescaped later.
        let raw = String::from_utf8_lossy(&data[..end]).replace('&', "&amp;");
        return (Cow::Owned(raw.into_bytes()), &data[end..]);
    }
    let end = memchr(b'<', text).unwrap_or(text.len());
    (Cow::Borrowed(&text[..end]), &text[end..])
}

fn read_value(kind: Kind, text: &[u8], sheet: &mut Sheet, book: &Book) -> Value {
    let mut own = |text: &[u8]| {
        let text = String::from_utf8_lossy(text);
        Value::Own(sheet.strings.push(&excel_escapes(unescape(&text, false))))
    };
    match kind {
        Kind::Number => match number(text) {
            Some(n) => Value::Number(n),
            None if text.trim_ascii().is_empty() => Value::Blank,
            None => own(text),
        },
        Kind::Shared => integer(text.trim_ascii()).map_or(Value::Blank, Value::Shared),
        Kind::Text | Kind::Inline => own(text),
        Kind::Bool => Value::Bool(flag(text.trim_ascii())),
        Kind::Error => std::str::from_utf8(text).ok().and_then(error_code).map_or_else(|| own(text), Value::Error),
        Kind::Date => {
            let date = std::str::from_utf8(text).ok().and_then(|text| iso_date(text, book.date1904));
            date.map_or_else(|| own(text), Value::Number)
        }
    }
}

/// The address in `HYPERLINK("https://…", …)`.
fn link_formula(formula: &[u8]) -> Option<String> {
    let rest = formula.strip_prefix(b"HYPERLINK(")?;
    let formula = unescape(std::str::from_utf8(rest).ok()?, false);
    let address = formula.strip_prefix('"')?;
    let (address, after) = address.split_once('"')?;
    // A longer expression, such as one text joined to another, is not worked out.
    (after.trim_start().starts_with([',', ')']) && is_safe_link(address)).then(|| address.to_string())
}
