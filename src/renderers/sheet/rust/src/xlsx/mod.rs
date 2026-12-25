//! Workbooks of Excel 2007 and later: `.xlsx`, `.xlsm`, `.xltx`, `.xltm`.

pub mod comments;
pub mod conditional;
pub mod drawing;
pub mod elements;
pub mod rows;
pub mod sparklines;
pub mod styles;
pub mod tables;

#[cfg(test)]
mod tests;

use uniview_drawing::media::PictureFile;
use uniview_drawing::List;
use uniview_opc::xml::Reader;
use uniview_text::Fonts;

use crate::art::Art;
use crate::book::{refused, Book, Name, Opened, Source};
use crate::chart_cells::Answers;
use crate::color::Colors;
use crate::drawing::Drawing;
use crate::grid::Range;
use crate::parts::Parts;
use crate::sheet::{Sheet, SheetInfo, Visibility};
use crate::strings::{excel_escapes, SharedStrings};
use crate::table::Table;

use comments::People;
use rows::Rows;

pub struct Xlsx {
    parts: Parts,
    /// The part of each sheet.
    sheets: Vec<String>,
    art: Art,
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
    let (book, sheets, theme_part) = read(&parts, &main)?;
    let people = People::read(&parts, &parts.rels(&main));
    Ok((book, Box::new(Xlsx { parts, sheets, art: Art::new(theme_part), people })))
}

/// The workbook without its sheets, the part of each of them and that of the
/// theme. `main` is the main part.
pub fn read(parts: &Parts, main: &str) -> Result<(Book, Vec<String>, String), String> {
    let rels = parts.rels(main);
    let mut book = Book::default();
    let mut sheets = Vec::new();
    let text = parts.xml(main).unwrap_or_default();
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
                    let name = excel_escapes(tag.attr("name").unwrap_or_default()).into_owned();
                    book.sheets.push(SheetInfo { name, visibility, ..SheetInfo::default() });
                    sheets.push(part);
                }
            }
            "oleSize" => book.shown = tag.attr("ref").and_then(|text| Range::parse(&text)),
            "definedNames" => {
                while let Some(tag) = reader.child(2) {
                    let Some(name) = tag.attr("name") else { continue };
                    let sheet = tag.int("localSheetId").and_then(|n| usize::try_from(n).ok());
                    book.names.push(Name { name: name.into_owned(), place: reader.text().into_owned(), sheet });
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
    let theme_part = of("theme", "xl/theme/theme1.xml");
    let theme = parts.tree(&theme_part);
    let colors = Colors { theme: styles::theme_colors(theme.as_ref()), ..Colors::default() };
    book.styles = styles::read(&parts.xml(&of("styles", "xl/styles.xml")).unwrap_or_default(), colors);
    book.shared = SharedStrings::new(parts.feed(&of("sharedStrings", "xl/sharedStrings.xml")));
    Ok((book, sheets, theme_part))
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
                "drawing" => drawing::read(&self.parts, target, &mut sheet.drawings),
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

    fn draw(&self, drawing: &Drawing, size: (f32, f32), book: &Book, fonts: &mut Fonts) -> List {
        self.art.draw(&self.parts, drawing, size, book.date1904, fonts)
    }

    fn tables(&self) -> Vec<(usize, Table)> {
        let mut found = Vec::new();
        for (index, part) in self.sheets.iter().enumerate() {
            let mut sheet = Sheet::default();
            for rel in self.parts.rels(part).iter().filter(|rel| rel.kind == "table") {
                if let Some(text) = rel.part().and_then(|part| self.parts.xml(part)) {
                    tables::read(&text, &mut sheet);
                }
            }
            found.extend(sheet.tables.into_iter().map(|table| (index, table)));
        }
        found
    }

    fn asks(&self, drawing: &Drawing, _book: &Book) -> Vec<String> {
        self.art.asks(&self.parts, drawing)
    }

    fn tell(&self, drawing: &Drawing, answers: &Answers) {
        self.art.tell(&self.parts, drawing, answers);
    }

    fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.art.picture(&self.parts, number)
    }
}
