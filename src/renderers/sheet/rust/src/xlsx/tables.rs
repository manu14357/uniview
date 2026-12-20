//! Tables and filter buttons.

use uniview_opc::xml::{Reader, Start};

use crate::grid::{Range, MAX_COLS};
use crate::sheet::{Filter, Sheet};
use crate::strings::excel_escapes;
use crate::table::Table;

/// Read a table part.
pub fn read(text: &str, sheet: &mut Sheet) {
    let mut reader = Reader::new(text);
    let Some(tag) = reader.root() else { return };
    let Some(range) = tag.attr("ref").and_then(|text| Range::parse(&text)) else { return };
    let count = |name: &str, usual: i64| tag.int(name).unwrap_or(usual).clamp(0, 1) as u32;
    let name = tag.attr("displayName").or_else(|| tag.attr("name")).unwrap_or_default().into_owned();
    let mut table = Table { name, range, header_rows: count("headerRowCount", 1), total_rows: count("totalsRowCount", 0), ..Table::default() };
    while let Some(tag) = reader.child(1) {
        match tag.name {
            "tableColumns" => {
                while let Some(tag) = reader.child(2) {
                    if tag.name == "tableColumn" && table.columns.len() < MAX_COLS as usize {
                        table.columns.push(excel_escapes(tag.attr("name").unwrap_or_default()).into_owned());
                    }
                }
            }
            "autoFilter" => sheet.filters.extend(filter(&tag, &mut reader)),
            "tableStyleInfo" => {
                let on = |name: &str| tag.flag(name).unwrap_or(false);
                table.style = tag.attr("name").unwrap_or_default().into_owned();
                table.first_column = on("showFirstColumn");
                table.last_column = on("showLastColumn");
                table.row_stripes = on("showRowStripes");
                table.column_stripes = on("showColumnStripes");
            }
            _ => {}
        }
    }
    sheet.tables.push(table);
}

/// Read an `autoFilter` element that was just opened.
pub fn filter(tag: &Start, reader: &mut Reader) -> Option<Filter> {
    let range = tag.attr("ref").and_then(|text| Range::parse(&text))?;
    let mut filter = Filter { range, active: Vec::new(), hidden: Vec::new() };
    let depth = reader.depth();
    while let Some(tag) = reader.child(depth) {
        let Some(col) = tag.int("colId").and_then(|n| u32::try_from(n).ok()) else { continue };
        if tag.flag("hiddenButton") == Some(true) || tag.flag("showButton") == Some(false) {
            filter.hidden.push(col);
        }
        if reader.child(depth + 1).is_some() {
            filter.active.push(col);
        }
    }
    Some(filter)
}
