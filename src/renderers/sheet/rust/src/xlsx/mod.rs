//! Workbooks of Excel 2007 and later: `.xlsx`, `.xlsm`, `.xltx`, `.xltm`.

pub mod comments;
pub mod conditional;
pub mod drawing;
pub mod elements;
pub mod rows;
pub mod styles;
pub mod tables;

#[cfg(test)]
mod tests;

use std::borrow::Cow;

use uniview_opc::xml::Reader;

use crate::book::{refused, Book, Opened, Source};
use crate::color::Colors;
use crate::parts::Parts;
use crate::sheet::{Sheet, SheetInfo, Visibility};
use crate::strings::SharedStrings;

use comments::People;
use rows::Rows;

pub struct Xlsx {
    pub parts: Parts,
    /// The part of each sheet.
    sheets: Vec<String>,
    /// Parts with pictures, by the number drawings use.
    images: Vec<String>,
    people: People,
}

/// Parts that belong to a Word, PowerPoint or other package.
fn is_other_package(parts: &Parts) -> bool {
    parts.names().any(|name| ["word/document", "ppt/presentation", "visio/"].iter().any(|start| name.starts_with(start)))
}

pub fn open(parts: Parts) -> Result<(Book, Box<dyn Source>), String> {
    let Some(main) = parts.main_part() else {
        let reason = if is_other_package(&parts) || !parts.contains("[Content_Types].xml") { refused::NOT_A_SHEET } else { refused::DAMAGED };
        return Err(reason.into());
    };
    if is_other_package(&parts) {
        return Err(refused::NOT_A_SHEET.into());
    }
    if main.ends_with(".bin") {
        return crate::xlsb::open(parts, &main);
    }
    let rels = parts.rels(&main);
    let mut book = Book::default();
    let mut sheets = Vec::new();
    let text = parts.xml(&main).unwrap_or_default();
    let mut reader = Reader::new(&text);
    reader.root();
    while let Some(tag) = reader.child(1) {
        match tag.name {
            "workbookPr" => book.date1904 = tag.flag("date1904").unwrap_or(false),
            "bookViews" => {
                if let Some(view) = reader.child(2) {
                    book.active = view.int("activeTab").and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
                }
            }
            "sheets" => {
                while let Some(tag) = reader.child(2) {
                    let part = tag.rel("id").and_then(|id| rels.part(&id).map(str::to_string));
                    let part = part.unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", sheets.len() + 1));
                    let visibility = match tag.attr("state").as_deref() {
                        Some("hidden") => Visibility::Hidden,
                        Some("veryHidden") => Visibility::VeryHidden,
                        _ => Visibility::Visible,
                    };
                    let name = tag.attr("name").unwrap_or_default().into_owned();
                    book.sheets.push(SheetInfo { name, visibility, ..SheetInfo::default() });
                    sheets.push(part);
                }
            }
            "definedNames" => {
                while let Some(tag) = reader.child(2) {
                    let Some(name) = tag.attr("name") else { continue };
                    book.names.push((name.into_owned(), reader.text().into_owned()));
                }
            }
            _ => {}
        }
    }
    if sheets.is_empty() {
        // The list is lost: take the sheets that are there.
        let is_sheet = |name: &&str| name.contains("worksheets/") && name.ends_with(".xml");
        sheets = parts.names().filter(is_sheet).map(str::to_string).collect();
        sheets.sort_by_key(|name| (name.len(), name.clone()));
        let name = |n| SheetInfo { name: format!("Sheet{}", n + 1), ..SheetInfo::default() };
        book.sheets = (0..sheets.len()).map(name).collect();
    }
    if sheets.is_empty() {
        return Err(if text.is_empty() { refused::DAMAGED } else { refused::NO_SHEETS }.into());
    }
    let of = |kind: &str, usual: &str| {
        let part = rels.first(kind).and_then(|r| r.part()).unwrap_or(usual);
        part.to_string()
    };
    let theme = parts.tree(&of("theme", "xl/theme/theme1.xml"));
    let colors = Colors { theme: styles::theme_colors(theme.as_ref()), ..Colors::default() };
    book.styles = styles::read(&parts.xml(&of("styles", "xl/styles.xml")).unwrap_or_default(), colors);
    book.shared = SharedStrings::new(parts.feed(&of("sharedStrings", "xl/sharedStrings.xml")));
    let people = People::read(&parts, &rels);
    Ok((book, Box::new(Xlsx { parts, sheets, images: Vec::new(), people })))
}

impl Source for Xlsx {
    fn sheet(&mut self, index: usize, book: &mut Book) -> Opened {
        let mut sheet = Sheet::default();
        let Some(part) = self.sheets.get(index) else { return (sheet, None) };
        let rels = self.parts.rels(part);
        for rel in rels.iter() {
            let Some(target) = rel.part() else { continue };
            match rel.kind.as_str() {
                "table" => {
                    if let Some(text) = self.parts.xml(target) {
                        tables::read(&text, &mut sheet);
                    }
                }
                "comments" => {
                    if let Some(text) = self.parts.xml(target) {
                        comments::read(&text, &mut sheet);
                    }
                }
                "drawing" => drawing::read(&self.parts, target, &mut self.images, &mut sheet.drawings),
                _ => {}
            }
        }
        for rel in rels.iter().filter(|rel| rel.kind == "threadedComment") {
            if let Some(text) = rel.part().and_then(|part| self.parts.xml(part)) {
                self.people.threads(&text, &mut sheet);
            }
        }
        let Some(feed) = self.parts.feed(part) else { return (sheet, None) };
        let rows = Rows::new(feed, rels, &mut sheet, book);
        (sheet, rows.map(|rows| Box::new(rows) as _))
    }

    fn image(&self, number: u32) -> Option<Cow<'_, [u8]>> {
        self.parts.read(self.images.get(number as usize)?)
    }

    fn parts(&self) -> Option<&Parts> {
        Some(&self.parts)
    }
}
