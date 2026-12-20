//! Draws one slide of a `.ppt`: the shapes of its masters, then its own.

use std::rc::Rc;

use uniview_drawing::data::Data;
use uniview_drawing::escher::{self, page_fill, records, Drawing, Found, Palette, Props, Record, Shape};
use uniview_drawing::list::Rule;
use uniview_drawing::media::PictureSource;
use uniview_drawing::shape::draw_picture;
use uniview_drawing::{Color, Fill, List, Path, Rect, TextBody};
use uniview_text::Fonts;

use super::date::now;
use super::file::{kind, utf16};
use super::style::{read_levels, CharChange, Cursor, Levels, Names, ParaChange, UNIT};
use super::text::{self, newer_records, Around, Field, Source};
use super::Ppt;

/// What a slide takes from its master, from its first record.
const SHAPES: u16 = 1;
const COLORS: u16 = 2;
const BACKGROUND: u16 = 4;

/// Masters of masters are followed this far; there are two at most.
const DEEPEST: usize = 4;

/// A slide or a master.
struct Page<'a> {
    record: Record<'a>,
    takes: u16,
    drawing: Drawing<'a>,
}

impl<'a> Page<'a> {
    fn new(record: Record<'a>) -> Self {
        let drawing = record.child(kind::DRAWING).and_then(|drawing| drawing.child(0xF002));
        let drawing = drawing.map(|drawing| Drawing::read(drawing.data)).unwrap_or_default();
        Self { record, takes: atom(&record).u16(20), drawing }
    }

    fn is_main(&self) -> bool {
        self.record.kind == kind::MAIN_MASTER
    }
}

fn atom<'a>(record: &Record<'a>) -> Data<'a> {
    record.child(kind::SLIDE_ATOM).map_or(Data(&[]), |atom| atom.data)
}

/// Texts that slides have in common.
#[derive(Debug, Default)]
struct Headers {
    flags: u16,
    date_format: u16,
    /// Date, header and footer.
    texts: [String; 3],
}

impl Headers {
    fn read(record: &Record) -> Self {
        let mut headers = Self::default();
        for part in record.children() {
            if part.kind == kind::HEADERS_ATOM {
                (headers.date_format, headers.flags) = (part.data.u16(0), part.data.u16(2));
            } else if let (kind::STRING, Some(text)) = (part.kind, headers.texts.get_mut(usize::from(part.instance))) {
                *text = utf16(part.data);
            }
        }
        headers
    }

    /// Whether the placeholder of a master is shown on slides.
    fn shows(&self, placeholder: u8) -> bool {
        match placeholder {
            7 => self.flags & 0x01 != 0,
            8 => self.flags & 0x08 != 0,
            9 => self.flags & 0x20 != 0,
            _ => false,
        }
    }
}

/// What is known while one slide is drawn.
struct Host<'a> {
    deck: &'a Ppt,
    index: usize,
    scheme: [Color; 8],
    /// The slide first, then its masters.
    pages: Vec<Page<'a>>,
    /// The looks of each kind of text.
    levels: [Levels; 9],
    /// Texts of the slide that are kept in the list of slides.
    outline: Vec<Source<'a>>,
    headers: Headers,
    fill: Fill,
    /// Which of the pages is being drawn.
    drawing: usize,
}

fn placeholder(shape: &Shape) -> u8 {
    let found = shape.client.and_then(|client| records(client).find(|record| record.kind == kind::PLACEHOLDER));
    found.map_or(0, |record| record.data.u8(4))
}

/// Properties of a shape with neither a fill nor a line: what a placeholder is
/// like that no master knows.
const BARE: [u8; 12] = [0xBF, 0x01, 0, 0, 0x10, 0, 0xFF, 0x01, 0, 0, 0x08, 0];

/// The placeholders of a master that one of a slide takes its looks from.
fn master_kinds(kind: u8) -> &'static [u8] {
    match kind {
        13 | 17 => &[1, 3],
        15 => &[3, 1],
        16 => &[4, 2],
        14 | 18 => &[2],
        _ => &[],
    }
}

impl Palette for Host<'_> {
    fn scheme(&self, index: u8) -> Color {
        self.scheme.get(usize::from(index)).copied().unwrap_or(Color::BLACK)
    }

    fn picture(&self, number: u32) -> Option<Found> {
        self.deck.pictures.picture(number, &self.deck.streams.pictures, &self.deck.media)
    }
}

impl Around for Host<'_> {
    fn field(&self, field: Field) -> String {
        let [date, header, footer] = &self.headers.texts;
        match field {
            Field::Number => (self.deck.first_number as usize + self.index).to_string(),
            Field::Date if self.headers.flags & 0x02 != 0 => now().text(self.headers.date_format),
            Field::Date => date.clone(),
            Field::Header => header.clone(),
            Field::Footer => footer.clone(),
            Field::Today(format) => now().text(format),
        }
    }

    fn link(&self, link: &Record) -> Option<Rc<str>> {
        let atom = link.child(kind::LINK_ATOM)?.data;
        let last = self.deck.slides.len() - 1;
        // Jumps to the next, previous, first and last slide.
        let page = match (atom.u8(8), atom.u8(10)) {
            (3, 1) => (self.index + 1).min(last),
            (3, 2) => self.index.saturating_sub(1),
            (3, 3) => 0,
            (3, 4) => last,
            _ => {
                let number = atom.u32(4);
                return self.deck.links.iter().find(|(found, _)| *found == number).map(|(_, to)| to.clone());
            }
        };
        Some(format!("#{page}").into())
    }
}

impl<'a> Host<'a> {
    fn source(&self, shape: &Shape<'a>) -> Option<Source<'a>> {
        let content = shape.text?;
        let mut found = text::sources(records(content));
        let reference = records(content).find(|record| record.kind == kind::OUTLINE_TEXT);
        let mut source = match reference.filter(|_| found.iter().all(Source::is_empty)) {
            Some(reference) => {
                let mut source = self.outline.get(reference.data.u32(0) as usize)?.clone();
                source.ruler_from(records(content));
                source
            }
            None if found.is_empty() => return None,
            None => found.swap_remove(0),
        };
        let tags = shape.client.into_iter().flat_map(records).filter(|record| record.kind == kind::TAGS);
        let newer = tags.flat_map(|tags| newer_records(&tags)).find(|record| record.kind == kind::TEXT_STYLE_9);
        source.newer = newer.map(|record| record.data).or(source.newer);
        Some(source)
    }

    /// Draw the shapes of one of the pages.
    fn draw(&mut self, list: &mut List, fonts: &mut Fonts, page: usize) {
        self.drawing = page;
        let source = PictureSource { media: &self.deck.media, package: None };
        escher::draw(list, fonts, &self.pages[page].drawing.shapes, self, source);
    }
}

impl<'a> escher::Host<'a> for Host<'a> {
    fn anchor(&self, shape: &Shape<'a>) -> Option<Rect> {
        let data = shape.anchor?;
        let [top, left, right, bottom] = if data.len() >= 16 {
            [0, 4, 8, 12].map(|at| data.i32(at) as f32)
        } else {
            [0, 2, 4, 6].map(|at| f32::from(data.i16(at)))
        };
        Some(Rect::new(left * UNIT, top * UNIT, (right - left) * UNIT, (bottom - top) * UNIT))
    }

    fn inherited(&self, shape: &Shape<'a>) -> Props<'a> {
        let mut masters = self.pages.iter().skip(self.drawing + 1);
        let master = match shape.master() {
            Some(id) => masters.find_map(|page| page.drawing.shape(id)),
            // Some programs leave out which placeholder of the master is meant.
            None => {
                let kinds = master_kinds(placeholder(shape));
                kinds.iter().find_map(|kind| {
                    let mut masters = self.pages.iter().skip(self.drawing + 1);
                    masters.find_map(|page| page.drawing.shapes.iter().find(|shape| placeholder(shape) == *kind))
                })
            }
        };
        match master {
            Some(master) => master.props.clone(),
            None => {
                let mut props = Props::default();
                if placeholder(shape) != 0 {
                    props.read(&Record { version: 3, instance: 2, kind: 0xF00B, data: Data(&BARE) });
                }
                props
            }
        }
    }

    fn text(&self, shape: &Shape<'a>) -> Option<TextBody> {
        let source = self.source(shape).filter(|source| !source.is_empty())?;
        let names = Names { fonts: &self.deck.fonts, scheme: &self.scheme };
        Some(text::body(&source, &self.levels[source.kind], &names, self))
    }

    fn link(&self, shape: &Shape<'a>) -> Option<Rc<str>> {
        let link = records(shape.client?).find(|record| record.kind == kind::LINK && record.instance == 0)?;
        Around::link(self, &link)
    }

    fn is_shown(&self, shape: &Shape<'a>) -> bool {
        let kind = placeholder(shape);
        if kind == 0 || shape.is_group() {
            return true;
        }
        if self.drawing > 0 {
            // Placeholders of masters only say where slides have theirs. The
            // slide may have a number or footer of its own.
            return self.headers.shows(kind) && !self.pages[0].drawing.shapes.iter().any(|own| placeholder(own) == kind);
        }
        // "Click to add text" is for the author only.
        let says = |id, bit| shape.props.flag(id, bit) == Some(true);
        says(0x1BF, 0x10)
            || says(0x1FF, 0x08)
            || shape.props.get(0x104).is_some()
            || self.source(shape).is_some_and(|source| !source.is_empty())
    }

    fn page(&self) -> (Fill, Rect) {
        (self.fill.clone(), self.deck.page)
    }
}

/// The slide and the masters it is based on, the nearest first.
fn pages<'a>(deck: &'a Ppt, slide: Record<'a>) -> Vec<Page<'a>> {
    let mut pages = vec![Page::new(slide)];
    while let Some(last) = pages.last().filter(|last| !last.is_main() && pages.len() < DEEPEST) {
        let id = atom(&last.record).u32(12);
        let Some(master) = deck.master(id).filter(|_| id != 0) else { break };
        pages.push(Page::new(master));
    }
    pages
}

/// The first page that does not leave something to its master.
fn deciding(pages: &[Page], leaves: u16) -> usize {
    pages.iter().position(|page| page.takes & leaves == 0 || page.is_main()).unwrap_or(pages.len() - 1)
}

fn scheme(page: &Page) -> [Color; 8] {
    const USUAL: [u32; 8] = [0xFFFFFF, 0x000000, 0x808080, 0x000000, 0xBBE0E3, 0x333399, 0x009999, 0x99CC00];
    let mut lists = page.record.children().filter(|record| record.kind == kind::COLOR_SCHEME);
    let Some(own) = lists.find(|record| record.instance == 1) else { return USUAL.map(Color::hex) };
    std::array::from_fn(|i| Color::rgb(own.data.u8(i * 4), own.data.u8(i * 4 + 1), own.data.u8(i * 4 + 2)))
}

/// The looks of every kind of text: those of the document, then the master's.
fn levels(deck: &Ppt, master: Option<Record>, names: &Names) -> [Levels; 9] {
    let mut levels: [Levels; 9] = Default::default();
    let environment = deck.streams.document().and_then(|document| document.child(kind::ENVIRONMENT));
    let find = |wanted| environment?.child(wanted).map(|record| Cursor { data: record.data, at: 0 });
    let para = find(kind::USUAL_PARAGRAPH).map(|mut from| ParaChange::read(&mut from, names)).unwrap_or_default();
    let chars = find(kind::USUAL_CHARS).map(|mut from| CharChange::read(&mut from, names));
    let mut usual = Levels::default();
    for level in &mut usual {
        level.para = para.clone();
        level.chars.extend(chars.clone());
    }
    let styles: Vec<Record> = [environment, master]
        .into_iter()
        .flatten()
        .flat_map(|record| record.children())
        .filter(|record| record.kind == kind::MASTER_STYLE)
        .collect();
    // Those that others are based on come first.
    for wanted in 0..levels.len() {
        let mut found = match wanted {
            0..=4 => usual.clone(),
            6 => levels[0].clone(),
            _ => levels[1].clone(),
        };
        for style in styles.iter().filter(|style| usize::from(style.instance) == wanted) {
            found = read_levels(style.data, wanted, &found, names);
        }
        levels[wanted] = found;
    }
    levels
}

/// The texts of a slide in the list of slides, with how they are numbered.
fn outline(deck: &Ppt, index: usize) -> Option<Vec<Source<'_>>> {
    let entry = deck.slides.get(index)?;
    let document = deck.streams.document()?;
    let list = document.children().find(|record| record.kind == kind::SLIDE_LIST && record.instance == 0)?;
    let is_this = |record: &Record| record.kind == kind::SLIDE_PERSIST && record.data.u32(0) == entry.object;
    let own = list.children().skip_while(|record| !is_this(record)).skip(1);
    let mut texts = text::sources(own.take_while(|record| record.kind != kind::SLIDE_PERSIST));
    let tags = document.children().filter(|record| record.kind == kind::INFO_LIST).flat_map(|info| info.children());
    let newer = tags.filter(|record| record.kind == kind::TAGS).flat_map(|tags| newer_records(&tags));
    for newer in newer.filter(|record| record.kind == kind::OUTLINE_STYLE_9) {
        let (Some(head), Some(style)) = (newer.child(kind::OUTLINE_HEAD_9), newer.child(kind::TEXT_STYLE_9)) else { continue };
        let of = head.data.u32(4) as usize;
        if head.data.u32(0) == entry.id {
            if let Some(text) = texts.iter_mut().find(|text| text.kind == of && text.newer.is_none()) {
                text.newer = Some(style.data);
            }
        }
    }
    Some(texts)
}

pub fn draw(deck: &Ppt, index: usize, fonts: &mut Fonts) -> Option<List> {
    let record = deck.streams.object(deck.slides.get(index)?.object)?;
    let pages = pages(deck, record);
    let scheme = scheme(&pages[deciding(&pages, COLORS)]);
    let names = Names { fonts: &deck.fonts, scheme: &scheme };
    let levels = levels(deck, pages.iter().find(|page| page.is_main()).map(|page| page.record), &names);
    let common = || deck.streams.document()?.children().find(|record| record.kind == kind::HEADERS && record.instance == 3);
    let is_bare = deck.plain_titles && atom(&record).u32(0) == 0;
    let headers = record.child(kind::HEADERS).or_else(common).filter(|_| !is_bare);
    let mut host = Host {
        deck,
        index,
        scheme,
        levels,
        outline: outline(deck, index).unwrap_or_default(),
        headers: headers.map(|record| Headers::read(&record)).unwrap_or_default(),
        fill: Fill::Solid(scheme[0]),
        drawing: 0,
        pages,
    };
    let background = host.pages[deciding(&host.pages, BACKGROUND)].drawing.background.clone();
    if let Some(fill) = background.and_then(|shape| page_fill(&shape, &host)) {
        host.fill = fill;
    }
    let (mut list, whole) = (List::new(), Path::rect(deck.page));
    list.fill_rect(deck.page, Color::WHITE);
    match &host.fill {
        Fill::Solid(color) => list.fill_rect(deck.page, *color),
        Fill::Picture(picture) => {
            draw_picture(&mut list, picture, &whole, deck.page, PictureSource { media: &deck.media, package: None });
        }
        fill => fill.draw(&mut list, &whole, deck.page, Rule::NonZero),
    }
    for page in (0..=deciding(&host.pages, SHAPES)).rev() {
        host.draw(&mut list, fonts, page);
    }
    Some(list)
}

/// What the speaker wrote about a slide.
pub fn notes(deck: &Ppt, index: usize) -> Option<String> {
    let slide = deck.streams.object(deck.slides.get(index)?.object)?;
    let id = atom(&slide).u32(16);
    let entry = deck.notes.iter().find(|notes| notes.id == id && id != 0)?;
    let page = Page::new(deck.streams.object(entry.object).filter(|record| record.kind == kind::NOTES)?);
    let bodies = page.drawing.shapes.iter().filter(|shape| placeholder(shape) == 12);
    let texts = bodies.filter_map(|shape| shape.text).flat_map(|text| text::sources(records(text)));
    Some(texts.map(|text| text.plain()).collect::<Vec<_>>().join("\n").trim().to_string())
}
