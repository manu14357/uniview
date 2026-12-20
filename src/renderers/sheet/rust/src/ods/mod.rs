//! OpenDocument spreadsheets of LibreOffice and others: `.ods`, and the same
//! as a single file of XML, `.fods`.

mod cell;
mod conditional;
mod formats;
mod places;
mod rows;
pub mod scan;
mod settings;
mod styles;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range as Span;
use std::rc::Rc;

use memchr::memmem::Finder;
use uniview_drawing::media::PictureFile;
use uniview_drawing::List;
use uniview_opc::xml::{Event, Reader};
use uniview_text::Fonts;

use crate::art::Art;
use crate::book::{refused, Book, Opened, Source};
use crate::drawing::Drawing;
use crate::parts::Parts;
use crate::sheet::{Filter, Sheet, SheetInfo, View, Visibility};

use rows::{attribute, decoded, Rows, Shared};
use scan::Tag;

/// A table of the document.
struct Table {
    place: Span<usize>,
    view: View,
    filters: Vec<Filter>,
}

struct Ods {
    parts: Option<Parts>,
    text: Rc<String>,
    tables: Vec<Table>,
    shared: Rc<RefCell<Shared>>,
    art: Art,
}

/// Whether an archive holds an OpenDocument file.
pub fn is_document(parts: &Parts) -> bool {
    parts.contains("content.xml") && !parts.contains("[Content_Types].xml")
}

/// Whether a text is an OpenDocument file in one piece.
pub fn is_flat(text: &[u8]) -> bool {
    let start = &text[..text.len().min(4096)];
    memchr::memmem::find(start, b"urn:oasis:names:tc:opendocument").is_some() && memchr::memmem::find(start, b":document").is_some()
}

pub fn open(parts: Parts) -> Result<(Book, Box<dyn Source>), String> {
    let protected = parts.xml("META-INF/manifest.xml").is_some_and(|text| text.contains("encryption-data"));
    if protected {
        return Err(refused::ODS_PASSWORD.into());
    }
    let text = parts.xml("content.xml").ok_or(refused::DAMAGED)?.into_owned();
    let styles = parts.xml("styles.xml").unwrap_or_default().into_owned();
    let settings = parts.xml("settings.xml").unwrap_or_default().into_owned();
    open_texts(Some(parts), text, &styles, &settings)
}

pub fn open_flat(data: Vec<u8>) -> Result<(Book, Box<dyn Source>), String> {
    let text = uniview_opc::xml::decode(Cow::Owned(data)).into_owned();
    open_texts(None, text.clone(), "", &text)
}

fn open_texts(parts: Option<Parts>, text: String, styles: &str, settings: &str) -> Result<(Book, Box<dyn Source>), String> {
    let mut shared = Shared::default();
    shared.styles.read(styles);
    shared.styles.read(&text);
    let mut book = Book::default();
    // Cells without a style look like this one.
    shared.styles.xf("Default", &mut book.styles);
    book.styles.complete();
    let found = tables(&text);
    let Some(first) = found.first() else {
        let is_sheet = text.contains(":spreadsheet");
        return Err(if is_sheet { refused::NO_SHEETS } else { refused::NOT_A_SHEET }.into());
    };
    book.date1904 = null_date(&text[..first.0.start]).is_some_and(|date| date.starts_with("1904"));
    let mut settings = settings::read(settings);
    let mut tables = Vec::new();
    for (tag, place) in &found {
        let (mut name, mut look) = (String::new(), styles::TableLook::default());
        for (key, value) in tag.attributes(&text) {
            match key {
                b"table:name" => name = decoded(value).into_owned(),
                b"table:style-name" => look = shared.styles.tables.get(&*decoded(value)).copied().unwrap_or_default(),
                _ => {}
            }
        }
        let mut view = settings.views.remove(&name).unwrap_or_default();
        view.right_to_left = look.right_to_left;
        if settings.active.as_ref() == Some(&name) {
            book.active = tables.len();
        }
        let visibility = if look.hidden { Visibility::Hidden } else { Visibility::Visible };
        book.sheets.push(SheetInfo { name, visibility, tab: look.tab });
        tables.push(Table { place: tag.end..place.end, view, filters: Vec::new() });
    }
    let last = found.last().map_or(0, |(_, place)| place.end);
    names_and_filters(&text, last, &mut book, &mut tables);
    Ok((book, Box::new(Ods { parts, text: Rc::new(text), tables, shared: Rc::new(RefCell::new(shared)), art: Art::default() })))
}

/// The first tag of each table, and the place of the whole.
fn tables(text: &str) -> Vec<(Tag, Span<usize>)> {
    let bytes = text.as_bytes();
    // Nearly all other names that begin like this go on with a dash.
    let (opening, closing) = (Finder::new(":table "), Finder::new(":table>"));
    let find = |finder: &Finder, at: usize| finder.find(&bytes[at..]).map_or(usize::MAX, |next| at + next);
    let (mut open, mut close) = (find(&opening, 0), find(&closing, 0));
    let mut found: Vec<(Tag, Span<usize>)> = Vec::new();
    let mut depth = 0;
    while open != usize::MAX || close != usize::MAX {
        let at = open.min(close);
        let name = text[..at].rfind(|c: char| !c.is_alphanumeric()).unwrap_or(0);
        if at == open {
            open = find(&opening, at + 1);
        } else {
            close = find(&closing, at + 1);
        }
        if bytes[..=name].ends_with(b"</") {
            depth -= i32::from(depth > 0);
            if let (0, Some((_, place))) = (depth, found.last_mut()) {
                place.end = at + 7;
            }
        } else if bytes[name] == b'<' {
            let Some(tag) = scan::tag(text, name, text.len()) else { break };
            if depth == 0 {
                // A file that breaks off has no end tag for the last one.
                found.push((tag, name..if tag.empty { tag.end } else { text.len() }));
            }
            depth += i32::from(!tag.empty);
        }
    }
    found
}

/// The day that dates are counted from.
fn null_date(before: &str) -> Option<String> {
    let start = before.rfind("null-date")?;
    let start = before[..start].rfind('<')?;
    let tag = scan::tag(before, start, before.len())?;
    let value = tag.attributes(before).find(|(name, _)| name.ends_with(b":date-value"))?.1;
    Some(decoded(value).into_owned())
}

/// What is said behind the tables: names for ranges, and lists with buttons.
fn names_and_filters(text: &str, mut at: usize, book: &mut Book, tables: &mut [Table]) {
    while let Some(tag) = scan::tag(text, at, text.len()) {
        at = tag.end;
        if tag.closing || !matches!(tag.name(text), "named-range" | "database-range") {
            continue;
        }
        at = scan::element_end(text, &tag, text.len());
        let mut reader = Reader::new(&text[tag.start..at]);
        let Some(tag) = reader.root() else { continue };
        let is_list = tag.name == "database-range";
        let address = attribute(&tag, if is_list { "target-range-address" } else { "cell-range-address" });
        let Some((sheet, range)) = places::range(&address) else { continue };
        let Some(index) = book.sheets.iter().position(|info| info.name == sheet) else { continue };
        if !is_list {
            book.name_place(attribute(&tag, "name"), index, range);
        } else if attribute(&tag, "display-filter-buttons") == "true" {
            let mut active = Vec::new();
            while let Some(event) = reader.next_event() {
                let Event::Start(tag) = event else { continue };
                if let Some(col) = tag.attr_any("field-number").and_then(|text| text.parse().ok()) {
                    active.push(col);
                }
            }
            tables[index].filters.push(Filter { range, active, hidden: Vec::new() });
        }
    }
}

impl Source for Ods {
    fn sheet(&mut self, index: usize, book: &mut Book) -> Opened {
        let Some(table) = self.tables.get(index) else { return (Sheet::default(), None) };
        let mut sheet = Sheet { view: table.view.clone(), ..Sheet::default() };
        let rows = Rows::new(self.text.clone(), table.place.clone(), self.shared.clone(), table.filters.clone(), &mut sheet, book);
        (sheet, Some(Box::new(rows)))
    }

    fn draw(&self, drawing: &Drawing, size: (f32, f32), book: &Book, fonts: &mut Fonts) -> List {
        self.parts.as_ref().map_or_else(List::new, |parts| self.art.draw(parts, drawing, size, book.date1904, fonts))
    }

    fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.art.picture(self.parts.as_ref()?, number)
    }
}
