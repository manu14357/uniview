//! Files of Word 6 and 95, of which only the text is read.

use super::file::Streams;
use super::text::Text;
use crate::document::{Document, Source};
use crate::inlines::Inlines;
use crate::model::{Block, Break, Content, Links, Paragraph};
use std::rc::Rc;

pub fn open(streams: &Streams) -> Document {
    let text = Text::read_old(streams);
    let props = Rc::default();
    let (mut inlines, mut links) = (Inlines::default(), Links::default());
    let mut blocks = Vec::new();
    let mut chars = text.trim_end_matches('\r').chars().chain(['\r']).peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                let content = inlines.take();
                blocks.push(Block::Paragraph(Rc::new(Paragraph { content, ..Paragraph::default() })));
            }
            // Cells stand next to each other, rows below each other.
            '\u{7}' if chars.peek() == Some(&'\u{7}') => {
                chars.next();
                let content = inlines.take();
                blocks.push(Block::Paragraph(Rc::new(Paragraph { content, ..Paragraph::default() })));
            }
            '\t' | '\u{7}' => inlines.push(Content::Tab, &props),
            '\u{b}' => inlines.push(Content::Break(Break::Line), &props),
            '\u{c}' => inlines.push(Content::Break(Break::Page), &props),
            '\u{13}' => inlines.begin_field(&props),
            '\u{14}' => inlines.separate_field(&mut links),
            '\u{15}' => inlines.end_field(),
            '\u{1e}' => inlines.text("\u{2011}", &props),
            '\u{1f}' => inlines.text("\u{ad}", &props),
            c if c >= ' ' => inlines.text(c.encode_utf8(&mut [0; 4]), &props),
            _ => {}
        }
    }
    let mut document = Document::new(Box::new(OldSource(blocks)));
    document.links = links;
    let section = document.sections.remove(0).with_columns();
    document.sections.push(section);
    document
}

struct OldSource(Vec<Block>);

impl Source for OldSource {
    fn more(&mut self, body: &mut Vec<Block>, _links: &mut Links) -> bool {
        body.append(&mut self.0);
        false
    }
}
