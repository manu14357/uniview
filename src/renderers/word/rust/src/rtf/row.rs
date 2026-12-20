//! Control words that describe a row of a table and its cells.

use super::border::Side;
use super::look::{twips, Shade, Tables};
use crate::model::Merge;
use crate::props::{Align, Border, CellAlign, Origin, Position, RowHeight, TextDirection};
use crate::rows::{CellLook, RowLook};

/// More cells than this are nonsense.
const MOST_CELLS: usize = 256;

/// A width at each side, and whether it is a length.
type Margins = [(f32, bool); 4];

#[derive(Clone, Debug, Default)]
pub struct RowDraft {
    look: RowLook,
    left: f32,
    /// The cell whose words come at the moment.
    cell: CellLook,
    shade: Shade,
    cell_margins: Margins,
    margins: Margins,
    spacing: (f32, bool),
}

impl RowDraft {
    pub fn word(&mut self, name: &str, number: Option<i32>, tables: &Tables) -> bool {
        let length = twips(number);
        let value = number.unwrap_or(0);
        let table = &mut self.look.table;
        let row = &mut self.look.props;
        let cell = &mut self.cell.props;
        match name {
            "trgaph" => self.look.gap = length.clamp(0.0, 100.0),
            "trleft" => self.left = length,
            "trrh" if value != 0 => {
                row.height = Some(if value < 0 { RowHeight::Exactly(-length) } else { RowHeight::AtLeast(length) });
            }
            "trhdr" => row.header = Some(true),
            "trkeep" => row.cant_split = Some(true),
            "trql" => table.align = Some(Align::Left),
            "trqc" => table.align = Some(Align::Center),
            "trqr" => table.align = Some(Align::Right),
            "rtlrow" => table.rtl = Some(true),
            "trcbpat" => table.shade = Some(tables.color(value)),
            "trpaddt" => self.margins[0].0 = length,
            "trpaddl" => self.margins[1].0 = length,
            "trpaddb" => self.margins[2].0 = length,
            "trpaddr" => self.margins[3].0 = length,
            "trpaddft" => self.margins[0].1 = value == 3,
            "trpaddfl" => self.margins[1].1 = value == 3,
            "trpaddfb" => self.margins[2].1 = value == 3,
            "trpaddfr" => self.margins[3].1 = value == 3,
            "trspdl" => self.spacing.0 = length,
            "trspdfl" => self.spacing.1 = value == 3,
            // Word mixes up the top and the left margin.
            "clpadl" => self.cell_margins[0].0 = length,
            "clpadt" => self.cell_margins[1].0 = length,
            "clpadb" => self.cell_margins[2].0 = length,
            "clpadr" => self.cell_margins[3].0 = length,
            "clpadfl" => self.cell_margins[0].1 = value == 3,
            "clpadft" => self.cell_margins[1].1 = value == 3,
            "clpadfb" => self.cell_margins[2].1 = value == 3,
            "clpadfr" => self.cell_margins[3].1 = value == 3,
            "clmrg" => self.cell.joins = true,
            "clvmgf" => self.cell.merge = Merge::Start,
            "clvmrg" => self.cell.merge = Merge::Continue,
            "clvertalt" => cell.align = Some(CellAlign::Top),
            "clvertalc" => cell.align = Some(CellAlign::Center),
            "clvertalb" => cell.align = Some(CellAlign::Bottom),
            "cltxlrtb" | "cltxlrtbv" => cell.direction = Some(TextDirection::Horizontal),
            "cltxtbrl" | "cltxtbrlv" => cell.direction = Some(TextDirection::Down),
            "cltxbtlr" => cell.direction = Some(TextDirection::Up),
            "clcbpat" => self.shade.back = tables.color(value),
            "clcfpat" => self.shade.front = tables.color(value),
            "clshdng" => self.shade.part = value,
            "clNoWrap" => cell.no_wrap = Some(true),
            "clFitText" => cell.fit_text = Some(true),
            "clhidemark" => cell.hide_mark = Some(true),
            "cellx" => self.end_cell(length),
            _ => return self.place(name, length),
        }
        if matches!(name, "clcbpat" | "clcfpat" | "clshdng") {
            self.cell.props.shade = Some(self.shade.color());
        }
        true
    }

    /// Words for tables that have text around them.
    fn place(&mut self, name: &str, length: f32) -> bool {
        let look = &mut self.look;
        match name {
            "tphmrg" => look.placed().from_x = Origin::Margin,
            "tphpg" => look.placed().from_x = Origin::Page,
            "tphcol" => look.placed().from_x = Origin::Column,
            "tpvmrg" => look.placed().from_y = Origin::Margin,
            "tpvpg" => look.placed().from_y = Origin::Page,
            "tpvpara" => look.placed().from_y = Origin::Paragraph,
            "tposx" | "tposnegx" => look.placed().x = Position::Offset(length),
            "tposxl" => look.placed().x = Position::Start,
            "tposxc" => look.placed().x = Position::Center,
            "tposxr" => look.placed().x = Position::End,
            "tposxi" => look.placed().x = Position::Inside,
            "tposxo" => look.placed().x = Position::Outside,
            "tposy" | "tposnegy" => look.placed().y = Position::Offset(length),
            "tposyt" => look.placed().y = Position::Start,
            "tposyc" => look.placed().y = Position::Center,
            "tposyb" => look.placed().y = Position::End,
            "tposyin" => look.placed().y = Position::Inside,
            "tposyout" => look.placed().y = Position::Outside,
            "tdfrmtxtLeft" => look.placed().distance.left = length.max(0.0),
            "tdfrmtxtRight" => look.placed().distance.right = length.max(0.0),
            "tdfrmtxtTop" => look.placed().distance.top = length.max(0.0),
            "tdfrmtxtBottom" => look.placed().distance.bottom = length.max(0.0),
            _ => return false,
        }
        true
    }

    /// The right edge of the cell whose words came before.
    fn end_cell(&mut self, edge: f32) {
        if self.look.cells.len() >= MOST_CELLS {
            return;
        }
        let before = *self.look.edges.last().unwrap_or(&self.left);
        if self.look.edges.is_empty() {
            self.look.edges.push(before);
        }
        self.look.edges.push(edge.max(before));
        let mut cell = std::mem::take(&mut self.cell);
        let p = &mut cell.props;
        set([&mut p.margin_top, &mut p.margin_left, &mut p.margin_bottom, &mut p.margin_right], &self.cell_margins);
        self.look.cells.push(cell);
        (self.cell_margins, self.shade) = Default::default();
    }

    pub fn border(&mut self, side: Side, border: Option<Border>) {
        let t = &mut self.look.table;
        *match side {
            Side::Top => &mut t.border_top,
            Side::Left => &mut t.border_left,
            Side::Bottom => &mut t.border_bottom,
            Side::Right => &mut t.border_right,
            Side::Between => &mut t.inside_h,
            _ => &mut t.inside_v,
        } = Some(border);
    }

    pub fn cell_border(&mut self, side: Side, border: Option<Border>) {
        let c = &mut self.cell.props;
        *match side {
            Side::Top => &mut c.border_top,
            Side::Left => &mut c.border_left,
            Side::Bottom => &mut c.border_bottom,
            Side::Right => &mut c.border_right,
            Side::Falling => &mut c.diagonal_down,
            Side::Rising => &mut c.diagonal_up,
            _ => return,
        } = Some(border);
    }

    pub fn finished(&self) -> RowLook {
        let mut look = self.look.clone();
        let t = &mut look.table;
        set([&mut t.margin_top, &mut t.margin_left, &mut t.margin_bottom, &mut t.margin_right], &self.margins);
        t.cell_spacing = Some(self.spacing.0).filter(|space| self.spacing.1 && *space > 0.0);
        look
    }
}

fn set(sides: [&mut Option<f32>; 4], margins: &Margins) {
    for (side, (width, is_length)) in sides.into_iter().zip(margins) {
        *side = is_length.then_some(width.max(0.0));
    }
}
