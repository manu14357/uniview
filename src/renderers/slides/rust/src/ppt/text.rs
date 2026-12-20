//! The texts of a `.ppt`: letters in one record, their looks in others that
//! count letters.

use std::ops::Range;
use std::rc::Rc;

use uniview_drawing::data::Data;
use uniview_drawing::escher::{records, Record};
use uniview_drawing::text::{CharStyle, Counters, Inline, Paragraph, TextBody, Underline};
use uniview_drawing::Fill;

use super::file::{kind, utf16};
use super::style::{read_tabs, scheme_name, CharChange, Cursor, Levels, Names, ParaChange};

/// A letter that stands for something the program knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Number,
    /// The day it is shown, in one of the formats of PowerPoint.
    Today(u16),
    /// The date that all slides have.
    Date,
    Header,
    Footer,
}

/// A text as it is in the file.
#[derive(Clone, Debug, Default)]
pub struct Source<'a> {
    /// Title, body and so on, by number.
    pub kind: usize,
    units: Vec<u16>,
    style: Option<Data<'a>>,
    ruler: Option<Data<'a>>,
    fields: Vec<(usize, Field)>,
    /// Letters that lead somewhere, with the record that says where.
    links: Vec<(Range<usize>, Record<'a>)>,
    /// Looks that came with PowerPoint 2000, such as numbers.
    pub newer: Option<Data<'a>>,
}

impl<'a> Source<'a> {
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    /// The shape that a text of the outline is in can have margins of its own.
    pub fn ruler_from(&mut self, shape: impl Iterator<Item = Record<'a>>) {
        self.ruler = shape.filter(|record| record.kind == kind::TEXT_RULER).last().map(|record| record.data).or(self.ruler);
    }

    pub fn plain(&self) -> String {
        String::from_utf16_lossy(&self.units).replace(['\r', '\u{b}'], "\n")
    }
}

/// Text of any other kind than those of the master.
const OTHER: usize = 4;
/// More letters than this in one text are cut.
const MOST_LETTERS: usize = 2_000_000;

/// The texts in some records; each begins with its kind.
pub fn sources<'a>(list: impl Iterator<Item = Record<'a>>) -> Vec<Source<'a>> {
    let mut found: Vec<Source> = Vec::new();
    let mut link = None;
    for record in list {
        let data = record.data;
        if record.kind == kind::TEXT_HEADER {
            found.push(Source { kind: data.u32(0).min(8) as usize, ..Source::default() });
            continue;
        }
        if found.is_empty() && matches!(record.kind, kind::TEXT_CHARS | kind::TEXT_BYTES) {
            found.push(Source { kind: OTHER, ..Source::default() });
        }
        let Some(text) = found.last_mut() else { continue };
        let mut field = |what| text.fields.push((data.u32(0) as usize, what));
        match record.kind {
            kind::TEXT_CHARS => text.units = (0..(data.len() / 2).min(MOST_LETTERS)).map(|i| data.u16(i * 2)).collect(),
            kind::TEXT_BYTES => text.units = data.0.iter().take(MOST_LETTERS).map(|byte| u16::from(*byte)).collect(),
            kind::TEXT_STYLE => text.style = Some(data),
            kind::TEXT_RULER => text.ruler = Some(data),
            kind::SLIDE_NUMBER => field(Field::Number),
            kind::DATE => field(Field::Today(u16::from(data.u8(4)))),
            kind::FORMATTED_DATE => field(Field::Today(0)),
            kind::USER_DATE => field(Field::Date),
            kind::HEADER => field(Field::Header),
            kind::FOOTER => field(Field::Footer),
            kind::LINK if record.instance == 0 => link = Some(record),
            kind::LINK_RANGE => {
                if let Some(link) = link.take() {
                    text.links.push((data.u32(0) as usize..data.u32(4) as usize, link));
                }
            }
            _ => {}
        }
    }
    found
}

/// What a text asks the slide it is on.
pub trait Around {
    fn field(&self, field: Field) -> String;
    fn link(&self, link: &Record) -> Option<Rc<str>>;
}

/// A text with all its looks.
pub fn body(source: &Source, levels: &Levels, names: &Names, around: &dyn Around) -> TextBody {
    let length = source.units.len();
    let runs = Runs::read(source.style, length, names);
    let ruler = source.ruler.map(read_ruler).unwrap_or_default();
    let newer = source.newer.map(|data| read_newer(data, names)).unwrap_or_default();
    let mut counters = Counters::default();
    let mut paragraphs = Vec::new();
    let (mut start, mut last_newer) = (0, 0);
    while start <= length {
        let end = source.units[start..].iter().position(|unit| *unit == 0x0D).map_or(length, |at| start + at);
        let (level, own) = runs.paragraph(start);
        let base = &levels[level];
        let mut change = base.para.then(&ruler[level]).then(&own);
        // The newer looks are listed in their order; letters say which are theirs.
        let wanted = usize::from(runs.letters(start).1.newer);
        if let Some(found) = (last_newer..newer.len()).find(|i| i % 16 == wanted) {
            last_newer = found;
            change = change.then(&newer[found]);
        }
        let style = Rc::new(change.style());
        let mut usual = CharStyle { latin: "Arial".into(), fill: Fill::Solid(names.scheme[1]), ..CharStyle::default() };
        base.chars.iter().for_each(|change| change.apply(&mut usual));
        let pieces = pieces(source, start..end, &runs, &usual, names, around);
        let bullet = if pieces.is_empty() { None } else { counters.bullet(level, &style) };
        let mut last = usual;
        runs.letters(end).1.apply(&mut last);
        paragraphs.push(Paragraph { style, bullet, pieces, end: Rc::new(last) });
        start = end + 1;
    }
    TextBody { paragraphs, ..TextBody::default() }
}

/// The letters of one paragraph, cut wherever something changes.
fn pieces(source: &Source, range: Range<usize>, runs: &Runs, usual: &CharStyle, names: &Names, around: &dyn Around) -> Vec<Inline> {
    let mut pieces = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let (end, change) = runs.letters(at);
        let mut end = end.clamp(at + 1, range.end);
        let mut style = usual.clone();
        change.apply(&mut style);
        for (linked, link) in &source.links {
            if linked.contains(&at) {
                end = end.min(linked.end);
                style.link = around.link(link);
                if style.link.is_some() {
                    style.fill = Fill::Solid(names.scheme[6]);
                    style.underline = Underline::Single;
                }
            } else if linked.start > at {
                end = end.min(linked.start);
            }
        }
        let style = Rc::new(style);
        let field = source.fields.iter().filter(|(place, _)| (at..end).contains(place)).min_by_key(|(place, _)| *place);
        match field {
            Some((place, field)) if *place == at => {
                let text = around.field(*field);
                if !text.is_empty() {
                    pieces.push(Inline::Text(text, style));
                }
                at += 1;
                continue;
            }
            Some((place, _)) => end = *place,
            None => {}
        }
        for (i, line) in source.units[at..end].split(|unit| *unit == 0x0B).enumerate() {
            if i > 0 {
                pieces.push(Inline::Break(style.clone()));
            }
            let text: String = String::from_utf16_lossy(line).chars().filter(|c| *c == '\t' || !c.is_control()).collect();
            if !text.is_empty() {
                pieces.push(Inline::Text(text, style.clone()));
            }
        }
        at = end;
    }
    pieces
}

/// The looks in one text, each up to a place in it.
#[derive(Default)]
struct Runs {
    paragraphs: Vec<(usize, usize, ParaChange)>,
    letters: Vec<(usize, CharChange)>,
}

impl Runs {
    fn read(data: Option<Data>, length: usize, names: &Names) -> Self {
        let mut runs = Self::default();
        let Some(data) = data else { return runs };
        let mut from = Cursor { data, at: 0 };
        // The end of the text counts as a letter.
        let mut at = 0;
        while at <= length && !from.is_done() {
            at = at.saturating_add(from.u32() as usize);
            let level = usize::from(from.u16()).min(4);
            runs.paragraphs.push((at, level, ParaChange::read(&mut from, names)));
        }
        at = 0;
        while at <= length && !from.is_done() {
            at = at.saturating_add(from.u32() as usize);
            runs.letters.push((at, CharChange::read(&mut from, names)));
        }
        runs
    }

    fn paragraph(&self, at: usize) -> (usize, ParaChange) {
        let found = self.paragraphs.partition_point(|(end, ..)| *end <= at);
        self.paragraphs.get(found).map(|(_, level, change)| (*level, change.clone())).unwrap_or_default()
    }

    /// The looks at a place, and where they end.
    fn letters(&self, at: usize) -> (usize, CharChange) {
        let found = self.letters.partition_point(|(end, _)| *end <= at);
        self.letters.get(found).cloned().unwrap_or((usize::MAX, CharChange::default()))
    }
}

/// Margins and tabs that the whole text has, for each level.
fn read_ruler(data: Data) -> [ParaChange; 5] {
    let mut from = Cursor { data, at: 0 };
    let mask = from.u32();
    let has = |bit: usize| mask >> bit & 1 != 0;
    if has(1) {
        from.u16(); // how many levels there are
    }
    let default_tab = has(0).then(|| from.u16() as i16);
    let tabs = has(2).then(|| read_tabs(&mut from));
    std::array::from_fn(|i| {
        let left = has(3 + i).then(|| from.u16() as i16);
        let first = has(8 + i).then(|| from.u16() as i16);
        let mut change = ParaChange::default();
        (change.left, change.first, change.default_tab, change.tabs) = (left, first, default_tab, tabs.clone());
        change
    })
}

/// How paragraphs are numbered.
fn read_newer(data: Data, names: &Names) -> Vec<ParaChange> {
    let mut from = Cursor { data, at: 0 };
    let mut found = Vec::new();
    while !from.is_done() {
        let mut change = ParaChange::default();
        let mask = from.u32();
        if mask & 0x80_0000 != 0 {
            from.u16(); // a picture as bullet
        }
        let counts = mask & 0x200_0000 != 0 && from.u16() != 0;
        let (scheme, start) = if mask & 0x100_0000 != 0 { (from.u16(), from.u16()) } else { (3, 1) };
        if counts {
            change.number = Some((scheme_name(scheme).into(), u32::from(start.max(1))));
        }
        CharChange::read(&mut from, names);
        skip_language(&mut from);
        found.push(change);
    }
    found
}

/// What the spelling checker knows about a text.
fn skip_language(from: &mut Cursor) {
    let mask = from.u32();
    for (bit, size) in [(1, 2), (2, 2), (4, 2), (0x40, 2), (0x20, 4)] {
        if mask & bit != 0 {
            from.at += size;
        }
    }
    if mask & 0x200 != 0 {
        let count = from.u32() as usize;
        from.at = from.at.saturating_add(count.saturating_mul(4));
    }
}

/// The records that PowerPoint 2000 added to `tags`.
pub fn newer_records<'a>(tags: &Record<'a>) -> impl Iterator<Item = Record<'a>> + use<'a> {
    let tags = tags.children().filter(|tag| tag.kind == kind::TAG);
    let named = tags.filter(|tag| tag.child(kind::STRING).is_some_and(|name| utf16(name.data) == "___PPT9"));
    named.filter_map(|tag| tag.child(kind::TAG_DATA)).flat_map(|data| records(data.data))
}
