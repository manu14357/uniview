//! Tables of Excel that are embedded in a sheet, such as bills of material.
//! The file has the workbook but no picture of it, so the cells are drawn here
//! as Excel lays them out.

use uniview_sheet::color::Color;
use uniview_sheet::grid::{Range, Value, NO_XF};
use uniview_sheet::parts::Parts;
use uniview_sheet::sheet::{RowReader, Sheet};
use uniview_sheet::style::{Fill, Font, Horizontal, Line, Look, Vertical};
use uniview_sheet::tile::{shown, NUMBER};
use uniview_sheet::xlsx::{self, rows::Rows};

use crate::grey::Grey;

/// More cells than this are not on one sheet of paper.
const MOST_CELLS: u32 = 100_000;
/// Pixels in a point.
const POINT: f64 = 96.0 / 72.0;
/// Pixels between the edge of a cell and its text.
const SPACE: f64 = 3.0;
/// How far below the base line of a text its box ends, and how high the box
/// is, for a font of the size 1.
const DESCENT: f64 = 0.25;
const LINE: f64 = 1.22;
/// The widths of texts are not exact, so a little too much is no reason to cut.
const ENOUGH: f64 = 1.08;
const GRIDLINE: [u8; 3] = [212; 3];

/// Lengths are pixels from the upper left corner, as in Excel.
#[derive(Debug, Default)]
pub struct Table {
    pub width: f64,
    pub height: f64,
    pub fills: Vec<([f64; 4], [u8; 3])>,
    pub lines: Vec<Stroke>,
    pub texts: Vec<Text>,
    /// It has pictures or charts, which are not drawn.
    pub has_drawings: bool,
}

#[derive(Debug, PartialEq)]
pub struct Stroke {
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub width: f64,
    pub rgb: [u8; 3],
}

#[derive(Debug, PartialEq)]
pub struct Text {
    pub text: String,
    pub font: String,
    pub size: f64,
    pub bold: bool,
    /// Where the base line starts, has its middle or ends.
    pub at: [f64; 2],
    pub side: Side,
    /// Counter-clockwise.
    pub angle: f64,
    pub rgb: [u8; 3],
    /// How wide the text is, about, where it has a line below.
    pub underline: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Middle,
    Right,
}

impl Table {
    /// How well the lines of the table fit to a picture of a sheet: 0 for not at
    /// all, and up to 1. `place` turns places on the table into pixels.
    pub fn fit(&self, picture: &Grey, place: impl Fn([f64; 2]) -> [f64; 2]) -> f64 {
        /// Pixels between a line and what is beside it.
        const BESIDE: f64 = 2.0;
        const STEPS: u32 = 8;
        let light = |x: f64, y: f64| {
            let is_inside = x >= 0.0 && y >= 0.0 && x < picture.width as f64 && y < picture.height as f64;
            is_inside.then(|| f64::from(picture.pixels[y as usize * picture.width + x as usize]))
        };
        let (mut sum, mut count) = (0.0, 0);
        for line in &self.lines {
            let (from, to) = (place(line.from), place(line.to));
            let across = if line.from[0] == line.to[0] { [1.0, 0.0] } else { [0.0, 1.0] };
            for step in 1..STEPS {
                let part = f64::from(step) / f64::from(STEPS);
                let at = |by: f64| light(from[0] + part * (to[0] - from[0]) + by * across[0], from[1] + part * (to[1] - from[1]) + by * across[1]);
                if let (Some(before), Some(on), Some(after)) = (at(-BESIDE), at(0.0), at(BESIDE)) {
                    sum += (before + after) / 2.0 - on;
                    count += 1;
                }
            }
        }
        sum / f64::from(count.max(1)) / 255.0
    }
}

/// The part of a workbook that a document shows it is embedded in.
pub fn read(file: &[u8]) -> Option<Table> {
    let parts = Parts::open(file.to_vec())?;
    let (mut book, sheets, _) = xlsx::read(&parts, &parts.main_part()?).ok()?;
    let part = sheets.get(book.first_visible(book.active))?;
    let mut sheet = Sheet::default();
    let rels = parts.rels(part);
    let has_drawings = rels.iter().any(|rel| rel.kind == "drawing");
    if let Some(mut rows) = Rows::new(parts.feed(part)?, rels, &mut sheet, &mut book) {
        while !rows.read(&mut sheet, &mut book) {}
    }
    let rows = sheet.grid.rows().last().map_or(0, |row| row.index);
    let used = Range { r0: 0, c0: 0, r1: rows, c1: sheet.grid.cols.saturating_sub(1) };
    let range = book.shown.unwrap_or(used);
    if (range.r1 - range.r0 + 1).saturating_mul(range.c1 - range.c0 + 1) > MOST_CELLS {
        return None;
    }
    let cells = (range.r0..=range.r1).flat_map(|r| (range.c0..=range.c1).map(move |c| (r, c)));
    let text = |(r, c)| match sheet.grid.cell(r, c)?.value() {
        Value::Shared(text) => Some(text),
        _ => None,
    };
    if let Some(last) = cells.filter_map(text).max() {
        book.shared.need(last, &mut book.styles);
    }
    book.styles.complete();
    let normal = book.styles.default_font().clone();
    let digit = (width_of("0", &normal)).round().max(1.0);
    let column = |col: u32| match sheet.column(col) {
        Some(columns) if columns.hidden => 0.0,
        found => match found.and_then(|columns| columns.width).or(sheet.default_width) {
            Some(width) => ((256.0 * width + (128.0 / digit).trunc()) / 256.0 * digit).trunc(),
            None => ((sheet.base_width.unwrap_or(8.0) * digit + 5.0) / 8.0).ceil() * 8.0,
        },
    };
    let usual_height = sheet.default_height.map_or(normal.size * 1.36, |height| height);
    let row = |row: u32| {
        let format = sheet.grid.row(row).map(|row| row.format);
        let is_hidden = format.map_or(sheet.rest_hidden, |format| format.hidden);
        let points = format.and_then(|format| format.height).unwrap_or(usual_height);
        if is_hidden { 0.0 } else { (f64::from(points) * POINT).round() }
    };
    let places = |from: u32, to: u32, size: &dyn Fn(u32) -> f64| {
        let mut end = 0.0;
        let mut all = vec![end];
        all.extend((from..=to).map(|i| {
            end += size(i);
            end
        }));
        all
    };
    let layout = Layout { xs: places(range.c0, range.c1, &column), ys: places(range.r0, range.r1, &row), range };
    let mut table = Table { width: *layout.xs.last()?, height: *layout.ys.last()?, has_drawings, ..Table::default() };
    if !(table.width > 0.0 && table.height > 0.0) {
        return None;
    }

    let look = |row: u32, col: u32| {
        let own = sheet.grid.cell(row, col).map(|cell| cell.xf);
        let row_xf = sheet.grid.row(row).map_or(NO_XF, |row| row.format.xf);
        book.styles.look(own.unwrap_or_else(|| sheet.empty_xf(row_xf, col)), std::iter::empty())
    };
    let merged = |row: u32, col: u32| sheet.merges.iter().find(|merge| merge.contains(row, col));
    let mut gridlines = Vec::new();
    for r in range.r0..=range.r1 {
        for c in range.c0..=range.c1 {
            let look = look(r, c);
            let merge = merged(r, c);
            let [x0, y0, x1, y1] = layout.cell(r, c);
            if x0 == x1 || y0 == y1 {
                continue;
            }
            // Nothing is drawn within merged cells.
            let ends = merge.map_or([true; 4], |m| [c == m.c0, r == m.r0, c == m.c1, r == m.r1]);
            let sides = [([x0, y0], [x0, y1]), ([x0, y0], [x1, y0]), ([x1, y0], [x1, y1]), ([x0, y1], [x1, y1])];
            let border = &look.border;
            let is_filled = fill(&look.fill).inspect(|rgb| table.fills.push(([x0, y0, x1, y1], *rgb))).is_some();
            for (i, line) in [border.left, border.top, border.right, border.bottom].into_iter().enumerate().filter(|(i, _)| ends[*i]) {
                let (from, to) = sides[i];
                if line.kind > 0 {
                    table.lines.extend(strokes(line, from, to));
                } else if i > 1 && sheet.view.gridlines && !is_filled {
                    gridlines.push(Stroke { from, to, width: 1.0, rgb: GRIDLINE });
                }
            }
            if merge.is_some_and(|merge| (merge.r0, merge.c0) != (r, c)) {
                continue;
            }
            let Some(cell) = sheet.grid.cell(r, c).filter(|cell| !cell.is_blank()) else { continue };
            let Some(format) = book.styles.formats.get(look.format as usize) else { continue };
            let (value, kind) = shown(&book, &sheet, cell.value(), format);
            let mut area = merge.map_or([x0, y0, x1, y1], |merge| layout.area(merge));
            if look.align.h == Horizontal::CenterContinuous {
                let is_free = |col: &u32| sheet.grid.cell(r, *col).is_none_or(|cell| cell.is_blank());
                area[2] = (c + 1..=range.c1).take_while(is_free).last().map_or(area[2], |col| layout.cell(r, col)[2]);
            }
            let rgb = value.color.or(look.font.color.rgb()).map_or([0; 3], rgb_of);
            // Long texts go on over empty cells beside them, up to the edge of what is shown.
            let is_free = |col: &u32| merge.is_none() && merged(r, *col).is_none() && sheet.grid.cell(r, *col).is_none_or(|cell| cell.is_blank());
            let right = (c + 1..=range.c1).take_while(is_free).last().map_or(area[2], |col| layout.cell(r, col)[2].max(area[2]));
            let left = (range.c0..c).rev().take_while(is_free).last().map_or(area[0], |col| layout.cell(r, col)[0]);
            write(&value.copied(), kind, &look, area, [left, right], rgb, &mut table.texts);
        }
    }
    // Lines of cells come last, over those that are always there.
    gridlines.append(&mut table.lines);
    table.lines = gridlines;
    Some(table)
}

/// Where columns and rows start, and the last ones end.
struct Layout {
    xs: Vec<f64>,
    ys: Vec<f64>,
    range: Range,
}

impl Layout {
    fn cell(&self, row: u32, col: u32) -> [f64; 4] {
        self.area(&Range { r0: row, c0: col, r1: row, c1: col })
    }

    /// Left, top, right and bottom of the part that is shown.
    fn area(&self, r: &Range) -> [f64; 4] {
        let at = |places: &[f64], i: u32, first: u32| places[(i.max(first) - first).min(places.len() as u32 - 1) as usize];
        let (c, r_) = (self.range.c0, self.range.r0);
        [at(&self.xs, r.c0, c), at(&self.ys, r.r0, r_), at(&self.xs, r.c1.saturating_add(1), c), at(&self.ys, r.r1.saturating_add(1), r_)]
    }
}

fn rgb_of(rgb: u32) -> [u8; 3] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}

fn fill(fill: &Fill) -> Option<[u8; 3]> {
    let known = |color: &Color, usual: u32| color.rgb().unwrap_or(usual);
    match fill {
        Fill::None => None,
        Fill::Solid(color) => color.rgb().map(rgb_of),
        // As dense as the pattern, about.
        Fill::Pattern { fg, bg, .. } => {
            let (a, b) = (rgb_of(known(fg, 0)), rgb_of(known(bg, 0xffffff)));
            Some([0, 1, 2].map(|i| ((u16::from(a[i]) + 2 * u16::from(b[i])) / 3) as u8))
        }
        Fill::Gradient(gradient) => gradient.stops.first().and_then(|(_, color)| color.rgb()).map(rgb_of),
    }
}

/// The lines of a side of a cell; two for a double one.
fn strokes(line: Line, from: [f64; 2], to: [f64; 2]) -> Vec<Stroke> {
    let width = match line.kind {
        2 | 8 | 10 | 12 | 13 => 2.0,
        5 => 3.0,
        7 => 0.5,
        _ => 1.0,
    };
    let rgb = line.color.rgb().map_or([0; 3], rgb_of);
    let is_upright = from[0] == to[0];
    let beside = |by: f64| {
        let by = if is_upright { [by, 0.0] } else { [0.0, by] };
        Stroke { from: [from[0] + by[0], from[1] + by[1]], to: [to[0] + by[0], to[1] + by[1]], width, rgb }
    };
    if line.kind == 6 { vec![beside(-1.0), beside(1.0)] } else { vec![beside(0.0)] }
}

/// Adds the lines of a text in a cell. `kind` tells numbers from others, and
/// `free` is how far to the left and to the right a text can go on.
fn write(text: &str, kind: u8, look: &Look, [x0, y0, x1, y1]: [f64; 4], free: [f64; 2], rgb: [u8; 3], texts: &mut Vec<Text>) {
    let (font, align) = (&look.font, &look.align);
    let size = f64::from(font.size) * POINT;
    let is_turned = align.rotation != 0 && align.rotation.abs() <= 90;
    let indent = f64::from(align.indent) * 9.0;
    let room = (x1 - x0 - 2.0 * SPACE - indent).max(1.0);
    let side = match align.h {
        Horizontal::Left | Horizontal::Fill | Horizontal::Justify => Side::Left,
        Horizontal::Center | Horizontal::CenterContinuous | Horizontal::Distributed => Side::Middle,
        Horizontal::Right => Side::Right,
        Horizontal::General => match kind {
            0 => Side::Left,
            NUMBER => Side::Right,
            _ => Side::Middle,
        },
    };
    let lines = if is_turned {
        vec![text.replace('\n', " ")]
    } else if kind == NUMBER && !text.contains('.') && width_of(text, font) > ENOUGH * (x1 - x0) {
        // Excel does not show a part of a number.
        vec!["#".repeat((room / width_of("#", font)) as usize)]
    } else if align.wrap && kind != NUMBER {
        text.lines().flat_map(|line| wrap(line, font, room)).collect()
    } else {
        let room = match side {
            Side::Left => free[1] - x0,
            Side::Middle => 2.0 * ((x0 + x1) / 2.0 - free[0]).min(free[1] - (x0 + x1) / 2.0),
            Side::Right => x1 - free[0],
        };
        vec![cut(text.replace(['\n', '\r'], ""), side, font, ENOUGH * room)]
    };
    let x = match side {
        Side::Left => x0 + SPACE + indent,
        Side::Middle => (x0 + x1) / 2.0,
        Side::Right => x1 - SPACE - indent,
    };
    let step = LINE * size;
    let mut add = |text: String, at: [f64; 2], side: Side, angle: f64| {
        if !text.trim().is_empty() {
            let underline = (font.underline > 0).then(|| width_of(&text, font));
            texts.push(Text { text, font: font.name.to_string(), size, bold: font.bold, at, side, angle, rgb, underline });
        }
    };
    if is_turned {
        // Around the middle of the cell.
        let angle = f64::from(align.rotation).to_radians();
        let down = (LINE / 2.0 - DESCENT) * size;
        let middle = [(x0 + x1) / 2.0 + down * angle.sin(), (y0 + y1) / 2.0 + down * angle.cos()];
        return lines.into_iter().for_each(|line| add(line, middle, Side::Middle, angle));
    }
    let height = step * lines.len() as f64;
    let top = match align.v {
        Vertical::Top | Vertical::Justify => y0 + 1.0,
        Vertical::Center | Vertical::Distributed => (y0 + y1 - height) / 2.0,
        Vertical::Bottom => y1 - 1.0 - height,
    };
    for (i, line) in lines.into_iter().enumerate() {
        add(line, [x, top + step * (i + 1) as f64 - DESCENT * size], side, 0.0);
    }
}

/// Leaves out the letters that are outside of the cell.
fn cut(text: String, side: Side, font: &Font, room: f64) -> String {
    let mut width = width_of(&text, font);
    let mut letters = text.chars();
    while width > room {
        let first = if side == Side::Left { None } else { letters.next() };
        let last = if side == Side::Right { None } else { letters.next_back() };
        width -= [first, last].into_iter().flatten().map(|c| width_of_letter(c, font)).sum::<f64>();
        if first.or(last).is_none() {
            break;
        }
    }
    letters.as_str().to_string()
}

/// Breaks a text into lines of at most `room` pixels.
fn wrap(text: &str, font: &Font, room: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let (mut line, mut width) = (String::new(), 0.0);
    for word in text.split_inclusive(' ') {
        if !line.is_empty() && width + width_of(word.trim_end(), font) > room {
            lines.push(std::mem::take(&mut line).trim_end().to_string());
            width = 0.0;
        }
        for c in word.chars() {
            let more = width_of_letter(c, font);
            // A word that is too long is broken as well.
            if c != ' ' && !line.is_empty() && width + more > room {
                lines.push(std::mem::take(&mut line));
                width = 0.0;
            }
            line.push(c);
            width += more;
        }
    }
    lines.push(line);
    lines
}

/// The width of a text in pixels, from the widths that letters have in Arial.
/// The browser draws the text; this is only to break it like Excel does.
fn width_of(text: &str, font: &Font) -> f64 {
    text.chars().map(|c| width_of_letter(c, font)).sum()
}

fn width_of_letter(letter: char, font: &Font) -> f64 {
    let narrow = if ["Calibri", "Arial Narrow"].contains(&&*font.name) { 0.91 } else { 1.0 };
    let units = match letter {
        'i' | 'j' | 'l' | '\'' | '|' => 0.24,
        ' ' | '.' | ',' | ':' | ';' | '!' | 'I' | 'f' | 't' | '/' | '\\' | '[' | ']' => 0.278,
        'r' | '-' | '(' | ')' | '"' | '*' | '`' => 0.34,
        'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' | 'J' => 0.5,
        'm' | 'M' => 0.833,
        'w' | 'C' | 'D' | 'H' | 'N' | 'R' | 'U' => 0.722,
        'G' | 'O' | 'Q' => 0.778,
        'W' | '@' => 0.95,
        'A' | 'B' | 'E' | 'K' | 'P' | 'S' | 'V' | 'X' | 'Y' | '&' => 0.667,
        'F' | 'T' | 'Z' => 0.611,
        c if c as u32 >= 0x2e80 => 1.0,
        _ => 0.556,
    };
    units * narrow * if font.bold { 1.06 } else { 1.0 } * f64::from(font.size) * POINT
}
