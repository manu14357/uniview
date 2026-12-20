//! Reads `.rtf` files. They are text with control words, and say everything
//! again for each paragraph, so that styles only matter for their names.

mod border;
mod heads;
mod look;
mod reader;
mod row;
mod shapes;
#[cfg(test)]
mod tests;
mod token;

use crate::document::{Document, Source};
use crate::model::{Block, Links, NoteKind};
use crate::old::OldPictures;
use std::collections::HashMap;
use std::rc::Rc;

pub struct Rtf {
    pub document: Document,
    pub title: String,
    pub author: String,
}

/// Whether the file is rich text, whatever its name is.
pub fn is_rtf(bytes: &[u8]) -> bool {
    without_mark(bytes).trim_ascii_start().starts_with(b"{\\rtf")
}

pub fn open(bytes: &[u8]) -> Rtf {
    reader::Reader::new(without_mark(bytes)).read()
}

/// Some programs put the byte order mark of UTF-8 in front.
fn without_mark(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

/// The whole file is read at once; this hands out its parts.
struct Parts {
    body: Vec<Block>,
    stories: HashMap<Rc<str>, Vec<Block>>,
    notes: HashMap<(NoteKind, i32), Vec<Block>>,
    pictures: OldPictures,
}

impl Source for Parts {
    fn more(&mut self, body: &mut Vec<Block>, _links: &mut Links) -> bool {
        body.append(&mut self.body);
        false
    }

    fn story(&mut self, name: &str, _links: &mut Links) -> Vec<Block> {
        self.stories.remove(name).unwrap_or_default()
    }

    fn note(&mut self, kind: NoteKind, id: i32, _links: &mut Links) -> Vec<Block> {
        self.notes.remove(&(kind, id)).unwrap_or_default()
    }

    fn old_pictures(&self) -> Option<&OldPictures> {
        Some(&self.pictures)
    }
}
