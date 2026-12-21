//! An open workbook: its sheets as far as they are read, and what the page
//! asks about them.

use uniview_drawing::media::PictureFile;
use uniview_drawing::List;
use uniview_text::Fonts;

use crate::book::{Book, Source};
use crate::chart_cells::Values;
use crate::grid::{Range, Value, MAX_COLS, MAX_ROWS, MAX_TEXT_ROWS, NO_XF};
use crate::formula::Names;
use crate::json::Json;
use crate::layout::{row_pixels, Unit};
use crate::looks::Looks;
use crate::numfmt;
use crate::sheet::{RowReader, Sheet, Visibility};
use crate::sparkline::{self, Line, Sparks};
use crate::table::{builtin_style, TableStyle};
use crate::tile::{shown, Maker};

/// Rows whose height is worked out before the sheet is completely read.
const FIRST_ROWS: usize = 300;

/// More values than these in one reference of a chart are left out.
const MOST_VALUES: usize = 100_000;

/// Cells looked at for all sparklines of a sheet.
const MOST_IN_SPARKLINES: usize = 4_000_000;

struct Loaded {
    sheet: Sheet,
    /// Reads the rest of the rows; `None` when all are there.
    reader: Option<Box<dyn RowReader>>,
    table_styles: Vec<Option<TableStyle>>,
    /// Heights in pixels of the rows that do not have the usual one.
    heights: Vec<(u32, u32)>,
    /// Other sheets that the conditional formats look at.
    looks_at: Vec<usize>,
    /// Made when one of them comes into view.
    sparks: Option<Sparks>,
}

pub struct Document {
    book: Book,
    source: Box<dyn Source>,
    sheets: Vec<Option<Loaded>>,
    looks: Looks,
    unit: Unit,
    /// The serial number of now, for formulas that ask for it.
    now: f64,
}

impl Document {
    pub fn new(book: Book, source: Box<dyn Source>, now: f64, fonts: &mut Fonts) -> Document {
        let unit = Unit::new(book.styles.default_font(), fonts);
        let sheets = (0..book.sheets.len()).map(|_| None).collect();
        Document { book, source, sheets, looks: Looks::default(), unit, now }
    }

    /// The sheet to start with, counted from 0.
    pub fn first(&self, wanted: usize) -> usize {
        self.book.first_visible(wanted)
    }

    /// The list of sheets as JSON.
    pub fn list(&self) -> String {
        let mut json = Json::default();
        json.list(|j| {
            for sheet in &self.book.sheets {
                j.object(|j| {
                    j.key("name").text(&sheet.name).key("hidden").flag(sheet.visibility != Visibility::Visible);
                    if let Some(rgb) = sheet.tab.rgb() {
                        j.key("tab").raw(&crate::color::hex(rgb));
                    }
                });
            }
        });
        json.finish()
    }

    fn loaded(&self, index: usize) -> Option<&Loaded> {
        self.sheets.get(index)?.as_ref()
    }

    /// Begin to read a sheet unless that was done before. False when there is none.
    fn load(&mut self, index: usize, fonts: &mut Fonts) -> bool {
        match self.sheets.get(index) {
            None => return false,
            Some(Some(_)) => return true,
            Some(None) => {}
        }
        let (sheet, reader) = self.source.sheet(index, &mut self.book);
        let styles = &self.book.styles;
        let style_of = |name: &str| styles.table_styles.get(name).cloned().or_else(|| builtin_style(name, &styles.colors));
        let table_styles = sheet.tables.iter().map(|table| style_of(&table.style)).collect();
        if self.book.sheets[index].tab.rgb().is_none() {
            self.book.sheets[index].tab = sheet.tab;
        }
        let complete = reader.is_none();
        self.sheets[index] = Some(Loaded { sheet, reader, table_styles, heights: Vec::new(), looks_at: Vec::new(), sparks: None });
        if complete {
            self.resolve_names(index);
            self.measure_rows(index, true, fonts);
        } else {
            self.more(index, fonts);
        }
        true
    }

    /// Read some more rows. True when the sheet is complete.
    pub fn more(&mut self, index: usize, fonts: &mut Fonts) -> bool {
        let Some(loaded) = self.sheets.get_mut(index).and_then(Option::as_mut) else { return true };
        let Some(reader) = &mut loaded.reader else { return true };
        let early = loaded.sheet.grid.rows().len() < FIRST_ROWS;
        let done = reader.read(&mut loaded.sheet, &mut self.book);
        if done {
            loaded.reader = None;
            self.resolve_names(index);
        }
        if done || early {
            self.measure_rows(index, done, fonts);
        }
        done
    }

    /// The conditional formats are there: find what the names in them stand for.
    fn resolve_names(&mut self, index: usize) {
        let Some(loaded) = self.sheets[index].as_mut().filter(|loaded| !loaded.sheet.conditionals.is_empty()) else { return };
        let tables = || self.source.tables();
        let mut names = Names::new(&self.book, index, &tables);
        for rule in loaded.sheet.conditionals.iter_mut().flat_map(|c| &mut c.rules) {
            rule.test.resolve(&mut names);
        }
        loaded.looks_at = names.sheets;
    }

    /// Read all of the sheets that the conditional formats of a sheet look at.
    fn load_others(&mut self, index: usize, fonts: &mut Fonts) {
        let others = self.sheets[index].as_mut().map_or(Vec::new(), |loaded| loaded.looks_at.clone());
        for &other in &others {
            self.load(other, fonts);
            while !self.more(other, fonts) {}
            if let Some(other) = &self.sheets[other] {
                need(&mut self.book, &other.sheet, 0, MAX_ROWS, false);
            }
        }
    }

    /// Make the sparklines of a sheet when one of them may be in `area`.
    fn make_sparks(&mut self, index: usize, area: &Range, fonts: &mut Fonts) {
        let Some(loaded) = &self.sheets[index] else { return };
        let sheet = &loaded.sheet;
        if sheet.sparklines.is_empty() || loaded.sparks.is_some() {
            return;
        }
        let mut lines = sheet.sparklines.iter().flat_map(|group| &group.lines);
        let is_near = lines.any(|line| area.contains(line.cell.0, line.cell.1));
        // In a merged area, it may belong to a cell outside.
        if !is_near && !sheet.merges.iter().any(|m| m.meets(area) && !area.contains(m.r0, m.c0)) {
            return;
        }
        let groups = sheet.sparklines.clone();
        let (mut sparks, mut left) = (Sparks::default(), MOST_IN_SPARKLINES);
        for group in &groups {
            let values = group.lines.iter().map(|line| self.numbers(&line.place, index, group.hidden, &mut left, fonts)).collect();
            let made = group.lines.iter().zip(group.sparks(values));
            sparks.extend(made.filter_map(|(line, spark)| Some((line.cell, spark?))));
        }
        if let Some(loaded) = &mut self.sheets[index] {
            loaded.sparks = Some(sparks);
        }
    }

    /// The numbers in the cells of a reference, for a sparkline on the sheet `from`.
    fn numbers(&mut self, reference: &str, from: usize, hidden: bool, left: &mut usize, fonts: &mut Fonts) -> sparkline::Values {
        let mut values = Vec::new();
        // Looking for the sheet or name takes time as well.
        *left = left.saturating_sub(self.book.sheets.len() + self.book.names.len());
        if *left == 0 {
            return values;
        }
        let Some([sheet, r0, c0, r1, c1]) = self.place(reference, from) else { return values };
        let sheet = sheet as usize;
        if !self.load(sheet, fonts) {
            return values;
        }
        while self.read_rows(sheet) <= f64::from(r1) && !self.more(sheet, fonts) {}
        let Some(Loaded { sheet, .. }) = &self.sheets[sheet] else { return values };
        // Empty cells at the end count, but not all those of a whole row or column.
        let (rows, cols) = used(sheet);
        let r1 = if r1 == MAX_ROWS - 1 { rows.saturating_sub(1) } else { r1 };
        let c1 = if c1 == MAX_COLS - 1 { cols.saturating_sub(1) } else { c1 };
        for row in r0..=r1 {
            let found = sheet.grid.row(row);
            if *left == 0 || values.len() >= MOST_VALUES {
                break;
            }
            *left -= 1;
            if !hidden && found.is_some_and(|row| row.format.hidden) {
                continue;
            }
            for col in c0..=c1 {
                *left = left.saturating_sub(1);
                if hidden || !sheet.column(col).is_some_and(|c| c.hidden) {
                    let value = found.and_then(|_| sheet.grid.cell(row, col)).map(|cell| cell.value());
                    values.push(match value {
                        Some(Value::Number(n)) if n.is_finite() => Some(n),
                        _ => None,
                    });
                }
            }
        }
        values
    }

    /// Work out the heights of the rows.
    fn measure_rows(&mut self, index: usize, all: bool, fonts: &mut Fonts) {
        let Some(loaded) = self.sheets[index].as_mut() else { return };
        let rows = loaded.sheet.grid.rows();
        let rows = if all { rows } else { &rows[..rows.len().min(FIRST_ROWS)] };
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return };
        need(&mut self.book, &loaded.sheet, first.index, last.index, true);
        let usual = usual_height(&loaded.sheet, &self.unit);
        let rest = if loaded.sheet.rest_hidden { 0 } else { usual };
        let mut heights = Vec::new();
        let mut maker = maker(&self.book, loaded, &mut self.looks, fonts, self.unit, self.now);
        for row in rows {
            let height = match row.format.height {
                _ if row.format.hidden => 0,
                Some(points) => row_pixels(points) as u32,
                None => (maker.row_height(row.index, loaded.sheet.grid.cells(row)).round() as u32).max(usual),
            };
            if height != rest {
                heights.push((row.index, height));
            }
        }
        loaded.heights = heights;
    }

    /// Everything about a sheet but its cells, as JSON (`SheetHead` in protocol.ts).
    pub fn head(&mut self, index: usize, fonts: &mut Fonts) -> String {
        if !self.load(index, fonts) {
            return "null".into();
        }
        let Some(loaded) = &self.sheets[index] else { return "null".into() };
        let sheet = &loaded.sheet;
        let (used_rows, used_cols) = used(sheet);
        let (drawn_rows, drawn_cols) = drawn(sheet, &self.book, &mut self.looks, fonts);
        let unit = self.unit;
        let maker = maker(&self.book, loaded, &mut self.looks, fonts, unit, self.now);
        let mut json = Json::default();
        json.object(|j| {
            j.key("complete").flag(loaded.reader.is_none());
            j.key("rows").number(f64::from(used_rows)).key("cols").number(f64::from(used_cols));
            j.key("maxRows").number(f64::from(most_rows(sheet)));
            let claimed = if loaded.reader.is_some() { sheet.claimed_rows } else { 0 };
            j.key("drawnRows").number(f64::from(drawn_rows.max(claimed))).key("drawnCols").number(f64::from(drawn_cols));
            j.key("columnWidth").number(f64::from(maker.usual_column()));
            j.key("columns").list(|j| {
                for c in &sheet.columns {
                    let width = maker.column(c.first);
                    j.list(|j| {
                        j.number(f64::from(c.first)).number(f64::from(c.last)).number(f64::from(width));
                    });
                }
            });
            let view = &sheet.view;
            j.key("gridlines").flag(view.gridlines && !sheet.is_chart).key("headings").flag(view.headings && !sheet.is_chart).key("rightToLeft").flag(view.right_to_left);
            j.key("frozen").list(|j| {
                j.number(f64::from(view.frozen.0)).number(f64::from(view.frozen.1));
            });
            j.key("filters").list(|j| {
                for filter in &sheet.filters {
                    for col in filter.range.c0..=filter.range.c1.min(filter.range.c0 + 1000) {
                        let at = col - filter.range.c0;
                        if !filter.hidden.contains(&at) {
                            let on = filter.active.contains(&at);
                            j.list(|j| {
                                j.number(f64::from(filter.range.r0)).number(f64::from(col)).number(f64::from(u8::from(on)));
                            });
                        }
                    }
                }
            });
            j.key("drawings").list(|j| sheet.drawings.iter().for_each(|drawing| drawing.write(j)));
            j.key("chartSheet").flag(sheet.is_chart);
        });
        json.finish()
    }

    /// Rows that are read by now; infinite when that is all of them.
    pub fn read_rows(&self, index: usize) -> f64 {
        match self.loaded(index) {
            Some(Loaded { sheet, reader: Some(_), .. }) => f64::from(used(sheet).0),
            _ => f64::INFINITY,
        }
    }

    /// Heights as pairs of a first row and the pixels of it and those after it.
    pub fn heights(&self, index: usize) -> Vec<u32> {
        let Some(loaded) = self.loaded(index) else { return Vec::new() };
        let usual = if loaded.sheet.rest_hidden { 0 } else { usual_height(&loaded.sheet, &self.unit) };
        let mut out = vec![0, usual];
        let mut put = |row: u32, height: u32| {
            let last = out.len();
            if out[last - 2] == row {
                out[last - 1] = height;
            } else if out[last - 1] != height {
                out.extend([row, height]);
            }
        };
        let mut next = 0;
        for &(row, height) in &loaded.heights {
            if row != next {
                put(next, usual);
            }
            put(row, height);
            next = row + 1;
        }
        put(next, usual);
        out
    }

    /// The merged areas, four numbers each.
    pub fn merges(&self, index: usize) -> Vec<u32> {
        let merges = self.loaded(index).map_or(&[][..], |l| &l.sheet.merges);
        merges.iter().flat_map(|m| [m.r0, m.c0, m.r1, m.c1]).collect()
    }

    /// The cells of a block, with the looks from number `known` on.
    pub fn tile(&mut self, index: usize, area: Range, known: usize, fonts: &mut Fonts) -> Vec<u8> {
        if !self.load(index, fonts) {
            return Vec::new();
        }
        let Some(loaded) = &self.sheets[index] else { return Vec::new() };
        let Some(area) = area.within(most_rows(&loaded.sheet)) else { return Vec::new() };
        let meets = |range: &Range| range.meets(&area);
        let conditional = loaded.sheet.conditionals.iter().any(|c| c.ranges.iter().any(meets));
        if conditional && !loaded.looks_at.is_empty() {
            self.load_others(index, fonts);
        }
        self.make_sparks(index, &area, fonts);
        let Some(loaded) = &self.sheets[index] else { return Vec::new() };
        let (from, to) = if conditional { (0, MAX_ROWS) } else { (area.r0, area.r1) };
        need(&mut self.book, &loaded.sheet, from, to, false);
        // Merged areas that began before the block show their text in it.
        for merge in loaded.sheet.merges.iter().filter(|m| m.r0 < area.r0 && m.meets(&area)) {
            need(&mut self.book, &loaded.sheet, merge.r0, merge.r0, false);
        }
        let mut maker = maker(&self.book, loaded, &mut self.looks, fonts, self.unit, self.now);
        maker.others = loaded.looks_at.iter().filter_map(|&at| Some((at as u32, &self.sheets[at].as_ref()?.sheet))).collect();
        let tile = maker.tile(area);
        tile.finish(&self.looks, known)
    }

    /// The complete value of a cell for the bar above the sheet.
    pub fn cell(&mut self, index: usize, row: u32, col: u32) -> String {
        let Some(loaded) = self.sheets.get(index).and_then(Option::as_ref) else { return String::new() };
        if let Some(text) = &loaded.sheet.text {
            return text.row(row as usize).nth(col as usize).map_or(String::new(), |field| field.text().into_owned());
        }
        let Some(cell) = loaded.sheet.grid.cell(row, col) else { return String::new() };
        if let Value::Shared(n) = cell.value() {
            self.book.shared.need(n, &mut self.book.styles);
        }
        let format = &self.book.styles.formats[self.book.styles.xf(cell.xf).format as usize];
        match cell.value() {
            Value::Number(n) if !format.is_date() => {
                let percent = format.number(n, self.book.date1904).copied().trim().ends_with('%');
                if percent { precise(n * 100.0) + "%" } else { precise(n) }
            }
            value => shown(&self.book, &loaded.sheet, value, format).0.copied(),
        }
    }

    /// The texts of a range, separated by tabs, as spreadsheets paste them.
    pub fn copy(&mut self, index: usize, range: Range) -> String {
        let Some(loaded) = self.sheets.get(index).and_then(Option::as_ref) else { return String::new() };
        let sheet = &loaded.sheet;
        need(&mut self.book, sheet, range.r0, range.r1, false);
        let quoted = |text: &str| match text.contains(['\t', '\n', '"']) {
            true => format!("\"{}\"", text.replace('"', "\"\"")),
            false => text.to_string(),
        };
        let (rows, cols) = used(sheet);
        let (last_row, last_col) = (range.r1.min(rows.saturating_sub(1)), range.c1.min(cols.saturating_sub(1)));
        // Rows that a filter hides are not copied; others are, as in Excel.
        let filtered = sheet.filters.iter().any(|filter| !filter.active.is_empty());
        let mut lines = Vec::new();
        for r in range.r0..=last_row.max(range.r0) {
            let row = sheet.grid.row(r);
            if filtered && row.is_some_and(|row| row.format.hidden) {
                continue;
            }
            let count = (last_col.max(range.c0) - range.c0 + 1) as usize;
            let mut line = vec![String::new(); count];
            if let Some(text) = &sheet.text {
                for (place, field) in line.iter_mut().zip(text.row(r as usize).skip(range.c0 as usize)) {
                    *place = quoted(&field.text());
                }
            }
            for cell in row.map_or(&[][..], |row| sheet.grid.cells(row)) {
                let at = u32::from(cell.col).checked_sub(range.c0).map(|at| at as usize);
                if let Some(place) = at.and_then(|at| line.get_mut(at)) {
                    let format = &self.book.styles.formats[self.book.styles.xf(cell.xf).format as usize];
                    *place = quoted(shown(&self.book, sheet, cell.value(), format).0.copied().trim());
                }
            }
            lines.push(line.join("\t"));
        }
        lines.join("\r\n")
    }

    /// The display list of a drawing of a sheet in a box of `size`.
    pub fn draw(&mut self, index: usize, number: usize, size: (f32, f32), fonts: &mut Fonts) -> List {
        let drawing = self.loaded(index).and_then(|loaded| loaded.sheet.drawings.get(number)).cloned();
        let Some(drawing) = drawing else { return List::new() };
        let asked = self.source.asks(&drawing, &self.book);
        if !asked.is_empty() {
            let answers = asked.into_iter().map(|cells| (cells.clone(), self.values(&cells, index, fonts))).collect();
            self.source.tell(&drawing, &answers);
        }
        self.source.draw(&drawing, size, &self.book, fonts)
    }

    /// What the cells of a reference in a chart hold; `from` is its sheet.
    fn values(&mut self, reference: &str, from: usize, fonts: &mut Fonts) -> Values {
        let mut values = Values::default();
        for place in areas(reference) {
            let Some([sheet, r0, c0, r1, c1]) = self.place(place, from) else { continue };
            let sheet = sheet as usize;
            if !self.load(sheet, fonts) {
                continue;
            }
            while self.read_rows(sheet) <= f64::from(r1) && !self.more(sheet, fonts) {}
            let Some(loaded) = self.sheets[sheet].as_ref() else { continue };
            need(&mut self.book, &loaded.sheet, r0, r1, false);
            let (rows, cols) = used(&loaded.sheet);
            // Charts leave out what is hidden.
            let cols = (c0..=c1.min(cols.saturating_sub(1))).filter(|col| !loaded.sheet.column(*col).is_some_and(|c| c.hidden));
            let cols: Vec<u32> = cols.collect();
            for row in r0..=r1.min(rows.saturating_sub(1)) {
                if values.cells.len() >= MOST_VALUES {
                    return values;
                }
                let found = loaded.sheet.grid.row(row);
                if found.is_some_and(|row| row.format.hidden) {
                    continue;
                }
                for &col in &cols {
                    let cell = loaded.sheet.grid.cell(row, col);
                    let format = cell.map(|cell| &self.book.styles.formats[self.book.styles.xf(cell.xf).format as usize]);
                    if let Some(format) = format.filter(|_| values.format.is_empty()) {
                        values.format = format.code.to_string();
                    }
                    let value = cell.map_or(Value::Blank, |cell| cell.value());
                    values.has_text |= matches!(value, Value::Shared(_) | Value::Own(_));
                    values.cells.push(match value {
                        Value::Blank | Value::Error(_) => None,
                        Value::Number(n) => Some(n.to_string()),
                        Value::Bool(yes) => Some(u8::from(yes).to_string()),
                        Value::Shared(n) => Some(self.book.shared.table.get(n).to_string()),
                        Value::Own(n) => Some(loaded.sheet.strings.get(n).to_string()),
                    });
                }
            }
        }
        values
    }

    /// A picture by the number that display lists have for it.
    pub fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.source.picture(number)
    }

    /// Where a link within the workbook leads: sheet, and the range in it.
    pub fn place(&self, text: &str, from: usize) -> Option<[u32; 5]> {
        let text = text.trim_start_matches('#');
        let named = |sheet: Option<usize>| self.book.names.iter().find(|n| n.sheet == sheet && n.name.eq_ignore_ascii_case(text));
        let text = named(Some(from)).or_else(|| named(None)).map_or(text, |name| name.place.trim_start_matches('='));
        let (sheet, cells) = match text.rsplit_once('!') {
            Some((name, cells)) => {
                let name = name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')).unwrap_or(name).replace("''", "'");
                (self.book.sheets.iter().position(|s| s.name.to_lowercase() == name.to_lowercase())?, cells)
            }
            None => (from, text),
        };
        let range = Range::parse(cells)?;
        Some([sheet as u32, range.r0, range.c0, range.r1, range.c1])
    }
}

/// The parts of a reference such as `('My, sheet'!A1,B!C2:C5)`.
fn areas(reference: &str) -> Vec<&str> {
    let inside = reference.trim().trim_start_matches('=');
    let inside = inside.strip_prefix('(').and_then(|inside| inside.strip_suffix(')')).unwrap_or(inside);
    let mut quoted = false;
    let separate = |c: char| {
        quoted ^= c == '\'';
        c == ',' && !quoted
    };
    inside.split(separate).collect()
}

fn maker<'a>(book: &'a Book, loaded: &'a Loaded, looks: &'a mut Looks, fonts: &'a mut Fonts, unit: Unit, now: f64) -> Maker<'a> {
    Maker {
        book,
        sheet: &loaded.sheet,
        others: Vec::new(),
        sparks: loaded.sparks.as_ref(),
        table_styles: &loaded.table_styles,
        looks,
        fonts,
        unit,
        complete: loaded.reader.is_none(),
        now,
    }
}

/// All digits of a number, as the formula bar shows it: at most 15 that count.
fn precise(n: f64) -> String {
    let short = numfmt::general(n);
    if n == 0.0 || !(1e-9..1e15).contains(&n.abs()) {
        return short;
    }
    let digits = 14 - n.abs().log10().floor() as i32;
    let text = format!("{:.*}", digits.clamp(0, 24) as usize, n);
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

fn usual_height(sheet: &Sheet, unit: &Unit) -> u32 {
    sheet.default_height.map_or(unit.row, row_pixels) as u32
}

/// Read the shared strings that the rows refer to. `high`: only those of cells
/// that may be higher than one line.
fn need(book: &mut Book, sheet: &Sheet, from: u32, to: u32, high: bool) {
    let mut most = None;
    for row in sheet.grid.rows_between(from, to.saturating_add(1)) {
        for cell in sheet.grid.cells(row) {
            let Value::Shared(n) = cell.value() else { continue };
            if most < Some(n) {
                let align = book.styles.xf(cell.xf).align;
                if !high || align.wrap || align.rotation != 0 {
                    most = Some(n);
                }
            }
        }
    }
    if let Some(most) = most {
        book.shared.need(most, &mut book.styles);
    }
}

/// How many rows the sheet can have.
fn most_rows(sheet: &Sheet) -> u32 {
    if sheet.text.is_some() { MAX_TEXT_ROWS } else { MAX_ROWS }
}

/// Rows and columns up to the last value.
fn used(sheet: &Sheet) -> (u32, u32) {
    match &sheet.text {
        Some(text) => (text.row_count() as u32, text.cols as u32),
        None => (sheet.grid.used_rows(), sheet.grid.cols),
    }
}

/// Rows and columns up to the last one with anything to see.
fn drawn(sheet: &Sheet, book: &Book, looks: &mut Looks, fonts: &mut Fonts) -> (u32, u32) {
    let (mut rows, mut cols) = used(sheet);
    if let Some(text) = &sheet.text {
        return ((text.expected_rows() as u32).clamp(rows, MAX_TEXT_ROWS), cols);
    }
    let mut visible = |xf: u32| {
        let look = looks.plain(xf, &book.styles, fonts);
        looks.get(look).visible
    };
    let mut later = sheet.grid.rows().iter().rev().take_while(|row| row.index >= rows).take(20_000);
    if let Some(row) = later.find(|row| sheet.grid.cells(row).iter().any(|cell| visible(cell.xf))) {
        rows = row.index + 1;
    }
    for row in sheet.grid.rows().iter().take(2000) {
        let last = sheet.grid.cells(row).iter().rev().find(|cell| visible(cell.xf));
        cols = cols.max(last.map_or(0, |cell| u32::from(cell.col) + 1));
    }
    for c in &sheet.columns {
        if c.xf != NO_XF && c.last < MAX_COLS - 1 && visible(c.xf) {
            cols = cols.max(c.last + 1);
        }
    }
    let ranges = sheet.merges.iter().chain(sheet.tables.iter().map(|table| &table.range));
    for range in ranges.filter(|range| range.r1 < MAX_ROWS - 1 && range.c1 < MAX_COLS - 1) {
        (rows, cols) = (rows.max(range.r1 + 1), cols.max(range.c1 + 1));
    }
    for &Line { cell: (row, col), .. } in sheet.sparklines.iter().flat_map(|group| &group.lines) {
        (rows, cols) = (rows.max(row + 1), cols.max(col + 1));
    }
    (rows, cols)
}
