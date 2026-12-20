//! Notes on cells, and the threads of comments that newer Excel has.

use std::collections::HashMap;

use uniview_opc::xml::Reader;
use uniview_opc::Relationships;

use crate::grid::Range;
use crate::parts::Parts;
use crate::sheet::{Comment, Sheet};
use crate::strings::excel_escapes;

/// The text of a string item that was just opened, without its formats.
fn plain_text(reader: &mut Reader) -> String {
    let mut text = String::new();
    let depth = reader.depth();
    while let Some(tag) = reader.child(depth) {
        match tag.name {
            "t" => text.push_str(&reader.text()),
            "r" => {
                while let Some(tag) = reader.child(depth + 1) {
                    if tag.name == "t" {
                        text.push_str(&reader.text());
                    }
                }
            }
            _ => {}
        }
    }
    excel_escapes(text.into()).into_owned()
}

/// Read a part with notes.
pub fn read(text: &str, sheet: &mut Sheet) {
    let mut reader = Reader::new(text);
    let mut authors = Vec::new();
    reader.root();
    while let Some(list) = reader.child(1) {
        match list.name {
            "authors" => {
                while reader.child(2).is_some() {
                    authors.push(reader.text().into_owned());
                }
            }
            "commentList" => {
                while let Some(tag) = reader.child(2) {
                    let range = tag.attr("ref").and_then(|text| Range::parse(&text));
                    let author = tag.int("authorId").and_then(|n| authors.get(usize::try_from(n).ok()?));
                    let mut text = String::new();
                    while let Some(tag) = reader.child(3) {
                        if tag.name == "text" {
                            text = plain_text(&mut reader);
                        }
                    }
                    if let Some(range) = range {
                        add(sheet, Comment { row: range.r0, col: range.c0, author: author.cloned().unwrap_or_default(), text });
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn add(sheet: &mut Sheet, mut comment: Comment) {
    // Excel begins a note with the name of its author; that is shown anyway.
    let name = format!("{}:", comment.author);
    if let Some(text) = comment.text.strip_prefix(&name).filter(|_| name.len() > 1) {
        comment.text = text.trim_start().to_string();
    }
    sheet.comments.push(comment);
}

/// Who wrote the comments, by the id that threads use.
#[derive(Debug, Default)]
pub struct People {
    names: HashMap<String, String>,
}

impl People {
    pub fn read(parts: &Parts, workbook: &Relationships) -> People {
        let mut people = People::default();
        for part in workbook.iter().filter(|rel| rel.kind == "person").filter_map(|rel| rel.part()) {
            let Some(text) = parts.xml(part) else { continue };
            let mut reader = Reader::new(&text);
            reader.root();
            while let Some(tag) = reader.child(1) {
                if let (Some(id), Some(name)) = (tag.attr("id"), tag.attr("displayName")) {
                    people.names.insert(id.into_owned(), name.into_owned());
                }
            }
        }
        people
    }

    /// Put threads in the place of the notes that stand for them in old Excel.
    pub fn threads(&self, text: &str, sheet: &mut Sheet) {
        let mut reader = Reader::new(text);
        let mut threads: Vec<Comment> = Vec::new();
        let mut places: HashMap<(u32, u32), usize> = HashMap::new();
        reader.root();
        while let Some(tag) = reader.child(1) {
            let Some(range) = tag.attr("ref").and_then(|text| Range::parse(&text)) else { continue };
            let author = tag.attr("personId").and_then(|id| self.names.get(&*id).cloned()).unwrap_or_default();
            let mut text = String::new();
            while let Some(tag) = reader.child(2) {
                if tag.name == "text" {
                    text = reader.text().into_owned();
                }
            }
            match places.get(&(range.r0, range.c0)) {
                Some(&at) => threads[at].text.push_str(&format!("\n\n{author}:\n{text}")),
                None => {
                    places.insert((range.r0, range.c0), threads.len());
                    threads.push(Comment { row: range.r0, col: range.c0, author, text });
                }
            }
        }
        sheet.comments.retain(|old| !places.contains_key(&(old.row, old.col)));
        sheet.comments.extend(threads);
    }
}
