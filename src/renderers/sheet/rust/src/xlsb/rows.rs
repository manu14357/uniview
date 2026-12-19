//! One sheet of an `.xlsb` file, read a few thousand records at a time.

use uniview_opc::relationships::is_safe_link;
use uniview_opc::Relationships;

use crate::book::Book;
use crate::bytes::{rk, Bytes};
use crate::grid::{Cell, RowFormat, Strings, Value, MAX_COLS, MAX_ROWS, NO_XF};
use crate::parts::Feed;
use crate::sheet::{Columns, Filter, Link, RowReader, Sheet};
use crate::xls::{rows::number, text::runs_of};
use crate::xlsx::elements::frozen;

use super::conditional::{self, Parts};
use super::records::{next, range, text};
use super::styles::color;

/// Bytes read in one go: about a millisecond's worth.
const PIECE: usize = 256 << 10;

/// Lists in a sheet are cut after this many entries.
const MOST: usize = 1 << 20;

/// The records around the rows.
const ROWS_BEGIN: u16 = 0x91;
const ROWS_END: u16 = 0x92;

pub struct Rows {
    feed: Feed,
    /// Behind the rows, some numbers of cell records mean other things.
    in_rows: bool,
    place: Place,
    rest: Rest,
}

impl Rows {
    /// Read what comes before the rows.
    pub fn new(feed: Feed, rels: Relationships, sheet: &mut Sheet, book: &mut Book) -> Rows {
        let mut rows = Rows { feed, in_rows: false, place: Place::default(), rest: Rest { rels, ..Rest::default() } };
        while rows.step(sheet, book).is_some_and(|id| id != ROWS_BEGIN) {}
        sheet.sort_columns();
        rows
    }

    /// Read one record. `None` when there are no more.
    fn step(&mut self, sheet: &mut Sheet, book: &mut Book) -> Option<u16> {
        loop {
            let mut rest = Bytes(self.feed.bytes());
            if let Some((id, data)) = next(&mut rest) {
                match id {
                    ROWS_BEGIN | ROWS_END => self.in_rows = id == ROWS_BEGIN,
                    0..=0x12 | 0x3E if self.in_rows => {
                        self.place.cell(id, data, sheet);
                    }
                    _ => {
                        self.rest.record(id, data, sheet, book);
                    }
                }
                let used = self.feed.bytes().len() - rest.0.len();
                self.feed.advance(used);
                return Some(id);
            }
            if !self.feed.more() {
                return None;
            }
        }
    }
}

impl RowReader for Rows {
    fn read(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let stop = self.feed.position() + PIECE;
        while self.feed.position() < stop {
            if self.step(sheet, book).is_none() {
                sheet.filters.extend(self.rest.filter.take());
                sheet.conditionals.retain(|group| !group.rules.is_empty());
                return true;
            }
        }
        false
    }
}

/// Where the next cell goes.
#[derive(Default)]
struct Place {
    row: u32,
    col: u32,
}

impl Place {
    fn cell(&mut self, id: u16, mut b: Bytes, sheet: &mut Sheet) -> Option<()> {
        if id == 0 {
            self.row = b.u32()?;
            self.col = 0;
            let (xf, height) = (b.u32()?, b.u16()?);
            b.u8()?;
            let flags = b.u8()?;
            let format = RowFormat {
                height: (flags & 0x20 != 0).then(|| f32::from(height) / 20.0),
                hidden: flags & 0x10 != 0,
                xf: if flags & 0x40 != 0 { xf } else { NO_XF },
            };
            if format != RowFormat::default() {
                sheet.grid.format_row(self.row, format);
            }
            return Some(());
        }
        // The short form of a cell stands to the right of the one before.
        let short = (0x0C..=0x12).contains(&id);
        let kind = if short { id - 0x0B } else { id };
        if !short {
            self.col = b.u32()?;
        }
        let col = self.col;
        self.col = col.saturating_add(1);
        let xf = b.u32()? & 0xFF_FFFF;
        let value = match kind {
            2 => Value::Number(rk(b.u32()?)),
            3 | 0x0B => Value::Error(b.u8()?),
            4 | 0x0A => Value::Bool(b.u8()? != 0),
            5 | 9 => number(b.f64()?),
            6 | 8 => Value::Own(sheet.strings.push(&text(&mut b)?)),
            7 => Value::Shared(b.u32()?),
            0x3E => Value::Own(rich(b, &mut sheet.strings)?),
            _ => Value::Blank,
        };
        if col < MAX_COLS {
            sheet.grid.push(self.row, Cell::new(col, xf, value));
        }
        Some(())
    }
}

/// A text with the fonts of its parts.
pub fn rich(mut b: Bytes, table: &mut Strings) -> Option<u32> {
    let flags = b.u8()?;
    let text = text(&mut b)?;
    if flags & 1 == 0 {
        return Some(table.push(&text));
    }
    let count = b.u32().unwrap_or(0);
    let fonts: Vec<(u16, u16)> = (0..count).map_while(|_| Some((b.u16()?, b.u16()?))).collect();
    Some(table.push_rich(&text, runs_of(&text, &fonts)))
}

/// Reads everything but rows and cells.
#[derive(Default)]
struct Rest {
    rels: Relationships,
    /// The row and column that were in view first.
    top: (u32, u32),
    /// The list with filter buttons that is being read, and the column in it.
    filter: Option<Filter>,
    filtered: Option<u32>,
    rule: Option<Parts>,
}

impl Rest {
    fn record(&mut self, id: u16, mut b: Bytes, sheet: &mut Sheet, book: &mut Book) -> Option<()> {
        let colors = &book.styles.colors;
        match id {
            0x93 => {
                b.take(3)?;
                sheet.tab = color(&mut b, colors)?;
            }
            0x94 => sheet.claimed_rows = range(&mut b)?.r1 + 1,
            0x89 => {
                let flags = b.u16()?;
                let view = &mut sheet.view;
                view.gridlines = flags & 4 != 0;
                view.headings = flags & 8 != 0;
                view.zeros = flags & 0x10 != 0;
                view.right_to_left = flags & 0x20 != 0;
                b.u32()?;
                self.top = (b.u32()?, b.u32()?);
            }
            0x97 => {
                let (cols, rows) = (b.f64()?, b.f64()?);
                b.take(12)?;
                if b.u8()? & 3 != 0 {
                    let split = |n: f64, most: u32| n.clamp(0.0, f64::from(most)) as u32;
                    sheet.view.frozen = frozen((split(rows, MAX_ROWS), split(cols, MAX_COLS)), self.top);
                }
            }
            0x1E5 => {
                let (width, base, height, flags) = (b.u32()?, b.u16()?, b.u16()?, b.u16()?);
                sheet.default_width = (width != u32::MAX).then(|| f64::from(width) / 256.0);
                sheet.base_width = Some(f64::from(base)).filter(|n| *n > 0.0);
                sheet.default_height = Some(f32::from(height) / 20.0).filter(|h| *h <= 409.5);
                sheet.rest_hidden = flags & 2 != 0;
            }
            0x3C if sheet.columns.len() < MAX_COLS as usize => {
                let (first, last, width, xf, flags) = (b.u32()?, b.u32()?, b.u32()?, b.u32()?, b.u16()?);
                let last = last.min(MAX_COLS - 1);
                let width = Some((f64::from(width) / 256.0).min(255.0));
                if first <= last {
                    sheet.columns.push(Columns { first, last, width, hidden: flags & 1 != 0, xf });
                }
            }
            0xB0 if sheet.merges.len() < MOST => {
                // A cell alone is no merged area.
                sheet.merges.extend(range(&mut b).filter(|m| (m.r0, m.c0) != (m.r1, m.c1)));
            }
            0x1EE if sheet.links.len() < MOST => sheet.links.extend(self.link(b)),
            0xA1 => self.filter = Some(Filter { range: range(&mut b)?, active: Vec::new(), hidden: Vec::new() }),
            0xA2 => sheet.filters.extend(self.filter.take()),
            0xA3 => {
                let (col, flags) = (b.u32()?, b.u16()?);
                self.filtered = Some(col);
                if flags & 3 != 0 {
                    self.filter.as_mut()?.hidden.push(col);
                }
            }
            0xA4 => self.filtered = None,
            // Whatever is in a column of the filter says what it lets through.
            _ if self.filtered.is_some() => self.filter.as_mut()?.active.extend(self.filtered.take()),
            0x1CD if sheet.conditionals.len() < MOST => sheet.conditionals.push(conditional::group(b)?),
            0x1CF => self.rule = Parts::new(b, sheet.conditionals.last()?),
            0x1D0 => {
                let rule = self.rule.take()?.finish();
                sheet.conditionals.last_mut()?.rules.extend(rule);
            }
            _ => self.rule.as_mut()?.add(id, b, colors)?,
        }
        Some(())
    }

    fn link(&self, mut b: Bytes) -> Option<Link> {
        let range = range(&mut b)?;
        let (id, place, tooltip) = (text(&mut b)?, text(&mut b)?, text(&mut b).unwrap_or_default());
        let place = Some(place).filter(|place| !place.is_empty());
        let (address, place) = match self.rels.get(&id) {
            Some(rel) => {
                let address = rel.external().filter(|address| is_safe_link(address))?;
                (Some(place.map_or(address.to_string(), |place| format!("{address}#{place}"))), None)
            }
            None => (None, Some(place?)),
        };
        Some(Link { range, address, place, tooltip })
    }
}
