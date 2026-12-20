//! Web pages with tables that have the name of a spreadsheet, as many web
//! programs export them, and as Excel itself saves a "web page".

mod css;
mod markup;
mod rows;
mod text;

#[cfg(test)]
mod tests;

use std::borrow::Cow;

use crate::book::{Book, Opened, Source};
use crate::sheet::{Sheet, SheetInfo};
use crate::style::Styles;

use rows::Rows;

struct Page {
    text: Option<String>,
}

/// Whether a text is a web page, or a part of one with a table.
pub fn is_page(data: &[u8]) -> bool {
    // Without the zeros of UTF-16 and the mark that the text may begin with.
    let start: Vec<u8> = data.iter().take(128 << 10).filter(|b| **b != 0).map(u8::to_ascii_lowercase).collect();
    let start = start.trim_ascii_start();
    let start = [&b"\xEF\xBB\xBF"[..], b"\xFF\xFE", b"\xFE\xFF"].iter().find_map(|mark| start.strip_prefix(*mark)).unwrap_or(start);
    let has = |text: &[u8]| memchr::memmem::find(start, text).is_some();
    start.trim_ascii_start().starts_with(b"<") && (has(b"<table") || has(b"<html") || has(b"<!doctype html") || has(b"<tr"))
}

pub fn open(data: Vec<u8>) -> (Book, Box<dyn Source>) {
    let mut text = decode(data);
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    let name = between(&text, "<x:Name>", "</x:Name>").map(|name| markup::decoded(name.trim()).into_owned());
    let name = name.filter(|name| !name.is_empty()).unwrap_or_else(|| "Sheet1".into());
    let book = Book { sheets: vec![SheetInfo { name, ..SheetInfo::default() }], styles: Styles::basic(), ..Book::default() };
    (book, Box::new(Page { text: Some(text) }))
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = memchr::memmem::find(text.as_bytes(), open.as_bytes())? + open.len();
    text[start..].split(close).next()
}

/// The text in the character set that the page names, unless it is UTF-8.
fn decode(data: Vec<u8>) -> String {
    let has_mark = data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]) || data.starts_with(&[b'<', 0]);
    let data = match String::from_utf8(data) {
        Ok(text) if !has_mark => return text,
        Ok(text) => text.into_bytes(),
        Err(error) => error.into_bytes(),
    };
    if has_mark {
        return uniview_opc::xml::decode(Cow::Owned(data)).into_owned();
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]).to_ascii_lowercase();
    let label = head.split_once("charset=").map(|(_, rest)| rest.trim_start_matches(['"', '\'']));
    let label = label.and_then(|rest| rest.split(['"', '\'', ' ', '>', ';', '/']).next()).filter(|label| *label != "utf-8");
    let named = label.and_then(|label| uniview_cfb::text::decode_label(&data, label));
    named.unwrap_or_else(|| uniview_cfb::text::decode_windows_1252(&data))
}

impl Source for Page {
    fn sheet(&mut self, _: usize, _: &mut Book) -> Opened {
        let mut sheet = Sheet { pixel_widths: true, merges_look_alike: true, default_width: Some(64.0), ..Sheet::default() };
        let text = self.text.take().unwrap_or_default();
        sheet.view.gridlines = !text.contains("<x:DoNotDisplayGridlines");
        sheet.view.right_to_left = text.contains("<x:DisplayRightToLeft");
        (sheet, Some(Box::new(Rows::new(text))))
    }
}
