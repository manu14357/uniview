//! A block of cells as the page draws it: texts that are ready to be shown,
//! and the number of each cell's look.

use std::cell::Cell as Counter;

use uniview_text::Fonts;

use crate::book::Book;
use crate::conditional::{Active, Outcome};
use crate::csv::Csv;
use crate::formula::{error_text, Cells, Val, REF, STEPS};
use crate::grid::{Cell, Range, Run, Strings, Value, NO_XF};
use crate::json::Json;
use crate::layout::{wrap, Face, Span, Unit, PADDING};
use crate::looks::{Key, Looks};
use crate::numfmt::{self, Format, Shown};
use crate::sheet::Sheet;
use crate::sparkline::{Spark, Sparks};
use crate::style::{write_font, Horizontal, Vertical, STACKED};
use crate::table::TableStyle;

/// Numbers are aligned to the right, TRUE and errors in the middle.
pub const NUMBER: u8 = 1;
pub const CENTERED: u8 = 2;
/// The text has marks for spaces and repeated characters.
pub const MARKED: u8 = 4;
/// The cell is filled with `#`: it is too narrow, or the value has no date.
pub const HASHES: u8 = 8;
/// The cell is outside of the block; its text or merged area reaches in.
pub const OUTSIDE: u8 = 16;

/// A cell that is not wrapped shows no more characters than this.
const LONGEST: usize = 2000;
const LONGEST_WRAPPED: usize = 8000;

/// What a block is made from.
pub struct Maker<'a> {
    pub book: &'a Book,
    pub sheet: &'a Sheet,
    /// Other sheets, by their number, that conditional formats look at.
    pub others: Vec<(u32, &'a Sheet)>,
    pub sparks: Option<&'a Sparks>,
    pub table_styles: &'a [Option<TableStyle>],
    pub looks: &'a mut Looks,
    pub fonts: &'a mut Fonts,
    pub unit: Unit,
    /// All rows are read.
    pub complete: bool,
    /// The serial number of now.
    pub now: f64,
}

#[derive(Default)]
pub struct Tile {
    rows: Vec<u32>,
    cols: Vec<u32>,
    looks: Vec<u32>,
    /// Where each text ends, in UTF-16 units.
    ends: Vec<u32>,
    /// Width of each text in pixels at 100 %.
    widths: Vec<f32>,
    flags: Vec<u8>,
    text: String,
    units: u32,
    /// What few cells have, as `{"i":cell, …}`.
    extras: Json,
}

impl Tile {
    fn push(&mut self, row: u32, col: u32, look: u32, text: &str, width: f32, flags: u8) {
        self.rows.push(row);
        self.cols.push(col);
        self.looks.push(look);
        self.text.push_str(text);
        self.units += if text.is_ascii() { text.len() as u32 } else { text.encode_utf16().count() as u32 };
        self.ends.push(self.units);
        self.widths.push(width);
        self.flags.push(flags);
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// As bytes for the page (see `readTile` in tiles.ts): counts, the columns
    /// of numbers, texts in UTF-8, and JSON. The page has `known` looks already.
    pub fn finish(self, looks: &Looks, known: usize) -> Vec<u8> {
        let json = format!("{{\"from\":{known},\"looks\":{},\"extras\":[{}]}}", looks.json(known), self.extras.finish());
        let mut out = Vec::with_capacity(16 + self.rows.len() * 21 + self.text.len() + json.len());
        for n in [self.rows.len(), self.text.len(), json.len(), looks.len()] {
            out.extend((n as u32).to_le_bytes());
        }
        for list in [&self.rows, &self.cols, &self.looks, &self.ends] {
            list.iter().for_each(|n| out.extend(n.to_le_bytes()));
        }
        self.widths.iter().for_each(|n| out.extend(n.to_le_bytes()));
        out.extend(&self.flags);
        out.extend(self.text.as_bytes());
        out.extend(json.as_bytes());
        out
    }
}

/// The cells of a sheet as conditional formats see them.
struct Looked<'a> {
    sheet: &'a Sheet,
    others: &'a [(u32, &'a Sheet)],
    shared: &'a Strings,
    date1904: bool,
    now: f64,
}

impl Looked<'_> {
    fn on(&self, sheet: Option<u32>) -> Option<&Sheet> {
        match sheet {
            None => Some(self.sheet),
            Some(wanted) => self.others.iter().find(|(number, _)| *number == wanted).map(|(_, sheet)| *sheet),
        }
    }
}

impl Cells for Looked<'_> {
    fn value(&self, sheet: Option<u32>, row: u32, col: u32) -> Val {
        let Some(sheet) = self.on(sheet) else { return Val::Error(REF) };
        match sheet.grid.cell(row, col).map_or(Value::Blank, Cell::value) {
            Value::Blank => Val::Empty,
            Value::Number(n) => Val::Number(n),
            Value::Bool(b) => Val::Bool(b),
            Value::Error(e) => Val::Error(e),
            Value::Shared(n) => Val::Text(self.shared.get(n).to_string()),
            Value::Own(n) => Val::Text(sheet.strings.get(n).to_string()),
        }
    }

    fn extent(&self, sheet: Option<u32>) -> (u32, u32) {
        let Some(sheet) = self.on(sheet) else { return (0, 0) };
        (sheet.grid.rows().last().map_or(0, |row| row.index + 1), sheet.grid.cols)
    }

    fn format(&self, v: f64, code: &str) -> String {
        Format::new(code).number(v, self.date1904).copied()
    }

    fn now(&self) -> f64 {
        self.now
    }

    fn date1904(&self) -> bool {
        self.date1904
    }
}

/// What a value shows in a format, and how it is aligned without one.
pub fn shown(book: &Book, sheet: &Sheet, value: Value, format: &Format) -> (Shown, u8) {
    let text = |text: &str| (if format.keeps_text() { Shown::plain(text) } else { format.text(text) }, 0);
    match value {
        Value::Blank => (Shown::default(), 0),
        Value::Number(n) if n == 0.0 && !sheet.view.zeros => (Shown::default(), NUMBER),
        Value::Number(n) => (format.number(n, book.date1904), NUMBER),
        // Formats treat them as texts: `;;;` hides them, as it does below check boxes.
        Value::Bool(b) => (text(if b { "TRUE" } else { "FALSE" }).0, CENTERED),
        Value::Error(e) => (Shown::plain(error_text(e)), CENTERED),
        Value::Shared(n) => text(book.shared.table.get(n)),
        Value::Own(n) => text(sheet.strings.get(n)),
    }
}

fn runs<'a>(book: &'a Book, sheet: &'a Sheet, value: Value) -> &'a [Run] {
    match value {
        Value::Shared(n) => book.shared.table.runs(n),
        Value::Own(n) => sheet.strings.runs(n),
        _ => &[],
    }
}

/// Without what has no place in a cell: line ends in cells that are not
/// wrapped, and the end of texts that are much longer than any cell.
fn cleaned(text: &str, runs: &[Run], keep_lines: bool) -> (String, Vec<Run>) {
    let longest = if keep_lines { LONGEST_WRAPPED } else { LONGEST };
    let mut out = String::with_capacity(text.len().min(longest * 3));
    let mut moved = Vec::new();
    let mut runs = runs.iter().peekable();
    for (at, c) in text.char_indices().take(longest) {
        while let Some(run) = runs.next_if(|run| run.start as usize <= at) {
            moved.push(Run { start: out.len() as u32, font: run.font });
        }
        match c {
            '\n' if keep_lines => out.push('\n'),
            '\n' | '\r' => {}
            '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    (out, moved)
}

/// What is the same for all cells of a block.
struct Context<'a> {
    active: &'a Active<'a>,
    steps: &'a Counter<u32>,
    tables: &'a [usize],
    others: &'a [(u32, &'a Sheet)],
}

impl Context<'_> {
    fn conditions(&self, book: &Book, sheet: &Sheet, now: f64, row: u32, col: u32) -> Outcome {
        if self.active.is_empty() {
            return Outcome::default();
        }
        let cells = Looked { sheet, others: self.others, shared: &book.shared.table, date1904: book.date1904, now };
        self.active.apply(&cells, row, col, self.steps)
    }
}

/// A cell to be added to a block.
struct Place<'a> {
    row: u32,
    col: u32,
    cell: Option<Cell>,
    merge: Option<&'a Range>,
    flag: u8,
}

impl Maker<'_> {
    pub fn column(&self, col: u32) -> f32 {
        match self.sheet.column(col) {
            Some(c) if c.hidden => 0.0,
            Some(c) => match c.width {
                Some(width) if self.sheet.pixel_widths => width.round() as f32,
                Some(width) => self.unit.column(width),
                None => self.usual_column(),
            },
            None => self.usual_column(),
        }
    }

    pub fn usual_column(&self) -> f32 {
        match self.sheet.default_width {
            Some(width) if self.sheet.pixel_widths => width.round() as f32,
            Some(width) => self.unit.column(width),
            None => self.unit.usual_column(self.sheet.base_width),
        }
    }

    fn columns(&self, from: u32, to: u32) -> f32 {
        (from..=to).map(|col| self.column(col)).sum()
    }

    pub fn tile(&mut self, area: Range) -> Tile {
        match &self.sheet.text {
            Some(csv) => self.text_tile(csv, area),
            None => self.cell_tile(area),
        }
    }

    /// A block of a text file.
    fn text_tile(&mut self, csv: &Csv, area: Range) -> Tile {
        let mut tile = Tile::default();
        let look = self.looks.plain(0, &self.book.styles, self.fonts);
        let face = self.looks.get(look).face;
        for row in area.r0..=area.r1 {
            // The last text before the block may be long enough to reach into it.
            let mut left: Option<(u32, String)> = None;
            let mut here = Vec::new();
            for (col, field) in csv.row(row as usize).enumerate().take_while(|(col, _)| *col as u32 <= area.c1) {
                if field.is_empty() {
                    continue;
                }
                // Excel wraps such a text; here its lines stand next to each other.
                let mut text = field.text();
                if text.contains('\n') {
                    text = text.replace("\r\n", " ").replace('\n', " ").into();
                }
                let (text, _) = cleaned(&text, &[], false);
                if col as u32 >= area.c0 {
                    here.push((col as u32, text, if field.is_number() { NUMBER } else { 0 }));
                } else {
                    left = Some((col as u32, text)).filter(|_| !field.is_number());
                }
            }
            if let Some((col, text)) = left {
                let width = face.width(self.fonts, &text);
                if self.reaches(col, area.c0, width) {
                    tile.push(row, col, look, &text, width, OUTSIDE);
                }
            }
            for (col, text, kind) in here {
                let width = face.width(self.fonts, &text);
                tile.push(row, col, look, &text, width, kind);
            }
        }
        tile
    }

    /// Whether `width` pixels from the start of column `col` go beyond the start of column `to`.
    fn reaches(&self, col: u32, to: u32, width: f32) -> bool {
        let mut left = width;
        for col in col..to {
            left -= self.column(col);
            if left <= 0.0 {
                return false;
            }
        }
        left > 0.0
    }

    fn shows(&mut self, xf: u32) -> bool {
        let look = self.looks.plain(xf, &self.book.styles, self.fonts);
        self.looks.get(look).visible
    }

    fn cell_tile(&mut self, area: Range) -> Tile {
        let mut tile = Tile::default();
        let sheet = self.sheet;
        let active = Active::new(&sheet.conditionals, &area, self.complete);
        let (height, width) = ((area.r1 - area.r0 + 1) as usize, (area.c1 - area.c0 + 1) as usize);
        // Which merged area each cell of the block is in, counted from 1.
        let mut merged: Vec<&Range> = Vec::new();
        let mut owner = vec![0u32; height * width];
        for range in sheet.merges.iter().filter(|range| range.meets(&area)) {
            merged.push(range);
            for r in range.r0.max(area.r0)..=range.r1.min(area.r1) {
                for c in range.c0.max(area.c0)..=range.c1.min(area.c1) {
                    owner[(r - area.r0) as usize * width + (c - area.c0) as usize] = merged.len() as u32;
                }
            }
        }
        let tables: Vec<usize> = (0..sheet.tables.len()).filter(|&i| sheet.tables[i].range.meets(&area)).collect();
        // Empty cells can have a look, too: that of their column, table or condition.
        let mut columns = sheet.columns.iter().filter(|c| c.xf != NO_XF && c.first <= area.c1 && c.last >= area.c0);
        let alike = sheet.merges_look_alike && !merged.is_empty();
        let sparks = self.sparks.is_some_and(|all| all.keys().any(|(row, col)| area.contains(*row, *col)));
        let dense = alike || sparks || !tables.is_empty() || !active.is_empty() || columns.any(|c| self.shows(c.xf));
        let steps = Counter::new(STEPS);
        let others = std::mem::take(&mut self.others);
        let context = Context { active: &active, steps: &steps, tables: &tables, others: &others };
        for range in merged.iter().filter(|range| !area.contains(range.r0, range.c0)) {
            let place = Place { row: range.r0, col: range.c0, cell: None, merge: Some(range), flag: OUTSIDE };
            self.cell(&mut tile, place, &context);
        }
        for row in area.r0..=area.r1 {
            let known = sheet.grid.row(row);
            let cells = known.map_or(&[][..], |row| sheet.grid.cells(row));
            let row_xf = known.map_or(NO_XF, |row| row.format.xf);
            self.neighbours(&mut tile, row, cells, &area, &context);
            let from = cells.partition_point(|c| u32::from(c.col) < area.c0);
            let to = cells.partition_point(|c| u32::from(c.col) <= area.c1);
            let here = &cells[from..to];
            let owners = &owner[(row - area.r0) as usize * width..][..width];
            let merge = |c: u32| match owners[(c - area.c0) as usize] {
                0 => None,
                n => Some(merged[n as usize - 1]),
            };
            if dense || (row_xf != NO_XF && self.shows(row_xf)) {
                let mut next = here.iter().peekable();
                for col in area.c0..=area.c1 {
                    let cell = next.next_if(|cell| u32::from(cell.col) == col).copied();
                    let cell = cell.unwrap_or_else(|| Cell::new(col, sheet.empty_xf(row_xf, col), Value::Blank));
                    self.cell(&mut tile, Place { row, col, cell: Some(cell), merge: merge(col), flag: 0 }, &context);
                }
            } else {
                for cell in here {
                    let col = u32::from(cell.col);
                    self.cell(&mut tile, Place { row, col, cell: Some(*cell), merge: merge(col), flag: 0 }, &context);
                }
            }
        }
        self.notes(&mut tile, &area);
        tile
    }

    /// Texts beside the block that reach into it.
    fn neighbours(&mut self, tile: &mut Tile, row: u32, cells: &[Cell], area: &Range, context: &Context) {
        let from = cells.partition_point(|c| u32::from(c.col) < area.c0);
        let to = cells.partition_point(|c| u32::from(c.col) <= area.c1);
        let left = cells[..from].iter().rev().find(|c| !c.is_blank());
        let right = cells[to..].iter().find(|c| !c.is_blank());
        for (cell, leftwards) in left.map(|c| (c, false)).into_iter().chain(right.map(|c| (c, true))) {
            if !matches!(cell.value(), Value::Shared(_) | Value::Own(_)) {
                continue;
            }
            let col = u32::from(cell.col);
            let look = self.looks.plain(cell.xf, &self.book.styles, self.fonts);
            let known = *self.looks.get(look);
            let part = match (known.align.h, leftwards) {
                (Horizontal::General | Horizontal::Left, false) | (Horizontal::Right, true) => 1.0,
                (Horizontal::CenterContinuous, false) => f32::INFINITY,
                (Horizontal::Center, _) => 0.5,
                _ => continue,
            };
            let alone = known.align.wrap || known.align.rotation != 0 || known.align.shrink;
            if alone || self.sheet.merges.iter().any(|m| m.contains(row, col)) {
                continue;
            }
            let format = &self.book.styles.formats[known.format as usize];
            let (text, _) = shown(self.book, self.sheet, cell.value(), format);
            let (text, _) = cleaned(&text.text, &[], false);
            // What is beside the cell, on the side of the block.
            let beyond = (known.face.width(self.fonts, &text) - self.column(col)) * part;
            let reaches = match leftwards {
                false => self.reaches(col + 1, area.c0, beyond),
                true => self.reaches(area.c1 + 1, col, beyond),
            };
            if reaches {
                self.cell(tile, Place { row, col, cell: Some(*cell), merge: None, flag: OUTSIDE }, context);
            }
        }
    }

    fn cell(&mut self, tile: &mut Tile, place: Place, context: &Context) {
        let Place { row, col, merge, .. } = place;
        let (book, sheet) = (self.book, self.sheet);
        let mut cell = place.cell.or_else(|| sheet.grid.cell(row, col).copied()).unwrap_or_else(|| {
            let row_xf = sheet.grid.row(row).map_or(NO_XF, |row| row.format.xf);
            Cell::new(col, sheet.empty_xf(row_xf, col), Value::Blank)
        });
        let covered = merge.is_some_and(|m| (m.r0, m.c0) != (row, col));
        if let Some(first) = merge.filter(|_| covered && sheet.merges_look_alike).and_then(|m| sheet.grid.cell(m.r0, m.c0)) {
            cell.xf = first.xf;
        }
        let value = if covered { Value::Blank } else { cell.value() };
        let outcome = context.conditions(book, sheet, self.now, row, col);
        let mut key = Key { xf: cell.xf, dxfs: outcome.dxfs.clone(), ..Key::default() };
        let table = context.tables.iter().find(|&&i| sheet.tables[i].range.contains(row, col)).and_then(|&i| {
            let style = self.table_styles.get(i)?.as_ref()?;
            key.table = (i as u32 + 1, sheet.tables[i].key(style, row, col));
            Some((&sheet.tables[i], style))
        });
        let mut look = if key.table.0 == 0 && key.dxfs.is_empty() {
            self.looks.plain(cell.xf, &book.styles, self.fonts)
        } else {
            let table = || table.map(|(table, style)| table.format(style, row, col));
            self.looks.look(key.clone(), table, &book.styles, self.fonts)
        };
        let known = *self.looks.get(look);
        let spark = self.sparks.and_then(|all| all.get(&(row, col))).filter(|_| !covered);
        if value == Value::Blank && !known.visible && merge.is_none() && outcome.is_empty() && spark.is_none() {
            return;
        }
        let (mut text, kind) = shown(book, sheet, value, &book.styles.formats[known.format as usize]);
        if outcome.hide_value {
            text = Shown::default();
        }
        if text.color.is_some() {
            key.color = text.color;
            let table = || table.map(|(table, style)| table.format(style, row, col));
            look = self.looks.look(key, table, &book.styles, self.fonts);
        }
        let space = match merge {
            _ if text.text.is_empty() => 0.0,
            Some(m) => self.columns(m.c0, m.c1.min(m.c0 + 2000)),
            None => self.column(col),
        };
        let flags = place.flag | kind;
        let align = &known.align;
        if kind == NUMBER || text.marked {
            let room = space - PADDING + 2.0 - self.indent(align.indent, align.h);
            let flexible = align.rotation != 0 || align.shrink || align.h == Horizontal::Fill || kind != NUMBER;
            if space > 0.0 && !flexible {
                self.fit(&mut text, value, known.face, room);
            }
            let width = known.face.marked_width(self.fonts, &text.text);
            let marks = if text.marked { MARKED } else { 0 } | if text.hashes { HASHES } else { 0 };
            tile.push(row, col, look, &text.text, width, flags | marks);
        } else {
            let runs = runs(book, sheet, value);
            let wraps = align.wrap
                || matches!(align.h, Horizontal::Justify | Horizontal::Distributed)
                || matches!(align.v, Vertical::Justify | Vertical::Distributed);
            let simple = runs.is_empty() && text.text.len() < LONGEST && !text.text.contains(['\n', '\r', '\t']);
            let (clean, runs) = if simple { (text.text, Vec::new()) } else { cleaned(&text.text, runs, wraps) };
            if wraps && align.rotation == 0 && !clean.is_empty() {
                let room = (space - PADDING - self.indent(align.indent, align.h)) / self.unit.scale;
                let spans = self.spans(known.face, &runs);
                let wrapped = wrap(&clean, &spans, room.max(1.0), self.fonts);
                let moved = |run: &Run| Run { start: wrapped.moved(run.start as usize) as u32, font: run.font };
                let runs: Vec<Run> = runs.iter().map(moved).collect();
                tile.push(row, col, look, &wrapped.text, 0.0, flags);
                self.runs(tile, &wrapped.text, &runs);
            } else {
                let width = if clean.is_empty() { 0.0 } else { self.rich_width(known.face, &clean, &runs) };
                tile.push(row, col, look, &clean, width, flags);
                self.runs(tile, &clean, &runs);
            }
        }
        self.decorate(tile, &outcome, spark);
    }

    /// A number that is wider than its cell loses digits after the point, or is not shown.
    fn fit(&mut self, text: &mut Shown, value: Value, face: Face, room: f32) {
        let scale = self.unit.scale;
        if face.marked_width(self.fonts, &text.text) * scale <= room {
            return;
        }
        let fonts = std::cell::RefCell::new(&mut *self.fonts);
        let fits = |text: &str| face.width(&mut fonts.borrow_mut(), text) * scale <= room;
        match (value, text.general) {
            (Value::Number(n), true) => match numfmt::fit(n, fits) {
                Some(fitting) => text.text = fitting,
                None => text.hashes = true,
            },
            _ => text.hashes = true,
        }
    }

    /// Pixels that an indent takes.
    fn indent(&self, steps: u8, h: Horizontal) -> f32 {
        match h {
            Horizontal::Center | Horizontal::Fill | Horizontal::CenterContinuous => 0.0,
            _ => f32::from(steps) * (self.unit.digit + 2.0),
        }
    }

    fn spans(&mut self, face: Face, runs: &[Run]) -> Vec<Span> {
        let mut spans = vec![Span { start: 0, face }];
        for run in runs {
            let face = if run.font == NO_XF { face } else { Face::new(self.book.styles.font(run.font), self.fonts) };
            spans.push(Span { start: run.start as usize, face });
        }
        spans
    }

    fn rich_width(&mut self, face: Face, text: &str, runs: &[Run]) -> f32 {
        if runs.is_empty() {
            // The longest line of those that a rotated cell has.
            return text.split('\n').map(|line| face.width(self.fonts, line)).fold(0.0, f32::max);
        }
        let spans = self.spans(face, runs);
        let ends = spans.iter().skip(1).map(|s| s.start).chain([text.len()]);
        spans.iter().zip(ends).map(|(span, end)| span.face.width(self.fonts, text.get(span.start..end).unwrap_or(""))).sum()
    }

    /// The fonts within the text of the cell that was just added.
    fn runs(&mut self, tile: &mut Tile, text: &str, runs: &[Run]) {
        if runs.is_empty() || text.is_empty() {
            return;
        }
        let at = tile.len() - 1;
        let (book, fonts) = (self.book, &mut *self.fonts);
        tile.extras.object(|j| {
            j.key("i").number(at as f64).key("runs").list(|j| {
                for run in runs {
                    let Some(before) = text.get(..run.start as usize) else { continue };
                    j.object(|j| {
                        j.key("at").number(before.encode_utf16().count() as f64);
                        if run.font != NO_XF {
                            let font = book.styles.font(run.font);
                            let id = fonts.font(&font.name, font.bold, font.italic);
                            write_font(font, &fonts.get(id).css, j);
                        }
                    });
                }
            });
        });
    }

    fn decorate(&self, tile: &mut Tile, outcome: &Outcome, spark: Option<&Spark>) {
        if outcome.fill.is_none() && outcome.bar.is_none() && outcome.icon.is_none() && spark.is_none() {
            return;
        }
        let at = tile.len() - 1;
        tile.extras.object(|j| {
            j.key("i").number(at as f64);
            if let Some(rgb) = outcome.fill {
                j.key("fill").raw(&crate::color::hex(rgb));
            }
            if let Some(bar) = &outcome.bar {
                j.key("bar").object(|j| {
                    j.key("from").number(bar.from).key("to").number(bar.to).key("color").raw(&crate::color::hex(bar.color));
                    j.key("gradient").flag(bar.gradient).key("leftwards").flag(bar.leftwards);
                    if let Some(axis) = bar.axis {
                        j.key("axis").number(axis);
                    }
                    if let Some(border) = bar.border {
                        j.key("border").raw(&crate::color::hex(border));
                    }
                });
            }
            if let Some((set, icon)) = &outcome.icon {
                j.key("icon").text(set).key("step").number(f64::from(*icon));
            }
            if let Some(spark) = spark {
                j.key("spark").object(|j| spark.write(j));
            }
        });
    }

    /// Links and comments of the block. Their cell may be empty and missing
    /// in the list, so they name their place.
    fn notes(&self, tile: &mut Tile, area: &Range) {
        for link in self.sheet.links.iter().filter(|link| link.range.meets(area)) {
            tile.extras.object(|j| {
                let r = &link.range;
                j.key("link").list(|j| {
                    for n in [r.r0, r.c0, r.r1, r.c1] {
                        j.number(f64::from(n));
                    }
                });
                if let Some(address) = &link.address {
                    j.key("url").text(address);
                }
                if let Some(place) = &link.place {
                    j.key("place").text(place);
                }
                if !link.tooltip.is_empty() {
                    j.key("tip").text(&link.tooltip);
                }
            });
        }
        for note in self.sheet.comments.iter().filter(|note| area.contains(note.row, note.col)) {
            tile.extras.object(|j| {
                j.key("note").text(&note.text).key("author").text(&note.author);
                j.key("at").list(|j| {
                    j.number(f64::from(note.row)).number(f64::from(note.col));
                });
            });
        }
    }

    /// Pixels that a row without a height of its own needs.
    pub fn row_height(&mut self, row: u32, cells: &[Cell]) -> f32 {
        let mut height = self.unit.row;
        for cell in cells {
            let look = self.looks.plain(cell.xf, &self.book.styles, self.fonts);
            let known = *self.looks.get(look);
            let line = known.face.line(self.fonts);
            height = height.max(line);
            if cell.is_blank() || (!known.align.wrap && known.align.rotation == 0) {
                continue;
            }
            let col = u32::from(cell.col);
            if self.sheet.merges.iter().any(|m| m.contains(row, col)) {
                continue;
            }
            let format = &self.book.styles.formats[known.format as usize];
            let (text, kind) = shown(self.book, self.sheet, cell.value(), format);
            if known.align.rotation == STACKED {
                height = height.max(line * text.text.chars().count().min(60) as f32);
            } else if known.align.rotation != 0 {
                let (sin, cos) = f32::from(known.align.rotation).to_radians().sin_cos();
                let width = known.face.width(self.fonts, &text.text);
                height = height.max(width * sin.abs() + line * cos.abs());
            } else if kind == 0 {
                let runs = runs(self.book, self.sheet, cell.value());
                let (clean, runs) = cleaned(&text.text, runs, true);
                let room = (self.column(col) - PADDING - self.indent(known.align.indent, known.align.h)) / self.unit.scale;
                let spans = self.spans(known.face, &runs);
                let line = spans.iter().map(|s| s.face.line(self.fonts)).fold(line, f32::max);
                height = height.max(line * wrap(&clean, &spans, room.max(1.0), self.fonts).lines() as f32);
            }
        }
        height.min(546.0) // Excel's highest row
    }
}
