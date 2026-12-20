//! Everything in a worksheet besides its rows.

use uniview_opc::relationships::is_safe_link;
use uniview_opc::xml::{Reader, Start};
use uniview_opc::Relationships;

use super::{conditional, sparklines, styles, tables};
use crate::book::Book;
use crate::grid::{Range, MAX_COLS, MAX_ROWS, NO_XF};
use crate::numfmt::date;
use crate::sheet::{Columns, Link, Sheet, View};

/// Lists in a sheet are cut after this many entries.
const MOST: usize = 1 << 20;

/// Read the elements before or after the rows; `text` begins with the start
/// tag of the sheet.
pub fn read(text: &str, rels: &Relationships, sheet: &mut Sheet, book: &mut Book) {
    let mut reader = Reader::new(text);
    reader.root();
    let mut bars = conditional::Bars::default();
    while let Some(tag) = reader.child(1) {
        match tag.name {
            "sheetPr" => {
                while let Some(tag) = reader.child(2) {
                    if tag.name == "tabColor" {
                        sheet.tab = styles::color(&tag, &book.styles.colors);
                    }
                }
            }
            "dimension" => {
                sheet.claimed_rows = tag.attr("ref").and_then(|text| Range::parse(&text)).map_or(0, |range| range.r1 + 1);
            }
            "sheetViews" => {
                if let Some(tag) = reader.child(2) {
                    sheet.view = view(&tag, &mut reader);
                }
            }
            "sheetFormatPr" => {
                sheet.default_width = tag.num("defaultColWidth").filter(|w| *w >= 0.0);
                sheet.base_width = tag.num("baseColWidth").filter(|w| *w > 0.0);
                sheet.default_height = tag.num("defaultRowHeight").filter(|h| (0.0..=409.5).contains(h)).map(|h| h as f32);
                sheet.rest_hidden = tag.flag("zeroHeight").unwrap_or(false);
            }
            "cols" => {
                while sheet.columns.len() < MAX_COLS as usize {
                    let Some(tag) = reader.child(2) else { break };
                    sheet.columns.extend(columns(&tag));
                }
                sheet.sort_columns();
            }
            "mergeCells" => {
                while sheet.merges.len() < MOST {
                    let Some(tag) = reader.child(2) else { break };
                    let range = tag.attr("ref").and_then(|text| Range::parse(&text));
                    sheet.merges.extend(range.filter(|r| r.r0 < r.r1 || r.c0 < r.c1));
                }
            }
            "conditionalFormatting" => conditional::read(&tag, &mut reader, sheet, &mut book.styles, &mut bars),
            "hyperlinks" => {
                while sheet.links.len() < MOST {
                    let Some(tag) = reader.child(2) else { break };
                    sheet.links.extend(link(&tag, rels));
                }
            }
            "autoFilter" => sheet.filters.extend(tables::filter(&tag, &mut reader)),
            "extLst" => {
                while reader.child(2).is_some() {
                    while let Some(tag) = reader.child(3) {
                        if tag.name == "sparklineGroups" {
                            while let Some(tag) = reader.child(4) {
                                sparklines::read(&tag, &mut reader, sheet, &book.styles.colors);
                            }
                        } else if tag.name == "conditionalFormattings" {
                            while reader.child(4).is_some() {
                                conditional::read_extended(&mut reader, sheet, &mut book.styles, &bars);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn view(tag: &Start, reader: &mut Reader) -> View {
    let mut view = View {
        gridlines: tag.flag("showGridLines").unwrap_or(true),
        headings: tag.flag("showRowColHeaders").unwrap_or(true),
        right_to_left: tag.flag("rightToLeft").unwrap_or(false),
        zeros: tag.flag("showZeros").unwrap_or(true),
        frozen: (0, 0),
    };
    let top = tag.attr("topLeftCell").and_then(|text| Range::parse(&text));
    let depth = reader.depth();
    while let Some(pane) = reader.child(depth) {
        if pane.name == "pane" && pane.attr("state").is_some_and(|state| state.starts_with("frozen")) {
            let split = |name: &str, most: u32| pane.num(name).unwrap_or(0.0).clamp(0.0, f64::from(most)) as u32;
            let (rows, cols) = (split("ySplit", MAX_ROWS), split("xSplit", MAX_COLS));
            view.frozen = frozen((rows, cols), top.map_or((0, 0), |top| (top.r0, top.c0)));
        }
    }
    view
}

/// The frozen part begins at the first row and column that were in view.
pub fn frozen(split: (u32, u32), top: (u32, u32)) -> (u32, u32) {
    let from = |split: u32, top: u32| if split == 0 { 0 } else { split.saturating_add(top) };
    (from(split.0, top.0).min(MAX_ROWS - 1), from(split.1, top.1).min(MAX_COLS - 1))
}

fn columns(tag: &Start) -> Option<Columns> {
    let first = u32::try_from(tag.int("min")? - 1).ok()?;
    let last = u32::try_from(tag.int("max").unwrap_or(i64::from(first) + 1) - 1).ok()?.min(MAX_COLS - 1);
    let width = tag.num("width").filter(|w| *w >= 0.0).map(|w| w.min(255.0));
    let xf = tag.int("style").and_then(|n| u32::try_from(n).ok()).unwrap_or(NO_XF);
    (first <= last).then(|| Columns { first, last, width, hidden: tag.flag("hidden").unwrap_or(false), xf })
}

fn link(tag: &Start, rels: &Relationships) -> Option<Link> {
    let range = Range::parse(&tag.attr("ref")?)?;
    let place = tag.attr("location").map(|text| text.trim_start_matches('#').to_string()).filter(|text| !text.is_empty());
    let target = tag.rel("id").and_then(|id| rels.get(&id)?.external().map(str::to_string));
    let (address, place) = match target {
        Some(address) if is_safe_link(&address) => match place {
            Some(place) if !address.contains('#') => (Some(format!("{address}#{place}")), None),
            _ => (Some(address), None),
        },
        // `#Sheet2!A1` is written as a target by some programs.
        Some(address) if address.starts_with('#') => (None, Some(address[1..].to_string())),
        Some(_) => return None,
        None => (None, place),
    };
    let tooltip = tag.attr("tooltip").unwrap_or_default().into_owned();
    (address.is_some() || place.is_some()).then_some(Link { range, address, place, tooltip })
}

/// `2024-05-17T13:30:00.5Z`, its parts optional, as a serial number.
pub fn iso_date(text: &str, date1904: bool) -> Option<f64> {
    let text = text.trim().trim_end_matches('Z');
    let (day, time) = match text.split_once('T') {
        Some((day, time)) => (Some(day), Some(time)),
        None if text.contains(':') => (None, Some(text)),
        None => (Some(text), None),
    };
    let mut serial = 0.0;
    if let Some(day) = day {
        let mut parts = day.splitn(3, '-').map(|part| part.parse::<i64>().ok());
        let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
        if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        serial = date::serial(y, m, d) as f64 - if date1904 { 1462.0 } else { 0.0 };
    }
    if let Some(time) = time {
        let time = time.split(['+', '-']).next()?;
        for (part, unit) in time.splitn(3, ':').zip([24.0, 1440.0, 86_400.0]) {
            serial += part.parse::<f64>().ok().filter(|n| (0.0..=60.0).contains(n))? / unit;
        }
    }
    Some(serial)
}
