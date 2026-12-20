//! Workbooks of Excel 5 to 2003: `.xls` in a compound file ([MS-XLS]).

pub mod conditional;
mod art;
mod chart;
pub mod drawing;
mod links;
pub mod old;
mod records;
mod references;
pub mod rows;
pub mod styles;
pub mod text;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use uniview_cfb::{CompoundFile, Error};
use uniview_drawing::media::PictureFile;
use uniview_drawing::List;
use uniview_text::Fonts;

use crate::book::{refused, Book, Opened, Source};
use crate::bytes::{u16_at, u32_at, Bytes};
use crate::chart_cells::{filled, missing, Answers};
use crate::color::PALETTE;
use crate::drawing::{Anchor, Content, Drawing};
use crate::grid::{Range, Strings};
use crate::parts::Parts;
use crate::sheet::{Sheet, SheetInfo, Visibility};
use crate::strings::SharedStrings;

use records::{is_beginning, pieces, record, records, whole, EOF};
use references::References;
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
    references: References,
    art: art::Art,
    /// Charts as newer files write them, by the place where they begin.
    charts: RefCell<HashMap<usize, String>>,
}

/// Open the workbook in a compound file. `name` is its stream, `Workbook` or `Book`.
pub fn open<D: AsRef<[u8]>>(file: &CompoundFile<D>, name: &str, password: Option<&str>) -> Result<(Book, Box<dyn Source>), String> {
    let stream = file.read(name).map_err(|_| refused::DAMAGED)?.into_owned();
    open_stream(stream, password)
}

pub fn open_stream(mut stream: Vec<u8>, password: Option<&str>) -> Result<(Book, Box<dyn Source>), String> {
    let first = record(&stream, 0).filter(|r| is_beginning(r.id)).ok_or(refused::DAMAGED)?;
    let biff8 = u16_at(first.data, 0) >= 0x0600;
    records::decrypt(&mut stream, biff8, password).map_err(|error| match error {
        Error::Password(_) => refused::password(password).to_string(),
        error => error.to_string(),
    })?;
    let mut globals = Globals::new(Encoding { biff8, code_page: 1252 });
    let book = globals.read(&stream)?;
    let art = art::Art::new(&globals.group);
    let source = Xls {
        stream: stream.into(),
        sheets: globals.places,
        encoding: globals.encoding,
        references: globals.references,
        art,
        charts: RefCell::default(),
    };
    Ok((book, Box::new(source)))
}

/// What is in the first part of the stream, for all sheets.
struct Globals {
    encoding: Encoding,
    places: Vec<Place>,
    /// The drawing data that all sheets share.
    group: Vec<u8>,
    references: References,
    /// Names and filters, until all sheets are known.
    names: Vec<(String, Vec<u8>)>,
    filters: Vec<(usize, Vec<u8>)>,
}

impl Globals {
    fn new(encoding: Encoding) -> Globals {
        Globals { encoding, places: Vec::new(), group: Vec::new(), references: References { sheets: Vec::new(), biff8: encoding.biff8 }, names: Vec::new(), filters: Vec::new() }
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
                self.references.sheets.extend((0..count).map_while(first));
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

    fn name_places(&mut self, book: &mut Book) {
        for (name, formula) in &self.names {
            if let Some((sheet, range)) = self.references.place(formula) {
                book.name_place(name.clone(), sheet, range);
            }
        }
        for (sheet, formula) in std::mem::take(&mut self.filters) {
            let range = self.references.place(&formula).map(|(_, range)| range);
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
            let (width, height) = chart::size(&self.stream, place.at).unwrap_or((900.0, 600.0));
            let content = Content::OldChart(place.at);
            let anchor = Anchor::Fixed(0.0, 0.0, width, height);
            let drawings = vec![Drawing { anchor, content, alt: String::new(), link: None }];
            return (Sheet { is_chart: true, drawings, ..sheet }, None);
        }
        let mut rows = Rows::new(self.stream.clone(), place, self.encoding);
        rows.start(&mut sheet, book);
        (sheet, Some(Box::new(rows)))
    }

    fn draw(&self, drawing: &Drawing, size: (f32, f32), book: &Book, fonts: &mut Fonts) -> List {
        match &drawing.content {
            Content::Old(shape) => self.art.draw(shape, size, &book.styles, fonts),
            Content::OldChart(at) => {
                let charts = self.charts.borrow();
                charts.get(at).map_or_else(List::new, |chart| self.art.chart(chart, size, book.date1904, fonts))
            }
            _ => List::new(),
        }
    }

    fn asks(&self, drawing: &Drawing, book: &Book) -> Vec<String> {
        let Content::OldChart(at) = drawing.content else { return Vec::new() };
        let mut charts = self.charts.borrow_mut();
        if charts.contains_key(&at) {
            return Vec::new();
        }
        let cells = |formula: &[u8]| self.references.write(formula, book);
        let chart = chart::chart_space(&self.stream, at, self.encoding, &book.styles, &cells).unwrap_or_default();
        let missing = missing(&chart);
        charts.insert(at, chart);
        missing
    }

    fn tell(&self, drawing: &Drawing, answers: &Answers) {
        let Content::OldChart(at) = drawing.content else { return };
        if let Some(chart) = self.charts.borrow_mut().get_mut(&at) {
            *chart = filled(chart, answers);
        }
    }

    fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.art.picture(number)
    }
}
