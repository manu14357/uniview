//! Tables: every row says on its own how it looks, after its last cell.

use super::props::{border, old_border, old_shade, origins, shade};
use super::sprm::sprms;
use crate::model::*;
use crate::props::{Align, BorderChoice, CellAlign, CellProps, Position, RowHeight, RowProps, TableProps, TextDirection, Width};
use std::rc::Rc;
use uniview_drawing::data::Data;

/// Word itself allows 63.
const MOST_CELLS: usize = 64;
/// Edges that are closer belong to the same column.
const SAME_EDGE: f32 = 0.5;

/// What a row says.
#[derive(Clone, Debug, Default)]
pub struct RowLook {
    props: RowProps,
    table: TableProps,
    float: Option<TableFloat>,
    /// Edges of the cells from the left margin, in points: one more than cells.
    edges: Vec<f32>,
    cells: Vec<CellLook>,
    /// Half the distance between the texts of two cells.
    gap: f32,
}

#[derive(Clone, Debug, Default)]
struct CellLook {
    props: CellProps,
    merge: Merge,
    /// It is one with the cell before it.
    joins: bool,
}

pub fn row(lists: &[&[u8]]) -> RowLook {
    let mut row = RowLook { gap: 5.4, ..RowLook::default() };
    for sprm in lists.iter().flat_map(|list| sprms(list)) {
        let value = sprm.value;
        let points = sprm.points();
        match sprm.code {
            0xD608 => definition(&mut row, value),
            0x5400 | 0x548A => {
                row.table.align = match value.u16(0) {
                    1 => Some(Align::Center),
                    2 => Some(Align::End),
                    _ => None,
                }
            }
            0x9601 => {
                // Where the text of the first cell starts, not its edge.
                let by = points - row.gap - row.edges.first().copied().unwrap_or(0.0);
                row.edges.iter_mut().for_each(|edge| *edge += by);
            }
            0x9602 => {
                let gap = points.clamp(0.0, 1000.0);
                if let Some(first) = row.edges.first_mut() {
                    *first += row.gap - gap;
                }
                row.gap = gap;
            }
            0x3403 | 0x3466 => row.props.cant_split = Some(sprm.is_on()),
            0x3404 => row.props.header = Some(sprm.is_on()),
            0x9407 => {
                row.props.height = match points {
                    0.0 => None,
                    exact if exact < 0.0 => Some(RowHeight::Exactly(-exact)),
                    least => Some(RowHeight::AtLeast(least)),
                };
            }
            0x560B => row.table.rtl = Some(sprm.is_on()),
            0xD605 | 0xD613 => {
                let old = sprm.code == 0xD605;
                let one = |i: usize| Some(if old { old_border(Data(value.part(4 * i, 4))) } else { border(Data(value.part(8 * i, 8))) });
                let t = &mut row.table;
                (t.border_top, t.border_left, t.border_bottom, t.border_right) = (one(0), one(1), one(2), one(3));
                (t.inside_h, t.inside_v) = (one(4), one(5));
            }
            0xD620 | 0xD62F => {
                let drawn = if sprm.code == 0xD620 { old_border(Data(value.part(3, 4))) } else { border(Data(value.part(3, 8))) };
                let sides = value.u8(2);
                for cell in row.range(value) {
                    for side in (0..6).filter(|side| sides >> side & 1 != 0) {
                        *side_of(&mut cell.props, side) = Some(drawn);
                    }
                }
            }
            0xD609 => {
                for (i, cell) in row.cells.iter_mut().enumerate().take(value.len() / 2) {
                    cell.props.shade = Some(old_shade(value.u16(2 * i)));
                }
            }
            0xD612 | 0xD616 | 0xD60C => {
                let first = match sprm.code {
                    0xD612 => 0,
                    0xD616 => 22,
                    _ => 44,
                };
                for (i, cell) in row.cells.iter_mut().skip(first).enumerate().take(value.len() / 10) {
                    cell.props.shade = Some(shade(Data(value.part(10 * i, 10))));
                }
            }
            // Colours for the lines of the definition, which knows only sixteen.
            0xD61A..=0xD61D => {
                for (i, cell) in row.cells.iter_mut().enumerate().take(value.len() / 4) {
                    let color = value.u32(4 * i);
                    if let Some(Some(border)) = side_of(&mut cell.props, (sprm.code - 0xD61A) as u8) {
                        border.color = super::props::color(color);
                    }
                }
            }
            0xD632 | 0xD634 if value.u8(3) == 3 => {
                let width = Some(f32::from(value.u16(4)) / 20.0);
                let sides = value.u8(2);
                let set = |edges: [&mut Option<f32>; 4]| {
                    edges.into_iter().enumerate().filter(|(i, _)| sides >> i & 1 != 0).for_each(|(_, edge)| *edge = width);
                };
                if sprm.code == 0xD634 {
                    let t = &mut row.table;
                    set([&mut t.margin_top, &mut t.margin_left, &mut t.margin_bottom, &mut t.margin_right]);
                } else {
                    for cell in row.range(value) {
                        let c = &mut cell.props;
                        set([&mut c.margin_top, &mut c.margin_left, &mut c.margin_bottom, &mut c.margin_right]);
                    }
                }
            }
            0xD633 if value.u8(3) == 3 => row.table.cell_spacing = Some(f32::from(value.u16(4)) / 20.0),
            0xD62B => {
                if let Some(cell) = row.cells.get_mut(usize::from(value.u8(0))) {
                    cell.merge = merge(value.u8(1));
                }
            }
            0xD62C => {
                let align = cell_align(value.u8(2));
                row.range(value).iter_mut().for_each(|cell| cell.props.align = Some(align));
            }
            0x7629 => {
                let direction = direction(value.u16(2));
                row.range(value).iter_mut().for_each(|cell| cell.props.direction = Some(direction));
            }
            0xD642 => {
                let hides = value.u8(2) & 1 != 0;
                row.range(value).iter_mut().for_each(|cell| cell.props.hide_mark = Some(hides));
            }
            0x5624 => {
                for (i, cell) in row.range(value).iter_mut().enumerate() {
                    cell.joins = i > 0;
                }
            }
            0x5625 => row.range(value).iter_mut().for_each(|cell| cell.joins = false),
            0x5622 => {
                let (from, to) = row.clamped(value);
                let gone = row.edges.get(to).zip(row.edges.get(from)).map_or(0.0, |(to, from)| to - from);
                if from < to && to < row.edges.len() {
                    row.cells.drain(from..to);
                    row.edges.drain(from + 1..=to);
                    row.edges.iter_mut().skip(from + 1).for_each(|edge| *edge -= gone);
                }
            }
            0x7623 => {
                let (from, to) = row.clamped(value);
                let width = f32::from(value.u16(2)) / 20.0;
                for i in from..to.min(row.edges.len().saturating_sub(1)) {
                    let by = width - (row.edges[i + 1] - row.edges[i]);
                    row.edges.iter_mut().skip(i + 1).for_each(|edge| *edge += by);
                }
            }
            0x360D => (row.placed().from_x, row.placed().from_y) = origins(value.u8(0)),
            0x940E => {
                row.placed().x = match value.i16(0) {
                    -4 => Position::Center,
                    -8 => Position::End,
                    -12 => Position::Inside,
                    -16 => Position::Outside,
                    0 => Position::Start,
                    _ => Position::Offset(points),
                }
            }
            0x940F => {
                row.placed().y = match value.i16(0) {
                    -4 => Position::Start,
                    -8 => Position::Center,
                    -12 => Position::End,
                    _ => Position::Offset(points),
                }
            }
            0x9410 => row.placed().distance.left = points.max(0.0),
            0x9411 => row.placed().distance.top = points.max(0.0),
            0x941E => row.placed().distance.right = points.max(0.0),
            0x941F => row.placed().distance.bottom = points.max(0.0),
            _ => {}
        }
    }
    row
}

impl RowLook {
    fn placed(&mut self) -> &mut TableFloat {
        self.float.get_or_insert_with(TableFloat::default)
    }

    /// The first cell and the one after the last that a change is for.
    fn clamped(&self, value: Data) -> (usize, usize) {
        let to = usize::from(value.u8(1)).min(self.cells.len());
        (usize::from(value.u8(0)).min(to), to)
    }

    fn range(&mut self, value: Data) -> &mut [CellLook] {
        let (from, to) = self.clamped(value);
        &mut self.cells[from..to]
    }
}

/// How many cells there are, where they stand and how each looks.
fn definition(row: &mut RowLook, value: Data) {
    let count = usize::from(value.u8(0)).min(MOST_CELLS);
    let start = 1 + 2 * (count + 1);
    row.edges = (0..=count).map(|i| f32::from(value.i16(1 + 2 * i)) / 20.0).collect();
    for i in 1..row.edges.len() {
        row.edges[i] = row.edges[i].max(row.edges[i - 1]);
    }
    row.cells = (0..count)
        .map(|i| {
            let cell = Data(value.part(start + 20 * i, 20));
            if cell.len() < 20 {
                return CellLook::default();
            }
            let flags = cell.u16(0);
            let mut props = CellProps {
                align: Some(cell_align((flags >> 7 & 3) as u8)),
                direction: Some(direction(flags >> 2 & 7)),
                no_wrap: Some(flags & 0x2000 != 0),
                hide_mark: Some(flags & 0x4000 != 0),
                ..CellProps::default()
            };
            for side in 0..4u8 {
                let line = Data(cell.part(4 + 4 * usize::from(side), 4));
                *side_of(&mut props, side) = match (line.u32(0), line.u8(1)) {
                    (0xFFFF_FFFF, _) => Some(None),
                    (_, 0) => None,
                    _ => Some(old_border(line)),
                };
            }
            CellLook { props, merge: merge((flags >> 5 & 3) as u8), joins: flags & 2 != 0 && flags & 1 == 0 }
        })
        .collect();
}

fn merge(code: u8) -> Merge {
    match code & 3 {
        1 => Merge::Continue,
        3 => Merge::Start,
        _ => Merge::None,
    }
}

fn cell_align(code: u8) -> CellAlign {
    match code {
        1 => CellAlign::Center,
        2 => CellAlign::Bottom,
        _ => CellAlign::Top,
    }
}

fn direction(code: u16) -> TextDirection {
    match code & 7 {
        1 | 5 => TextDirection::Down,
        3 => TextDirection::Up,
        _ => TextDirection::Horizontal,
    }
}

fn side_of(cell: &mut CellProps, side: u8) -> &mut BorderChoice {
    match side {
        0 => &mut cell.border_top,
        1 => &mut cell.border_left,
        2 => &mut cell.border_bottom,
        3 => &mut cell.border_right,
        4 => &mut cell.diagonal_down,
        _ => &mut cell.diagonal_up,
    }
}

/// Puts paragraphs into the cells they belong to, as they come.
#[derive(Default)]
pub struct Builder {
    pub out: Vec<Block>,
    /// The tables that are open, each in a cell of the one before.
    open: Vec<Open>,
}

#[derive(Default)]
struct Open {
    rows: Vec<(RowLook, Vec<Vec<Block>>)>,
    cells: Vec<Vec<Block>>,
    cell: Vec<Block>,
}

impl Builder {
    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// The next paragraph is inside this many tables.
    pub fn set_depth(&mut self, depth: usize) {
        while self.open.len() > depth {
            let Some(done) = self.open.pop() else { break };
            let table = done.finish();
            self.target().extend(table);
        }
        while self.open.len() < depth {
            self.open.push(Open::default());
        }
    }

    fn target(&mut self) -> &mut Vec<Block> {
        match self.open.last_mut() {
            Some(open) => &mut open.cell,
            None => &mut self.out,
        }
    }

    pub fn push(&mut self, block: Block) {
        self.target().push(block);
    }

    pub fn end_cell(&mut self) {
        if let Some(open) = self.open.last_mut() {
            let cell = std::mem::take(&mut open.cell);
            open.cells.push(cell);
        }
    }

    pub fn end_row(&mut self, look: RowLook) {
        if let Some(open) = self.open.last_mut() {
            if !open.cell.is_empty() {
                open.cells.push(std::mem::take(&mut open.cell));
            }
            let cells = std::mem::take(&mut open.cells);
            open.rows.push((look, cells));
        }
    }

    /// Everything, with the tables closed that the file left open.
    pub fn finish(&mut self) -> Vec<Block> {
        self.set_depth(0);
        std::mem::take(&mut self.out)
    }
}

impl Open {
    fn finish(mut self) -> Vec<Block> {
        if !self.cell.is_empty() {
            self.cells.push(self.cell);
        }
        // Without the end of the row nothing is known about it.
        let mut left: Vec<Block> = Vec::new();
        if !self.cells.is_empty() {
            match self.rows.last() {
                Some((look, _)) => self.rows.push((look.clone(), self.cells)),
                None => left = self.cells.into_iter().flatten().collect(),
            }
        }
        let rows = self.rows;
        if rows.is_empty() {
            return left;
        }
        vec![Block::Table(Rc::new(table(rows)))]
    }
}

fn table(rows: Vec<(RowLook, Vec<Vec<Block>>)>) -> Table {
    let mut edges: Vec<f32> = rows.iter().flat_map(|(look, _)| &look.edges).copied().collect();
    edges.sort_by(f32::total_cmp);
    edges.dedup_by(|b, a| *b - *a < SAME_EDGE);
    let column = |at: f32| edges.partition_point(|edge| *edge + SAME_EDGE <= at) as u32;
    let first = &rows[0].0;
    let gap = first.table.margin_left.unwrap_or(first.gap);
    let mut props = first.table.clone();
    props.fixed = Some(true);
    props.indent = Some(edges.first().copied().unwrap_or(0.0) + gap);
    props.margin_left = Some(gap);
    props.margin_right = Some(props.margin_right.unwrap_or(first.gap));
    let float = first.float;
    let grid = edges.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let rows = rows
        .into_iter()
        .map(|(look, contents)| {
            let before = look.edges.first().map_or(0, |edge| column(*edge));
            let mut cells: Vec<Cell> = Vec::with_capacity(contents.len());
            for (i, blocks) in contents.into_iter().enumerate() {
                let own = look.cells.get(i).cloned().unwrap_or_default();
                let place = look.edges.get(i).zip(look.edges.get(i + 1));
                let span = place.map_or(1, |(from, to)| column(*to).saturating_sub(column(*from)));
                if let Some(before) = cells.last_mut().filter(|_| own.joins) {
                    before.span += span;
                    continue;
                }
                let width = place.map_or(Width::Auto, |(from, to)| Width::Points(to - from));
                let props = CellProps { width: Some(width), ..own.props };
                cells.push(Cell { props, span, merge: own.merge, blocks: Rc::new(blocks) });
            }
            // Cells without a width are too narrow to be seen.
            let shown = cells.iter().any(|cell| cell.span > 0);
            cells.retain(|cell| cell.span > 0 || !shown);
            let exceptions = TableProps { align: None, ..look.table };
            Row { props: look.props, cells, before, table: Some(Box::new(exceptions)), ..Row::default() }
        })
        .collect();
    Table { props, grid, rows, float, look: Look::from_bits(0x600), ..Table::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(width: u8) -> [u8; 4] {
        [width, 1, 1, 0]
    }

    /// `TDefTable` for cells with these edges, in twips, and flags.
    fn define(edges: &[i16], flags: &[u16]) -> Vec<u8> {
        let mut value = vec![flags.len() as u8];
        edges.iter().for_each(|edge| value.extend(edge.to_le_bytes()));
        for flag in flags {
            value.extend(flag.to_le_bytes());
            value.extend([0, 0]);
            value.extend([line(8), [0; 4], [0xFF; 4], line(8)].concat());
        }
        let mut list = vec![0x08, 0xD6];
        list.extend((value.len() as u16 + 1).to_le_bytes());
        list.extend(value);
        list
    }

    #[test]
    fn rows_with_different_edges_share_columns() {
        let mut tables = Builder::default();
        tables.set_depth(1);
        for (edges, flags) in [(vec![-108, 892, 1892], vec![0, 0]), (vec![-108, 1892], vec![0x60]), (vec![892, 1392, 1892], vec![1, 2])] {
            for _ in &flags {
                tables.push(Block::Paragraph(Default::default()));
                tables.end_cell();
            }
            tables.end_row(row(&[&define(&edges, &flags)]));
        }
        let blocks = tables.finish();
        let [Block::Table(table)] = &blocks[..] else { panic!("{blocks:?}") };
        assert_eq!(table.grid, [50.0, 25.0, 25.0]);
        let shape: Vec<(u32, Vec<u32>)> =
            table.rows.iter().map(|row| (row.before, row.cells.iter().map(|cell| cell.span).collect())).collect();
        assert_eq!(shape, [(0, vec![1, 2]), (0, vec![3]), (1, vec![2])]);
        assert_eq!(table.rows[1].cells[0].merge, Merge::Start);
        let props = &table.rows[0].cells[0].props;
        assert_eq!(props.border_top.unwrap().unwrap().width, 1.0);
        assert_eq!((props.border_left, props.border_bottom), (None, Some(None)));
        // The text stands on the margin, the cell reaches out.
        assert_eq!(table.props.indent, Some(0.0));
    }

    #[test]
    fn a_table_inside_a_cell_and_one_that_never_ends() {
        let mut tables = Builder::default();
        tables.set_depth(2);
        tables.push(Block::Paragraph(Default::default()));
        tables.end_cell();
        tables.end_row(row(&[&define(&[0, 500], &[0])]));
        tables.set_depth(1);
        tables.push(Block::Paragraph(Default::default()));
        tables.end_cell();
        tables.end_row(row(&[&define(&[0, 1000], &[0])]));
        tables.push(Block::Paragraph(Default::default()));
        let blocks = tables.finish();
        let [Block::Table(table)] = &blocks[..] else { panic!("{blocks:?}") };
        assert_eq!(table.rows.len(), 2);
        assert!(matches!(table.rows[0].cells[0].blocks[..], [Block::Table(_), Block::Paragraph(_)]));
        tables.set_depth(1);
        tables.push(Block::Paragraph(Default::default()));
        assert!(matches!(tables.finish()[..], [Block::Paragraph(_)]));
    }

    #[test]
    fn changes_of_cells_after_the_definition() {
        let mut list = define(&[0, 1000, 2000, 3000], &[0, 0, 0]);
        list.extend([0x22, 0x56, 1, 2]); // without the second cell
        list.extend([0x23, 0x76, 0, 1, 0xF4, 0x01]); // the first one 25 pt wide
        list.extend([0x09, 0xD6, 4, 0xFF, 0xFF, 0x40, 0x00]); // shades
        list.extend([0x20, 0xD6, 7, 0, 99, 2, 16, 1, 6, 0]); // red lines on the left
        let look = row(&[&list]);
        assert_eq!(look.edges, [0.0, 25.0, 75.0]);
        assert_eq!(look.cells[0].props.shade, Some(None));
        let left = look.cells[1].props.border_left.unwrap().unwrap();
        assert_eq!((left.width, left.color), (2.0, Some(crate::props::Rgb(255, 0, 0))));
    }
}
