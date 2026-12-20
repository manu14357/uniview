//! Tables of files that describe each row on its own: `.doc` and RTF.

use crate::model::*;
use crate::props::{CellProps, RowProps, TableProps, Width};
use std::rc::Rc;

/// Edges that are closer belong to the same column.
const SAME_EDGE: f32 = 0.5;

/// What a row says.
#[derive(Clone, Debug, Default)]
pub struct RowLook {
    pub props: RowProps,
    pub table: TableProps,
    pub float: Option<TableFloat>,
    /// Edges of the cells from the left margin, in points: one more than cells.
    pub edges: Vec<f32>,
    pub cells: Vec<CellLook>,
    /// Half the distance between the texts of two cells.
    pub gap: f32,
}

#[derive(Clone, Debug, Default)]
pub struct CellLook {
    pub props: CellProps,
    pub merge: Merge,
    /// It is one with the cell before it.
    pub joins: bool,
}

impl RowLook {
    /// Where a table stands that has text around it.
    pub fn placed(&mut self) -> &mut TableFloat {
        self.float.get_or_insert_with(TableFloat::default)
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

    pub fn depth(&self) -> usize {
        self.open.len()
    }

    /// Nothing was put in yet.
    pub fn is_empty(&self) -> bool {
        self.out.is_empty() && !self.is_open()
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
