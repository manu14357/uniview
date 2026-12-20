//! Workbooks of Excel 5 to 2003: `.xls` in a compound file ([MS-XLS]).

pub mod conditional;
mod art;
pub mod drawing;
mod links;
pub mod old;
mod records;
pub mod rows;
pub mod styles;
pub mod text;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use uniview_cfb::{CompoundFile, Error};
use uniview_drawing::media::PictureFile;
use uniview_drawing::List;
use uniview_text::Fonts;

use crate::book::{refused, Book, Opened, Source};
use crate::bytes::{u16_at, u32_at, Bytes};
use crate::color::PALETTE;
use crate::drawing::{Content, Drawing};
use crate::grid::{Range, Strings};
use crate::parts::Parts;
use crate::sheet::{Sheet, SheetInfo, Visibility};
use crate::strings::SharedStrings;

use records::{is_beginning, pieces, record, records, whole, EOF};
use rows::{own_records, Rows};
use text::{Encoding, Pieces};

/// Tab colours are looked up in advance in files up to this size.
const SMALL: usize = 8 << 20;

/// Where a sheet is in the stream.
#[derive(Clone, Copy, Debug)]
struct Place {
    at: usize,
    is_chart: bool,
    filter: Option<Range>,
}

struct Xls {
    stream: Rc<[u8]>,
    sheets: Vec<Place>,
    encoding: Encoding,
    art: art::Art,
}

/// Open the workbook in a compound file. `name` is its stream, `Workbook` or `Book`.
pub fn open<D: AsRef<[u8]>>(file: &CompoundFile<D>, name: &str) -> Result<(Book, Box<dyn Source>), String> {
    let stream = file.read(name).map_err(|_| refused::DAMAGED)?.into_owned();
    open_stream(stream)
}

pub fn open_stream(mut stream: Vec<u8>) -> Result<(Book, Box<dyn Source>), String> {
    let first = record(&stream, 0).filter(|r| is_beginning(r.id)).ok_or(refused::DAMAGED)?;
    let biff8 = u16_at(first.data, 0) >= 0x0600;
    records::decrypt(&mut stream, biff8).map_err(|error| match error {
        Error::Password(_) => refused::PASSWORD.to_string(),
        error => error.to_string(),
    })?;
    let mut globals = Globals::new(Encoding { biff8, code_page: 1252 });
    let book = globals.read(&stream)?;
    let art = art::Art::new(&globals.group);
    let source = Xls { stream: stream.into(), sheets: globals.places, encoding: globals.encoding, art };
    Ok((book, Box::new(source)))
}

/// What is in the first part of the stream, for all sheets.
struct Globals {
    encoding: Encoding,
    places: Vec<Place>,
    /// The drawing data that all sheets share.
    group: Vec<u8>,
    /// First sheet of each place that formulas can refer to.
    references: Vec<u16>,
    /// Names and filters, until all sheets are known.
    names: Vec<(String, Vec<u8>)>,
    filters: Vec<(usize, Vec<u8>)>,
}

impl Globals {
    fn new(encoding: Encoding) -> Globals {
        Globals { encoding, places: Vec::new(), group: Vec::new(), references: Vec::new(), names: Vec::new(), filters: Vec::new() }
    }

    fn read(&mut self, stream: &[u8]) -> Result<Book, String> {
        let mut book = Book::default();
        let list = || records(stream, 0).skip(1).take_while(|r| r.id != EOF);
        // Colours and the code page come first: other records need them.
        for r in list() {
            match r.id {
                0x42 => self.encoding.code_page = u16_at(r.data, 0),
                0x92 => palette(r.data, &mut book),
                0x896 => theme(&whole(stream, &r), &mut book),
                _ => {}
            }
        }
        for r in list() {
            self.record(stream, &r, &mut book);
        }
        if self.places.is_empty() {
            self.find_sheets(stream, &mut book);
        }
        if self.places.is_empty() {
            return Err(refused::NO_SHEETS.into());
        }
        book.styles.complete();
        self.name_places(&mut book);
        if stream.len() <= SMALL {
            for (place, sheet) in self.places.iter().zip(&mut book.sheets) {
                let start = record(stream, place.at).map_or(place.at, |r| r.end);
                let tab = own_records(stream, start).find(|r| r.id == 0x862).map(|r| u32_at(r.data, 16) & 0x7F);
                sheet.tab = tab.filter(|n| *n != 0x7F).map_or(sheet.tab, |n| book.styles.colors.indexed(n));
            }
        }
        Ok(book)
    }

    fn record(&mut self, stream: &[u8], r: &records::Record, book: &mut Book) -> Option<()> {
        let (data, encoding) = (r.data, self.encoding);
        let mut b = Bytes(data);
        match r.id {
            0x22 => book.date1904 = u16_at(data, 0) != 0,
            0x3D => book.active = u16_at(data, 10).into(),
            0x31 | 0x231 => {
                let font = styles::font(data, encoding, &book.styles.colors).unwrap_or_default();
                if book.styles.fonts.len() == 4 {
                    // Files have no font with the number 4.
                    book.styles.fonts.push(font.clone());
                }
                book.styles.fonts.push(font);
            }
            0x41E => {
                let id = b.u16()?.into();
                let code = encoding.text(&mut b, encoding.biff8)?;
                book.styles.define_format(id, &code);
            }
            0xE0 => styles::xf(data, encoding.biff8, &mut book.styles),
            0x87D => styles::extend(&whole(stream, r), &mut book.styles)?,
            0x85 => self.sheet(b, stream, book)?,
            0xFC => {
                let mut pieces = Pieces::new(pieces(stream, r));
                pieces.u32()?;
                let count = pieces.u32()?;
                let (mut table, mut units) = (Strings::default(), Vec::new());
                for _ in 0..count {
                    if pieces.rich(&mut table, &mut units).is_none() {
                        break;
                    }
                }
                book.shared = SharedStrings::complete(table);
            }
            0xEB => self.group.extend(whole(stream, r).iter()),
            0x17 if encoding.biff8 => {
                let count = b.u16()?;
                let first = |_| {
                    b.u16()?;
                    let first = b.u16()?;
                    b.u16()?;
                    Some(first)
                };
                self.references.extend((0..count).map_while(first));
            }
            0x18 | 0x218 => self.name(b)?,
            _ => {}
        }
        Some(())
    }

    /// The list of sheets is lost: take the parts that are there.
    fn find_sheets(&mut self, stream: &[u8], book: &mut Book) {
        let mut depth = 0u32;
        for r in records(stream, 0) {
            if is_beginning(r.id) {
                if depth == 0 && u16_at(r.data, 2) == 0x10 {
                    self.places.push(Place { at: r.at, is_chart: false, filter: None });
                    book.sheets.push(SheetInfo { name: format!("Sheet{}", self.places.len()), ..SheetInfo::default() });
                }
                depth += 1;
            } else if r.id == EOF {
                depth = depth.saturating_sub(1);
            }
        }
    }

    fn sheet(&mut self, mut b: Bytes, stream: &[u8], book: &mut Book) -> Option<()> {
        let at = b.u32()? as usize;
        let (state, kind) = (b.u8()?, b.u8()?);
        let name = self.encoding.text(&mut b, false)?;
        // A module of Visual Basic has nothing to show.
        if kind == 6 || record(stream, at).is_none() {
            return None;
        }
        let visibility = match state & 3 {
            0 => Visibility::Visible,
            1 => Visibility::Hidden,
            _ => Visibility::VeryHidden,
        };
        book.sheets.push(SheetInfo { name, visibility, ..SheetInfo::default() });
        self.places.push(Place { at, is_chart: kind == 2, filter: None });
        Some(())
    }

    fn name(&mut self, mut b: Bytes) -> Option<()> {
        let flags = b.u16()?;
        b.u8()?;
        let (length, size) = (usize::from(b.u8()?), usize::from(b.u16()?));
        b.u16()?;
        let sheet = usize::from(b.u16()?);
        b.take(4)?;
        let name = self.encoding.characters(&mut b, length)?;
        let formula = b.take(size)?.to_vec();
        if flags & 0x20 == 0 {
            self.names.push((name, formula));
        } else if name == "\r" {
            // Excel's own name for the list that has filter buttons.
            self.filters.push((sheet.checked_sub(1)?, formula));
        }
        Some(())
    }

    /// The sheet and range of a formula that is nothing but a reference.
    fn place(&self, formula: &[u8]) -> Option<(usize, Range)> {
        let biff8 = self.encoding.biff8;
        let mut b = Bytes(formula);
        let is_area = match b.u8()? & 0x1F {
            0x1A => false,
            0x1B => true,
            _ => return None,
        };
        let sheet = if biff8 {
            *self.references.get(usize::from(b.u16()?))?
        } else {
            b.take(10)?;
            let first = b.u16()?;
            b.u16()?;
            first
        };
        let row_bits = if biff8 { 0xFFFF } else { 0x3FFF };
        let r0 = u32::from(b.u16()? & row_bits);
        let r1 = if is_area { u32::from(b.u16()? & row_bits) } else { r0 };
        let mut col = || Some(if biff8 { u32::from(b.u16()? & 0xFF) } else { u32::from(b.u8()?) });
        let c0 = col()?;
        let c1 = if is_area { col()? } else { c0 };
        Some((sheet.into(), Range { r0, c0, r1, c1 }.checked()?))
    }

    fn name_places(&mut self, book: &mut Book) {
        for (name, formula) in &self.names {
            if let Some((sheet, range)) = self.place(formula) {
                book.name_place(name.clone(), sheet, range);
            }
        }
        for (sheet, formula) in std::mem::take(&mut self.filters) {
            let range = self.place(&formula).map(|(_, range)| range);
            if let Some(place) = self.places.get_mut(sheet) {
                place.filter = range;
            }
        }
    }
}

fn palette(data: &[u8], book: &mut Book) {
    let mut b = Bytes(data);
    let count = usize::from(b.u16().unwrap_or(0)).min(PALETTE.len());
    for slot in &mut book.styles.colors.palette[..count] {
        let Some(color) = b.u32() else { return };
        *slot = color.swap_bytes() >> 8;
    }
}

/// Newer Excel keeps the theme of the workbook in a small package.
fn theme(data: &[u8], book: &mut Book) {
    let package = data.get(16..).filter(|data| data.starts_with(b"PK"));
    let Some(parts) = package.and_then(|data| Parts::open(data.to_vec())) else { return };
    let name = parts.names().find(|name| name.ends_with("theme1.xml")).map(str::to_string);
    if let Some(tree) = name.and_then(|name| parts.tree(&name)) {
        book.styles.colors.theme = crate::xlsx::styles::theme_colors(Some(&tree));
    }
}

impl Source for Xls {
    fn sheet(&mut self, index: usize, book: &mut Book) -> Opened {
        let mut sheet = Sheet::default();
        let Some(place) = self.sheets.get(index) else { return (sheet, None) };
        if place.is_chart {
            return (Sheet { is_chart: true, ..sheet }, None);
        }
        let mut rows = Rows::new(self.stream.clone(), place, self.encoding);
        rows.start(&mut sheet, book);
        (sheet, Some(Box::new(rows)))
    }

    fn draw(&self, drawing: &Drawing, size: (f32, f32), book: &Book, fonts: &mut Fonts) -> List {
        match &drawing.content {
            Content::Old(shape) => self.art.draw(shape, size, &book.styles, fonts),
            _ => List::new(),
        }
    }

    fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.art.picture(number)
    }
}
