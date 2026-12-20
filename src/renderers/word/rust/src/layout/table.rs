//! Puts the rows of a table on pages.

use super::floats::{grown, Float, Frames};
use super::flow::{Cursor, Filled, Filling, Progress, Region, Source, Stop};
use super::grid::{Grid, GridCell};
use super::item::{Item, Layers};
use super::para::Context;
use super::Layouter;
use crate::model::{Block, Table, WrapSide};
use crate::props::{Border, CellAlign, RowHeight, TextDirection};
use std::rc::Rc;
use uniview_drawing::{Matrix, Point, Rect};

/// Where a table goes on on the next page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableCursor {
    pub row: usize,
    /// For a row that was split: where each of its cells goes on.
    pub cells: Vec<Rest>,
    /// Merged cells that go on: the row and place they start at.
    pub merged: Vec<(usize, usize, Rest)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rest {
    At(Cursor),
    Done,
}

/// A merged cell whose last row was not reached yet.
struct Open {
    row: usize,
    cell: usize,
    /// Its top on this page, and where its content goes on.
    top: f32,
    rest: Rest,
    /// Where its background was left among the items.
    fill: Option<usize>,
}

impl Layouter {
    pub(super) fn table(&mut self, table: &Rc<Table>, cursor: &Cursor, f: &mut Filling<'_>) -> Progress {
        let grid = self.cached_grid(table, f);
        if let Some(float) = table.float.filter(|_| cursor.table.is_none()) {
            if let Some(progress) = self.floating_table(table, &grid, float, f) {
                return progress;
            }
        }
        let start = cursor.table.as_deref().cloned().unwrap_or_default();
        let x = f.region.x + grid.x;
        if cursor.table.is_none() {
            self.below_floats(x, total_width(&grid), f);
        }
        let top = f.y;
        let mut rows = Rows { table, grid: &grid, x, open: Vec::new(), y: top, finished: Vec::new() };
        let mark = f.layers.mark();
        if cursor.table.is_some() && start.row >= grid.headers && grid.headers > 0 {
            // The header rows again, if they leave room for anything else.
            for r in 0..grid.headers {
                let height = self.row_height(&mut rows, r, &[], f.context);
                if f.y + height > f.limit() - 12.0 {
                    f.layers.take_back(mark);
                    f.y = top;
                    break;
                }
                self.place_row(&mut rows, r, &[], height, f);
            }
            rows.open.clear();
        }
        rows.y = f.y;
        for (row, cell, rest) in &start.merged {
            let fill = leave_fill(&grid.rows[*row].cells[*cell], &mut f.layers);
            rows.open.push(Open { row: *row, cell: *cell, top: f.y, rest: rest.clone(), fill });
        }
        let body_top = f.y;
        let mut keep_from: Option<(usize, f32, super::item::LayerMark, usize)> = None;
        for r in start.row..grid.rows.len() {
            let rests: &[Rest] = if r == start.row { &start.cells } else { &[] };
            let here = (r, f.y, f.layers.mark(), f.notes.len());
            let height = self.row_height(&mut rows, r, rests, f.context);
            let line = grid.rows[r].cells.iter().filter_map(|c| c.borders.bottom).map(|b| b.thickness() / 2.0).fold(0.0, f32::max);
            let notes = if f.region.notes.is_some() { rows.notes() } else { Vec::new() };
            let first_here = f.y <= body_top && !f.any;
            let must = first_here && !f.region.can_defer;
            let mut fits = f.y + height + line <= f.limit() + 0.05;
            if fits && !notes.is_empty() {
                fits = notes.iter().all(|id| self.add_note(*id, Cursor::default(), f.y + height, must, f));
            }
            if fits {
                self.place_row(&mut rows, r, rests, height, f);
                let keeps = r + 1 < grid.rows.len() && self.row_keeps_next(table, r, f.context);
                keep_from = if keeps { keep_from.or(Some(here)) } else { None };
                f.any = true;
                continue;
            }
            // Split the row, unless it has to stay whole and can do so on the next page.
            let room = f.limit() - f.y;
            let exact = matches!(grid.rows[r].height, Some(RowHeight::Exactly(_)));
            if !(grid.rows[r].cant_split || exact) || must {
                let split = if exact { None } else { self.split_row(&rows, r, rests, room, must, f) };
                match split {
                    Some((cells, pieces, height)) => {
                        self.place_pieces(&mut rows, r, pieces, height, f);
                        f.any = true;
                        let merged = self.close_all(&mut rows, f);
                        let next = TableCursor { row: r, cells, merged };
                        return Progress::Stop(Stop::Full, Cursor { block: cursor.block, at: 0, table: Some(Rc::new(next)) });
                    }
                    None if must => {
                        self.place_row(&mut rows, r, rests, height, f);
                        f.any = true;
                        continue;
                    }
                    None => {}
                }
            }
            // The whole row goes to the next page, and with it the rows kept with it.
            let (mut row, mut cells) = (r, rests.to_vec());
            if let Some((first, y, layers, count)) = keep_from.filter(|(_, y, ..)| *y > body_top) {
                f.layers.take_back(layers);
                f.notes.truncate(count);
                rows.open.retain(|open| open.row < first);
                (f.y, row, cells) = (y, first, Vec::new());
            }
            if row == start.row && f.y <= body_top {
                f.layers.take_back(mark);
                f.y = top;
                if cursor.table.is_none() {
                    return Progress::NoRoom;
                }
                return Progress::Stop(Stop::Full, cursor.clone());
            }
            let merged = self.close_all(&mut rows, f);
            let next = TableCursor { row, cells, merged };
            return Progress::Stop(Stop::Full, Cursor { block: cursor.block, at: 0, table: Some(Rc::new(next)) });
        }
        self.close_all(&mut rows, f);
        if grid.spacing > 0.0 && cursor.table.is_none() {
            let rect = Rect::new(x, top, total_width(&grid), f.y - top);
            outline(&mut f.layers, rect, &grid.outer);
        }
        f.any = true;
        let keep = grid.rows.len() > 1 && self.row_keeps_next(table, grid.rows.len() - 1, f.context);
        f.keep_with_next(keep);
        Progress::Done
    }

    /// Text goes around a drawing, but a table that would run over it starts below it.
    fn below_floats(&self, x: f32, width: f32, f: &mut Filling<'_>) {
        // As far as the space beside the drawing, or the outer edge of a table, may reach over it.
        const SLACK: f32 = 6.0;
        let mut floats: Vec<Rect> = f.region.floats.iter().map(|float| float.rect).collect();
        floats.sort_by(|a, b| a.y.total_cmp(&b.y));
        for rect in floats {
            let beside = rect.right() <= x + SLACK || rect.x >= x + width - SLACK;
            let covers = rect.y < f.y + 1.0 && rect.bottom() > f.y + 1.0;
            if covers && !beside && rect.bottom() < f.limit() {
                f.y = rect.bottom();
            }
        }
    }

    /// The grid of a table, kept while the table goes on over pages.
    fn cached_grid(&mut self, table: &Rc<Table>, f: &Filling<'_>) -> Rc<Grid> {
        let key = (Rc::as_ptr(table) as usize, f.region.width.to_bits());
        if let Some((_, grid)) = self.grids.get(&key) {
            return grid.clone();
        }
        let grid = Rc::new(self.grid(table, f.region.width, f.context));
        self.grids.insert(key, (table.clone(), grid.clone()));
        grid
    }

    /// A table that stands beside the text. `None`: it is too high for that.
    fn floating_table(&mut self, table: &Rc<Table>, grid: &Rc<Grid>, float: crate::model::TableFloat, f: &mut Filling<'_>) -> Option<Progress> {
        let (width, page) = (total_width(grid), f.region.frames.page);
        let mut region = Region { width, bottom: f32::MAX, frames: f.region.frames, in_frame: true, ..Region::default() };
        let mut inner = Filling::new(&mut region, f.context);
        let mut rows = Rows { table, grid, x: 0.0, open: Vec::new(), y: 0.0, finished: Vec::new() };
        for r in 0..grid.rows.len() {
            let height = self.row_height(&mut rows, r, &[], f.context);
            self.place_row(&mut rows, r, &[], height, &mut inner);
            if inner.y > page.height {
                return None;
            }
        }
        self.close_all(&mut rows, &mut inner);
        let (height, mut layers, notes) = (inner.y, inner.layers, inner.notes);
        let frames = Frames {
            paragraph: f.y,
            column: Rect::new(f.region.x, f.region.top, f.region.width, 0.0),
            ..f.region.frames
        };
        let rect = frames.rect((float.x, float.from_x), (float.y, float.from_y), width, height);
        let hangs_on_text = float.from_y == crate::props::Origin::Paragraph;
        if hangs_on_text && frames.paragraph + height > f.limit() {
            // It does not fit under the text: move it to the next page, or lay it out like any other.
            return if f.can_wait() && height < f.region.frames.margin.height { Some(Progress::NoRoom) } else { None };
        }
        layers.shift(rect.x, rect.y);
        f.layers.append(layers);
        f.notes.extend(notes);
        f.region.floats.push(Float {
            id: Rc::as_ptr(table) as usize,
            rect: grown(rect, float.distance),
            side: WrapSide::Both,
            whole_width: false,
            outline: Vec::new(),
        });
        f.any = true;
        Some(Progress::Done)
    }

    /// Word keeps a row with the next one if its first paragraph says so.
    fn row_keeps_next(&mut self, table: &Table, r: usize, context: &Context) -> bool {
        let Some(Block::Paragraph(p)) = table.rows.get(r).and_then(|row| row.cells.first()).and_then(|cell| cell.blocks.first())
        else {
            return false;
        };
        self.para(&p.clone(), context).keep_next
    }

    /// Lay out the content of a cell in a room that may end.
    fn cell(&mut self, rows: &Rows, r: usize, cell: &GridCell, rest: Option<&Rest>, height: f32, can_defer: bool, context: &Context) -> Piece {
        let Some(own) = rows.table.rows.get(r).and_then(|row| row.cells.get(cell.index)) else { return Piece::default() };
        let cursor = match rest {
            Some(Rest::Done) => return Piece::default(),
            Some(Rest::At(cursor)) => cursor.clone(),
            None => Cursor::default(),
        };
        let vertical = cell.direction != TextDirection::Horizontal;
        let (left, right) = rows.sides(cell);
        let inner = (right - left - cell.margins.left - cell.margins.right).max(1.0);
        let width = if vertical { if height < 1e6 { height } else { 1e6 } } else { inner };
        let blocks = own.blocks.clone();
        if cell.hide_mark && matches!(&blocks[..], [Block::Paragraph(p)] if p.content.is_empty()) {
            return Piece::default();
        }
        let context = Context {
            table: cell.style.clone(),
            back: cell.shade.or(context.back),
            grid: context.grid.filter(|_| self.document.settings.grid_in_tables),
            vertical: vertical && cell.direction == TextDirection::Down,
            ..context.clone()
        };
        let width = if vertical && width >= 1e6 {
            // As long as its longest line: there is nothing it has to fit in.
            let widest = own.blocks.iter().filter_map(|block| match block {
                Block::Paragraph(p) => Some(self.para(p, &context).text.widths().0),
                Block::Table(_) => None,
            });
            widest.fold(1.0, f32::max).min(600.0)
        } else {
            width
        };
        let mut region = Region {
            width,
            bottom: if vertical { f32::MAX } else { height },
            frames: Frames { column: Rect::new(0.0, 0.0, inner, 0.0), page: Rect::new(-5000.0, -5000.0, 10_000.0, 20_000.0), ..Frames::default() },
            can_defer,
            goes_on: matches!(rest, Some(Rest::At(_))),
            ..Region::default()
        };
        region.frames.margin = Rect::new(0.0, 0.0, inner, 0.0);
        let filled = self.fill(&Source::List(blocks), cursor, &mut region, &context);
        Piece::new(filled, vertical.then_some(width))
    }

    /// Height of a row, when all of its content is in it.
    fn row_height(&mut self, rows: &mut Rows, r: usize, rests: &[Rest], context: &Context) -> f32 {
        let row = &rows.grid.rows[r];
        rows.finished.clear();
        if let Some(RowHeight::Exactly(height)) = row.height {
            return height + rows.grid.spacing;
        }
        let mut height = 0.0f32;
        for (i, cell) in row.cells.iter().enumerate() {
            let piece = (cell.rows == 1).then(|| self.cell(rows, r, cell, rests.get(i), f32::MAX, false, context));
            height = height.max(piece.as_ref().map_or(0.0, |piece| piece.height(cell)));
            rows.finished.push(piece);
        }
        // A merged cell that ends here may need more than its other rows gave it.
        for open in rows.open.iter().filter(|open| rows.ends_in(open, r)) {
            let cell = &rows.grid.rows[open.row].cells[open.cell];
            let piece = self.cell(rows, open.row, cell, Some(&open.rest), f32::MAX, false, context);
            height = height.max(piece.height(cell) - (rows.y - open.top));
        }
        if rests.is_empty() {
            if let Some(RowHeight::AtLeast(least)) = row.height {
                height = height.max(least);
            }
        }
        height + rows.grid.spacing
    }

    /// Put a row with all of its content on the page.
    fn place_row(&mut self, rows: &mut Rows, r: usize, rests: &[Rest], height: f32, f: &mut Filling<'_>) {
        let mut pieces = Vec::new();
        let mut finished = std::mem::take(&mut rows.finished);
        for (i, cell) in rows.grid.rows[r].cells.iter().enumerate() {
            pieces.push(match cell.rows {
                1 => match finished.get_mut(i).and_then(Option::take) {
                    Some(piece) if cell.direction == TextDirection::Horizontal => piece,
                    _ => {
                        let room = height - cell.margins.top - cell.margins.bottom;
                        let room = if cell.direction == TextDirection::Horizontal { f32::MAX } else { room };
                        self.cell(rows, r, cell, rests.get(i), room, false, f.context)
                    }
                },
                _ => Piece::default(),
            });
        }
        self.place_pieces(rows, r, pieces, height, f);
    }

    /// Cut a row at `room`. `None`: no line of it fits, or of one of its cells.
    fn split_row(&mut self, rows: &Rows, r: usize, rests: &[Rest], room: f32, must: bool, f: &mut Filling<'_>) -> Option<(Vec<Rest>, Vec<Piece>, f32)> {
        let (mut next, mut pieces) = (Vec::new(), Vec::new());
        let mut height = 0.0f32;
        let mut any = false;
        for (i, cell) in rows.grid.rows[r].cells.iter().enumerate() {
            if cell.rows != 1 || cell.direction != TextDirection::Horizontal {
                let piece = if cell.rows == 1 { self.cell(rows, r, cell, rests.get(i), room, true, f.context) } else { Piece::default() };
                pieces.push(piece);
                next.push(Rest::Done);
                continue;
            }
            let inner = room - cell.extra();
            let piece = self.cell(rows, r, cell, rests.get(i), inner, !must, f.context);
            let was_done = matches!(rests.get(i), Some(Rest::Done));
            if piece.rest.is_some() && !piece.any && !was_done {
                // Word does not split a row in which a cell has no room for a line.
                if !must {
                    return None;
                }
            }
            any |= piece.any;
            height = height.max(piece.height(cell));
            next.push(piece.rest.clone().map_or(Rest::Done, Rest::At));
            pieces.push(piece);
        }
        if !any {
            return None;
        }
        if f.region.notes.is_some() {
            let ids: Vec<i32> = pieces.iter().flat_map(|piece| piece.notes.iter().copied()).collect();
            for id in ids {
                self.add_note(id, Cursor::default(), f.y + height, true, f);
            }
        }
        Some((next, pieces, height.min(room)))
    }

    fn place_pieces(&mut self, rows: &mut Rows, r: usize, pieces: Vec<Piece>, height: f32, f: &mut Filling<'_>) {
        let grid = rows.grid;
        let top = f.y;
        rows.y = top;
        // All backgrounds come before the first line: a cell must not cover that of its neighbour.
        for (i, cell) in grid.rows[r].cells.iter().enumerate() {
            let fill = leave_fill(cell, &mut f.layers);
            if cell.rows > 1 {
                rows.open.push(Open { row: r, cell: i, top, rest: Rest::At(Cursor::default()), fill });
            } else {
                rows.fill(fill, cell, top, height, &mut f.layers);
            }
        }
        for (cell, piece) in grid.rows[r].cells.iter().zip(pieces) {
            if cell.rows == 1 {
                f.notes.extend(piece.notes.iter().copied().filter(|_| f.region.notes.is_none()));
                rows.draw_cell(cell, piece, top, height, &mut f.layers);
            }
        }
        f.y = top + height;
        rows.y = f.y;
        let ending: Vec<Open> = rows.take_open(|open, rows| rows.ends_in(open, r));
        for open in ending {
            self.close(rows, open, f);
        }
    }

    /// Draw a merged cell down to here. Returns where its content goes on.
    fn close(&mut self, rows: &Rows, open: Open, f: &mut Filling<'_>) -> Rest {
        let cell = &rows.grid.rows[open.row].cells[open.cell];
        let height = f.y - open.top;
        let room = height - cell.extra();
        let piece = self.cell(rows, open.row, cell, Some(&open.rest), room + 0.1, false, f.context);
        let rest = piece.rest.clone().map_or(Rest::Done, Rest::At);
        if f.region.notes.is_none() {
            f.notes.extend(piece.notes.iter().copied());
        }
        rows.fill(open.fill, cell, open.top, height, &mut f.layers);
        rows.draw_cell(cell, piece, open.top, height, &mut f.layers);
        rest
    }

    /// End the merged cells at the end of the page.
    fn close_all(&mut self, rows: &mut Rows, f: &mut Filling<'_>) -> Vec<(usize, usize, Rest)> {
        let open = std::mem::take(&mut rows.open);
        open.into_iter()
            .map(|open| {
                let (row, cell) = (open.row, open.cell);
                let rest = if f.y > open.top + 0.1 { self.close(rows, open, f) } else { open.rest };
                (row, cell, rest)
            })
            .collect()
    }
}

fn total_width(grid: &Grid) -> f32 {
    grid.edges.iter().copied().fold(0.0, f32::max)
}

/// The content of a cell, laid out from (0, 0).
#[derive(Default)]
pub struct Piece {
    layers: Layers,
    y: f32,
    any: bool,
    rest: Option<Cursor>,
    notes: Vec<i32>,
    /// For text that runs up or down: how long its lines may be.
    turned: Option<f32>,
}

impl Piece {
    fn new(filled: Filled, turned: Option<f32>) -> Piece {
        Piece {
            rest: (filled.stop == Stop::Full).then_some(filled.next),
            y: filled.y,
            any: filled.any,
            layers: filled.layers,
            notes: filled.notes,
            turned,
        }
    }

    /// Height of the cell that it needs.
    fn height(&self, cell: &GridCell) -> f32 {
        self.turned.unwrap_or(self.y) + cell.extra()
    }
}

impl GridCell {
    /// Height that its margins and lines take.
    fn extra(&self) -> f32 {
        self.margins.top + self.margins.bottom + self.lines.0 + self.lines.1
    }
}

/// The table while its rows are placed.
struct Rows<'a> {
    table: &'a Table,
    grid: &'a Grid,
    x: f32,
    open: Vec<Open>,
    /// Top of the next row.
    y: f32,
    /// The cells of the next row, when its height was measured.
    finished: Vec<Option<Piece>>,
}

impl Rows<'_> {
    /// Footnotes of the next row.
    fn notes(&self) -> Vec<i32> {
        self.finished.iter().flatten().flat_map(|piece| piece.notes.iter().copied()).collect()
    }

    fn ends_in(&self, open: &Open, r: usize) -> bool {
        open.row + self.grid.rows[open.row].cells[open.cell].rows == r + 1
    }

    fn take_open(&mut self, wanted: impl Fn(&Open, &Rows) -> bool) -> Vec<Open> {
        let all = std::mem::take(&mut self.open);
        let (ending, rest): (Vec<Open>, Vec<Open>) = all.into_iter().partition(|open| wanted(open, self));
        self.open = rest;
        ending
    }

    /// Left and right side of a cell on the page.
    fn sides(&self, cell: &GridCell) -> (f32, f32) {
        let edges = &self.grid.edges;
        let (a, b) = (edges[cell.column], edges[(cell.column + cell.span).min(edges.len() - 1)]);
        let gap = self.grid.spacing / 2.0;
        (self.x + a.min(b) + gap, self.x + a.max(b) - gap)
    }

    fn rect(&self, cell: &GridCell, top: f32, height: f32) -> Rect {
        let (left, right) = self.sides(cell);
        let gap = self.grid.spacing / 2.0;
        Rect::new(left, top + gap, right - left, height - 2.0 * gap)
    }

    /// Give the background that [`leave_fill`] left its size.
    fn fill(&self, at: Option<usize>, cell: &GridCell, top: f32, height: f32, layers: &mut Layers) {
        if let Some(Item::Fill(rect, _)) = at.and_then(|at| layers.main.get_mut(at)) {
            *rect = self.rect(cell, top, height);
        }
    }

    /// Content and lines of a cell.
    fn draw_cell(&self, cell: &GridCell, piece: Piece, top: f32, height: f32, layers: &mut Layers) {
        let rect = self.rect(cell, top, height);
        let (inner_left, inner_top) = (rect.x + cell.margins.left, rect.y + cell.margins.top + cell.lines.0);
        let room = rect.height - cell.extra();
        let mut content = piece.layers;
        match piece.turned {
            Some(length) => {
                // The lines stand side by side: centred across the cell as `align` says.
                let across = rect.width - cell.margins.left - cell.margins.right;
                let shift = shift_of(cell.align, across, piece.y);
                let matrix = if cell.direction == TextDirection::Up {
                    Matrix::rotate(-90.0).then(Matrix::translate(inner_left + shift, inner_top + length.max(room)))
                } else {
                    Matrix::rotate(90.0).then(Matrix::translate(inner_left + across - shift, inner_top))
                };
                layers.main.push(Item::Group { matrix, clip: None, items: content.into_ordered() });
            }
            None => {
                let shift = shift_of(cell.align, room, piece.y);
                content.shift(inner_left, inner_top + shift);
                if piece.y > room + 1.0 && !content.is_empty() {
                    // More than an exact height has room for.
                    let clip = Some(Rect::new(rect.x, rect.y, rect.width, rect.height));
                    layers.main.push(Item::Group { matrix: Matrix::IDENTITY, clip, items: content.into_ordered() });
                } else {
                    layers.append(content);
                }
            }
        }
        outline(layers, rect, &cell.borders);
        let corners = [(rect.x, rect.right()), (rect.right(), rect.x)];
        for (border, (from, to)) in cell.diagonals.iter().zip(corners) {
            if let Some(border) = border {
                let (from, to) = (Point { x: from, y: rect.y }, Point { x: to, y: rect.bottom() });
                layers.main.push(Item::Border { from, to, border: *border });
            }
        }
    }
}

/// Add the background of a cell, to be sized when its height is known.
fn leave_fill(cell: &GridCell, layers: &mut Layers) -> Option<usize> {
    let shade = cell.shade?;
    layers.main.push(Item::Fill(Rect::default(), shade));
    Some(layers.main.len() - 1)
}

fn shift_of(align: CellAlign, room: f32, taken: f32) -> f32 {
    let free = (room - taken).max(0.0);
    match align {
        CellAlign::Top => 0.0,
        CellAlign::Center => free / 2.0,
        CellAlign::Bottom => free,
    }
}

/// Lines around a rectangle. Horizontal ones reach over the ends of the others.
fn outline(layers: &mut Layers, rect: Rect, borders: &crate::props::Edges<Option<Border>>) {
    let half = |border: Option<Border>| border.map_or(0.0, |b| b.thickness() / 2.0);
    let (l, t, r, b) = (rect.x, rect.y, rect.right(), rect.bottom());
    let (out_left, out_right) = (half(borders.left), half(borders.right));
    let sides = [
        (borders.top, (l - out_left, t), (r + out_right, t)),
        (borders.bottom, (l - out_left, b), (r + out_right, b)),
        (borders.left, (l, t), (l, b)),
        (borders.right, (r, t), (r, b)),
    ];
    for (border, from, to) in sides {
        if let Some(border) = border {
            let (from, to) = (Point { x: from.0, y: from.1 }, Point { x: to.0, y: to.1 });
            layers.main.push(Item::Border { from, to, border });
        }
    }
}
