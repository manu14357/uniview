//! One sheet of an `.xls` file, read a few thousand records at a time.

use std::rc::Rc;

use crate::book::Book;
use crate::bytes::{rk, u16_at, u32_at, Bytes};
use crate::formula::{error_text, NUM};
use crate::grid::{Cell, Range, RowFormat, Value, NO_XF};
use crate::sheet::{Columns, Comment, Filter, RowReader, Sheet};

use super::drawing::{self, Object, ShapeText};
use super::records::{is_beginning, pieces, record, records, whole, Record, EOF};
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
    notes: Vec<(u16, Comment)>,
    /// The range with filter buttons, and the columns that are filtered.
    filter: Option<Range>,
    filtered: Vec<u32>,
    rules: i32,
}

impl Rows {
    pub(super) fn new(stream: Rc<[u8]>, place: &Place, encoding: Encoding) -> Rows {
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
            notes: Vec::new(),
            filter: place.filter,
            filtered: Vec::new(),
            rules: 0,
        }
    }

    /// What is in front of the first cells: sizes, columns, and how the sheet is seen.
    pub fn start(&mut self, sheet: &mut Sheet, book: &mut Book) {
        let stream = self.stream.clone();
        // These are written behind the cells, but the first screen needs them.
        for r in own_records(&stream, self.at).filter(|r| is_needed_early(r.id)) {
            self.record(&r, sheet, book);
        }
        for r in records(&stream, self.at) {
            let is_cell = matches!(r.id, 0x208 | 0x201 | 0x203..=0x205 | 0x27E | 0xBD | 0xBE | 0xFD | 0x06 | 0xD6 | EOF);
            if is_cell || is_beginning(r.id) {
                break;
            }
            if !is_needed_early(r.id) {
                self.record(&r, sheet, book);
            }
            self.at = r.end;
        }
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
            0x5D => {
                self.objects.push(Object { kind: u16_at(data, 4), id: u16_at(data, 6), ..Object::default() });
                // The drawing may go on behind it without a record of its own.
                let more = pieces(&self.stream, r).split_off(1);
                self.drawing.extend(more.concat());
            }
            0x1B6 => {
                let (text, more) = shape_text(data, pieces(&self.stream, r).split_off(1), self.encoding);
                self.drawing.extend(more.concat());
                self.objects.last_mut()?.text = text.map(Rc::new);
            }
            0x1C => self.note(b, sheet)?,
            _ => {}
        }
        Some(())
    }

    /// The value in a record of one cell; `None` when it comes later.
    fn value(&mut self, r: &Record, mut b: Bytes, place: (u32, u32, u32), sheet: &mut Sheet) -> Option<Value> {
        Some(match r.id {
            0x203 => number(b.f64()?),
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
                    _ => number(Bytes(result).f64()?),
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
            let Some(text) = self.objects.iter().find(|of| of.id == id).and_then(|of| of.text.as_ref()) else { continue };
            let text = &text.text;
            // Excel writes the author into the text as well.
            let without = text.strip_prefix(&note.author).and_then(|text| text.strip_prefix(':'));
            note.text = without.filter(|_| !note.author.is_empty()).unwrap_or(text).trim_start().to_string();
            sheet.comments.push(note);
        }
        if let Some(range) = self.filter.take() {
            sheet.filters.push(Filter { range, active: std::mem::take(&mut self.filtered), hidden: Vec::new() });
        }
        drawing::read(&self.drawing, std::mem::take(&mut self.objects), &mut sheet.drawings);
        sheet.conditionals.retain(|group| !group.rules.is_empty());
    }
}

/// The text of a shape from its record `TxO` and those that continue it, and
/// the ones among these that belong to the drawing again.
fn shape_text<'a>(data: &[u8], mut more: Vec<&'a [u8]>, encoding: Encoding) -> (Option<ShapeText>, Vec<&'a [u8]>) {
    let (mut left, mut sizes) = (usize::from(u16_at(data, 10)), usize::from(u16_at(data, 12)));
    if left == 0 {
        return (None, more);
    }
    let (mut text, mut used) = (String::new(), 0);
    for piece in &more {
        if left == 0 {
            break;
        }
        let width = if encoding.biff8 && piece.first().is_some_and(|flags| flags & 1 != 0) { 2 } else { 1 };
        let count = (piece.len().saturating_sub(usize::from(encoding.biff8)) / width).min(left);
        let Some(part) = encoding.characters(&mut Bytes(piece), count) else { break };
        text += &part;
        left -= count;
        used += 1;
    }
    let mut fonts = Vec::new();
    for piece in more.iter().skip(used) {
        if sizes == 0 {
            break;
        }
        let mut b = Bytes(piece);
        while let (Some(at), Some(font), Some(_)) = (b.u16(), b.u16(), b.u32()) {
            fonts.push((at, font));
        }
        sizes = sizes.saturating_sub(piece.len());
        used += 1;
    }
    fonts.pop(); // the last one only says where the text ends
    let flags = u16_at(data, 0);
    let (across, down) = ((flags >> 1 & 7) as u8, (flags >> 4 & 7) as u8);
    let runs = runs_of(&text, &fonts);
    (Some(ShapeText { text, across, down, turned: u16_at(data, 2), runs }), more.split_off(used.min(more.len())))
}

/// What Excel shows for a number that is none.
pub fn number(n: f64) -> Value {
    if n.is_finite() { Value::Number(n) } else { Value::Error(NUM) }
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
                // A chart stands behind the record of its shape.
                if let Some(object) = self.objects.last_mut().filter(|_| self.inner == 0) {
                    object.chart.get_or_insert(r.at);
                }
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
