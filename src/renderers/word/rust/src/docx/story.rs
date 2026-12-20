//! The texts of a package: the body, read piece by piece, and the headers,
//! footers, notes and text boxes, each read when a page needs it.

use super::body::{ContentReader, Part};
use crate::fields::Fields;
use super::parts::background;
use crate::document::{join_deleted, Source};
use crate::model::{Block, Links, NoteKind};
use crate::props::Rgb;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_opc::xml::{Ns, Reader};
use uniview_opc::{Package, Relationships};

/// How much of the body is read at a time. A normal first page has less.
const CHUNK: usize = 64 << 10;

/// The text of the main part, and how far it was read.
pub struct Body {
    text: String,
    /// Start tags of the root and of `w:body`, which every piece is read behind.
    pub root: Rc<str>,
    pub depth: usize,
    at: usize,
    pub background: Option<Rgb>,
    /// Fields that go on from one piece to the next.
    fields: Fields,
    /// A paragraph that goes on in the next piece.
    pending: Vec<Block>,
}

impl Body {
    pub fn new(text: String) -> Body {
        let mut body = Body {
            root: "".into(),
            depth: 1,
            at: text.len(),
            background: None,
            fields: Fields::default(),
            pending: Vec::new(),
            text: String::new(),
        };
        let mut xml = Reader::new(&text);
        if xml.root().is_some() {
            let root = start_tag(&text, xml.position());
            body.root = root.into();
            while let Some(tag) = xml.child(1) {
                match tag.name {
                    "background" => body.background = background(&tag),
                    "body" if tag.ns == Ns::Word => {
                        let tag = start_tag(&text, xml.position());
                        if !tag.ends_with("/>") {
                            (body.at, body.depth) = (xml.position(), 2);
                            body.root = format!("{root}{tag}").into();
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
        body.text = text;
        body
    }

    /// A reader that stands in the body, of text that starts with `root`.
    pub fn reader<'s>(&self, source: &'s str) -> Reader<'s> {
        let mut xml = Reader::new(source);
        xml.root();
        if self.depth > 1 {
            xml.child(1);
        }
        xml
    }

    /// Every `w:sectPr` of the text but the ones that tell how a section was
    /// before a tracked change.
    pub fn sections(&self) -> Vec<&str> {
        let mut found = Vec::new();
        let mut from = self.at;
        while let Some(at) = self.text.get(from..).and_then(|rest| rest.find("sectPr")).map(|at| from + at) {
            from = at + 6;
            let after = self.text.as_bytes().get(from);
            let Some(open) = self.text[..at].rfind('<') else { continue };
            let prefix = &self.text[open + 1..at];
            let is_start = matches!(after, Some(b' ' | b'>' | b'/' | b'\n' | b'\r' | b'\t'))
                && prefix.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':');
            let before = self.text[..open].trim_end();
            let is_old = before.rfind('<').is_some_and(|tag| before[tag..].contains("sectPrChange"));
            if !is_start || is_old {
                continue;
            }
            let end_tag = format!("</{prefix}sectPr>");
            let tag_end = self.text[at..].find('>').map_or(self.text.len(), |end| at + end + 1);
            let end = if self.text[..tag_end].ends_with("/>") {
                tag_end
            } else {
                // A tracked change has an old one inside this one.
                let mut end = tag_end;
                let inner = format!("{prefix}sectPrChange>");
                loop {
                    let Some(next) = self.text[end..].find(&end_tag) else { break self.text.len() };
                    end += next + end_tag.len();
                    if !self.text[end..].trim_start().trim_start_matches("</").starts_with(&inner) {
                        break end;
                    }
                }
            };
            found.push(&self.text[open..end]);
            from = end;
        }
        found
    }

    /// Reads on until there is at least one more block.
    fn more(&mut self, part: &Part, blocks: &mut Vec<Block>, links: &mut Links) -> bool {
        let mut size = CHUNK;
        loop {
            if self.at >= self.text.len() {
                blocks.append(&mut self.pending);
                return false;
            }
            let mut end = (self.at + size).min(self.text.len());
            while !self.text.is_char_boundary(end) {
                end += 1;
            }
            let is_rest = end == self.text.len();
            let source = format!("{}{}", self.root, &self.text[self.at..end]);
            let mut xml = self.reader(&source);
            let mut content = ContentReader::new(part, links, &source);
            content.fields = std::mem::take(&mut self.fields);
            let mut read = 0;
            let mut found = std::mem::take(&mut self.pending);
            loop {
                let (fields, known) = (content.fields.clone(), found.len());
                let Some(tag) = xml.child(self.depth) else {
                    if is_rest || !xml.is_cut_off() {
                        read = end - self.at;
                    }
                    break;
                };
                content.block(&mut xml, &tag, &mut found);
                let position = xml.position() - self.root.len();
                // Cut off in the middle: read it again with more text.
                if !is_rest && (position >= end - self.at || xml.is_cut_off()) {
                    content.fields = fields;
                    found.truncate(known);
                    break;
                }
                read = position;
            }
            self.fields = std::mem::take(&mut content.fields);
            self.at += read;
            join_deleted(&mut found);
            if self.at < self.text.len() && matches!(found.last(), Some(Block::Paragraph(p)) if p.joins_next) {
                self.pending.extend(found.pop());
            }
            let any = !found.is_empty();
            blocks.append(&mut found);
            if any {
                return true;
            }
            size = size.saturating_mul(if read == 0 { 4 } else { 1 });
        }
    }
}

/// The start tag that ends at `end`.
fn start_tag(text: &str, end: usize) -> &str {
    let start = text.get(..end).and_then(|text| text.rfind('<')).unwrap_or(0);
    text.get(start..end).unwrap_or("")
}

pub struct PackageSource {
    package: Package,
    main: Part,
    body: Body,
    /// Footnotes and endnotes, once one of them was asked for.
    notes: [Option<HashMap<i32, Vec<Block>>>; 2],
}

impl PackageSource {
    pub fn new(package: Package, main: String, rels: Relationships, body: Body) -> Self {
        let main = Part { name: main.into(), rels, root: root_of(&body.text).into() };
        PackageSource { package, main, body, notes: [None, None] }
    }

    fn read_notes(&self, kind: NoteKind, links: &mut Links) -> Option<HashMap<i32, Vec<Block>>> {
        let kind = if kind == NoteKind::Footnote { "footnotes" } else { "endnotes" };
        let name = self.main.rels.first(kind)?.part()?;
        let text = self.package.xml(name)?;
        let part = self.part(name, &text);
        let mut xml = Reader::new(&text);
        xml.root()?;
        let mut notes = HashMap::new();
        let mut content = ContentReader::new(&part, links, &text);
        while let Some(tag) = xml.child(1) {
            // The others are the lines between text and notes.
            let is_note = matches!(tag.attr("type").as_deref(), None | Some("normal"));
            if let Some(id) = tag.int("id").filter(|_| is_note) {
                let blocks = content.blocks(&mut xml);
                notes.insert(id as i32, blocks);
            }
        }
        Some(notes)
    }

    fn part(&self, name: &str, text: &str) -> Part {
        Part { name: name.into(), rels: self.package.rels(name), root: root_of(text).into() }
    }
}

fn root_of(text: &str) -> &str {
    let mut xml = Reader::new(text);
    match xml.root() {
        Some(_) => start_tag(text, xml.position()),
        None => "",
    }
}

impl Source for PackageSource {
    fn more(&mut self, blocks: &mut Vec<Block>, links: &mut Links) -> bool {
        self.body.more(&self.main, blocks, links)
    }

    fn story(&mut self, name: &str, links: &mut Links) -> Vec<Block> {
        let Some(text) = self.package.xml(name) else { return Vec::new() };
        let part = self.part(name, &text);
        let mut xml = Reader::new(&text);
        if xml.root().is_none() {
            return Vec::new();
        }
        ContentReader::new(&part, links, &text).blocks(&mut xml)
    }

    fn note(&mut self, kind: NoteKind, id: i32, links: &mut Links) -> Vec<Block> {
        let slot = usize::from(kind == NoteKind::Endnote);
        if self.notes[slot].is_none() {
            self.notes[slot] = Some(self.read_notes(kind, links).unwrap_or_default());
        }
        self.notes[slot].as_mut().and_then(|notes| notes.remove(&id)).unwrap_or_default()
    }

    fn picture(&self, name: &str) -> Option<Vec<u8>> {
        self.package.read(name).ok().map(|bytes| bytes.into_owned())
    }

    fn text_boxes(&mut self, xml: &str, part: &str, links: &mut Links) -> Vec<Vec<Block>> {
        let part = Part { name: part.into(), rels: self.package.rels(part), root: root_of(xml).into() };
        let mut reader = Reader::new(xml);
        reader.root();
        let mut boxes = Vec::new();
        let mut content = ContentReader::new(&part, links, xml);
        while let Some(event) = reader.next_event() {
            if matches!(&event, uniview_opc::xml::Event::Start(tag) if tag.is(Ns::Word, "txbxContent")) {
                boxes.push(content.blocks(&mut reader));
            }
        }
        boxes
    }

    fn theme(&self) -> Option<(uniview_opc::Tree, Relationships)> {
        let name = self.main.rels.first("theme")?.part()?;
        Some((self.package.tree(name)?, self.package.rels(name)))
    }

    fn package(&self) -> Option<&Package> {
        Some(&self.package)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Content, Paragraph};
    use uniview_opc::testing::zip;

    const W: &str = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main' \
        xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";

    fn open(body: &str) -> crate::document::Document {
        let text = format!("<?xml version='1.0'?><w:document {W}><w:body>{body}</w:body></w:document>");
        super::super::open(Package::open(zip(&[("word/document.xml", &text)])).unwrap()).unwrap()
    }

    fn text(p: &Paragraph) -> String {
        p.content.iter().filter_map(|i| if let Content::Text(t) = &i.content { Some(&**t) } else { None }).collect()
    }

    fn all(document: &mut crate::document::Document) -> Vec<String> {
        let mut found = Vec::new();
        while let Some(block) = document.block(found.len()) {
            found.push(match block {
                Block::Paragraph(p) => text(&p),
                Block::Table(t) => format!("{} rows", t.rows.len()),
            });
        }
        found
    }

    #[test]
    fn a_long_body_is_read_in_pieces() {
        let paragraph = |i: usize| format!("<w:p><w:r><w:t>é{i}</w:t></w:r></w:p>");
        let many: String = (0..5000).map(paragraph).collect();
        // One table that is longer than a piece.
        let rows = "<w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr>".repeat(3000);
        let mut document = open(&format!("{many}<w:tbl>{rows}</w:tbl>{many}<w:sectPr/>"));
        assert!(document.block(0).is_some() && document.blocks_read() < 3000);
        let found = all(&mut document);
        assert_eq!(found.len(), 10_001);
        assert_eq!((&*found[4999], &*found[5000], &*found[10_000]), ("é4999", "3000 rows", "é4999"));
    }

    #[test]
    fn fields_and_deleted_marks_go_on_in_the_next_piece() {
        let pad = format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", "x".repeat(30_000));
        let mut document = open(&format!(
            "<w:p><w:r><w:fldChar w:fldCharType='begin'/></w:r><w:r><w:instrText>HYPERLINK \"http://a.b\"</w:instrText></w:r>\
             <w:r><w:fldChar w:fldCharType='separate'/></w:r></w:p>{pad}{pad}{pad}\
             <w:p><w:pPr><w:rPr><w:del/></w:rPr></w:pPr><w:r><w:t>a</w:t></w:r></w:p>\
             <w:p><w:r><w:t>b</w:t></w:r><w:r><w:fldChar w:fldCharType='end'/></w:r><w:r><w:t>c</w:t></w:r></w:p>"
        ));
        let found = all(&mut document);
        assert_eq!(found.last().unwrap(), "abc");
        let Some(Block::Paragraph(last)) = document.block(found.len() - 1) else { panic!() };
        assert_eq!(last.content.iter().map(|i| i.link).collect::<Vec<_>>(), [1, 1, 0]);
    }

    #[test]
    fn finds_sections_before_the_text_is_read() {
        let document = open(
            "<w:p><w:pPr><w:sectPr w:rsidR='1'><w:pgSz w:w='1000' w:h='2000'/><w:sectPrChange><w:sectPr><w:pgSz w:w='4000'/></w:sectPr>\
             </w:sectPrChange></w:sectPr></w:pPr></w:p><w:sectPr><w:pgSz w:w='3000' w:h='2000'/></w:sectPr>",
        );
        assert_eq!(document.sections.iter().map(|s| s.width).collect::<Vec<_>>(), [50.0, 150.0]);
        assert_eq!(open("<w:p/>").sections.len(), 1);
        assert_eq!(open("<w:sectPr/>").sections.len(), 1);
    }

    #[test]
    fn broken_bodies() {
        for body in ["", "<w:p>", "<w:p><w:r><w:t>a", "</w:p>", "<w:tbl><w:tr>", "<w:sectPr>", "a < b"] {
            all(&mut open(body));
        }
        let bad = |text: &str| super::super::open(Package::open(zip(&[("word/document.xml", text)])).unwrap());
        for text in ["", "<", "<w:document>", "<html/>", "<w:document><w:body/></w:document>"] {
            if let Ok(mut document) = bad(text) {
                assert!(all(&mut document).is_empty());
            }
        }
        assert!(super::super::open(Package::open(zip(&[("a.txt", "")])).unwrap()).is_err_and(|e| e.starts_with("[")));
    }
}
