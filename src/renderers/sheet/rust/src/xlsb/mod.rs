//! Binary workbooks of Excel 2007 and later: `.xlsb` ([MS-XLSB]). The archive
//! is that of `.xlsx`, its large parts are lists of records.

mod conditional;
mod lists;
mod records;
mod rows;
mod styles;

#[cfg(test)]
mod tests;

use uniview_drawing::media::PictureFile;
use uniview_drawing::List;
use uniview_text::Fonts;

use crate::art::Art;
use crate::book::{refused, Book, Opened, Source};
use crate::bytes::{u32_at, Bytes};
use crate::chart_cells::Answers;
use crate::color::Colors;
use crate::drawing::Drawing;
use crate::grid::{Range, Strings};
use crate::parts::Parts;
use crate::sheet::{RowReader, Sheet, SheetInfo, Visibility};
use crate::strings::SharedStrings;
use crate::xlsx::comments::People;
use crate::xlsx::{drawing, styles::theme_colors};

use records::{formula, records, text};
use rows::{rich, Rows};

struct Xlsb {
    parts: Parts,
    sheets: Vec<String>,
    art: Art,
    people: People,
}

/// Open the workbook whose main part is `main`.
pub fn open(parts: Parts, main: &str) -> Result<(Book, Box<dyn Source>), String> {
    let rels = parts.rels(main);
    let mut book = Book::default();
    let mut sheets = Vec::new();
    // Names, and the sheets that formulas can refer to.
    let (mut names, mut references) = (Vec::new(), Vec::new());
    let data = parts.read(main).unwrap_or_default().into_owned();
    for (id, mut b) in records(&data) {
        match id {
            0x99 => book.date1904 = b.u32().is_some_and(|flags| flags & 1 != 0),
            0x9E => book.active = u32_at(b.0, 24) as usize,
            0x9C => {
                let Some((info, id)) = sheet_info(b) else { continue };
                let part = rels.part(&id).map(str::to_string);
                sheets.push(part.unwrap_or_else(|| format!("xl/worksheets/sheet{}.bin", sheets.len() + 1)));
                book.sheets.push(info);
            }
            0x16A => {
                let count = b.u32().unwrap_or(0);
                references.extend((0..count).map_while(|_| b.take(12)).map(|data| u32_at(data, 4)));
            }
            0x27 => names.extend(name(b)),
            _ => {}
        }
    }
    if sheets.is_empty() {
        // The list is lost: take the sheets that are there.
        let is_sheet = |name: &&str| name.contains("worksheets/sheet") && name.ends_with(".bin");
        sheets = parts.names().filter(is_sheet).map(str::to_string).collect();
        sheets.sort_by_key(|name| (name.len(), name.clone()));
        let name = |n| SheetInfo { name: format!("Sheet{}", n + 1), ..SheetInfo::default() };
        book.sheets = (0..sheets.len()).map(name).collect();
    }
    if sheets.is_empty() {
        return Err(if data.is_empty() { refused::DAMAGED } else { refused::NO_SHEETS }.into());
    }
    for (name, formula) in names {
        if let Some((sheet, range)) = place(&formula, &references) {
            book.name_place(name, sheet, range);
        }
    }
    let of = |kind: &str, usual: &str| rels.first(kind).and_then(|r| r.part()).unwrap_or(usual).to_string();
    let theme_part = of("theme", "xl/theme/theme1.xml");
    let theme = parts.tree(&theme_part);
    let colors = Colors { theme: theme_colors(theme.as_ref()), ..Colors::default() };
    book.styles = styles::read(&parts.read(&of("styles", "xl/styles.bin")).unwrap_or_default(), colors);
    book.shared = strings(&parts.read(&of("sharedStrings", "xl/sharedStrings.bin")).unwrap_or_default());
    let people = People::read(&parts, &rels);
    Ok((book, Box::new(Xlsb { parts, sheets, art: Art::new(theme_part), people })))
}

fn strings(data: &[u8]) -> SharedStrings {
    let mut table = Strings::default();
    for (_, b) in records(data).filter(|(id, _)| *id == 0x13) {
        // A damaged text keeps its place in the table.
        if rich(b, &mut table).is_none() {
            table.push("");
        }
    }
    SharedStrings::complete(table)
}

/// A sheet and the name of the relationship that leads to its part.
fn sheet_info(mut b: Bytes) -> Option<(SheetInfo, String)> {
    let visibility = match b.u32()? {
        0 => Visibility::Visible,
        1 => Visibility::Hidden,
        _ => Visibility::VeryHidden,
    };
    b.u32()?;
    let id = text(&mut b)?;
    Some((SheetInfo { name: text(&mut b)?, visibility, ..SheetInfo::default() }, id))
}

/// A name that somebody gave, with its formula.
fn name(mut b: Bytes) -> Option<(String, Vec<u8>)> {
    let is_own = b.u32()? & 0x20 != 0;
    b.take(5)?;
    let name = text(&mut b)?;
    let formula = formula(&mut b)?.to_vec();
    (!is_own).then_some((name, formula))
}

/// The sheet and range of a formula that is nothing but a reference.
fn place(formula: &[u8], references: &[u32]) -> Option<(usize, Range)> {
    let mut b = Bytes(formula);
    let is_area = match b.u8()? & 0x1F {
        0x1A => false,
        0x1B => true,
        _ => return None,
    };
    let sheet = *references.get(usize::from(b.u16()?))? as usize;
    let r0 = b.u32()?;
    let r1 = if is_area { b.u32()? } else { r0 };
    let c0 = u32::from(b.u16()? & 0x3FFF);
    let c1 = if is_area { u32::from(b.u16()? & 0x3FFF) } else { c0 };
    Some((sheet, Range { r0, c0, r1, c1 }.checked()?))
}

impl Source for Xlsb {
    fn sheet(&mut self, index: usize, book: &mut Book) -> Opened {
        let mut sheet = Sheet::default();
        let Some(part) = self.sheets.get(index) else { return (sheet, None) };
        sheet.is_chart = part.contains("chartsheets/");
        let rels = self.parts.rels(part);
        for rel in rels.iter() {
            let Some(target) = rel.part() else { continue };
            match rel.kind.as_str() {
                "table" => {
                    lists::table(&self.parts.read(target).unwrap_or_default(), &mut sheet);
                    // Its filter buttons are written as those of a sheet.
                    if let Some(feed) = self.parts.feed(target) {
                        let mut buttons = Rows::new(feed, Default::default(), &mut sheet, book);
                        while !buttons.read(&mut sheet, book) {}
                    }
                }
                "comments" => lists::notes(&self.parts.read(target).unwrap_or_default(), &mut sheet),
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
        (sheet, Some(Box::new(rows)))
    }

    fn draw(&self, drawing: &Drawing, size: (f32, f32), book: &Book, fonts: &mut Fonts) -> List {
        self.art.draw(&self.parts, drawing, size, book.date1904, fonts)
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
