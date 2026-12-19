//! Tables on slides.

use std::ops::Range;
use std::rc::Rc;

use uniview_opc::{Node, Tree};

use crate::fill::Fill;
use crate::geometry::{point, Path, Point, Rect};
use crate::line::LineStyle;
use crate::list::{Break, List};
use crate::outline::EMU;
use crate::shape::{Drawer, Placing};
use crate::text::{draw_body, read_body, Anchor, Direction, Laid, Look, TextBody, TextLevels};
use crate::theme::StyleList;
use crate::Color;

mod built_in;

/// Larger tables are cut: nobody makes them, and a page has no room for them.
const MOST_COLUMNS: usize = 1000;
const MOST_ROWS: usize = 5000;
const MOST_CELLS: usize = 100_000;

/// What a style says about the text of a cell.
#[derive(Clone, Default)]
struct TextLook {
    bold: Option<bool>,
    italic: Option<bool>,
    color: Option<Color>,
}

struct Cell {
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
    text: TextBody,
    fill: Fill,
    /// From corner to corner: down and up.
    diagonals: [Option<LineStyle>; 2],
}

type Edge = Option<Rc<LineStyle>>;

/// The lines around the cells. Cells side by side share one.
struct Edges {
    columns: usize,
    /// Above every cell, and below the last row.
    level: Vec<Edge>,
    /// Left of every cell, and right of the last column.
    upright: Vec<Edge>,
}

impl Edges {
    fn new(rows: usize, columns: usize) -> Self {
        Self { columns, level: vec![None; (rows + 1) * columns], upright: vec![None; rows * (columns + 1)] }
    }

    fn set_level(&mut self, row: usize, columns: Range<usize>, line: &Edge) {
        for column in columns {
            if let Some(edge) = self.level.get_mut(row * self.columns + column) {
                *edge = line.clone();
            }
        }
    }

    fn set_upright(&mut self, column: usize, rows: Range<usize>, line: &Edge) {
        for row in rows {
            if let Some(edge) = self.upright.get_mut(row * (self.columns + 1) + column) {
                *edge = line.clone();
            }
        }
    }
}

/// A part of a table that a style gives its own look: its name and the cells.
struct Region {
    name: &'static str,
    rows: Range<usize>,
    columns: Range<usize>,
}

/// The parts that `properties` switches on, the strongest last.
fn regions(properties: Option<Node>, rows: usize, columns: usize) -> Vec<Region> {
    let on = |name| properties.and_then(|node| node.flag(name)).unwrap_or(false);
    let region = |name, rows, columns| Region { name, rows, columns };
    let mut found = vec![region("wholeTbl", 0..rows, 0..columns)];
    let (first_row, last_row) = (usize::from(on("firstRow")), usize::from(on("lastRow")));
    let (first_column, last_column) = (usize::from(on("firstCol")), usize::from(on("lastCol")));
    if on("bandCol") {
        for (i, column) in (first_column..columns.saturating_sub(last_column)).enumerate() {
            found.push(region(["band1V", "band2V"][i % 2], 0..rows, column..column + 1));
        }
    }
    if on("bandRow") {
        for (i, row) in (first_row..rows.saturating_sub(last_row)).enumerate() {
            found.push(region(["band1H", "band2H"][i % 2], row..row + 1, 0..columns));
        }
    }
    let (end_row, end_column) = (rows.saturating_sub(1), columns.saturating_sub(1));
    if last_column > 0 {
        found.push(region("lastCol", 0..rows, end_column..columns));
    }
    if first_column > 0 {
        found.push(region("firstCol", 0..rows, 0..1));
    }
    if last_row > 0 {
        found.push(region("lastRow", end_row..rows, 0..columns));
    }
    if first_row > 0 {
        found.push(region("firstRow", 0..1, 0..columns));
    }
    for (name, row, column, on) in [
        ("seCell", end_row, end_column, last_row * last_column),
        ("swCell", end_row, 0, last_row * first_column),
        ("neCell", 0, end_column, first_row * last_column),
        ("nwCell", 0, 0, first_row * first_column),
    ] {
        if on > 0 {
            found.push(region(name, row..row + 1, column..column + 1));
        }
    }
    found
}

/// Everything the style of a table gives to its cells.
struct Styled {
    fills: Vec<Option<Fill>>,
    texts: Vec<TextLook>,
    edges: Edges,
    background: Option<Fill>,
}

impl Styled {
    fn new(style: Option<Node>, properties: Option<Node>, rows: usize, columns: usize, look: &Look) -> Self {
        let mut styled = Self {
            fills: vec![None; rows * columns],
            texts: vec![TextLook::default(); rows * columns],
            edges: Edges::new(rows, columns),
            background: None,
        };
        let Some(style) = style else { return styled };
        styled.background = style.child("tblBg").and_then(|background| area_fill(background, look));
        for region in regions(properties, rows, columns) {
            if let Some(part) = style.child(region.name) {
                styled.apply(&region, part, columns, look);
            }
        }
        styled
    }

    fn apply(&mut self, region: &Region, part: Node, columns: usize, look: &Look) {
        let cells = || region.rows.clone().flat_map(|row| region.columns.clone().map(move |c| row * columns + c));
        if let Some(text) = part.child("tcTxStyle") {
            let on = |name| match text.attr(name)? {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            };
            let color = look.colors.inside(text).or_else(|| look.colors.inside(text.child("fontRef")?));
            for cell in cells() {
                let known = &mut self.texts[cell];
                known.bold = on("b").or(known.bold);
                known.italic = on("i").or(known.italic);
                known.color = color.or(known.color);
            }
        }
        let Some(style) = part.child("tcStyle") else { return };
        if let Some(fill) = area_fill(style, look) {
            for cell in cells() {
                self.fills[cell] = Some(fill.clone());
            }
        }
        let Some(borders) = style.child("tcBdr") else { return };
        let (rows, columns) = (region.rows.clone(), region.columns.clone());
        let line = |name: &str| borders.child(name).map(|side| border(side, look));
        if let Some(line) = line("insideH") {
            (rows.start + 1..rows.end).for_each(|row| self.edges.set_level(row, columns.clone(), &line));
        }
        if let Some(line) = line("insideV") {
            (columns.start + 1..columns.end).for_each(|column| self.edges.set_upright(column, rows.clone(), &line));
        }
        for (name, row) in [("top", rows.start), ("bottom", rows.end)] {
            if let Some(line) = line(name) {
                self.edges.set_level(row, columns.clone(), &line);
            }
        }
        for (name, column) in [("left", columns.start), ("right", columns.end)] {
            if let Some(line) = line(name) {
                self.edges.set_upright(column, rows.clone(), &line);
            }
        }
    }
}

/// `a:fill` or `a:fillRef` in a table style.
fn area_fill(node: Node, look: &Look) -> Option<Fill> {
    if let Some(fill) = node.child("fill") {
        return Fill::inside(fill, &look.colors, &look.links);
    }
    let reference = node.child("fillRef")?;
    let found = look.colors.theme.style(StyleList::Fill, reference.int("idx")?)?;
    let colors = look.colors.with_placeholder(look.colors.inside(reference));
    Some(Fill::new(found, &colors, &look.theme_links))
}

/// A side of `a:tcBdr`: a line, or a reference to one of the theme.
fn border(side: Node, look: &Look) -> Edge {
    let line = match side.child("ln") {
        Some(line) => LineStyle::cascade(&[(line, look.colors, look.links)]),
        None => {
            let reference = side.child("lnRef")?;
            let found = look.colors.theme.style(StyleList::Line, reference.int("idx")?)?;
            let colors = look.colors.with_placeholder(look.colors.inside(reference));
            LineStyle::cascade(&[(found, colors, look.theme_links)])
        }
    };
    line.filter(|line| !line.is_none()).map(Rc::new)
}

fn size(node: Node, name: &str) -> f32 {
    (node.num(name).unwrap_or(0.0) / EMU).clamp(0.0, 100_000.0) as f32
}

impl<'a> Drawer<'a, '_> {
    /// Draw `a:tbl`. It starts at the corner of `place`; its rows grow with
    /// their text.
    pub(crate) fn table(&mut self, list: &mut List, table: Node<'a>, place: &Placing) {
        let look = self.look;
        let properties = table.child("tblPr");
        let grid = table.child("tblGrid").into_iter().flat_map(|grid| grid.all("gridCol"));
        let widths: Vec<f32> = grid.take(MOST_COLUMNS).map(|column| size(column, "w")).collect();
        let most = (MOST_CELLS / widths.len().max(1)).min(MOST_ROWS);
        let rows: Vec<Node> = table.all("tr").take(most).collect();
        if widths.is_empty() || rows.is_empty() {
            return;
        }
        let id = properties.and_then(|node| node.child("tableStyleId")).map_or("", |id| id.text().trim());
        let built_in;
        let inline = properties.and_then(|node| node.child("tableStyle"));
        let style = match inline.or_else(|| find_style(self.table_styles?, id)) {
            Some(found) => Some(found),
            None => {
                built_in = built_in::style(id).map(|text| Tree::parse(&text));
                built_in.as_ref().and_then(Tree::root)
            }
        };
        let mut styled = Styled::new(style, properties, rows.len(), widths.len(), &look);
        let cells = self.cells(&rows, widths.len(), &mut styled);

        let mut x = vec![0.0];
        x.extend(widths.iter().scan(0.0, |at, width| {
            *at += width;
            Some(*at)
        }));
        let heights: Vec<f32> = rows.iter().map(|row| size(*row, "h")).collect();
        let y = self.row_edges(&cells, &x, heights);
        let total = Rect::new(0.0, 0.0, x[widths.len()], y[rows.len()]);
        let from_right = properties.and_then(|node| node.flag("rtl")).unwrap_or(false);
        let across = |column: usize| if from_right { total.width - x[column] } else { x[column] };

        list.scope(|list| {
            let rect = Rect { width: total.width, height: total.height, ..place.rect };
            list.transform(Placing { rect, turn: place.turn, flip_x: false, flip_y: false }.matrix());
            let own = properties.and_then(|node| Fill::inside(node, &look.colors, &look.links));
            if let Some(fill) = own.or(styled.background.take()) {
                self.fill(list, &Path::rect(total), total, &fill);
            }
            let rect = |cell: &Cell| {
                let corner = point(across(cell.column), y[cell.row]);
                Rect::around(corner, point(across(cell.column + cell.columns), y[cell.row + cell.rows]))
            };
            for cell in &cells {
                match &cell.fill {
                    Fill::Solid(color) => list.fill_rect(rect(cell), *color),
                    fill => self.fill(list, &Path::rect(rect(cell)), rect(cell), fill),
                }
            }
            for cell in &cells {
                let rect = rect(cell);
                draw_body(&cell.text, list, self.fonts, rect);
                let last = cell.column + cell.columns >= widths.len();
                list.text_break(if last { Break::Paragraph } else { Break::Cell });
                for (line, from, to) in [(0, rect.y, rect.bottom()), (1, rect.bottom(), rect.y)] {
                    if let Some(line) = &cell.diagonals[line] {
                        let mut path = Path::default();
                        path.move_to(rect.x, from).line_to(rect.right(), to);
                        line.draw(list, &path, rect);
                    }
                }
            }
            draw_edges(list, &styled.edges, rows.len(), across, &y);
        });
    }

    fn cells(&mut self, rows: &[Node<'a>], columns: usize, styled: &mut Styled) -> Vec<Cell> {
        let look = self.look;
        let mut cells = Vec::new();
        for (row, node) in rows.iter().enumerate() {
            for (column, cell) in node.all("tc").take(columns).enumerate() {
                let covered = |name| cell.flag(name).unwrap_or(false);
                if covered("hMerge") || covered("vMerge") {
                    continue;
                }
                let span = |name, most: usize| cell.int(name).unwrap_or(1).clamp(1, most as i64) as usize;
                let (across, down) = (span("gridSpan", columns - column), span("rowSpan", rows.len() - row));
                let properties = cell.child("tcPr");
                let at = row * columns + column;
                let fill = properties.and_then(|node| Fill::inside(node, &look.colors, &look.links));
                let line = |name: &str| {
                    let line = properties?.child(name)?;
                    LineStyle::cascade(&[(line, look.colors, look.links)])
                };
                // Lines inside merged cells are not seen.
                for inner in row + 1..row + down {
                    styled.edges.set_level(inner, column..column + across, &None);
                }
                for inner in column + 1..column + across {
                    styled.edges.set_upright(inner, row..row + down, &None);
                }
                let seen = |line: LineStyle| Some(line).filter(|line| !line.is_none()).map(Rc::new);
                for (name, edge) in [("lnT", row), ("lnB", row + down)] {
                    if let Some(line) = line(name) {
                        styled.edges.set_level(edge, column..column + across, &seen(line));
                    }
                }
                for (name, edge) in [("lnL", column), ("lnR", column + across)] {
                    if let Some(line) = line(name) {
                        styled.edges.set_upright(edge, row..row + down, &seen(line));
                    }
                }
                cells.push(Cell {
                    row,
                    column,
                    rows: down,
                    columns: across,
                    text: self.cell_text(cell, properties, &styled.texts[at]),
                    fill: fill.or_else(|| styled.fills[at].clone()).unwrap_or(Fill::None),
                    diagonals: [line("lnTlToBr"), line("lnBlToTr")].map(|line| line.filter(|line| !line.is_none())),
                });
            }
        }
        cells
    }

    fn cell_text(&self, cell: Node, properties: Option<Node>, styled: &TextLook) -> TextBody {
        let Some(body) = cell.child("txBody") else { return TextBody::default() };
        let mut levels: TextLevels = (*self.levels).clone();
        if styled.bold.is_some() || styled.italic.is_some() || styled.color.is_some() {
            levels.change(|chars| {
                chars.bold = styled.bold.unwrap_or(chars.bold);
                chars.italic = styled.italic.unwrap_or(chars.italic);
                if let Some(color) = styled.color {
                    chars.fill = Fill::Solid(color);
                }
            });
        }
        if let Some(styles) = body.child("lstStyle") {
            levels.apply(styles, &self.look);
        }
        let mut text = read_body(body, &[], &levels, &self.look);
        let margin = |name, usual: f32| {
            let value = properties.and_then(|node| node.num(name));
            value.map_or(usual, |value| (value / EMU).clamp(0.0, 5000.0) as f32)
        };
        text.insets = [margin("marL", 9.6), margin("marT", 4.8), margin("marR", 9.6), margin("marB", 4.8)];
        text.anchor = match properties.and_then(|node| node.attr("anchor")) {
            Some("ctr") => Anchor::Middle,
            Some("b") => Anchor::Bottom,
            _ => Anchor::Top,
        };
        text.direction = Direction::named(properties.and_then(|node| node.attr("vert")));
        text
    }

    /// Where the rows start and end: as high as the file says, or more where
    /// the text needs it.
    fn row_edges(&mut self, cells: &[Cell], x: &[f32], mut heights: Vec<f32>) -> Vec<f32> {
        // Cells over several rows come last, as the rows before give them room.
        let mut order: Vec<&Cell> = cells.iter().collect();
        order.sort_by_key(|cell| cell.rows);
        for cell in order.into_iter().filter(|cell| cell.text.direction == Direction::Across) {
            let [left, top, right, bottom] = cell.text.insets;
            let width = x[cell.column + cell.columns] - x[cell.column] - left - right;
            let needed = Laid::new(&cell.text, self.fonts, width, f32::INFINITY).height + top + bottom;
            let rows = cell.row..cell.row + cell.rows;
            let missing = needed - heights[rows.clone()].iter().sum::<f32>();
            if missing > 0.0 {
                heights[rows.end - 1] += missing;
            }
        }
        let mut y = vec![0.0];
        for height in heights {
            y.push(y[y.len() - 1] + height);
        }
        y
    }
}

fn find_style<'a>(styles: &'a Tree, id: &str) -> Option<Node<'a>> {
    let mut all = styles.root()?.all("tblStyle");
    all.find(|style| style.attr("styleId").is_some_and(|known| known.eq_ignore_ascii_case(id)))
}

/// Draw the lines between the cells, long ones in one piece.
fn draw_edges(list: &mut List, edges: &Edges, rows: usize, x: impl Fn(usize) -> f32, y: &[f32]) {
    let same = |a: &Edge, b: &Edge| match (a, b) {
        (Some(a), Some(b)) => Rc::ptr_eq(a, b) || a == b,
        (None, None) => true,
        _ => false,
    };
    let mut draw = |line: &Edge, from: Point, to: Point| {
        if let Some(line) = line {
            line.draw_rule(list, from, to);
        }
    };
    for row in 0..=rows {
        let line = &edges.level[row * edges.columns..(row + 1) * edges.columns];
        let mut start = 0;
        for end in 1..=edges.columns {
            if end == edges.columns || !same(&line[end], &line[start]) {
                draw(&line[start], point(x(start), y[row]), point(x(end), y[row]));
                start = end;
            }
        }
    }
    for column in 0..=edges.columns {
        let at = |row: usize| &edges.upright[row * (edges.columns + 1) + column];
        let mut start = 0;
        for end in 1..=rows {
            if end == rows || !same(at(end), at(start)) {
                draw(at(start), point(x(column), y[start]), point(x(column), y[end]));
                start = end;
            }
        }
    }
}
