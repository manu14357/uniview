//! The shape of a table before its text is laid out: widths of its columns,
//! which cells belong together, and the borders and colours of every cell.

use super::para::Context;
use super::Layouter;
use crate::model::{Block, Look, Merge, Table};
use crate::props::{Align, Border, BorderChoice, CellAlign, CellProps, Edges, Rgb, RowHeight, TableProps, TextDirection, Width};
use crate::styles::{PartProps, Resolved, TablePart};
use std::collections::HashMap;
use std::rc::Rc;

/// A table ready to be filled with text.
pub struct Grid {
    /// Left edges of the columns and the right edge of the last one, from the
    /// left edge of the table.
    pub edges: Vec<f32>,
    /// From the left edge of the area to that of the table.
    pub x: f32,
    pub rows: Vec<GridRow>,
    /// Rows repeated at the top of every page.
    pub headers: usize,
    pub spacing: f32,
    /// Around the whole table, when its cells stand apart.
    pub outer: Edges<Option<Border>>,
}

pub struct GridRow {
    pub cells: Vec<GridCell>,
    pub height: Option<RowHeight>,
    pub cant_split: bool,
}

pub struct GridCell {
    /// Position in the row of the table.
    pub index: usize,
    pub column: usize,
    pub span: usize,
    /// Rows that it goes over; 0 for the covered parts of a merged cell.
    pub rows: usize,
    pub margins: Edges<f32>,
    pub borders: Edges<Option<Border>>,
    /// Height of the lines above and below it that its row makes room for.
    pub lines: (f32, f32),
    pub diagonals: [Option<Border>; 2],
    pub shade: Option<Rgb>,
    pub align: CellAlign,
    pub direction: TextDirection,
    pub hide_mark: bool,
    /// Properties for its paragraphs.
    pub style: Option<Rc<PartProps>>,
}

/// Which parts of a table style count for a cell, as a set of bits.
type Parts = u16;

/// Parts of table styles that were put together, by style and set of parts.
#[derive(Default)]
pub struct TableStyles {
    known: HashMap<(Rc<str>, Parts), Rc<PartProps>>,
}

/// Rows looked at to find out how wide the columns have to be: nobody waits for
/// the rest of a table with ten thousand rows.
const MEASURED_ROWS: usize = 60;

/// More columns than this are not shown.
const MAX_COLUMNS: usize = 200;

impl Layouter {
    pub(super) fn grid(&mut self, table: &Table, width: f32, context: &Context) -> Grid {
        let document = &self.document;
        let style_id = table.style.clone().or_else(|| document.styles.table.clone()).unwrap_or_default();
        let style = document.styles.resolve(&style_id, &document.lists);
        let mut props = style.props.table.clone();
        for (part, own) in &style.parts {
            if *part == TablePart::WholeTable {
                props.over(&own.table);
            }
        }
        props.over(&table.props);

        let columns = table.rows.iter().map(row_columns).max().unwrap_or(0).clamp(1, MAX_COLUMNS);
        let spans = row_spans(table, columns);
        let mut rows: Vec<GridRow> = Vec::with_capacity(table.rows.len());
        for (r, row) in table.rows.iter().enumerate() {
            let exceptions = row.table.as_deref();
            let mut own = props.clone();
            if let Some(exceptions) = exceptions {
                own.over(exceptions);
            }
            let mut cells = Vec::with_capacity(row.cells.len());
            let mut column = row.before as usize;
            for (index, cell) in row.cells.iter().enumerate() {
                if column >= columns {
                    break;
                }
                let span = (cell.span.max(1) as usize).min(columns - column);
                let place = Place {
                    row: r,
                    rows: table.rows.len(),
                    column,
                    span,
                    columns,
                    bands: (props.row_band.unwrap_or(1).max(1) as usize, props.column_band.unwrap_or(1).max(1) as usize),
                    look: table.look,
                };
                let parts = place.parts(&style);
                let part = self.table_styles.get(&style_id, &style, parts);
                let borders = place.borders(&style, parts, &cell.props, &own);
                let margin = |cell: Option<f32>, part: Option<f32>, table: Option<f32>, usual: f32| {
                    cell.or(part).or(table).unwrap_or(usual).clamp(0.0, 1000.0)
                };
                let mut shown = part.cell.clone();
                shown.over(&cell.props);
                let choose = &shown;
                cells.push(GridCell {
                    index,
                    column,
                    span,
                    rows: spans[r].get(index).copied().unwrap_or(1),
                    margins: Edges {
                        top: margin(cell.props.margin_top, part.cell.margin_top, own.margin_top, 0.0),
                        right: margin(cell.props.margin_right, part.cell.margin_right, own.margin_right, 5.4),
                        bottom: margin(cell.props.margin_bottom, part.cell.margin_bottom, own.margin_bottom, 0.0),
                        left: margin(cell.props.margin_left, part.cell.margin_left, own.margin_left, 5.4),
                    },
                    borders,
                    lines: (0.0, 0.0),
                    diagonals: [choose.diagonal_down.flatten(), choose.diagonal_up.flatten()],
                    shade: choose.shade.or(own.shade).flatten(),
                    align: choose.align.unwrap_or_default(),
                    direction: choose.direction.unwrap_or_default(),
                    hide_mark: choose.hide_mark == Some(true),
                    style: Some(part),
                });
                column += span;
            }
            rows.push(GridRow {
                cells,
                height: row.props.height.or(style.props.row.height),
                cant_split: row.props.cant_split.or(style.props.row.cant_split) == Some(true),
            });
        }

        let first_margin = rows.first().and_then(|row| row.cells.first()).map_or(5.4, |cell| cell.margins.left);
        keep_text_off_lines(&mut rows);
        // Each of two neighbours keeps this distance, so it is twice as wide between them.
        let spacing = 2.0 * props.cell_spacing.unwrap_or(0.0).clamp(0.0, 100.0);
        let widths = self.column_widths(table, &props, &rows, columns, width, context);
        let total: f32 = widths.iter().sum();
        let rtl = props.rtl == Some(true);
        let indent = props.indent.unwrap_or(0.0);
        // Until Word 2010 the text of a table stood on the margin, later its border.
        let out = if self.document.settings.compatibility < 15 { first_margin } else { 0.0 };
        let x = match (props.align.unwrap_or_default(), rtl) {
            _ if table.float.is_some() => 0.0,
            (Align::Center, _) => (width - total) / 2.0,
            (Align::End | Align::Right, false) | (Align::Start | Align::Left, true) => width - total + out - indent,
            _ => indent - out,
        };
        let mut edges = Vec::with_capacity(columns + 1);
        let mut at = 0.0;
        edges.push(0.0);
        for width in widths {
            at += width;
            edges.push(at);
        }
        if rtl {
            edges.iter_mut().for_each(|edge| *edge = total - *edge);
            for cell in rows.iter_mut().flat_map(|row| &mut row.cells) {
                std::mem::swap(&mut cell.borders.left, &mut cell.borders.right);
            }
        }
        if spacing > 0.0 {
            let thickness = |border: Option<Border>| border.map_or(0.0, |border| border.thickness());
            for cell in rows.iter_mut().flat_map(|row| &mut row.cells) {
                cell.lines = (thickness(cell.borders.top), thickness(cell.borders.bottom));
            }
        } else {
            settle_borders(&mut rows, columns, rtl);
            make_room_for_lines(&mut rows);
        }
        let headers = table.rows.iter().take_while(|row| row.props.header == Some(true)).count();
        Grid {
            edges,
            x,
            headers: if headers < rows.len() { headers } else { 0 },
            rows,
            spacing,
            outer: Edges {
                top: props.border_top.flatten(),
                right: props.border_right.flatten(),
                bottom: props.border_bottom.flatten(),
                left: props.border_left.flatten(),
            },
        }
    }

    /// Widths of the columns: those of the file where it has them, and wide
    /// enough for the longest word.
    fn column_widths(
        &mut self,
        table: &Table,
        props: &TableProps,
        rows: &[GridRow],
        columns: usize,
        room: f32,
        context: &Context,
    ) -> Vec<f32> {
        let wanted = match props.width.unwrap_or_default() {
            Width::Points(width) if width > 0.0 => Some(width),
            Width::Part(part) if part > 0.0 => Some(part * room),
            _ => None,
        };
        let fixed = props.fixed == Some(true);
        let mut widths: Vec<f32> = table.grid.iter().copied().take(columns).collect();
        let has_grid = widths.len() == columns && widths.iter().all(|w| *w > 0.0);
        widths.resize(columns, 0.0);
        let base = wanted.unwrap_or(room);
        let from_cells = cell_widths(table, columns, base);
        if !has_grid || fixed {
            // The cells say more than a grid that is missing or made up.
            for (width, cell) in widths.iter_mut().zip(&from_cells) {
                if let Some(cell) = cell {
                    *width = *cell;
                }
            }
        }
        let grid_fits = has_grid
            && from_cells.iter().zip(&widths).all(|(cell, width)| cell.is_none_or(|cell| (cell - width).abs() < 2.0 + width * 0.2));
        if !fixed && !grid_fits {
            for (width, cell) in widths.iter_mut().zip(&from_cells) {
                *width = cell.unwrap_or(*width);
            }
        }
        let total: f32 = widths.iter().sum();
        let unknown = widths.iter().filter(|w| **w <= 0.0).count();
        let words = if fixed && unknown == 0 { None } else { Some(self.content_widths(table, rows, columns, context)) };
        if unknown > 0 {
            let words = words.as_ref();
            let left = (base - total).max(0.0);
            let most = |c: usize| words.map_or(1.0, |w| w[c].0).max(1.0);
            let needed: f32 = (0..columns).filter(|c| widths[*c] <= 0.0).map(most).sum();
            // Wide enough for everything, or shared by how much there is in each.
            let part = if needed <= left && wanted.is_none() { 1.0 } else { left.max(unknown as f32 * 8.0) / needed };
            for c in 0..columns {
                if widths[c] <= 0.0 {
                    widths[c] = most(c) * part;
                }
            }
        }
        let total: f32 = widths.iter().sum();
        if let Some(wanted) = wanted.filter(|wanted| total > 0.0 && (wanted - total).abs() > 1.0) {
            let is_part = matches!(props.width, Some(Width::Part(_)));
            if is_part || !fixed && !has_grid {
                widths.iter_mut().for_each(|w| *w *= wanted / total);
            }
        }
        if let Some(words) = words.filter(|_| !fixed) {
            let room = room.max(widths.iter().sum());
            widen_for_words(&mut widths, &words, room);
        }
        widths.iter_mut().for_each(|w| *w = w.clamp(1.0, 5000.0));
        widths
    }

    /// Width that the text of each column needs: at most, and for its longest word.
    fn content_widths(&mut self, table: &Table, rows: &[GridRow], columns: usize, context: &Context) -> Vec<(f32, f32)> {
        let mut needed = vec![(0.0f32, 0.0f32); columns];
        for (row, grid_row) in table.rows.iter().zip(rows).take(MEASURED_ROWS) {
            for cell in grid_row.cells.iter().filter(|cell| cell.span == 1 && cell.rows > 0) {
                let Some(own) = row.cells.get(cell.index) else { continue };
                if cell.direction != TextDirection::Horizontal {
                    continue;
                }
                let context = Context { table: cell.style.clone(), ..context.clone() };
                let margins = cell.margins.left + cell.margins.right;
                for block in own.blocks.iter().take(20) {
                    if let Block::Paragraph(p) = block {
                        let (most, least) = self.para(p, &context).text.widths();
                        let least = if own.props.no_wrap == Some(true) { most } else { least };
                        let slot = &mut needed[cell.column];
                        *slot = (slot.0.max(most + margins + 0.5), slot.1.max(least + margins + 0.5));
                    }
                }
            }
        }
        needed
    }
}

/// Columns that are narrower than a word take room from wider ones.
fn widen_for_words(widths: &mut [f32], words: &[(f32, f32)], room: f32) {
    let short: f32 = widths.iter().zip(words).map(|(w, need)| (need.1 - w).max(0.0)).sum();
    if short < 0.5 {
        return;
    }
    let total: f32 = widths.iter().sum();
    let free = (room - total).max(0.0);
    let spare: f32 = widths.iter().zip(words).map(|(w, need)| (w - need.1).max(0.0)).sum();
    let taken = (short - free).max(0.0);
    if spare <= 0.0 && free <= 0.0 {
        return;
    }
    let give = (taken / spare.max(0.01)).min(1.0);
    let get = ((free.min(short) + spare * give) / short).min(1.0);
    for (width, need) in widths.iter_mut().zip(words) {
        if *width < need.1 {
            *width += (need.1 - *width) * get;
        } else {
            *width -= (*width - need.1) * give;
        }
    }
}

/// Widths that cells of a single column ask for.
fn cell_widths(table: &Table, columns: usize, base: f32) -> Vec<Option<f32>> {
    let mut widths = vec![None; columns];
    for row in table.rows.iter().take(1000) {
        let mut column = row.before as usize;
        for cell in &row.cells {
            let span = cell.span.max(1) as usize;
            if span == 1 && column < columns && widths[column].is_none() {
                widths[column] = match cell.props.width.unwrap_or_default() {
                    Width::Points(width) if width > 0.0 => Some(width),
                    Width::Part(part) if part > 0.0 => Some(part * base),
                    _ => None,
                };
            }
            column += span;
        }
        if widths.iter().all(Option::is_some) {
            break;
        }
    }
    widths
}

fn row_columns(row: &crate::model::Row) -> usize {
    let cells: usize = row.cells.iter().map(|cell| (cell.span as usize).clamp(1, MAX_COLUMNS)).sum();
    (row.before as usize).saturating_add(cells).min(MAX_COLUMNS)
}

/// For every cell the number of rows it goes over.
fn row_spans(table: &Table, columns: usize) -> Vec<Vec<usize>> {
    let mut spans: Vec<Vec<usize>> = table.rows.iter().map(|row| vec![1; row.cells.len()]).collect();
    // The cell that a column's merged cells belong to.
    let mut open: Vec<Option<(usize, usize)>> = vec![None; columns + 1];
    for (r, row) in table.rows.iter().enumerate() {
        let mut column = row.before as usize;
        open.iter_mut().take(column.min(columns)).for_each(|slot| *slot = None);
        for (c, cell) in row.cells.iter().enumerate() {
            if column >= columns {
                break;
            }
            let span = (cell.span.max(1) as usize).min(columns - column);
            let owner = match (cell.merge, open[column]) {
                (Merge::Continue, Some((start, index))) => {
                    spans[r][c] = 0;
                    spans[start][index] += 1;
                    Some((start, index))
                }
                (Merge::Start, _) => Some((r, c)),
                _ => None,
            };
            open[column..column + span].fill(None);
            open[column] = owner;
            column += span;
        }
        if column < columns {
            open[column..].fill(None);
        }
    }
    spans
}

impl TableStyles {
    fn get(&mut self, id: &Rc<str>, style: &Resolved, parts: Parts) -> Rc<PartProps> {
        self.known
            .entry((id.clone(), parts))
            .or_insert_with(|| {
                let mut all = style.props.clone();
                for (part, props) in &style.parts {
                    if parts & bit(*part) != 0 {
                        all.over(props);
                    }
                }
                Rc::new(all)
            })
            .clone()
    }
}

fn bit(part: TablePart) -> Parts {
    1 << part as u16
}

/// A cell's place in its table.
struct Place {
    row: usize,
    rows: usize,
    column: usize,
    span: usize,
    columns: usize,
    bands: (usize, usize),
    look: Look,
}

impl Place {
    fn is_last_column(&self) -> bool {
        self.column + self.span >= self.columns
    }

    /// The parts of the style that the cell is in.
    fn parts(&self, style: &Resolved) -> Parts {
        let look = self.look;
        let has = |part| style.parts.iter().any(|(known, _)| *known == part);
        let (first_row, last_row) = (look.first_row && self.row == 0, look.last_row && self.row + 1 == self.rows);
        let (first_column, last_column) = (look.first_column && self.column == 0, look.last_column && self.is_last_column());
        let mut parts = bit(TablePart::WholeTable);
        let mut add = |condition: bool, part: TablePart| {
            if condition {
                parts |= bit(part);
            }
        };
        if look.row_bands && !first_row && !last_row {
            let skipped = usize::from(look.first_row && has(TablePart::FirstRow));
            let odd = (self.row.saturating_sub(skipped) / self.bands.0) % 2 == 0;
            add(odd, TablePart::OddRows);
            add(!odd, TablePart::EvenRows);
        }
        if look.column_bands && !first_column && !last_column {
            let skipped = usize::from(look.first_column && has(TablePart::FirstColumn));
            let odd = (self.column.saturating_sub(skipped) / self.bands.1) % 2 == 0;
            add(odd, TablePart::OddColumns);
            add(!odd, TablePart::EvenColumns);
        }
        add(first_row, TablePart::FirstRow);
        add(last_row, TablePart::LastRow);
        add(first_column, TablePart::FirstColumn);
        add(last_column, TablePart::LastColumn);
        add(first_row && first_column, TablePart::TopLeft);
        add(first_row && last_column, TablePart::TopRight);
        add(last_row && first_column, TablePart::BottomLeft);
        add(last_row && last_column, TablePart::BottomRight);
        parts
    }

    /// Whether the cell is at the top, right, bottom and left edge of a part.
    fn at_edges(&self, part: TablePart) -> [bool; 4] {
        let (top, bottom) = (self.row == 0, self.row + 1 == self.rows);
        let (left, right) = (self.column == 0, self.is_last_column());
        let skipped = usize::from(self.look.first_row);
        let in_band = self.row.saturating_sub(skipped) % self.bands.0;
        match part {
            TablePart::WholeTable => [top, right, bottom, left],
            TablePart::FirstRow | TablePart::LastRow => [true, right, true, left],
            TablePart::OddRows | TablePart::EvenRows => [in_band == 0 || top, right, in_band + 1 == self.bands.0 || bottom, left],
            TablePart::FirstColumn | TablePart::LastColumn | TablePart::OddColumns | TablePart::EvenColumns => {
                [top, true, bottom, true]
            }
            _ => [true; 4],
        }
    }

    /// The borders that the cell asks for: its own, else those of the style's
    /// parts, else those of the table.
    fn borders(&self, style: &Resolved, parts: Parts, own: &CellProps, table: &TableProps) -> Edges<Option<Border>> {
        let mut found: [BorderChoice; 4] = [own.border_top, own.border_right, own.border_bottom, own.border_left];
        for (part, props) in style.parts.iter().rev().filter(|(part, _)| parts & bit(*part) != 0) {
            let at = self.at_edges(*part);
            let (cell, rows) = (&props.cell, &props.table);
            let cells = [
                (cell.border_top, cell.inside_h),
                (cell.border_right, cell.inside_v),
                (cell.border_bottom, cell.inside_h),
                (cell.border_left, cell.inside_v),
            ];
            let tables = [
                (rows.border_top, rows.inside_h),
                (rows.border_right, rows.inside_v),
                (rows.border_bottom, rows.inside_h),
                (rows.border_left, rows.inside_v),
            ];
            for side in 0..4 {
                let of = |(outer, inner): (BorderChoice, BorderChoice)| if at[side] { outer } else { inner };
                // The lines of the whole table may be replaced by the table itself.
                let from_table = if *part == TablePart::WholeTable { None } else { of(tables[side]) };
                found[side] = found[side].or(of(cells[side])).or(from_table);
            }
        }
        let at = self.at_edges(TablePart::WholeTable);
        let tables = [
            (table.border_top, table.inside_h),
            (table.border_right, table.inside_v),
            (table.border_bottom, table.inside_h),
            (table.border_left, table.inside_v),
        ];
        for side in 0..4 {
            found[side] = found[side].or(if at[side] { tables[side].0 } else { tables[side].1 });
        }
        let [top, right, bottom, left] = found.map(Option::flatten);
        Edges { top, right, bottom, left }
    }
}

/// Where two cells meet only one line is drawn: the heavier one, kept by the
/// cell above or to the left.
fn settle_borders(rows: &mut [GridRow], columns: usize, rtl: bool) {
    for row in rows.iter_mut() {
        for c in 1..row.cells.len() {
            let (before, after) = row.cells.split_at_mut(c);
            let (Some(a), Some(b)) = (before.last_mut(), after.first_mut()) else { continue };
            let (a, b) = if rtl { (b, a) } else { (a, b) };
            a.borders.right = heavier(a.borders.right, b.borders.left);
            b.borders.left = None;
        }
    }
    // The lowest cell of every column in the row above, as its place in that row.
    for r in 1..rows.len() {
        let (above, below) = rows.split_at_mut(r);
        let (Some(above), Some(below)) = (above.last_mut(), below.first_mut()) else { continue };
        let mut at = vec![None; columns];
        for (i, cell) in above.cells.iter().enumerate() {
            at[cell.column..cell.column + cell.span].fill(Some(i));
        }
        let mut settled = vec![false; above.cells.len()];
        for cell in &mut below.cells {
            if cell.rows == 0 {
                // Inside a merged cell there is no line.
                for i in at[cell.column..cell.column + cell.span].iter().flatten() {
                    above.cells[*i].borders.bottom = None;
                }
                cell.borders.top = None;
                continue;
            }
            let mut covered = true;
            for slot in &at[cell.column..cell.column + cell.span] {
                match slot {
                    Some(i) => {
                        let upper = &mut above.cells[*i];
                        // Only if the lower cell lies below all of the upper one can it take the line over.
                        if upper.column >= cell.column && upper.column + upper.span <= cell.column + cell.span {
                            if !settled[*i] {
                                upper.borders.bottom = heavier(upper.borders.bottom, cell.borders.top);
                                settled[*i] = true;
                            }
                        } else {
                            covered = false;
                        }
                    }
                    None => covered = false,
                }
            }
            if covered {
                cell.borders.top = None;
            }
        }
    }
}

/// A line between two cells takes half of its thickness from each of them, which
/// counts where their margins are smaller.
fn keep_text_off_lines(rows: &mut [GridRow]) {
    let half = |border: Option<Border>| border.map_or(0.0, |border| border.thickness() / 2.0);
    for row in rows {
        let mut line = row.cells.first().and_then(|cell| cell.borders.left);
        for c in 0..row.cells.len() {
            let next = row.cells.get(c + 1).and_then(|cell| cell.borders.left);
            let Some(cell) = row.cells.get_mut(c) else { break };
            cell.margins.left = cell.margins.left.max(half(line));
            line = heavier(cell.borders.right, next);
            cell.margins.right = cell.margins.right.max(half(line));
        }
    }
}

/// Every row starts with the line above it, which is as thick for all its cells.
fn make_room_for_lines(rows: &mut [GridRow]) {
    let thickest = |cells: &[GridCell], side: fn(&Edges<Option<Border>>) -> Option<Border>| {
        cells.iter().filter_map(|cell| side(&cell.borders)).map(|border| border.thickness()).fold(0.0, f32::max)
    };
    let mut above = 0.0f32;
    for row in rows {
        let line = above.max(thickest(&row.cells, |borders| borders.top));
        row.cells.iter_mut().for_each(|cell| cell.lines.0 = line);
        above = thickest(&row.cells, |borders| borders.bottom);
    }
}

/// The border that wins where two meet.
fn heavier(a: Option<Border>, b: Option<Border>) -> Option<Border> {
    let (Some(a), Some(b)) = (a, b) else { return a.or(b) };
    let weight = |border: &Border| {
        use crate::props::LineStyle::*;
        let lines = match border.style {
            Double | ThinThick | ThickThin | DoubleWave => 3.0,
            Triple => 5.0,
            _ => 1.0,
        };
        lines * border.width
    };
    let dark = |border: &Border| border.color.map_or(0, |c| u32::from(c.0) + u32::from(c.1) * 2 + u32::from(c.2));
    let (wa, wb) = (weight(&a), weight(&b));
    if wb > wa || wb == wa && dark(&b) < dark(&a) { Some(b) } else { Some(a) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Cell, Row};
    use crate::props::LineStyle;

    fn line(width: f32) -> Border {
        Border { style: LineStyle::Single, width, space: 0.0, color: None }
    }

    #[test]
    fn the_heavier_border_wins() {
        assert_eq!(heavier(Some(line(0.5)), Some(line(1.0))), Some(line(1.0)));
        let double = Border { style: LineStyle::Double, ..line(0.5) };
        assert_eq!(heavier(Some(double), Some(line(1.0))), Some(double));
        assert_eq!(heavier(None, Some(line(1.0))), Some(line(1.0)));
        let light = Border { color: Some(Rgb(200, 200, 200)), ..line(1.0) };
        assert_eq!(heavier(Some(light), Some(line(1.0))), Some(line(1.0)));
    }

    #[test]
    fn merged_cells_are_counted() {
        let cell = |merge| Cell { span: 1, merge, ..Cell::default() };
        let row = |a, b| Row { cells: vec![cell(a), cell(b)], ..Row::default() };
        let table = Table {
            rows: vec![
                row(Merge::Start, Merge::Continue),
                row(Merge::Continue, Merge::Start),
                row(Merge::Continue, Merge::None),
                row(Merge::None, Merge::Continue),
            ],
            ..Table::default()
        };
        assert_eq!(row_spans(&table, 2), [vec![3, 1], vec![0, 1], vec![0, 1], vec![1, 1]]);
    }

    #[test]
    fn narrow_columns_take_room_from_wide_ones() {
        let mut widths = vec![10.0, 100.0];
        widen_for_words(&mut widths, &[(60.0, 40.0), (50.0, 20.0)], 110.0);
        assert!((widths[0] - 40.0).abs() < 0.1 && (widths[1] - 70.0).abs() < 0.1, "{widths:?}");
        let mut widths = vec![10.0, 10.0];
        widen_for_words(&mut widths, &[(60.0, 40.0), (50.0, 40.0)], 20.0);
        assert_eq!(widths, [10.0, 10.0]);
        let mut widths = vec![10.0, 10.0];
        widen_for_words(&mut widths, &[(60.0, 40.0), (50.0, 5.0)], 100.0);
        assert!((widths[0] - 40.0).abs() < 0.1 && (widths[1] - 10.0).abs() < 0.1);
    }
}
