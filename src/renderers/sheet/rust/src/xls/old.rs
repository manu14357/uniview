//! Files of Excel 2 to 4: one sheet that is the whole file, without a
//! container around it. Excel 3 and 4 write their cells as Excel 5 does, so
//! only fonts and formats are read here; the records of Excel 2 are first
//! rewritten as those of Excel 3. Some programs mix both in a file.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::book::{refused, Book, Source};
use crate::bytes::{u16_at, u32_at, Bytes};
use crate::color::Color;
use crate::sheet::SheetInfo;
use crate::style::{Align, Border, Fill, Font, Horizontal, Line, Styles, Vertical, Xf, STACKED};

use super::art::Art;
use super::records::{is_beginning, record, records, FILE_PASS};
use super::references::References;
use super::rows::own_records;
use super::text::Encoding;
use super::{palette, Place, Xls};

/// Whether the file is a bare stream of records, of any version.
pub fn is_stream(data: &[u8]) -> bool {
    let first = record(data, 0).filter(|r| is_beginning(r.id) && (4..=16).contains(&r.data.len()));
    // What begins is a workbook, a sheet, a chart, a macro sheet or a workspace.
    first.is_some_and(|r| matches!(u16_at(r.data, 2), 5 | 0x10 | 0x20 | 0x40 | 0x100) && record(data, r.end).is_some())
}

pub fn open(mut stream: Vec<u8>, password: Option<&str>) -> Result<(Book, Box<dyn Source>), String> {
    let first = record(&stream, 0).ok_or(refused::DAMAGED)?;
    let kind = u16_at(first.data, 2);
    if first.id == 0x0809 {
        return super::open_stream(stream, password);
    }
    if kind == 0x100 {
        return Err("[unsupported] Workspaces of Excel 4 cannot be shown. Save it as .xlsx and open that file.".into());
    }
    let start = first.end;
    if own_records(&stream, start).any(|r| r.id == FILE_PASS) {
        return Err(refused::OLD_PASSWORD.into());
    }
    stream = as_excel_3(&stream);
    let mut book = Book { sheets: vec![SheetInfo { name: "Sheet1".into(), ..SheetInfo::default() }], ..Book::default() };
    let encoding = globals(&stream, &mut book);
    let place = Place { at: 0, is_chart: kind == 0x20, filter: None };
    let source = Xls {
        stream: stream.into(),
        sheets: vec![place],
        encoding,
        references: References::default(),
        art: Art::new(&[]),
        charts: RefCell::default(),
    };
    Ok((book, Box::new(source)))
}

fn globals(stream: &[u8], book: &mut Book) -> Encoding {
    let mut encoding = Encoding { biff8: false, code_page: 1252 };
    let start = record(stream, 0).map_or(0, |r| r.end);
    for r in own_records(stream, start) {
        match r.id {
            0x22 => book.date1904 = u16_at(r.data, 0) != 0,
            0x42 => encoding.code_page = u16_at(r.data, 0),
            0x92 => palette(r.data, book),
            _ => {}
        }
    }
    let mut formats = 0;
    for r in own_records(stream, start) {
        let styles = &mut book.styles;
        match r.id {
            0x231 => {
                let font = font(r.data, encoding, styles).unwrap_or_default();
                if styles.fonts.len() == 4 {
                    // Files have no font with the number 4.
                    styles.fonts.push(font.clone());
                }
                styles.fonts.push(font);
            }
            // Formats are known by their place in the list.
            0x1E | 0x41E => {
                let mut b = Bytes(r.data.get(if r.id == 0x1E { 0 } else { 2 }..).unwrap_or(&[]));
                styles.define_format(formats, &encoding.text(&mut b, false).unwrap_or_default());
                formats += 1;
            }
            _ => {}
        }
    }
    for r in own_records(stream, start).filter(|r| matches!(r.id, 0x243 | 0x443)) {
        xf(r.data, r.id == 0x443, &mut book.styles);
    }
    book.styles.complete();
    encoding
}

fn font(data: &[u8], encoding: Encoding, styles: &Styles) -> Option<Font> {
    let mut b = Bytes(data);
    let (height, flags, color) = (b.u16()?, b.u16()?, b.u16()?);
    Some(Font {
        name: encoding.text(&mut b, false)?.trim_end_matches('\0').into(),
        size: if height == 0 { 10.0 } else { f32::from(height) / 20.0 },
        bold: flags & 1 != 0,
        italic: flags & 2 != 0,
        underline: u8::from(flags & 4 != 0),
        strike: flags & 8 != 0,
        color: if color == 0x7FFF { Color::Auto } else { styles.colors.indexed(color.into()) },
        ..Font::default()
    })
}

/// Colours have five bits here; the last ones are those of the window.
fn color(bits: u32, styles: &Styles) -> Color {
    let index = bits & 0x1F;
    if index >= 24 { styles.colors.indexed(index + 40) } else { styles.colors.indexed(index) }
}

fn xf(data: &[u8], is_4: bool, styles: &mut Styles) {
    let at = |i: usize| data.get(i).copied().unwrap_or(0);
    let bits = at(4);
    let align = Align {
        h: Horizontal::from_number(bits & 7),
        wrap: bits & 8 != 0,
        v: if is_4 { Vertical::from_number(bits >> 4 & 3) } else { Vertical::default() },
        rotation: match if is_4 { bits >> 6 } else { 0 } { 1 => STACKED, 2 => 90, 3 => -90, _ => 0 },
        ..Align::default()
    };
    let (area, lines) = (u32::from(u16_at(data, 6)), u32_at(data, 8));
    let line = |from: u32| Line { kind: (lines >> from & 7) as u8, color: color(lines >> (from + 3), styles) };
    let border = Border { top: line(0), left: line(8), bottom: line(16), right: line(24), ..Border::default() };
    let fill = Fill::pattern((area & 0x3F) as u8, color(area >> 6, styles), color(area >> 11, styles));
    let format = styles.format(at(1).into());
    styles.fills.push(fill);
    styles.borders.push(border);
    let (fill, border) = (styles.fills.len() as u32 - 1, styles.borders.len() as u32 - 1);
    styles.xfs.push(Xf { font: at(0).into(), fill, border, format, align });
}

/// Writes the records of Excel 2 anew.
struct Rewrite {
    out: Vec<u8>,
    /// Looks of cells that name no format of the file, and their numbers.
    looks: HashMap<[u8; 3], u16>,
    formats: u16,
    /// The number of a format that has no room in the cell after it.
    long_xf: Option<u16>,
    has_formats: bool,
}

fn as_excel_3(stream: &[u8]) -> Vec<u8> {
    let count = |ids: &[u16]| records(stream, 0).filter(|r| ids.contains(&r.id)).count();
    let mut to = Rewrite {
        out: Vec::with_capacity(stream.len() * 2),
        looks: HashMap::new(),
        formats: u16::try_from(count(&[0x43, 0x243, 0x443])).unwrap_or(u16::MAX),
        long_xf: None,
        has_formats: count(&[0x1E, 0x41E]) > 0,
    };
    for r in records(stream, 0) {
        to.record(r.id, r.data);
    }
    to.out
}

impl Rewrite {
    fn put(&mut self, id: u16, parts: &[&[u8]]) {
        let length = parts.iter().map(|part| part.len()).sum::<usize>().min(0xFFFF);
        self.out.extend(id.to_le_bytes());
        self.out.extend((length as u16).to_le_bytes());
        let start = self.out.len();
        parts.iter().for_each(|part| self.out.extend(*part));
        self.out.truncate(start + length);
    }

    fn record(&mut self, id: u16, data: &[u8]) -> Option<()> {
        let mut b = Bytes(data);
        match id {
            0x09 => self.put(0x209, &[data]),
            0x00 => self.put(0x200, &[data]),
            0x25 => self.put(0x225, &[&[0, 0], data]),
            0x24 => {
                let (first, last) = (b.u8()?, b.u8()?);
                self.put(0x7D, &[&[first, 0, last, 0], &b.u16()?.to_le_bytes(), &[0xFF, 0xFF, 0, 0]]);
            }
            0x3E => {
                let mut flags = 0u8;
                for bit in [1, 2, 4, 8, 16] {
                    flags |= if b.u8()? != 0 { bit } else { 0 };
                }
                self.put(0x23E, &[&[flags, 0]]);
            }
            0x31 => self.put(0x231, &[data.get(..4)?, &[0xFF, 0x7F], &data[4..]]),
            0x45 => {
                // The colour of the font that was just written.
                let font = records(&self.out, 0).last().filter(|r| r.id == 0x231)?.at;
                self.out.get_mut(font + 8..font + 10)?.copy_from_slice(data.get(..2)?);
            }
            0x43 => {
                let (font, _, format, look) = (b.u8()?, b.u8()?, b.u8()?, b.u8()?);
                self.xf(font, format & 0x3F, look);
            }
            0x44 => self.long_xf = b.u16(),
            0x08 => {
                let edges = b.take(6)?;
                let height = b.u16()?;
                self.put(0x208, &[edges, &height.to_le_bytes(), &[0; 8]]);
            }
            0x01..=0x06 => {
                let place = b.take(4)?;
                let xf = self.look(b.take(3)?.try_into().ok()?)?.to_le_bytes();
                match id {
                    0x01 => self.put(0x201, &[place, &xf]),
                    0x02 => self.put(0x203, &[place, &xf, &f64::from(b.u16()?).to_le_bytes()]),
                    0x04 => self.put(0x204, &[place, &xf, &[b.u8()?, 0], b.0]),
                    _ => self.put(0x200 + id, &[place, &xf, b.0]),
                }
            }
            0x07 => self.put(0x207, &[&[b.u8()?, 0], b.0]),
            _ => self.put(id, &[data]),
        }
        Some(())
    }

    /// The number of the format of a cell, from the three bytes in its record.
    fn look(&mut self, bytes: [u8; 3]) -> Option<u16> {
        let [xf, format, _] = bytes;
        match xf & 0x3F {
            63 => self.long_xf.take(),
            // Without a list of formats the cell itself says how it looks.
            0 if self.formats == 0 || !self.looks.is_empty() => {
                let next = u16::try_from(self.looks.len()).ok()?;
                let known = *self.looks.entry(bytes).or_insert(next);
                if known == next && usize::from(next) + 1 == self.looks.len() {
                    self.formats = next + 1;
                    self.xf(format >> 6, format & 0x3F, bytes[2]);
                }
                Some(known)
            }
            n => Some(n.into()),
        }
    }

    fn xf(&mut self, font: u8, format: u8, look: u8) {
        // Files without formats mean those of Excel 2, which had no fractions.
        let format = if self.has_formats || format < 12 { format } else { format + 2 };
        let mut lines = [0u8; 4];
        for (bit, side) in [(0x20, 0), (0x08, 1), (0x40, 2), (0x10, 3)] {
            lines[side] = if look & bit != 0 { 24 << 3 | 1 } else { 0 };
        }
        // A shaded cell has the pattern of fine dots, black on white.
        let shade = if look & 0x80 != 0 { 17 | 24 << 6 | 25 << 11 } else { 0u16 };
        self.put(0x243, &[&[font, format, 0, 0, look & 7, 0], &shade.to_le_bytes(), &lines]);
    }
}

#[cfg(test)]
mod tests {
    use uniview_opc::testing::Random;

    use super::super::tests::stream;
    use super::*;
    use crate::grid::Value;
    use crate::sheet::Sheet;

    fn read(data: Vec<u8>) -> (Book, Sheet) {
        assert!(is_stream(&data));
        let (mut book, mut source) = crate::open::open(data, "xls", None).unwrap_or_else(|e| panic!("{e}"));
        let (mut sheet, reader) = source.sheet(0, &mut book);
        let mut reader = reader.unwrap();
        while !reader.read(&mut sheet, &mut book) {}
        (book, sheet)
    }

    fn show(book: &Book, sheet: &Sheet, row: u32, col: u32) -> String {
        let cell = sheet.grid.cell(row, col).unwrap();
        let format = &book.styles.formats[book.styles.xf(cell.xf).format as usize];
        match cell.value() {
            Value::Number(n) => format.number(n, false).text,
            Value::Own(n) => sheet.strings.get(n).to_string(),
            value => format!("{value:?}"),
        }
    }

    fn cell(row: u16, col: u16, rest: &[&[u8]]) -> Vec<u8> {
        [&row.to_le_bytes()[..], &col.to_le_bytes(), &rest.concat()].concat()
    }

    fn excel_2(with_list: bool) -> Vec<u8> {
        let mut records = vec![(0x09, vec![2, 0, 0x10, 0])];
        if with_list {
            records.push((0x1E, b"\x07General".to_vec()));
            records.push((0x1E, b"\x040.00".to_vec()));
            records.push((0x31, [&[200, 0, 1, 0][..], b"\x05Arial"].concat()));
            records.push((0x45, vec![2, 0]));
            records.push((0x43, vec![0, 0, 1, 0x80]));
        }
        let look: &[u8] = if with_list { &[0, 0, 0] } else { &[0, 2, 0x22] };
        let time: &[u8] = if with_list { &[0, 0, 0] } else { &[0, 18, 0] };
        records.extend([
            (0x24, vec![1, 2, 0, 20]),
            (0x02, cell(0, 0, &[look, &[7, 0]])),
            (0x03, cell(0, 1, &[time, &0.5f64.to_le_bytes()])),
            (0x04, cell(1, 0, &[look, b"\x02hi"])),
            (0x05, cell(1, 1, &[look, &[1, 0]])),
            (0x06, cell(2, 0, &[look, &[0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0, 0]])),
            (0x07, b"\x03yes".to_vec()),
            (0x3E, vec![0, 0, 1, 1, 1, 0, 0]),
            (0x41, vec![1, 0, 2, 0]),
            (0x0A, vec![]),
        ]);
        stream(&records)
    }

    #[test]
    fn excel_2_with_a_list_of_formats() {
        let (book, sheet) = read(excel_2(true));
        assert_eq!([(0, 0), (0, 1), (1, 0), (2, 0)].map(|(r, c)| show(&book, &sheet, r, c)), ["7.00", "0.50", "hi", "yes"]);
        assert_eq!(sheet.grid.cell(1, 1).unwrap().value(), Value::Bool(true));
        let look = book.styles.look(0, std::iter::empty());
        assert!(look.font.bold && look.is_visible());
        assert_eq!(look.font.color.rgb(), Some(0xFF0000));
        assert_eq!((sheet.columns[0].first, sheet.columns[0].last, sheet.columns[0].width), (1, 2, Some(20.0)));
        assert_eq!((sheet.view.gridlines, sheet.view.headings, sheet.view.frozen), (false, true, (2, 1)));
    }

    #[test]
    fn excel_2_whose_cells_say_how_they_look() {
        let (book, sheet) = read(excel_2(false));
        assert_eq!([show(&book, &sheet, 0, 0), show(&book, &sheet, 0, 1)], ["7.00", "12:00"]);
        assert_eq!(book.styles.xfs.len(), 2);
    }

    #[test]
    fn excel_3_and_4() {
        for (start, format, xf) in [(0x209, 0x1E, 0x243), (0x409, 0x41E, 0x443)] {
            let code = |text: &[u8]| [if format == 0x1E { &[][..] } else { &[0, 0] }, &[text.len() as u8], text].concat();
            let data = stream(&[
                (start, vec![0, 0, 0x10, 0, 0, 0]),
                (0x231, [&[200, 0, 2, 0, 0xFF, 0x7F][..], b"\x05Arial"].concat()),
                (format, code(b"General")),
                (format, code(b"0.0%")),
                (xf, vec![0, 1, 0, 0, 2, 0, 1 | 2 << 6 & 0xFF, 25 << 3, 1, 0, 0, 0]),
                (0x203, cell(0, 0, &[&[0, 0], &0.25f64.to_le_bytes()])),
                (0x204, cell(0, 1, &[&[0, 0], &[2, 0], b"hi"])),
                (if start == 0x209 { 0x206 } else { 0x406 }, cell(1, 0, &[&[0, 0], &2f64.to_le_bytes(), &[0; 4]])),
                (0x0A, vec![]),
            ]);
            let (book, sheet) = read(data);
            assert_eq!([(0, 0), (0, 1), (1, 0)].map(|(r, c)| show(&book, &sheet, r, c)), ["25.0%", "hi", "200.0%"]);
            let look = book.styles.look(0, std::iter::empty());
            assert!(look.font.italic && look.is_visible());
        }
    }

    #[test]
    fn cells_of_excel_2_in_a_file_of_excel_3() {
        let data = stream(&[
            (0x209, vec![0, 3, 0x10, 0, 0, 0]),
            (0x1E, b"\x07General".to_vec()),
            (0x1E, b"\x040.00".to_vec()),
            (0x243, vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            (0x03, cell(0, 0, &[&[0, 0, 0], &2f64.to_le_bytes()])),
            (0x04, cell(0, 1, &[&[0, 0, 0], b"\x02hi"])),
            (0x0A, vec![]),
        ]);
        let (book, sheet) = read(data);
        assert_eq!([show(&book, &sheet, 0, 0), show(&book, &sheet, 0, 1)], ["2.00", "hi"]);
    }

    #[test]
    fn what_is_refused() {
        let error = |data: Vec<u8>| crate::open::open(data, "xls", None).map(|_| ()).unwrap_err();
        assert!(error(stream(&[(0x409, vec![0, 0, 0, 1, 0, 0]), (0x0A, vec![])])).starts_with("[unsupported]"));
        assert!(error(stream(&[(0x09, vec![2, 0, 0x10, 0]), (0x2F, vec![1, 2, 3, 4])])).starts_with("[unsupported] This file has a password"));
        assert!(!is_stream(b"a,b\n1,2\n"));
    }

    #[test]
    fn damaged_files_never_stop_the_reader() {
        let mut random = Random(5);
        for list in [true, false] {
            let file = excel_2(list);
            for _ in 0..2000 {
                let damaged = random.damaged(&file);
                let Ok((mut book, mut source)) = open(damaged, None) else { continue };
                if let (mut sheet, Some(mut reader)) = source.sheet(0, &mut book) {
                    while !reader.read(&mut sheet, &mut book) {}
                }
            }
        }
    }
}
