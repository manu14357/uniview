//! One sheet of a workbook, whatever kind of file it comes from.

use crate::book::Book;
use crate::color::Color;
use crate::conditional::Conditional;
use crate::csv::Csv;
use crate::drawing::Drawing;
use crate::grid::{Grid, Range, Strings, NO_XF};
use crate::sparkline::Group;
use crate::table::Table;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    Visible,
    Hidden,
    /// Only a macro can show it in Excel.
    VeryHidden,
}

/// An entry of the list of sheets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetInfo {
    pub name: String,
    pub visibility: Visibility,
    pub tab: Color,
}

/// Columns next to each other with the same width and format.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub first: u32,
    pub last: u32,
    /// In digits of the default font, with the space around them; `None` for the usual width.
    pub width: Option<f64>,
    pub hidden: bool,
    /// Format of the cells the file does not list, or [`NO_XF`].
    pub xf: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub gridlines: bool,
    pub headings: bool,
    pub right_to_left: bool,
    /// Cells that are zero show it.
    pub zeros: bool,
    /// Rows and columns that stay in place when the sheet is scrolled.
    pub frozen: (u32, u32),
}

impl Default for View {
    fn default() -> Self {
        View {
            gridlines: true,
            headings: true,
            right_to_left: false,
            zeros: true,
            frozen: (0, 0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub range: Range,
    /// A web or mail address; checked to be one.
    pub address: Option<String>,
    /// A place in the workbook, such as `Sheet2!A1`.
    pub place: Option<String>,
    pub tooltip: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comment {
    pub row: u32,
    pub col: u32,
    pub author: String,
    pub text: String,
}

/// The buttons that filter a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    /// The list with its header row.
    pub range: Range,
    /// Columns that are filtered now, counted from the first one.
    pub active: Vec<u32>,
    /// Columns without a button.
    pub hidden: Vec<u32>,
}

#[derive(Debug, Default)]
pub struct Sheet {
    pub grid: Grid,
    /// Texts that are not in the workbook's table.
    pub strings: Strings,
    /// A text file has this instead of a grid.
    pub text: Option<Csv>,
    /// Width of columns without one of their own, as in [`Columns`].
    pub default_width: Option<f64>,
    /// Digits that fit in such a column when there is no `default_width`.
    pub base_width: Option<f64>,
    /// In points.
    pub default_height: Option<f32>,
    /// Rows the file does not mention are hidden.
    pub rest_hidden: bool,
    pub columns: Vec<Columns>,
    /// All widths are in pixels instead, as in `.ods`.
    pub pixel_widths: bool,
    pub merges: Vec<Range>,
    /// All cells of a merged area look like its first one; in files of Excel
    /// each has a look of its own.
    pub merges_look_alike: bool,
    pub view: View,
    pub tab: Color,
    pub links: Vec<Link>,
    pub comments: Vec<Comment>,
    pub filters: Vec<Filter>,
    pub tables: Vec<Table>,
    pub conditionals: Vec<Conditional>,
    pub drawings: Vec<Drawing>,
    pub sparklines: Vec<Group>,
    /// Rows the file says it has; a guess until all are read.
    pub claimed_rows: u32,
    /// The sheet is nothing but a chart.
    pub is_chart: bool,
}

impl Sheet {
    pub fn column(&self, col: u32) -> Option<&Columns> {
        let at = self.columns.partition_point(|c| c.last < col);
        self.columns.get(at).filter(|c| c.first <= col)
    }

    /// Format of a cell that the file does not list.
    pub fn empty_xf(&self, row_xf: u32, col: u32) -> u32 {
        match row_xf {
            NO_XF => self.column(col).map_or(0, |c| if c.xf == NO_XF { 0 } else { c.xf }),
            xf => xf,
        }
    }

    /// Put the columns in order; where two entries overlap, the first one counts.
    pub fn sort_columns(&mut self) {
        self.columns.sort_by_key(|c| c.first);
        let mut free = 0;
        self.columns.retain_mut(|c| {
            c.first = c.first.max(free);
            let keep = c.first <= c.last;
            if keep {
                free = c.last + 1;
            }
            keep
        });
    }
}

/// Reads the rows of a sheet piece by piece.
pub trait RowReader {
    /// Read some more rows into the sheet: about a millisecond's worth. True
    /// when the sheet is complete.
    fn read(&mut self, sheet: &mut Sheet, book: &mut Book) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_put_in_order() {
        let columns = |first, last, xf| Columns { first, last, width: None, hidden: false, xf };
        let mut sheet = Sheet { columns: vec![columns(5, 9, 2), columns(0, 6, 1), columns(8, 8, 3)], ..Sheet::default() };
        sheet.sort_columns();
        assert_eq!(sheet.columns, [columns(0, 6, 1), columns(7, 9, 2)]);
        assert_eq!([0, 6, 7, 10].map(|c| sheet.empty_xf(NO_XF, c)), [1, 1, 2, 0]);
        assert_eq!(sheet.empty_xf(4, 0), 4);
    }
}
