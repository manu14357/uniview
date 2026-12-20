//! Puts the tables of a page into one sheet, below each other as Excel does.
//! A table inside of a cell takes the cells from there on.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_opc::relationships::is_safe_link;

use crate::book::Book;
use crate::csv::looks_numeric;
use crate::formula::error_code;
use crate::grid::{Cell, Range, RowFormat, Value, MAX_COLS, MAX_ROWS, NO_XF};
use crate::sheet::{Columns, Link, RowReader, Sheet};
use crate::style::{Border, Fill, Horizontal, Line, Styles};
use crate::tags::{integer, number};
use crate::xml2003::styles::named_format;

use super::css::{length, Look, Rules};
use super::markup::{self, attributes, Token};
use super::text::Writer;

/// Bytes of text read in one go: about a millisecond's worth.
const PIECE: usize = 128 << 10;

/// Tables in each other up to this depth; deeper ones are read as text.
const MOST_LEVELS: usize = 32;

/// Columns without a width are as wide as their texts, within these limits in pixels.
const WIDTHS: (f64, f64) = (64.0, 420.0);

/// How a table, a row or a cell looks, and its numbers in the workbook's list.
struct Known {
    look: Look,
    /// The line around every cell of a table with the attribute `border`.
    grid: Line,
    /// As it is, with line breaks, with a number in it, and with both.
    xfs: [Option<u32>; 4],
}

/// A cell of an earlier row that reaches down into others.
struct Reaching {
    from: u32,
    to: u32,
    last_row: u32,
}

/// A table that is open.
struct Level {
    first_col: u32,
    row: u32,
    col: u32,
    has_rows: bool,
    /// The last row that this table and those in it use, and the column after the last.
    bottom: u32,
    right: u32,
    reaching: Vec<Reaching>,
    look: usize,
    row_look: usize,
    /// Columns that `col` elements were read for.
    sized: u32,
}

/// A cell that is open, or text outside of all tables.
struct OpenCell {
    row: u32,
    col: u32,
    rows: u32,
    cols: u32,
    look: usize,
    writer: Writer,
    link: Option<String>,
    /// What Excel's own attributes say about the value.
    number: Option<String>,
    error: Option<u8>,
    flag: Option<bool>,
    is_text: bool,
    /// It goes on behind a table inside of it, or is outside of all.
    is_extra: bool,
}

pub struct Rows {
    text: Rc<str>,
    at: usize,
    rules: Rules,
    looks: Vec<Known>,
    by_key: HashMap<(usize, String), usize>,
    levels: Vec<Level>,
    cell: Option<OpenCell>,
    /// The first row below all tables.
    next_row: u32,
    /// Widths in pixels that the page gives, and hidden columns.
    widths: Vec<(Option<f64>, bool)>,
    /// The most characters in a column.
    longest: Vec<usize>,
    sized: bool,
}

impl Rows {
    pub fn new(text: String) -> Rows {
        let page = Known { look: Look::default(), grid: Line::default(), xfs: [None; 4] };
        Rows {
            text: text.into(),
            at: 0,
            rules: Rules::default(),
            looks: vec![page],
            by_key: HashMap::new(),
            levels: Vec::new(),
            cell: None,
            next_row: 0,
            widths: Vec::new(),
            longest: Vec::new(),
            sized: false,
        }
    }

    /// The look of an element inside of another one, from its declarations.
    fn look(&mut self, parent: usize, declarations: String, is_cell: bool, grid: Option<Line>) -> usize {
        let key = (parent, declarations);
        if let Some(&at) = self.by_key.get(&key) {
            return at;
        }
        let outer = &self.looks[parent];
        let grid = grid.unwrap_or(outer.grid);
        let mut look = outer.look.inherited();
        if is_cell {
            look.border = Border { left: grid, right: grid, top: grid, bottom: grid, ..Border::default() };
        }
        look.apply(&key.1);
        self.looks.push(Known { look, grid, xfs: [None; 4] });
        self.by_key.insert(key, self.looks.len() - 1);
        self.looks.len() - 1
    }

    /// The declarations for an element: those of its attributes, of the rules and its own.
    fn declarations(&self, name: &str, rest: &str) -> String {
        let (mut out, mut own, mut classes) = (String::new(), None, None);
        if name == "th" {
            out.push_str("font-weight:bold;text-align:center;");
        }
        for (key, value) in attributes(rest) {
            match &*key {
                "bgcolor" => out += &format!("background:{value};"),
                "align" => out += &format!("text-align:{value};"),
                "valign" => out += &format!("vertical-align:{value};"),
                "class" => classes = Some(value),
                "style" => own = Some(value),
                _ => {}
            }
        }
        self.rules.add(name, classes.as_deref().unwrap_or(""), &mut out);
        out.push_str(own.as_deref().unwrap_or(""));
        out
    }

    fn open(&mut self, name: &str, rest: &str, sheet: &mut Sheet, book: &mut Book) {
        match name {
            "style" => {
                let inside = self.inside(name);
                self.rules.read(&self.text[inside]);
            }
            "script" | "title" | "xml" | "select" | "textarea" | "noscript" => {
                self.inside(name);
            }
            "body" => {
                let declarations = self.declarations(name, rest);
                let at = self.look(0, declarations, false, None);
                self.looks[0].look = self.looks[at].look.inherited();
                self.looks[0].look.fill = Fill::None;
            }
            "table" if self.levels.len() < MOST_LEVELS => self.table(rest, sheet, book),
            "col" => self.column(rest),
            "tr" if !self.levels.is_empty() => self.row(rest, sheet, book),
            "td" | "th" if !self.levels.is_empty() => self.start_cell(name, rest, sheet, book),
            "br" | "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "tr" | "table" => {
                self.end_line(sheet, book);
                if name.len() == 2 && name.starts_with('h') && name != "hr" {
                    self.ensure_cell();
                    self.inline("b", "", book);
                }
            }
            "a" => {
                let href = attributes(rest).find(|(key, _)| key == "href").map(|(_, value)| value.into_owned());
                if let (Some(cell), Some(href)) = (&mut self.cell, href) {
                    cell.link.get_or_insert(href);
                }
                self.inline(name, rest, book);
            }
            _ => self.inline(name, rest, book),
        }
    }

    fn close(&mut self, name: &str, sheet: &mut Sheet, book: &mut Book) {
        match name {
            "td" | "th" | "tr" if self.levels.last().is_some() => self.end_cell(sheet, book),
            "table" if self.levels.last().is_some() => self.end_table(sheet, book),
            "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if let Some(cell) = &mut self.cell {
                    cell.writer.close("b");
                }
                self.end_line(sheet, book);
            }
            _ => {
                if let Some(cell) = &mut self.cell {
                    cell.writer.close(name);
                }
            }
        }
    }

    /// Pass over an element that is no text; gives the place of what is in it.
    fn inside(&mut self, name: &str) -> std::ops::Range<usize> {
        let (start, bytes) = (self.at, self.text.as_bytes());
        let mut at = start;
        while let Some(found) = memchr::memmem::find(&bytes[at..], b"</") {
            at += found + 2;
            if bytes[at..].len() >= name.len() && bytes[at..at + name.len()].eq_ignore_ascii_case(name.as_bytes()) {
                self.at = at - 2;
                return start..at - 2;
            }
        }
        self.at = bytes.len();
        start..bytes.len()
    }

    /// An element within a text that changes its font.
    fn inline(&mut self, name: &str, rest: &str, book: &mut Book) {
        let declarations = match name {
            "b" | "strong" => "font-weight:bold",
            "i" | "em" | "cite" => "font-style:italic",
            "u" | "ins" => "text-decoration:underline",
            "s" | "strike" | "del" => "text-decoration:line-through",
            "sub" => "vertical-align:sub",
            "sup" => "vertical-align:super",
            "span" | "font" | "a" => {
                let mut out = String::new();
                for (key, value) in attributes(rest).filter(|_| name == "font") {
                    match &*key {
                        "color" => out += &format!("color:{value};"),
                        "face" => out += &format!("font-family:{value};"),
                        "size" => {
                            let points = [7.5, 10.0, 12.0, 13.5, 18.0, 24.0, 36.0];
                            let size = value.parse::<usize>().ok().and_then(|n| points.get(n.checked_sub(1)?));
                            out += &size.map_or(String::new(), |size| format!("font-size:{size}pt;"));
                        }
                        _ => {}
                    }
                }
                &(out + &self.declarations(name, rest))
            }
            _ => return,
        };
        if let Some(cell) = &mut self.cell {
            cell.writer.open(name, declarations, &self.looks[cell.look].look.font, &mut book.styles);
        }
    }

    fn table(&mut self, rest: &str, sheet: &mut Sheet, book: &mut Book) {
        let (mut row, mut col) = (self.next_row, 0);
        if let Some(level) = self.levels.last() {
            (row, col) = (level.row, level.col);
            if let Some(cell) = &self.cell {
                (row, col) = (cell.row + u32::from(!cell.writer.is_blank()), cell.col);
            }
            // The cell makes room for the table in it.
            self.cell.iter_mut().for_each(|cell| (cell.rows, cell.cols) = (1, 1));
        }
        self.end_cell(sheet, book);
        row = row.max(if self.levels.is_empty() { self.next_row } else { 0 });
        let width = attributes(rest).find(|(key, _)| key == "border").map(|(_, value)| if value.is_empty() { 1.0 } else { length(&value).unwrap_or(0.0) });
        let line = Line { kind: u8::from(width.unwrap_or(0.0) > 0.0), ..Line::default() };
        let mut declarations = self.declarations("table", rest);
        // So that tables with lines and without are told apart.
        declarations.insert_str(0, if line.kind > 0 { "grid:1;" } else { "grid:0;" });
        let parent = self.levels.last().map_or(0, |level| level.row_look);
        let look = self.look(parent, declarations, false, Some(line));
        self.levels.push(Level {
            first_col: col,
            row,
            col,
            has_rows: false,
            bottom: row,
            right: col,
            reaching: Vec::new(),
            look,
            row_look: look,
            sized: col,
        });
    }

    fn end_table(&mut self, sheet: &mut Sheet, book: &mut Book) {
        self.end_cell(sheet, book);
        let Some(inner) = self.levels.pop() else { return };
        let Some(outer) = self.levels.last_mut() else {
            self.next_row = inner.bottom.saturating_add(1);
            return;
        };
        outer.bottom = outer.bottom.max(inner.bottom);
        outer.col = outer.col.max(inner.right);
        outer.right = outer.right.max(inner.right);
        let (row, look) = (outer.bottom.saturating_add(1), outer.row_look);
        self.cell = Some(OpenCell::new(row, inner.first_col, look, true));
    }

    fn column(&mut self, rest: &str) {
        let Some(level) = self.levels.last_mut() else { return };
        let (mut span, mut width, mut look) = (1, None, Look::default());
        for (key, value) in attributes(rest) {
            match &*key {
                "span" => span = integer(value.as_bytes()).unwrap_or(1).clamp(1, MAX_COLS),
                "width" => width = length(&value),
                "style" => look.apply(&value),
                _ => {}
            }
        }
        let end = level.sized.saturating_add(span).min(MAX_COLS);
        for col in std::mem::replace(&mut level.sized, end)..end {
            self.size(col, look.width.or(width), look.hidden);
        }
    }

    fn size(&mut self, col: u32, width: Option<f64>, hidden: bool) {
        let col = col as usize;
        if self.sized || (width.is_none() && !hidden) || col >= MAX_COLS as usize {
            return;
        }
        if self.widths.len() <= col {
            self.widths.resize(col + 1, (None, false));
        }
        let known = &mut self.widths[col];
        *known = (known.0.or(width), known.1 || hidden);
    }

    fn row(&mut self, rest: &str, sheet: &mut Sheet, book: &mut Book) {
        self.end_cell(sheet, book);
        let declarations = self.declarations("tr", rest);
        let Some(level) = self.levels.last_mut() else { return };
        if level.has_rows {
            level.row = level.bottom.max(level.row).saturating_add(1);
        }
        level.has_rows = true;
        level.bottom = level.row;
        level.col = level.first_col;
        let row = level.row;
        level.reaching.retain(|cell| cell.last_row >= row);
        let table = level.look;
        let at = self.look(table, declarations, false, None);
        self.levels.last_mut().expect("a table is open").row_look = at;
        let look = &self.looks[at].look;
        let attribute = attributes(rest).find(|(key, _)| key == "height").and_then(|(_, value)| length(&value));
        let height = look.height.or(attribute).map(|pixels| (pixels * 0.75).min(409.0) as f32);
        if height.is_some() || look.hidden {
            sheet.grid.format_row(row, RowFormat { height: height.filter(|height| *height > 0.0), hidden: look.hidden, xf: NO_XF });
        }
    }

    fn start_cell(&mut self, name: &str, rest: &str, sheet: &mut Sheet, book: &mut Book) {
        self.end_cell(sheet, book);
        let declarations = self.declarations(name, rest);
        let level = self.levels.last_mut().expect("a table is open");
        level.has_rows = true;
        while let Some(above) = level.reaching.iter().find(|cell| (cell.from..cell.to).contains(&level.col)) {
            level.col = above.to;
        }
        let (row, col, parent) = (level.row, level.col, level.row_look);
        let look = self.look(parent, declarations, true, None);
        let mut cell = OpenCell::new(row, col, look, false);
        let mut width = self.looks[look].look.width;
        for (key, value) in attributes(rest) {
            let count = || integer(value.trim().as_bytes()).unwrap_or(1);
            match &*key {
                "colspan" => cell.cols = count().clamp(1, MAX_COLS),
                "rowspan" => cell.rows = count().clamp(1, MAX_ROWS),
                "width" => width = width.or_else(|| length(&value)),
                "x:num" => cell.number = Some(value.into_owned()),
                "x:str" => cell.is_text = true,
                "x:err" => cell.error = error_code(&value),
                "x:bool" => cell.flag = Some(value.eq_ignore_ascii_case("true")),
                _ => {}
            }
        }
        if cell.cols == 1 {
            self.size(col, width, false);
        }
        self.cell = Some(cell);
    }

    /// Text outside of tables gets cells of its own.
    fn ensure_cell(&mut self) {
        if self.levels.is_empty() && self.cell.is_none() {
            self.cell = Some(OpenCell::new(self.next_row, 0, 0, true));
        }
    }

    /// A line break: within a cell, or the end of a text outside of tables.
    fn end_line(&mut self, sheet: &mut Sheet, book: &mut Book) {
        if self.levels.is_empty() {
            self.end_cell(sheet, book);
        } else if let Some(cell) = &mut self.cell {
            cell.writer.line_break();
        }
    }

    /// Put the cell that is open into the sheet.
    fn end_cell(&mut self, sheet: &mut Sheet, book: &mut Book) {
        let Some(mut cell) = self.cell.take() else { return };
        let is_blank = cell.writer.is_blank();
        if is_blank && cell.is_extra {
            return;
        }
        let (row, col) = (cell.row, cell.col);
        let end = col.saturating_add(cell.cols);
        match self.levels.last_mut() {
            None => self.next_row = row.saturating_add(1),
            Some(level) => {
                level.col = level.col.max(end);
                level.right = level.right.max(end).min(MAX_COLS);
                level.bottom = level.bottom.max(row);
                if cell.rows > 1 {
                    level.reaching.push(Reaching { from: col, to: end, last_row: row.saturating_add(cell.rows - 1) });
                }
            }
        }
        if row >= MAX_ROWS || col >= MAX_COLS {
            return;
        }
        if cell.rows > 1 || cell.cols > 1 {
            let area = Range { r0: row, c0: col, r1: row.saturating_add(cell.rows - 1), c1: end - 1 };
            sheet.merges.extend(area.checked());
        }
        let (text, runs) = cell.writer.finish();
        if !self.sized && cell.cols == 1 && !cell.is_extra {
            let length = text.lines().map(|line| line.chars().count()).max().unwrap_or(0);
            let col = col as usize;
            self.longest.resize(self.longest.len().max(col + 1), 0);
            self.longest[col] = self.longest[col].max(length);
        }
        let look = &self.looks[cell.look].look;
        let format = look.format.as_deref().map_or("General", named_format);
        let known = match (&cell.number, cell.error, cell.flag) {
            (_, Some(error), _) => Some(Value::Error(error)),
            (_, _, Some(flag)) => Some(Value::Bool(flag)),
            (Some(n), _, _) if !n.is_empty() => number(n.as_bytes()).map(Value::Number),
            (Some(_), _, _) => number(text.replace(',', "").as_bytes()).map(Value::Number),
            // Without a format the number is shown as the page writes it.
            _ if !cell.is_text && !matches!(format, "General" | "@") => number(text.as_bytes()).map(Value::Number),
            _ => None,
        };
        let is_number = known.is_none() && !cell.is_text && format != "@" && looks_numeric(text.as_bytes());
        let is_shown = look.fill != Fill::None || look.border != Border::default();
        let has_lines = text.contains('\n');
        let value = match known {
            Some(value) => value,
            None if is_blank => Value::Blank,
            None => Value::Own(sheet.strings.push_rich(&text, runs)),
        };
        if value != Value::Blank || is_shown {
            let xf = self.xf(cell.look, has_lines, is_number, &mut book.styles);
            sheet.grid.push(row, Cell::new(col, xf, value));
        }
        if let Some(href) = cell.link.filter(|href| is_safe_link(href)) {
            sheet.links.push(Link { range: Range::cell(row, col), address: Some(href), place: None, tooltip: String::new() });
        }
    }

    /// The number of a look, for a text with line breaks and for one that is a number.
    fn xf(&mut self, look: usize, has_lines: bool, is_number: bool, styles: &mut Styles) -> u32 {
        let known = &mut self.looks[look];
        let slot = &mut known.xfs[usize::from(has_lines) + 2 * usize::from(is_number)];
        *slot.get_or_insert_with(|| {
            let look = &known.look;
            let mut align = look.align;
            align.wrap |= has_lines;
            if is_number && align.h == Horizontal::General {
                align.h = Horizontal::Right;
            }
            let format = styles.format_of(look.format.as_deref().map_or("General", named_format));
            styles.add(look.font.clone(), look.fill.clone(), look.border, format, align)
        })
    }

    /// The columns, as wide as the page says or as the first texts ask for.
    fn set_columns(&mut self, sheet: &mut Sheet) {
        self.sized = true;
        let count = self.widths.len().max(self.longest.len());
        for col in 0..count {
            let (width, hidden) = self.widths.get(col).copied().unwrap_or_default();
            let longest = self.longest.get(col).copied().unwrap_or(0);
            let width = width.unwrap_or_else(|| (longest as f64 * 7.0 + 12.0).clamp(WIDTHS.0, WIDTHS.1));
            let hidden = hidden || width == 0.0;
            sheet.columns.push(Columns { first: col as u32, last: col as u32, width: Some(width), hidden, xf: NO_XF });
        }
    }
}

impl OpenCell {
    fn new(row: u32, col: u32, look: usize, is_extra: bool) -> OpenCell {
        OpenCell {
            row,
            col,
            rows: 1,
            cols: 1,
            look,
            writer: Writer::default(),
            link: None,
            number: None,
            error: None,
            flag: None,
            is_text: false,
            is_extra,
        }
    }
}

impl RowReader for Rows {
    fn read(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool {
        let text = self.text.clone();
        let stop = self.at + PIECE;
        let mut done = false;
        while self.at < stop && !done {
            let mut at = self.at;
            let token = markup::next(&text, &mut at);
            self.at = at;
            match token {
                None => done = true,
                Some(Token::Text(part)) => {
                    if !part.trim_ascii().is_empty() {
                        self.ensure_cell();
                    }
                    if let Some(cell) = &mut self.cell {
                        cell.writer.push(&markup::decoded(part));
                    }
                }
                Some(Token::Open(name, rest)) => self.open(&name, rest, sheet, book),
                Some(Token::Close(name)) => self.close(&name, sheet, book),
            }
        }
        if done {
            self.end_cell(sheet, book);
        }
        if !self.sized {
            self.set_columns(sheet);
        }
        done
    }
}
