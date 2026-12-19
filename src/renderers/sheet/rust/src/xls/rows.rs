//! One sheet of an `.xls` file, read a few thousand records at a time.

use std::rc::Rc;

use crate::book::Book;
use crate::bytes::{rk, u16_at, u32_at, Bytes};
use crate::formula::error_text;
use crate::grid::{Cell, Range, RowFormat, Value, NO_XF};
use crate::sheet::{Columns, Comment, Filter, RowReader, Sheet};

use super::drawing::{self, Object};
use super::records::{is_beginning, record, records, whole, Record, EOF};
use super::styles::cf_color;
use super::text::{runs_of, Encoding};
use super::{conditional, links, Place};

/// Bytes of the stream read in one go: about a millisecond's worth.
const PIECE: usize = 256 << 10;

pub struct Rows {
    stream: Rc<[u8]>,
    at: usize,
    encoding: Encoding,
    /// Parts within the sheet, such as its charts, are passed over.
    inner: u32,
    /// The formula whose text comes in a later record.
    waiting: Option<(u32, u32, u32)>,
    frozen: bool,
    drawing: Vec<u8>,
    objects: Vec<Object>,
    /// Texts of shapes, by the number of the object.
    texts: Vec<(u16, String)>,
    notes: Vec<(u16, Comment)>,
    /// The range with filter buttons, and the columns that are filtered.
    filter: Option<Range>,
    filtered: Vec<u32>,
    rules: i32,
}

impl Rows {
    pub fn new(stream: Rc<[u8]>, place: &Place, encoding: Encoding) -> Rows {
        // The part begins with a record that says so.
        let at = record(&stream, place.at).filter(|r| is_beginning(r.id)).map_or(place.at, |r| r.end);
        Rows {
            stream,
            at,
            encoding,
            inner: 0,
            waiting: None,
            frozen: false,
            drawing: Vec::new(),
            objects: Vec::new(),
            texts: Vec::new(),
            notes: Vec::new(),
            filter: place.filter,
            filtered: Vec::new(),
            rules: 0,
        }
    }

    /// What is in front of the first cells: sizes, columns, and how the sheet is seen.
    pub fn start(&mut self, sheet: &mut Sheet, book: &mut Book) {
        let stream = self.stream.clone();
        for r in records(&stream, self.at) {
            let is_cell = matches!(r.id, 0x208 | 0x201 | 0x203..=0x205 | 0x27E | 0xBD | 0xBE | 0xFD | 0x06 | 0xD6 | EOF);
            if is_cell || is_beginning(r.id) {
                break;
            }
            if !is_needed_early(r.id) {
                self.record(&r, sheet, book);
            }
        }
        // These are written behind the cells, but the first screen needs them.
        for r in own_records(&stream, self.at).filter(|r| is_needed_early(r.id)) {
            self.record(&r, sheet, book);
        }
        let first = records(&stream, self.at).find(|r| matches!(r.id, 0x208 | EOF) || is_beginning(r.id) || r.id == 0x203);
        self.at = first.map_or(self.at, |r| r.at).max(self.at);
        sheet.sort_columns();
    }

    fn record(&mut self, r: &Record, sheet: &mut Sheet, book: &mut Book) -> Option<()> {
        let data = r.data;
        let mut b = Bytes(data);
        match r.id {
            0x200 => {
                let rows = if self.encoding.biff8 { u32_at(data, 4) } else { u16_at(data, 2).into() };
                sheet.claimed_rows = rows.min(65_536);
            }
            0x55 => sheet.base_width = Some(f64::from(b.u16()?)),
            0x99 => sheet.default_width = Some(f64::from(b.u16()?) / 256.0),
            0x225 => {
                let (flags, height) = (b.u16()?, b.u16()?);
                sheet.default_height = Some(f32::from(height & 0x7FFF) / 20.0);
                sheet.rest_hidden = flags & 2 != 0;
            }
            0x7D => {
                let (first, last, width, xf, flags) = (b.u16()?, b.u16()?, b.u16()?, b.u16()?, b.u16()?);
                sheet.columns.push(Columns {
                    first: first.into(),
                    last: last.min(255).into(),
                    width: Some(f64::from(width) / 256.0),
                    hidden: flags & 1 != 0,
                    xf: xf.into(),
                });
            }
            0x208 => row_format(b, sheet)?,
            0x201 | 0x203 | 0x204 | 0x205 | 0x27E | 0xFD | 0xD6 | 0x06 | 0x206 | 0x406 => {
                let place @ (row, col, xf) = (b.u16()?.into(), b.u16()?.into(), b.u16()?.into());
                let value = self.value(r, b, place, sheet)?;
                sheet.grid.push(row, Cell::new(col, xf, value));
            }
            0xBD => {
                let (row, mut col) = (b.u16()?.into(), b.u16()?.into());
                while b.0.len() >= 6 {
                    let (xf, n) = (b.u16()?, b.u32()?);
                    sheet.grid.push(row, Cell::new(col, xf.into(), Value::Number(rk(n))));
                    col += 1;
                }
            }
            0xBE => {
                let (row, mut col) = (b.u16()?.into(), b.u16()?.into());
                while b.0.len() >= 4 {
                    sheet.grid.push(row, Cell::new(col, b.u16()?.into(), Value::Blank));
                    col += 1;
                }
            }
            0x207 => {
                let (row, col, xf) = self.waiting.take()?;
                let data = whole(&self.stream, r);
                let text = self.encoding.text(&mut Bytes(&data), true)?;
                sheet.grid.push(row, Cell::new(col, xf, Value::Own(sheet.strings.push(&text))));
            }
            0xE5 => {
                let count = b.u16()?;
                let merges = (0..count).map_while(|_| links::range(&mut b));
                // A cell alone is no merged area.
                sheet.merges.extend(merges.filter(|m| (m.r0, m.c0) != (m.r1, m.c1)));
            }
            0x23E => {
                let flags = b.u16()?;
                let view = &mut sheet.view;
                view.gridlines = flags & 2 != 0;
                view.headings = flags & 4 != 0;
                view.zeros = flags & 0x10 != 0;
                view.right_to_left = flags & 0x40 != 0;
                self.frozen = flags & 8 != 0;
            }
            0x41 if self.frozen => {
                let (cols, rows) = (b.u16()?, b.u16()?);
                sheet.view.frozen = (rows.into(), cols.into());
            }
            0x862 => {
                let color = u32_at(data, 16) & 0x7F;
                if color != 0x7F {
                    sheet.tab = book.styles.colors.indexed(color);
                }
                let better = data.get(24..).and_then(|data| cf_color(&mut Bytes(data), &book.styles.colors));
                sheet.tab = better.unwrap_or(sheet.tab);
            }
            0x1B8 => sheet.links.extend(links::read(&whole(&self.stream, r))),
            0x800 => links::tooltip(data, &mut sheet.links)?,
            0x9E => self.filtered.push(b.u16()?.into()),
            0x1B0 => sheet.conditionals.extend(conditional::group(data)),
            0x879 => sheet.conditionals.extend(conditional::group12(data)),
            0x1B1 | 0x87A => {
                let group = sheet.conditionals.last_mut()?;
                self.rules += 1;
                let data = whole(&self.stream, r);
                let rule = match r.id {
                    0x1B1 => conditional::rule(&data, group, self.rules, self.encoding, &mut book.styles),
                    _ => conditional::rule12(&data, group, self.encoding, &mut book.styles),
                };
                group.rules.extend(rule);
            }
            0xEC => self.drawing.extend(whole(&self.stream, r).iter()),
            0x5D => self.objects.push(Object { kind: u16_at(data, 4), id: u16_at(data, 6) }),
            0x1B6 => {
                let length = usize::from(u16_at(data, 10));
                let text = record(&self.stream, r.end).filter(|_| length > 0)?;
                let text = self.encoding.characters(&mut Bytes(text.data), length)?;
                self.texts.push((self.objects.last()?.id, text));
            }
            0x1C => self.note(b, sheet)?,
            _ => {}
        }
        Some(())
    }

    /// The value in a record of one cell; `None` when it comes later.
    fn value(&mut self, r: &Record, mut b: Bytes, place: (u32, u32, u32), sheet: &mut Sheet) -> Option<Value> {
        Some(match r.id {
            0x203 => Value::Number(b.f64()?),
            0x27E => Value::Number(rk(b.u32()?)),
            0xFD => Value::Shared(b.u32()?),
            0x205 => {
                let (value, is_error) = (b.u8()?, b.u8()? != 0);
                if is_error { Value::Error(value) } else { Value::Bool(value != 0) }
            }
            0x204 => Value::Own(sheet.strings.push(&self.encoding.text(&mut b, true)?)),
            0xD6 => {
                let text = self.encoding.text(&mut b, true)?;
                let fonts: Vec<(u16, u16)> = if self.encoding.biff8 {
                    let count = b.u16().unwrap_or(0);
                    (0..count).map_while(|_| Some((b.u16()?, b.u16()?))).collect()
                } else {
                    let count = b.u8().unwrap_or(0);
                    (0..count).map_while(|_| Some((b.u8()?.into(), b.u8()?.into()))).collect()
                };
                Value::Own(sheet.strings.push_rich(&text, runs_of(&text, &fonts)))
            }
            0x06 | 0x206 | 0x406 => {
                let result = b.take(8)?;
                self.waiting = None;
                match (result[6], result[7], result[0]) {
                    (0xFF, 0xFF, 0) => {
                        self.waiting = Some(place);
                        return None;
                    }
                    (0xFF, 0xFF, 1) => Value::Bool(result[2] != 0),
                    (0xFF, 0xFF, 2) if !error_text(result[2]).is_empty() => Value::Error(result[2]),
                    (0xFF, 0xFF, _) => Value::Own(sheet.strings.push("")),
                    _ => Value::Number(Bytes(result).f64()?),
                }
            }
            _ => Value::Blank,
        })
    }

    fn note(&mut self, mut b: Bytes, sheet: &mut Sheet) -> Option<()> {
        let (row, col) = (b.u16()?.into(), b.u16()?.into());
        if self.encoding.biff8 {
            b.u16()?;
            let id = b.u16()?;
            let author = self.encoding.text(&mut b, true).unwrap_or_default();
            self.notes.push((id, Comment { row, col, author, text: String::new() }));
            return Some(());
        }
        // A long text comes in several records; the others have no cell.
        let length = usize::from(b.u16()?);
        let text = self.encoding.narrow(&b.0[..length.min(b.0.len())]);
        if row == 0xFFFF {
            sheet.comments.last_mut()?.text += &text;
        } else {
            sheet.comments.push(Comment { row, col, author: String::new(), text });
        }
        Some(())
    }

    fn finish(&mut self, sheet: &mut Sheet) {
        for (id, mut note) in self.notes.drain(..) {
            let Some((_, text)) = self.texts.iter().find(|(of, _)| *of == id) else { continue };
            // Excel writes the author into the text as well.
            let without = text.strip_prefix(&note.author).and_then(|text| text.strip_prefix(':'));
            note.text = without.filter(|_| !note.author.is_empty()).unwrap_or(text).trim_start().to_string();
            sheet.comments.push(note);
        }
        if let Some(range) = self.filter.take() {
            sheet.filters.push(Filter { range, active: std::mem::take(&mut self.filtered), hidden: Vec::new() });
        }
        drawing::read(&self.drawing, &self.objects, &mut sheet.drawings);
        sheet.conditionals.retain(|group| !group.rules.is_empty());
    }
}

/// Records behind the cells that are read before them: the window, its frozen
/// rows, merged areas and the tab.
fn is_needed_early(id: u16) -> bool {
    matches!(id, 0x23E | 0x41 | 0xE5 | 0x862)
}

fn row_format(mut b: Bytes, sheet: &mut Sheet) -> Option<()> {
    let row = b.u16()?.into();
    b.take(4)?;
    let height = b.u16()?;
    b.take(4)?;
    let (flags, xf) = (b.u16()?, b.u16().unwrap_or(0));
    let format = RowFormat {
        height: (height & 0x8000 == 0).then(|| f32::from(height & 0x7FFF) / 20.0),
        hidden: flags & 0x20 != 0,
        xf: if flags & 0x80 != 0 { u32::from(xf & 0xFFF) } else { NO_XF },
    };
    if format != RowFormat::default() {
        sheet.grid.format_row(row, format);
    }
    Some(())
}

/// The records of one part of the stream without the parts inside of it.
pub fn own_records(stream: &[u8], at: usize) -> impl Iterator<Item = Record<'_>> {
    let mut inner = 0u32;
    records(stream, at)
        .map_while(move |r| {
            if is_beginning(r.id) {
                inner += 1;
            } else if r.id == EOF {
                inner = inner.checked_sub(1)?;
            } else if inner == 0 {
                return Some(Some(r));
            }
            Some(None)
        })
        .flatten()
}

impl RowReader for Rows {
    fn read(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let stream = self.stream.clone();
        let stop = self.at + PIECE;
        while self.at < stop {
            let Some(r) = record(&stream, self.at) else {
                self.finish(sheet);
                return true;
            };
            self.at = r.end;
            if is_beginning(r.id) {
                self.inner += 1;
            } else if r.id == EOF {
                if self.inner == 0 {
                    self.finish(sheet);
                    return true;
                }
                self.inner -= 1;
            } else if self.inner == 0 && !is_needed_early(r.id) {
                self.record(&r, sheet, book);
            }
        }
        false
    }
}
