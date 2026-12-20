//! An open document: what its pages are made from, read when it is needed.

use crate::lists::{Counters, Lists};
use crate::model::*;
use crate::old::OldPictures;
use crate::props::ListRef;
use crate::styles::{Styles, ThemeFonts};
use std::collections::HashMap;
use std::rc::Rc;
use uniview_opc::{Relationships, Tree};

/// Where the rest of a document comes from: the package of a docx file, or
/// memory for formats that are read at once.
pub trait Source {
    /// Reads the next blocks of the body and adds them. `false`: there are no more.
    fn more(&mut self, _body: &mut Vec<Block>, _links: &mut Links) -> bool {
        false
    }

    /// The content of a header or footer.
    fn story(&mut self, _name: &str, _links: &mut Links) -> Vec<Block> {
        Vec::new()
    }

    fn note(&mut self, _kind: NoteKind, _id: i32, _links: &mut Links) -> Vec<Block> {
        Vec::new()
    }

    /// The bytes of a picture.
    fn picture(&self, _name: &str) -> Option<Vec<u8>> {
        None
    }

    /// The text boxes inside DrawingML, in the order in which they are written.
    fn text_boxes(&mut self, _xml: &str, _part: &str, _links: &mut Links) -> Vec<Vec<Block>> {
        Vec::new()
    }

    /// The theme, for the colours and styles of drawings, and its relationships.
    fn theme(&self) -> Option<(Tree, Relationships)> {
        None
    }

    /// The pictures that drawings of old files use.
    fn old_pictures(&self) -> Option<&OldPictures> {
        None
    }

    /// The package, for drawings that are read from it when they are drawn.
    fn package(&self) -> Option<&uniview_opc::Package> {
        None
    }
}

pub type Blocks = Rc<Vec<Block>>;

pub struct Document {
    pub styles: Styles,
    pub lists: Lists,
    pub settings: Settings,
    pub fonts: ThemeFonts,
    /// At least one.
    pub sections: Vec<Section>,
    pub links: Links,
    /// Number of pages that the program which saved the file counted.
    pub saved_pages: Option<u32>,
    body: Vec<Block>,
    complete: bool,
    counters: Counters,
    source: Box<dyn Source>,
    stories: HashMap<Rc<str>, Blocks>,
    notes: HashMap<(NoteKind, i32), Blocks>,
}

impl Document {
    pub fn new(source: Box<dyn Source>) -> Document {
        Document {
            styles: Styles::default(),
            lists: Lists::default(),
            settings: Settings::default(),
            fonts: ThemeFonts::default(),
            sections: vec![Section::default()],
            links: Links::default(),
            saved_pages: None,
            body: Vec::new(),
            complete: false,
            counters: Counters::default(),
            source,
            stories: HashMap::new(),
            notes: HashMap::new(),
        }
    }

    /// Block `index` of the body, read now if it was not before.
    pub fn block(&mut self, index: usize) -> Option<Block> {
        while index >= self.body.len() && !self.complete {
            let known = self.body.len();
            self.complete = !self.source.more(&mut self.body, &mut self.links);
            number(&mut self.body[known..], &self.styles, &self.lists, &mut self.counters);
        }
        self.body.get(index).cloned()
    }

    /// How much of the body was read.
    #[cfg(test)]
    pub fn blocks_read(&self) -> usize {
        self.body.len()
    }

    pub fn story(&mut self, name: &Rc<str>) -> Blocks {
        if let Some(found) = self.stories.get(name) {
            return found.clone();
        }
        let blocks = self.source.story(name, &mut self.links);
        let blocks = self.numbered(blocks);
        self.stories.insert(name.clone(), blocks.clone());
        blocks
    }

    pub fn note(&mut self, kind: NoteKind, id: i32) -> Blocks {
        if let Some(found) = self.notes.get(&(kind, id)) {
            return found.clone();
        }
        let blocks = self.source.note(kind, id, &mut self.links);
        let blocks = self.numbered(blocks);
        self.notes.insert((kind, id), blocks.clone());
        blocks
    }

    pub fn text_boxes(&mut self, xml: &str, part: &str) -> Vec<Blocks> {
        let boxes = self.source.text_boxes(xml, part, &mut self.links);
        boxes.into_iter().map(|blocks| self.numbered(blocks)).collect()
    }

    pub fn theme(&self) -> Option<(Tree, Relationships)> {
        self.source.theme()
    }

    pub fn picture(&self, name: &str) -> Option<Vec<u8>> {
        self.source.picture(name)
    }

    pub fn old_pictures(&self) -> Option<&OldPictures> {
        self.source.old_pictures()
    }

    pub fn package(&self) -> Option<&uniview_opc::Package> {
        self.source.package()
    }

    /// Lists in headers, notes and text boxes count on their own.
    fn numbered(&self, mut blocks: Vec<Block>) -> Blocks {
        number(&mut blocks, &self.styles, &self.lists, &mut Counters::default());
        Rc::new(blocks)
    }
}

/// A paragraph whose mark was deleted goes on in the next one.
pub fn join_deleted(blocks: &mut Vec<Block>) {
    let mut i = 0;
    while i + 1 < blocks.len() {
        let joins = matches!(&blocks[i], Block::Paragraph(p) if p.joins_next)
            && matches!(&blocks[i + 1], Block::Paragraph(_));
        if joins {
            if let Block::Paragraph(first) = blocks.remove(i) {
                if let Block::Paragraph(next) = &mut blocks[i] {
                    join(first, next);
                }
            }
        } else {
            i += 1;
        }
    }
}

/// The joined paragraph looks like the second one.
fn join(first: Rc<Paragraph>, next: &mut Rc<Paragraph>) {
    if let (Ok(mut first), Some(next)) = (Rc::try_unwrap(first), Rc::get_mut(next)) {
        first.content.append(&mut next.content);
        next.content = first.content;
        next.ends_section |= first.ends_section;
    }
}

/// The list that a paragraph is an item of.
pub fn list_of(paragraph: &Paragraph, styles: &Styles, lists: &Lists) -> Option<(u32, u8)> {
    let style = paragraph.style.as_ref().or(styles.paragraph.as_ref());
    let inherited = style.and_then(|id| styles.resolve(id, lists).props.para.list).unwrap_or_default();
    let own = paragraph.props.list.unwrap_or(ListRef::default());
    let number = own.number.or(inherited.number).filter(|n| *n > 0)?;
    Some((number, own.level.or(inherited.level).unwrap_or(0)))
}

/// Give the items of lists their numbers.
fn number(blocks: &mut [Block], styles: &Styles, lists: &Lists, counters: &mut Counters) {
    if lists.lists.is_empty() {
        return;
    }
    for block in blocks {
        match block {
            Block::Paragraph(p) => {
                let Some(p) = Rc::get_mut(p) else { continue };
                if let Some((number, level)) = list_of(p, styles, lists) {
                    p.label = counters.next(lists, number, level).map(Rc::new);
                }
                for inline in &mut p.content {
                    let drawing = match &mut inline.content {
                        Content::Drawing(drawing) => Rc::get_mut(drawing),
                        Content::Anchor(anchor) => Rc::get_mut(anchor).map(|anchor| &mut anchor.drawing),
                        _ => None,
                    };
                    if let Some(drawing) = drawing {
                        number_drawing(drawing, styles, lists);
                    }
                }
            }
            Block::Table(table) => {
                let Some(table) = Rc::get_mut(table) else { continue };
                for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
                    if let Some(blocks) = Rc::get_mut(&mut cell.blocks) {
                        number(blocks, styles, lists, counters);
                    }
                }
            }
        }
    }
}

fn number_drawing(drawing: &mut Drawing, styles: &Styles, lists: &Lists) {
    match &mut drawing.graphic {
        Graphic::Shape(Shape { text: Some(text), .. }) => {
            if let Some(blocks) = Rc::get_mut(&mut text.blocks) {
                number(blocks, styles, lists, &mut Counters::default());
            }
        }
        Graphic::Old(old) => {
            for blocks in old.texts.iter_mut().filter_map(|(_, text)| Rc::get_mut(&mut text.blocks)) {
                number(blocks, styles, lists, &mut Counters::default());
            }
        }
        Graphic::Group(members) => {
            members.iter_mut().for_each(|(_, member)| number_drawing(member, styles, lists));
        }
        _ => {}
    }
}
