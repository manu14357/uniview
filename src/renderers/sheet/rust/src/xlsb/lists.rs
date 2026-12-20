//! Tables and notes, which have parts of their own.

use crate::sheet::{Comment, Sheet};
use crate::table::Table;
use crate::xlsx::comments;

use super::records::{range, records, text};

pub fn table(data: &[u8], sheet: &mut Sheet) {
    let mut table = None;
    for (id, mut b) in records(data) {
        match (id, &mut table) {
            (0x157, None) => {
                let Some(range) = range(&mut b) else { return };
                b.take(8);
                let mut rows = || b.u32().unwrap_or(0).min(1);
                table = Some(Table { range, header_rows: rows(), total_rows: rows(), ..Table::default() });
            }
            (0x201, Some(table)) => {
                let flags = b.u16().unwrap_or(0);
                table.style = text(&mut b).unwrap_or_default();
                table.first_column = flags & 1 != 0;
                table.last_column = flags & 2 != 0;
                table.row_stripes = flags & 4 != 0;
                table.column_stripes = flags & 8 != 0;
            }
            _ => {}
        }
    }
    sheet.tables.extend(table);
}

pub fn notes(data: &[u8], sheet: &mut Sheet) {
    let mut authors = Vec::new();
    let mut note = None;
    for (id, mut b) in records(data) {
        match (id, &mut note) {
            (0x278, _) => authors.push(text(&mut b).unwrap_or_default()),
            (0x27B, _) => {
                let author = b.u32().and_then(|n| authors.get(n as usize).cloned()).unwrap_or_default();
                note = range(&mut b).map(|r| Comment { row: r.r0, col: r.c0, author, text: String::new() });
            }
            (0x27D, Some(note)) => {
                b.u8();
                note.text = text(&mut b).unwrap_or_default();
            }
            (0x27C, _) => {
                if let Some(note) = note.take() {
                    comments::add(sheet, note);
                }
            }
            _ => {}
        }
    }
}
