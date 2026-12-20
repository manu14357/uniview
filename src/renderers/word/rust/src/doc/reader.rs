//! Turns stretches of the text into paragraphs and tables.

use super::file::{Lengths, Plc, Streams, Table};
use super::form::{self, Form};
use super::props::{para, run, switch, with_large, ParaLook, RunLook};
use super::shapes::{self, Shapes};
use super::table::row;
use super::text::{PropertyPages, Text};
use crate::document::{join_deleted, Source};
use crate::inlines::Inlines;
use crate::lists::Lists;
use crate::model::*;
use crate::old::OldPictures;
use crate::props::RunProps;
use crate::rows::Builder;
use crate::styles::Styles;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_drawing::data::Data;
use uniview_drawing::escher::Shape;

/// Paragraphs read at once.
const CHUNK: usize = 200;
/// Text boxes inside text boxes.
const DEEPEST: u32 = 6;

/// Which of the texts of the file something is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Body,
    Headers,
    Notes,
    Boxes,
}

/// A text that is being read.
struct Flow {
    part: Part,
    at: usize,
    end: usize,
    inlines: Inlines,
    tables: Builder,
    depth: u32,
}

/// Something at a place of the text that has no letter of its own.
#[derive(Clone)]
enum Mark {
    Note(NoteKind, i32, bool),
    Bookmark(Rc<str>),
}

/// Changes to text: where they are in the stream, and those of the piece.
type LookKey = ((usize, usize), usize);
/// With the properties on their own, which much text shares.
type SharedLook = Rc<(RunLook, Rc<RunProps>)>;

pub struct Reader {
    pub streams: Streams,
    pub text: Text,
    pub lengths: Lengths,
    fonts: Vec<Rc<str>>,
    styles: Styles,
    /// Where the sections end, but for the last one.
    section_ends: Vec<usize>,
    paragraphs: PropertyPages,
    runs: PropertyPages,
    /// In the order of the text.
    marks: Vec<(usize, Mark)>,
    shapes: Shapes,
    pictures: OldPictures,
    looks: RefCell<HashMap<LookKey, SharedLook>>,
}

pub struct DocSource {
    reader: Reader,
    body: Flow,
}

impl Reader {
    pub fn new(streams: Streams, fonts: Vec<Rc<str>>, styles: Styles, section_ends: Vec<usize>) -> Reader {
        let (shapes, pictures) = Shapes::read(&streams);
        let mut marks: Vec<(usize, Mark)> =
            super::parts::bookmarks(&streams).into_iter().map(|(at, name)| (at, Mark::Bookmark(name))).collect();
        for (kind, table) in [(NoteKind::Footnote, Table::FootnoteRefs), (NoteKind::Endnote, Table::EndnoteRefs)] {
            let refs = Plc::new(streams.table(table), 2);
            marks.extend((0..refs.len()).map(|i| (refs.at(i), Mark::Note(kind, i as i32, refs.item(i).u16(0) == 0))));
        }
        marks.sort_by_key(|(at, _)| *at);
        Reader {
            text: Text::read(&streams),
            lengths: streams.lengths(),
            fonts,
            styles,
            section_ends,
            paragraphs: PropertyPages::read(&streams, Table::ParagraphPages),
            runs: PropertyPages::read(&streams, Table::RunPages),
            marks,
            shapes,
            pictures,
            looks: RefCell::default(),
            streams,
        }
    }

    /// Reads one paragraph and puts it where it belongs.
    fn paragraph(&self, flow: &mut Flow, links: &mut Links) {
        let from = flow.at;
        let end = self.paragraph_end(flow);
        let mark = end - 1;
        flow.at = end;
        let data = Data(&self.streams.data);
        let main = Data(&self.streams.main);

        let mut look = ParaLook::default();
        let mut lists: Vec<&[u8]> = Vec::new();
        let mut style = 0;
        if let Some(piece) = self.text.piece(mark).map(|i| &self.text.pieces[i]) {
            if let Some(found) = self.paragraphs.find(main.0, piece.offset_of(mark)) {
                let props = main.part(found.props.0, found.props.1);
                style = Data(props).u16(0);
                lists = with_large(props.get(2..).unwrap_or_default(), data);
            }
            lists.push(&piece.changes);
        }
        lists.iter().for_each(|list| para(&mut look, list));
        look.finish();

        let depth = look.table_depth();
        flow.tables.set_depth(depth);
        if look.is_row_end() {
            flow.inlines.take();
            flow.tables.end_row(row(&lists));
            return;
        }
        let style = super::props::style_name(look.style.unwrap_or(style));
        let last = self.text.units[mark];
        let is_mark = matches!(last, 7 | 12 | 13);
        self.content(flow, from, if is_mark { mark } else { end }, &style, links);
        let of_mark = self.run_look(mark, &style).0;
        let ends_section = last == 12 && flow.part == Part::Body && self.section_ends.binary_search(&end).is_ok();
        if last == 12 && !ends_section && flow.part == Part::Body && end < flow.end {
            flow.inlines.push(Content::Break(Break::Page), &of_mark.1);
        }
        let paragraph = Paragraph {
            style: Some(style),
            props: look.props,
            tabs: look.tabs,
            content: flow.inlines.take(),
            mark: (*of_mark.1).clone(),
            ends_section,
            joins_next: of_mark.0.deleted && last == 13,
            label: None,
        };
        flow.tables.push(Block::Paragraph(Rc::new(paragraph)));
        if look.ends_inner_cell || (depth == 1 && last == 7) {
            flow.tables.end_cell();
        }
    }

    /// The position after the mark at the end of the paragraph.
    fn paragraph_end(&self, flow: &Flow) -> usize {
        for at in flow.at..flow.end {
            let ends = match self.text.units[at] {
                7 | 13 => true,
                // A page break does not end the paragraph, unless its properties do.
                12 => self.section_ends.binary_search(&(at + 1)).is_ok() || self.ends_stretch(at),
                _ => false,
            };
            if ends {
                return at + 1;
            }
        }
        flow.end
    }

    fn ends_stretch(&self, at: usize) -> bool {
        let Some(piece) = self.text.piece(at).map(|i| &self.text.pieces[i]) else { return false };
        let found = self.paragraphs.find(&self.streams.main, piece.offset_of(at));
        found.is_some_and(|found| piece.position_of(found.to, at + 1) == at + 1)
    }

    /// How a character looks, and where the next one is that may look different.
    fn run_look(&self, at: usize, style: &Rc<str>) -> (SharedLook, usize) {
        let Some(number) = self.text.piece(at) else { return (Rc::default(), at + 1) };
        let piece = &self.text.pieces[number];
        let found = self.runs.find(&self.streams.main, piece.offset_of(at));
        let (place, to) = found.map_or(((0, 0), piece.to), |found| (found.props, piece.position_of(found.to, at + 1)));
        let key = (place, if piece.changes.is_empty() { usize::MAX } else { number });
        if let Some(known) = self.looks.borrow().get(&key) {
            return (known.clone(), to);
        }
        let mut look = RunLook::default();
        run(&mut look, Data(&self.streams.main).part(place.0, place.1), &self.fonts);
        run(&mut look, &piece.changes, &self.fonts);
        let opposite = std::mem::take(&mut look.opposite);
        if !opposite.is_empty() {
            let lists = Lists::default();
            let mut of_style = self.styles.resolve(style, &lists).props.run.clone();
            if let Some(own) = &look.props.style {
                of_style.over_style(&self.styles.resolve(own, &lists).props.run);
            }
            for code in &opposite {
                let on = switch(&mut of_style, *code).and_then(|on| *on) == Some(true);
                if let Some(switch) = switch(&mut look.props, *code) {
                    *switch = Some(!on);
                }
            }
        }
        let props = Rc::new(look.props.clone());
        let look = Rc::new((look, props));
        // What is the opposite of the style changes with the style.
        if opposite.is_empty() {
            self.looks.borrow_mut().insert(key, look.clone());
        }
        (look, to)
    }

    fn content(&self, flow: &mut Flow, from: usize, to: usize, style: &Rc<str>, links: &mut Links) {
        let mut marks = &self.marks[..0];
        if flow.part == Part::Body {
            marks = &self.marks[self.marks.partition_point(|(at, _)| *at < from)..];
        }
        let mut at = from;
        let mut letters: Vec<u16> = Vec::new();
        while at < to {
            let (shared, next) = self.run_look(at, style);
            let (look, props) = &*shared;
            let next = next.min(to);
            if look.deleted {
                at = next;
                continue;
            }
            for position in at..next {
                let unit = self.text.units[position];
                let is_marked = marks.first().is_some_and(|(at, _)| *at <= position);
                // Many files do not mark a symbol as something special.
                let is_symbol = unit == 0x28 && look.symbol.is_some();
                if unit >= 0x20 && !look.special && !is_symbol && !is_marked {
                    letters.push(unit);
                    continue;
                }
                flow.inlines.text(&String::from_utf16_lossy(&letters), props);
                letters.clear();
                while let Some((_, mark)) = marks.first().filter(|(at, _)| *at <= position) {
                    marks = &marks[1..];
                    let content = match mark {
                        Mark::Note(kind, id, custom) => Content::Note { kind: *kind, id: *id, custom: *custom },
                        Mark::Bookmark(name) => Content::Bookmark(name.clone()),
                    };
                    flow.inlines.push(content, props);
                }
                letters.extend(self.special(flow, unit, position, &shared, links));
            }
            flow.inlines.text(&String::from_utf16_lossy(&letters), props);
            letters.clear();
            at = next;
        }
        // A bookmark may also be in front of the mark of the paragraph.
        for (_, mark) in marks.iter().take_while(|(at, _)| *at <= to) {
            if let Mark::Bookmark(name) = mark {
                flow.inlines.push(Content::Bookmark(name.clone()), &Rc::default());
            }
        }
    }

    /// What stands for something else. Gives back what is a letter after all.
    fn special(&self, flow: &mut Flow, unit: u16, at: usize, shared: &SharedLook, links: &mut Links) -> Option<u16> {
        let (look, props) = &**shared;
        let content = match unit {
            0x09 => Content::Tab,
            0x0B => Content::Break(Break::Line),
            0x0C => Content::Break(Break::Page),
            0x0E => Content::Break(Break::Column),
            0x13 => {
                flow.inlines.begin_field(props);
                if let Some(name) = self.field_name(at) {
                    flow.inlines.fields.name(name);
                }
                return None;
            }
            0x14 => {
                flow.inlines.separate_field(links);
                return None;
            }
            0x15 => {
                flow.inlines.end_field();
                return None;
            }
            0x1E => return Some(0x2011),
            0x1F => return Some(0x00AD),
            0x01 if look.special => {
                let place = look.picture?;
                if look.is_form {
                    match form::read(Data(Data(&self.streams.data).part(place, usize::MAX))) {
                        Some(Form::Checkbox(checked)) => flow.inlines.fields.checked(checked),
                        Some(Form::Choice(text)) => flow.inlines.fields.chosen(text),
                        None => {}
                    }
                    return None;
                }
                Content::Drawing(Rc::new(shapes::inline(&self.streams, place)?))
            }
            0x02 if look.special && flow.part == Part::Notes => Content::NoteNumber,
            0x08 if look.special => Content::Anchor(Rc::new(self.anchor(flow, at, links)?)),
            0x28 if look.symbol.is_some() => {
                let (font, code) = look.symbol?;
                let code = char::from_u32(u32::from(code))?;
                match self.fonts.get(usize::from(font)) {
                    Some(font) => Content::Symbol(font.clone(), code),
                    None => Content::Text(code.to_string().into()),
                }
            }
            0x20.. => return Some(unit),
            _ => return None,
        };
        flow.inlines.push(content, props);
        None
    }

    /// What the field at this place is, whose instruction may be written in the
    /// language of the Word that made it.
    fn field_name(&self, at: usize) -> Option<&'static str> {
        let l = &self.lengths;
        let parts = [
            (Table::HeaderBoxFields, l.header_text_boxes_start()),
            (Table::BoxFields, l.text_boxes_start()),
            (Table::EndnoteFields, l.endnotes_start()),
            (Table::HeaderFields, l.headers_start()),
            (Table::FootnoteFields, l.body),
            (Table::Fields, 0),
        ];
        let (table, start) = parts.into_iter().find(|(_, start)| *start <= at)?;
        let places = Plc::new(self.streams.table(table), 2);
        let field = places.item(places.search(at - start)?);
        if field.u8(0) & 0x1F != 0x13 {
            return None;
        }
        Some(match field.u8(1) {
            3 => "REF",
            26 => "NUMPAGES",
            33 => "PAGE",
            37 => "PAGEREF",
            49 => "EQ",
            50 => "GOTOBUTTON",
            51 => "MACROBUTTON",
            57 => "SYMBOL",
            66 => "SECTIONPAGES",
            71 => "FORMCHECKBOX",
            88 => "HYPERLINK",
            _ => return None,
        })
    }

    fn anchor(&self, flow: &Flow, at: usize, links: &mut Links) -> Option<Anchor> {
        let (table, start) = match flow.part {
            Part::Body => (Table::Shapes, 0),
            Part::Headers => (Table::HeaderShapes, self.lengths.headers_start()),
            _ => return None,
        };
        let places = shapes::places(&self.streams, table);
        let place = places.item(places.search(at.checked_sub(start)?)?);
        let in_header = flow.part == Part::Headers;
        self.shapes.anchor(place, &mut |shape| self.text_box(shape, in_header, flow.depth + 1, links))
    }

    fn text_box(&self, shape: &Shape, in_header: bool, depth: u32, links: &mut Links) -> Option<TextBox> {
        let id = shape.props.get(0x80).filter(|id| *id != 0 && depth < DEEPEST)?;
        let (table, start) = if in_header {
            (Table::HeaderTextBoxes, self.lengths.header_text_boxes_start())
        } else {
            (Table::TextBoxes, self.lengths.text_boxes_start())
        };
        let texts = Plc::new(self.streams.table(table), 22);
        // The upper half counts the texts; in the lower one, boxes that go on
        // with the text of another one are counted.
        let number = (id as usize >> 16).checked_sub(1).filter(|i| *i < texts.len() && id & 0xFFFF == 0);
        let i = number.or_else(|| (0..texts.len()).find(|i| texts.item(*i).u32(14) == shape.id))?;
        let (from, to) = texts.range(i)?;
        let blocks = self.story(Part::Boxes, start + from, start + to, depth, links);
        Some(TextBox { blocks: Rc::new(blocks), ..crate::old::text_box(&shape.props) })
    }

    /// A text that is read at once. An empty paragraph closes each of them.
    fn story(&self, part: Part, from: usize, to: usize, depth: u32, links: &mut Links) -> Vec<Block> {
        let mut flow = Flow::new(part, from, to.min(self.text.units.len()), depth);
        while flow.at < flow.end {
            self.paragraph(&mut flow, links);
        }
        let mut blocks = flow.tables.finish();
        let is_empty = matches!(blocks.last(), Some(Block::Paragraph(last)) if last.content.is_empty());
        if is_empty && blocks.len() > 1 && part != Part::Notes {
            blocks.pop();
        }
        join_deleted(&mut blocks);
        blocks
    }
}

impl Flow {
    fn new(part: Part, at: usize, end: usize, depth: u32) -> Flow {
        Flow { part, at, end, inlines: Inlines::default(), tables: Builder::default(), depth }
    }
}

impl DocSource {
    pub fn new(reader: Reader) -> DocSource {
        let end = reader.lengths.body.min(reader.text.units.len());
        DocSource { body: Flow::new(Part::Body, 0, end, 0), reader }
    }
}

impl Source for DocSource {
    fn more(&mut self, body: &mut Vec<Block>, links: &mut Links) -> bool {
        let flow = &mut self.body;
        let mut count = 0;
        // A table is put out when all its rows are there.
        while flow.at < flow.end && (count < CHUNK || flow.tables.is_open() || goes_on(&flow.tables.out)) {
            self.reader.paragraph(flow, links);
            count += 1;
        }
        let is_done = flow.at >= flow.end;
        if is_done {
            flow.tables.set_depth(0);
        }
        let mut blocks = std::mem::take(&mut flow.tables.out);
        join_deleted(&mut blocks);
        body.append(&mut blocks);
        !is_done
    }

    fn story(&mut self, name: &str, links: &mut Links) -> Vec<Block> {
        let stories = Plc::new(self.reader.streams.table(Table::Headers), 0);
        let Some((from, to)) = name.parse().ok().and_then(|i| stories.range(i)) else { return Vec::new() };
        let start = self.reader.lengths.headers_start();
        self.reader.story(Part::Headers, start + from, start + to, 0, links)
    }

    fn note(&mut self, kind: NoteKind, id: i32, links: &mut Links) -> Vec<Block> {
        let (table, start) = match kind {
            NoteKind::Footnote => (Table::FootnoteTexts, self.reader.lengths.body),
            NoteKind::Endnote => (Table::EndnoteTexts, self.reader.lengths.endnotes_start()),
        };
        let texts = Plc::new(self.reader.streams.table(table), 0);
        let Some((from, to)) = texts.range(id as usize) else { return Vec::new() };
        self.reader.story(Part::Notes, start + from, start + to, 0, links)
    }

    fn old_pictures(&self) -> Option<&OldPictures> {
        Some(&self.reader.pictures)
    }
}

/// Whether the last paragraph goes on in the next one.
fn goes_on(blocks: &[Block]) -> bool {
    matches!(blocks.last(), Some(Block::Paragraph(last)) if last.joins_next)
}
