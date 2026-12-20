//! Workbooks that Excel 2003 and many other programs write as a single file
//! of XML, mostly under the name `.xls`
//! (`urn:schemas-microsoft-com:office:spreadsheet`).

mod cell;
mod rows;
pub mod styles;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::ops::Range as Span;
use std::rc::Rc;

use memchr::memmem::{find, find_iter};

use crate::book::{refused, Book, Opened, Source};
use crate::color::Color;
use crate::ods::scan;
use crate::sheet::{Sheet, SheetInfo, Visibility};
use crate::tags::integer;

use rows::{attribute, Rows};

struct Workbook {
    text: Rc<String>,
    sheets: Vec<Span<usize>>,
    styles: Rc<HashMap<String, u32>>,
}

/// Whether a text is such a workbook, also one in UTF-16.
pub fn is_workbook(data: &[u8]) -> bool {
    let start: Vec<u8> = data.iter().copied().take(8192).filter(|b| *b != 0).collect();
    find(&start, b"urn:schemas-microsoft-com:office:spreadsheet").is_some() && find(&start, b"Workbook").is_some()
}

pub fn open(data: Vec<u8>) -> Result<(Book, Box<dyn Source>), String> {
    let text = uniview_opc::xml::decode(data.into()).into_owned();
    let mut book = Book::default();
    let (mut styles, mut sheets) = (HashMap::new(), Vec::new());
    let (mut at, end) = (0, text.len());
    while let Some(tag) = scan::tag(&text, at, end) {
        at = tag.end;
        if tag.closing {
            continue;
        }
        match tag.name(&text) {
            "Styles" => {
                at = scan::element_end(&text, &tag, end);
                styles = styles::read(&text[tag.start..at], &mut book.styles);
            }
            "ExcelWorkbook" => {
                at = scan::element_end(&text, &tag, end);
                let options = &text[tag.start..at];
                book.date1904 = option(options, "Date1904").is_some();
                book.active = option(options, "ActiveSheet").and_then(|n| n.parse().ok()).unwrap_or(0);
            }
            "Worksheet" => {
                if !tag.empty {
                    let close = format!("</{}>", tag.full_name(&text));
                    at = find(&text.as_bytes()[at..], close.as_bytes()).map_or(end, |length| at + length + close.len());
                }
                let mut info = SheetInfo { name: attribute(&text, &tag, "Name").unwrap_or_default(), ..SheetInfo::default() };
                let options = sheet_options(&text[tag.start..at]);
                info.visibility = match option(options, "Visible") {
                    Some("SheetHidden") => Visibility::Hidden,
                    Some("SheetVeryHidden") => Visibility::VeryHidden,
                    _ => Visibility::Visible,
                };
                let tab = option(options, "TabColorIndex").and_then(|n| n.parse().ok());
                info.tab = tab.map_or(Color::Auto, |n| book.styles.colors.indexed(n));
                book.sheets.push(info);
                sheets.push(tag.start..at);
            }
            _ => {}
        }
    }
    if sheets.is_empty() {
        return Err(refused::NO_SHEETS.into());
    }
    book.styles.complete();
    Ok((book, Box::new(Workbook { text: text.into(), sheets, styles: styles.into() })))
}

/// The text in an element such as `<ActiveSheet>1</ActiveSheet>`, empty for `<FreezePanes/>`.
fn option<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    find_iter(text.as_bytes(), name.as_bytes()).find_map(|at| {
        let prefix = text[..at].rsplit('<').next().filter(|prefix| prefix.len() < at)?;
        let after = &text[at + name.len()..];
        if !(prefix.is_empty() || prefix.ends_with(':')) || !after.starts_with(['>', '/', ' ']) {
            return None;
        }
        let inside = after.split_once('>').map_or("", |(_, inside)| inside);
        Some(inside.split('<').next().unwrap_or("").trim())
    })
}

/// How a sheet is seen, which is written behind its rows.
fn sheet_options(sheet: &str) -> &str {
    let name = "WorksheetOptions";
    let Some(end) = sheet.rfind("WorksheetOptions>") else { return "" };
    sheet[..end].rfind(name).map_or("", |start| &sheet[start + name.len()..end])
}

impl Source for Workbook {
    fn sheet(&mut self, index: usize, book: &mut Book) -> Opened {
        let mut sheet = Sheet { pixel_widths: true, merges_look_alike: true, default_width: Some(64.0), ..Sheet::default() };
        let Some(place) = self.sheets.get(index).cloned() else { return (sheet, None) };
        let options = sheet_options(&self.text[place.clone()]);
        let has = |name: &str| option(options, name).is_some();
        let count = |name: &str| option(options, name).and_then(|n| integer(n.as_bytes())).unwrap_or(0);
        sheet.tab = book.sheets.get(index).map_or(Color::Auto, |info| info.tab);
        sheet.view.gridlines = !has("DoNotDisplayGridlines");
        sheet.view.headings = !has("DoNotDisplayHeadings");
        sheet.view.right_to_left = has("DisplayRightToLeft");
        sheet.view.zeros = !has("DoNotDisplayZeros");
        if has("FreezePanes") {
            sheet.view.frozen = (count("SplitHorizontal"), count("SplitVertical"));
        }
        let rows = Rows::new(self.text.clone(), place, self.styles.clone(), &mut sheet, book);
        (sheet, Some(Box::new(rows)))
    }
}
