//! Text files with separators as a workbook of one sheet.

use crate::book::{Book, Opened, Source};
use crate::csv::Csv;
use crate::grid::{MAX_TEXT_ROWS, NO_XF};
use crate::sheet::{Columns, RowReader, Sheet, SheetInfo};
use crate::style::Styles;

/// Rows found in one go: about a millisecond's worth.
const ROWS: usize = 5000;

/// Columns are made as wide as their texts, within these limits (in characters).
const NARROWEST: usize = 8;
const WIDEST: usize = 60;

struct TextFile {
    text: Option<Csv>,
}

struct Rows;

pub fn open(data: Vec<u8>, delimiter: Option<u8>) -> (Book, Box<dyn Source>) {
    let book = Book {
        sheets: vec![SheetInfo { name: "Sheet1".into(), ..SheetInfo::default() }],
        styles: Styles::basic(),
        ..Book::default()
    };
    (book, Box::new(TextFile { text: Some(Csv::new(data, delimiter)) }))
}

impl Source for TextFile {
    fn sheet(&mut self, _: usize, _: &mut Book) -> Opened {
        (Sheet { text: self.text.take(), ..Sheet::default() }, Some(Box::new(Rows)))
    }
}

impl RowReader for Rows {
    fn read(&mut self, sheet: &mut Sheet, _: &mut Book) -> bool {
        let Some(text) = &mut sheet.text else { return true };
        let done = text.read(ROWS) || text.row_count() >= MAX_TEXT_ROWS as usize;
        if sheet.columns.is_empty() {
            let column = |(col, width): (usize, usize)| Columns {
                first: col as u32,
                last: col as u32,
                width: Some(width.clamp(NARROWEST, WIDEST) as f64 + 1.7),
                hidden: false,
                xf: NO_XF,
            };
            sheet.columns = text.widths().into_iter().enumerate().map(column).collect();
        }
        done
    }
}
