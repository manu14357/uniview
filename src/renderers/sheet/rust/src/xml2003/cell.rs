//! What is inside of a cell: its value, with fonts in the text, and its note.

use uniview_opc::xml::{Event, Reader, Start};

use crate::book::Book;
use crate::formula::error_code;
use crate::grid::{Run, Value, NO_XF};
use crate::sheet::{Comment, Sheet};
use crate::style::{place, Font, Styles};
use crate::tags::{flag, number};
use crate::xlsx::elements::iso_date;

use super::styles::color_of;

/// The value of the element `Cell`; its note goes to the sheet.
pub fn read(text: &str, (row, col, xf): (u32, u32, u32), sheet: &mut Sheet, book: &mut Book) -> Value {
    let mut reader = Reader::new(text);
    let mut value = Value::Blank;
    reader.root();
    while let Some(tag) = reader.child(1) {
        match tag.name {
            "Data" => {
                let kind = tag.attr_any("Type").unwrap_or_default();
                let (text, runs) = rich(&mut reader, xf, &mut book.styles);
                let known = match &*kind {
                    "Number" => number(text.as_bytes()).map(Value::Number),
                    "DateTime" => iso_date(&text, book.date1904).map(Value::Number),
                    "Boolean" => Some(Value::Bool(flag(text.trim().as_bytes()))),
                    "Error" => error_code(text.trim()).map(Value::Error),
                    _ => None,
                };
                value = known.unwrap_or_else(|| Value::Own(sheet.strings.push_rich(&text, runs)));
            }
            "Comment" => {
                let author = tag.attr_any("Author").unwrap_or_default().into_owned();
                let (text, _) = rich(&mut reader, xf, &mut book.styles);
                // Excel writes the author into the text as well.
                let without = text.trim().strip_prefix(&author).and_then(|text| text.strip_prefix(':'));
                let text = without.filter(|_| !author.is_empty()).unwrap_or(&text).trim().to_string();
                sheet.comments.push(Comment { row, col, author, text });
            }
            _ => {}
        }
    }
    value
}

/// The text of the element that was just opened, with the fonts that `<B>`
/// and `<Font>` in it ask for.
fn rich(reader: &mut Reader, xf: u32, styles: &mut Styles) -> (String, Vec<Run>) {
    let (mut text, mut runs) = (String::new(), vec![Run { start: 0, font: NO_XF }]);
    let mut fonts: Vec<Font> = Vec::new();
    let depth = reader.depth();
    while reader.depth() >= depth {
        match reader.next_event() {
            None => break,
            Some(Event::Text(part)) => {
                text.push_str(&part);
                continue;
            }
            Some(Event::Start(tag)) => {
                let mut font = fonts.last().unwrap_or_else(|| styles.font(styles.xf(xf).font)).clone();
                change(&tag, &mut font);
                fonts.push(font);
            }
            Some(Event::End { .. }) => {
                fonts.pop();
            }
        }
        let font = fonts.last().map_or(NO_XF, |font| place(&mut styles.fonts, font.clone()));
        let start = text.len() as u32;
        // Of several that begin at the same place, the last one counts.
        runs.pop_if(|run| run.start == start);
        runs.push(Run { start, font });
    }
    runs.pop_if(|run| run.start as usize >= text.len());
    if runs.len() < 2 && runs.first().is_none_or(|run| run.font == NO_XF) {
        runs.clear();
    }
    (text, runs)
}

fn change(tag: &Start, font: &mut Font) {
    match tag.name {
        "B" => font.bold = true,
        "I" => font.italic = true,
        "U" => font.underline = 1,
        "S" => font.strike = true,
        "Sup" => font.script = 1,
        "Sub" => font.script = -1,
        "Font" => {
            if let Some(name) = tag.attr_any("Face") {
                font.name = (&*name).into();
            }
            let size = tag.attr_any("Size").and_then(|n| n.parse().ok()).filter(|n| (1.0..=409.0).contains(n));
            font.size = size.unwrap_or(font.size);
            if tag.attr_any("Color").is_some() {
                font.color = color_of(tag, "Color");
            }
        }
        _ => {}
    }
}
