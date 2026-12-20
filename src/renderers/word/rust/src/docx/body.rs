//! Reads paragraphs and tables, of the body as of headers, notes and text boxes.

use super::drawing;
use crate::fields::{FieldKind, Fields};
use super::props::{cell_props, leader, para_props, row_props, run_props, table_prop};
use super::measure::switch;
use super::vml;
use crate::document::join_deleted;
use crate::model::*;
use crate::props::RunProps;
use std::rc::Rc;
use uniview_opc::xml::{Event, Ns, Reader, Start};
use uniview_opc::Relationships;

/// What is the same for everything in one part of the package.
pub struct Part {
    pub name: Rc<str>,
    pub rels: Relationships,
    /// The start tag of the root, for the namespaces in it.
    pub root: Rc<str>,
}

/// Tables and text boxes inside each other deeper than this are left out: no
/// page shows them, and every level needs room on the stack.
const MAX_NESTING: u32 = 16;

/// Reads the content of one part.
pub struct ContentReader<'a> {
    pub part: &'a Part,
    pub links: &'a mut Links,
    /// The text that the XML reader reads.
    pub source: &'a str,
    pub fields: Fields,
    nesting: u32,
    /// Properties of the run before, with their text: most runs repeat them.
    last_props: Option<(&'a str, Rc<RunProps>)>,
    plain: Rc<RunProps>,
}

impl<'a> ContentReader<'a> {
    pub fn new(part: &'a Part, links: &'a mut Links, source: &'a str) -> Self {
        let plain = Rc::new(RunProps::default());
        ContentReader { part, links, source, fields: Fields::default(), nesting: 0, last_props: None, plain }
    }

    /// For text boxes whose source is read on its own: they count as inside this content.
    pub fn inside<'b>(&'b mut self, source: &'b str) -> ContentReader<'b>
    where
        'a: 'b,
    {
        ContentReader { nesting: self.nesting, ..ContentReader::new(self.part, self.links, source) }
    }

    /// All blocks in the element that just started.
    pub fn blocks(&mut self, xml: &mut Reader<'a>) -> Vec<Block> {
        let mut blocks = Vec::new();
        if self.nesting < MAX_NESTING {
            self.nesting += 1;
            let depth = xml.depth();
            while let Some(tag) = xml.child(depth) {
                self.block(xml, &tag, &mut blocks);
            }
            self.nesting -= 1;
        }
        join_deleted(&mut blocks);
        blocks
    }

    /// One child of a body, cell, and so on; wrappers are opened.
    pub fn block(&mut self, xml: &mut Reader<'a>, tag: &Start<'a>, blocks: &mut Vec<Block>) {
        match (tag.ns, tag.name) {
            (Ns::Word, "p") => blocks.push(Block::Paragraph(Rc::new(self.paragraph(xml)))),
            (Ns::Word, "tbl") => {
                if let Some(table) = self.table(xml) {
                    blocks.push(Block::Table(Rc::new(table)));
                }
            }
            (Ns::Word, "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" | "smartTag") => {
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    self.block(xml, &tag, blocks);
                }
            }
            // An equation that stands between paragraphs.
            (Ns::Math, "oMathPara" | "oMath") => {
                let mut paragraph = Paragraph::default();
                self.inline(xml, tag, &mut paragraph.content, 0);
                blocks.push(Block::Paragraph(Rc::new(paragraph)));
            }
            _ => {}
        }
    }

    fn paragraph(&mut self, xml: &mut Reader<'a>) -> Paragraph {
        let mut p = Paragraph::default();
        let depth = xml.depth();
        while let Some(tag) = xml.child(depth) {
            if tag.is(Ns::Word, "pPr") {
                let (props, extras) = para_props(xml);
                p.props = props;
                (p.style, p.tabs, p.mark) = (extras.style, extras.tabs, extras.mark);
                p.ends_section = extras.section;
                p.joins_next = extras.joins_next;
            } else {
                let link = self.fields.link();
                self.inline(xml, &tag, &mut p.content, link);
            }
        }
        p
    }

    /// One child of a paragraph, or of a wrapper in it.
    fn inline(&mut self, xml: &mut Reader<'a>, tag: &Start<'a>, out: &mut Vec<Inline>, link: u32) {
        match (tag.ns, tag.name) {
            (Ns::Word, "r") => self.run(xml, out, link),
            (Ns::Word, "hyperlink") => {
                let address = tag.rel("id").and_then(|id| self.part.rels.get(&id)?.external().map(str::to_string));
                let place = tag.attr("anchor").filter(|a| !a.is_empty());
                let own = match (address, place) {
                    (Some(mut address), place) => {
                        if let Some(place) = place.filter(|_| !address.contains('#')) {
                            address = format!("{address}#{place}");
                        }
                        self.links.add(Link::Address(address.into()))
                    }
                    (None, Some(place)) => self.links.add(Link::Bookmark(place.into())),
                    (None, None) => 0,
                };
                self.children(xml, out, if own > 0 { own } else { link });
            }
            (Ns::Word, "ins" | "moveTo" | "smartTag" | "customXml" | "sdt" | "sdtContent" | "dir" | "bdo") => {
                self.children(xml, out, link);
            }
            (Ns::Word, "fldSimple") => {
                let instruction = tag.attr("instr").unwrap_or_default();
                self.fields.begin();
                self.fields.instruction(&instruction);
                self.fields.separate(self.links);
                let link = self.fields.link();
                self.children(xml, out, link);
                self.end_field(out);
            }
            (Ns::Word, "bookmarkStart") => {
                if let Some(name) = tag.attr("name").filter(|name| *name != "_GoBack") {
                    self.push(out, self.plain.clone(), Content::Bookmark(name.into()), 0);
                }
            }
            (Ns::Math, "oMath" | "oMathPara") => {
                let math = crate::math::read(xml, tag.name == "oMathPara");
                let props = self.last_props.as_ref().map_or_else(|| self.plain.clone(), |(_, props)| props.clone());
                self.push(out, props, Content::Math(Rc::new(math)), link);
            }
            _ => {}
        }
    }

    fn children(&mut self, xml: &mut Reader<'a>, out: &mut Vec<Inline>, link: u32) {
        let depth = xml.depth();
        while let Some(tag) = xml.child(depth) {
            self.inline(xml, &tag, out, link);
        }
    }

    fn push(&self, out: &mut Vec<Inline>, props: Rc<RunProps>, content: Content, link: u32) {
        out.push(Inline { props, content, link });
    }

    /// The text from `start` to where the reader is now.
    fn raw(&self, xml: &Reader<'a>, start: usize) -> &'a str {
        self.source.get(start..xml.position()).unwrap_or("")
    }

    fn run(&mut self, xml: &mut Reader<'a>, out: &mut Vec<Inline>, link: u32) {
        let mut props = self.plain.clone();
        let depth = xml.depth();
        let mut before = xml.position();
        while let Some(tag) = xml.child(depth) {
            if tag.is(Ns::Word, "rPr") {
                props = self.run_props(xml, before);
            } else {
                // A field can begin and end within a run, and its link with it.
                let link = if link > 0 { link } else { self.fields.link() };
                self.run_content(xml, &tag, &props, out, link, before);
            }
            before = xml.position();
        }
    }

    fn run_props(&mut self, xml: &mut Reader<'a>, start: usize) -> Rc<RunProps> {
        let rest = self.source.get(start..).unwrap_or("");
        if let Some((_, props)) = self.last_props.as_ref().filter(|(text, _)| rest.starts_with(text)) {
            xml.skip();
            return props.clone();
        }
        let props = Rc::new(run_props(xml));
        let raw = self.raw(xml, start);
        if raw.ends_with('>') {
            self.last_props = Some((raw, props.clone()));
        }
        props
    }

    fn run_content(
        &mut self,
        xml: &mut Reader<'a>,
        tag: &Start<'a>,
        props: &Rc<RunProps>,
        out: &mut Vec<Inline>,
        link: u32,
        start: usize,
    ) {
        if tag.is(Ns::Word, "fldChar") {
            match tag.attr("fldCharType").as_deref() {
                Some("begin") => {
                    self.fields.begin();
                    let depth = xml.depth();
                    while let Some(tag) = xml.child(depth) {
                        if tag.name == "ffData" {
                            form(xml, &mut self.fields);
                        }
                    }
                    self.fields.props(props.clone());
                }
                Some("separate") => self.fields.separate(self.links),
                Some("end") => self.end_field(out),
                _ => {}
            }
            return;
        }
        if tag.is(Ns::Word, "instrText") {
            self.fields.instruction(&xml.text());
            return;
        }
        if let Some(field) = self.fields.result(props) {
            // The result is worked out here, with the looks of the stored one.
            if let Some((field, props)) = field {
                self.push(out, props, Content::Field(field), link);
            }
            return;
        }
        let content = match (tag.ns, tag.name) {
            (Ns::Word, "t") => {
                let keeps = tag.attr_any("space").as_deref() == Some("preserve");
                let text = xml.text();
                let text = if keeps { &*text } else { text.trim_matches(|c: char| c.is_ascii_whitespace()) };
                self.text(text, props, out, link);
                return;
            }
            (Ns::Word, "tab") => Content::Tab,
            (Ns::Word, "br") => Content::Break(match tag.attr("type").as_deref() {
                Some("page") => Break::Page,
                Some("column") => Break::Column,
                _ if matches!(tag.attr("clear").as_deref(), Some("all" | "left" | "right")) => Break::LineClear,
                _ => Break::Line,
            }),
            (Ns::Word, "cr") => Content::Break(Break::Line),
            (Ns::Word, "noBreakHyphen") => Content::Text("\u{2011}".into()),
            (Ns::Word, "softHyphen") => Content::Text("\u{ad}".into()),
            (Ns::Word, "sym") => {
                let code = tag.attr("char").and_then(|c| u32::from_str_radix(c.trim(), 16).ok()).and_then(char::from_u32);
                let (Some(code), Some(font)) = (code, tag.attr("font")) else { return };
                Content::Symbol(font.into(), code)
            }
            (Ns::Word, "pgNum") => Content::Field(Field::Page(None)),
            (Ns::Word, "ptab") => {
                let align = match tag.attr("alignment").as_deref() {
                    Some("center") => uniview_text::TabKind::Center,
                    Some("right") => uniview_text::TabKind::End,
                    _ => uniview_text::TabKind::Start,
                };
                Content::PlacedTab(align, leader(tag.attr("leader").as_deref()))
            }
            (Ns::Word, "footnoteReference" | "endnoteReference") => {
                let kind = if tag.name == "footnoteReference" { NoteKind::Footnote } else { NoteKind::Endnote };
                let Some(id) = tag.int("id") else { return };
                Content::Note { kind, id: id as i32, custom: tag.flag("customMarkFollows") == Some(true) }
            }
            (Ns::Word, "footnoteRef" | "endnoteRef") => Content::NoteNumber,
            (Ns::Word, "lastRenderedPageBreak") => Content::RenderedPageBreak,
            (Ns::Word, "drawing") => match drawing::read(xml, self) {
                Some(content) => content,
                None => return,
            },
            (Ns::Word, "pict" | "object") => {
                xml.skip();
                let raw = self.raw(xml, start);
                for content in vml::read(raw, self) {
                    self.push(out, props.clone(), content, link);
                }
                return;
            }
            (Ns::Word, "ruby") => match ruby(xml) {
                Some(content) => content,
                None => return,
            },
            _ => return,
        };
        self.push(out, props.clone(), content, link);
    }

    /// Text goes on in the piece before when nothing else changes.
    fn text(&self, text: &str, props: &Rc<RunProps>, out: &mut Vec<Inline>, link: u32) {
        if text.is_empty() {
            return;
        }
        if let Some(Inline { props: before, content: Content::Text(start), link: before_link }) = out.last_mut() {
            if Rc::ptr_eq(before, props) && *before_link == link {
                *start = format!("{start}{text}").into();
                return;
            }
        }
        self.push(out, props.clone(), Content::Text(text.into()), link);
    }

    fn end_field(&mut self, out: &mut Vec<Inline>) {
        let link = self.fields.link();
        if let Some((kind, props)) = self.fields.end() {
            let content = match kind {
                FieldKind::Value(field) => Content::Field(field),
                FieldKind::Checkbox(checked) => Content::Text(if checked { "☒" } else { "☐" }.into()),
                FieldKind::Made(content) => content,
                _ => return,
            };
            self.push(out, props, content, link);
        }
    }

    fn table(&mut self, xml: &mut Reader<'a>) -> Option<Table> {
        let depth = xml.depth();
        let mut table = Table::default();
        self.table_content(xml, depth, &mut table);
        (!table.rows.is_empty()).then_some(table)
    }

    fn table_content(&mut self, xml: &mut Reader<'a>, depth: usize, table: &mut Table) {
        while let Some(tag) = xml.child(depth) {
            match tag.name {
                "tblPr" => {
                    let depth = xml.depth();
                    while let Some(tag) = xml.child(depth) {
                        match tag.name {
                            "tblStyle" => table.style = tag.attr("val").map(Into::into),
                            "tblLook" => table.look = look(&tag),
                            "tblpPr" => table.float = Some(drawing::table_float(&tag)),
                            _ => table_prop(&mut table.props, &tag, xml),
                        }
                    }
                }
                "tblGrid" => {
                    let depth = xml.depth();
                    while let Some(tag) = xml.child(depth) {
                        if tag.name == "gridCol" && table.grid.len() < 1000 {
                            table.grid.push(super::measure::twips(&tag, "w").unwrap_or(0.0).max(0.0));
                        }
                    }
                }
                "tr" => table.rows.extend(self.row(xml)),
                "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" => {
                    let depth = xml.depth();
                    self.table_content(xml, depth, table);
                }
                _ => {}
            }
        }
    }

    fn row(&mut self, xml: &mut Reader<'a>) -> Option<Row> {
        let mut row = Row::default();
        let mut hidden = false;
        let depth = xml.depth();
        self.row_content(xml, depth, &mut row, &mut hidden);
        (!hidden).then_some(row)
    }

    fn row_content(&mut self, xml: &mut Reader<'a>, depth: usize, row: &mut Row, hidden: &mut bool) {
        while let Some(tag) = xml.child(depth) {
            match tag.name {
                "trPr" => {
                    let (props, extras) = row_props(xml);
                    row.props = props;
                    (row.before, row.after, row.before_width) = (extras.before, extras.after, extras.before_width);
                    *hidden |= extras.hidden;
                }
                "tblPrEx" => row.table = Some(Box::new(super::props::table_props(xml))),
                "tc" if row.cells.len() < 1000 => {
                    let mut cell = Cell { span: 1, ..Cell::default() };
                    let mut blocks = Vec::new();
                    if self.nesting < MAX_NESTING {
                        self.nesting += 1;
                        let depth = xml.depth();
                        while let Some(tag) = xml.child(depth) {
                            if tag.name == "tcPr" {
                                (cell.props, cell.span, cell.merge) = cell_props(xml);
                            } else {
                                self.block(xml, &tag, &mut blocks);
                            }
                        }
                        self.nesting -= 1;
                        join_deleted(&mut blocks);
                    }
                    cell.blocks = Rc::new(blocks);
                    row.cells.push(cell);
                }
                "sdt" | "sdtContent" | "customXml" => {
                    let depth = xml.depth();
                    self.row_content(xml, depth, row, hidden);
                }
                _ => {}
            }
        }
    }
}

fn look(tag: &Start) -> Look {
    if let Some(bits) = tag.attr("val").and_then(|v| u32::from_str_radix(v.trim(), 16).ok()) {
        if tag.attr("firstRow").is_none() {
            return Look::from_bits(bits);
        }
    }
    let on = |name: &str| tag.flag(name) == Some(true);
    Look {
        first_row: on("firstRow"),
        last_row: on("lastRow"),
        first_column: on("firstColumn"),
        last_column: on("lastColumn"),
        row_bands: !on("noHBand"),
        column_bands: !on("noVBand"),
    }
}

/// What was checked or chosen in the field of a form that `w:ffData` describes.
fn form(xml: &mut Reader, fields: &mut Fields) {
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "checkBox" => {
                let (mut default, mut checked) = (false, None);
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    match tag.name {
                        "default" => default = switch(&tag),
                        "checked" => checked = Some(switch(&tag)),
                        _ => {}
                    }
                }
                fields.checked(checked.unwrap_or(default));
            }
            "ddList" => {
                let (mut default, mut result, mut items) = (0, None, Vec::new());
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    match tag.name {
                        "default" => default = tag.int("val").unwrap_or(0),
                        "result" => result = tag.int("val"),
                        "listEntry" if items.len() < 1000 => items.push(tag.attr("val").unwrap_or_default().into_owned()),
                        _ => {}
                    }
                }
                let chosen = usize::try_from(result.unwrap_or(default)).unwrap_or(0);
                if chosen < items.len() {
                    fields.chosen(items.swap_remove(chosen));
                }
            }
            _ => {}
        }
    }
}

fn ruby(xml: &mut Reader) -> Option<Content> {
    let (mut base, mut reading, mut size) = (String::new(), String::new(), 5.0);
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "rubyPr" => {
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    if tag.name == "hps" {
                        size = tag.num("val").unwrap_or(10.0) as f32 / 2.0;
                    }
                }
            }
            "rt" => texts(xml, &mut reading),
            "rubyBase" => texts(xml, &mut base),
            _ => {}
        }
    }
    (!base.is_empty()).then(|| Content::Ruby {
        base: base.into(),
        reading: reading.into(),
        reading_size: size.clamp(1.0, 100.0),
    })
}

/// The text of all `w:t` in the element that just started.
fn texts(xml: &mut Reader, out: &mut String) {
    let depth = xml.depth();
    while let Some(event) = xml.next_event() {
        match event {
            Event::Start(tag) if tag.name == "t" => out.push_str(&xml.text()),
            Event::End { .. } if xml.depth() < depth => break,
            _ => {}
        }
    }
}
