//! Makes one page after the other: the area of the text, its columns, headers
//! and footers, and the sections that share a page.

use super::floats::{Float, Frames};
use super::flow::{Cursor, Filling, NoteRest, NoteSpace, Region, Source, Stop};
use super::item::{Item, Layers};
use super::para::{Context, Numbers};
use super::Layouter;
use crate::model::{NoteKind, NoteRestart, PageAlign, Section, SectionStart};
use crate::props::{Border, Edges, LineStyle, TextDirection};
use std::rc::Rc;
use uniview_drawing::{Matrix, Point, Rect};

/// A page with everything in its place.
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub section: usize,
    pub numbers: Numbers,
    /// Header, footer and borders, behind the text.
    pub furniture: Layers,
    pub body: Layers,
    /// Raised when the page changed after it was made.
    pub version: u32,
}

/// What is left to lay out.
#[derive(Clone)]
pub struct Rest {
    pub(super) cursor: Cursor,
    section: usize,
    /// The next page is the first of its section.
    section_starts: bool,
    /// The page before was full: this one goes on with its text.
    goes_on: bool,
    /// Footnotes that go on.
    notes: Vec<NoteRest>,
    stage: Stage,
}

#[derive(Clone, PartialEq)]
enum Stage {
    Body,
    /// The endnote that comes next.
    Endnotes(usize),
    Done,
}

impl Default for Rest {
    fn default() -> Self {
        Rest {
            cursor: Cursor::default(),
            section: 0,
            section_starts: true,
            goes_on: false,
            notes: Vec::new(),
            stage: Stage::Body,
        }
    }
}

/// The part of a page between its margins, header and footer.
#[derive(Clone, Copy)]
struct Area {
    page: Rect,
    body: Rect,
    margin: Rect,
    is_left: bool,
}

/// Some columns of text on a page.
struct Columns {
    next: Cursor,
    stop: Stop,
    /// Bottom of the longest one.
    y: f32,
    any: bool,
    layers: Layers,
    /// Footnotes that go on on the next page, and the room that notes took.
    notes: Vec<NoteRest>,
    notes_height: f32,
}

/// A page that does not get on is tried this often.
const MAX_TRIES: usize = 12;

impl Layouter {
    pub fn is_done(&self) -> bool {
        self.rest.stage == Stage::Done
    }

    /// Lay out the next page. `false`: there is none.
    pub fn next_page(&mut self) -> bool {
        if self.is_done() {
            return false;
        }
        let rest = self.rest.clone();
        let index = rest.section.min(self.document.sections.len() - 1);
        let section = Rc::new(self.document.sections[index].clone().with_columns());
        let before = self.pages.last().map_or(0, |page| page.numbers.page);
        let number = section.page_start.filter(|_| rest.section_starts).unwrap_or(before + 1);
        let numbers = Numbers {
            page: number,
            page_format: section.page_format.unwrap_or_default(),
            pages: i64::from(self.total),
            section_pages: i64::from(self.total),
        };
        self.section = section.clone();
        for (kind, format) in [(NoteKind::Footnote, &section.footnote_format), (NoteKind::Endnote, &section.endnote_format)] {
            let starts = rest.section_starts && format.restart == NoteRestart::Section;
            if starts || format.restart == NoteRestart::Page {
                self.notes.restart(kind);
            }
        }
        let left = number % 2 == 0;
        let is_wrong_side = match section.start {
            SectionStart::EvenPage => !left,
            SectionStart::OddPage => left,
            _ => false,
        };
        if rest.section_starts && is_wrong_side && !self.pages.is_empty() && section.page_start.is_none() {
            self.pages.push(Page {
                width: section.width,
                height: section.height,
                section: index,
                numbers,
                furniture: Layers::default(),
                body: Layers::default(),
                version: 0,
            });
            return true;
        }

        let (mut furniture, area) = self.furniture(&section, &numbers, rest.section_starts);
        let mut floats: Vec<Float> = Vec::new();
        let mut known = Vec::new();
        let mut body = None;
        for attempt in 0..MAX_TRIES {
            let mut tried = floats.clone();
            let last = attempt + 1 == MAX_TRIES;
            match self.body(&rest, &area, &numbers, &mut tried, &mut known) {
                Some(done) => {
                    body = Some(done);
                    break;
                }
                // Only the drawings that made the page start again are known from the start.
                None if !last => floats = tried.into_iter().filter(|float| known.contains(&float.id)).collect(),
                None => {}
            }
        }
        let (mut layers, next) = body.unwrap_or_else(|| (Layers::default(), Rest { stage: Stage::Done, ..rest.clone() }));
        let first = rest.section_starts;
        self.page_borders(&section, &area, first, &mut furniture);
        if let Some(numbers) = section.line_numbers {
            self.number_lines(&numbers, first, &mut layers);
        }
        self.pages.push(Page {
            width: section.width,
            height: section.height,
            section: index,
            numbers,
            furniture,
            body: layers,
            version: 0,
        });
        // A page that did not get on would be made again for ever. One row or note
        // may be many pages long: then its cells or the note got on.
        let notes_got_on = next.notes.len() < rest.notes.len() || next.notes.len() == rest.notes.len() && next.notes != rest.notes;
        let stuck =
            next.stage == rest.stage && next.section == rest.section && next.cursor == rest.cursor && !notes_got_on;
        self.stuck = if stuck { self.stuck + 1 } else { 0 };
        self.rest = next;
        if self.stuck > 3 {
            self.stuck = 0;
            self.rest.notes.clear();
            self.rest.cursor = Cursor::block(rest.cursor.block + 1);
        }
        if self.pages.len() >= MAX_PAGES {
            self.rest.stage = Stage::Done;
        }
        self.forget_paragraphs();
        if self.is_done() {
            self.correct_totals();
        }
        true
    }

    /// Header and footer, and the room that they leave.
    fn furniture(&mut self, section: &Section, numbers: &Numbers, first: bool) -> (Layers, Area) {
        let is_left = numbers.page % 2 == 0;
        let settings = &self.document.settings;
        let mirrored = settings.mirror_margins && is_left;
        let mut margins = section.margins;
        if mirrored {
            std::mem::swap(&mut margins.left, &mut margins.right);
        }
        match (settings.gutter_at_top, section.gutter_right != mirrored) {
            (true, _) => margins.top += section.gutter * margins.top.signum(),
            (_, true) => margins.right += section.gutter,
            _ => margins.left += section.gutter,
        }
        let page = Rect::new(0.0, 0.0, section.width, section.height);
        let width = (page.width - margins.left - margins.right).max(12.0);
        let margin = Rect::new(margins.left, margins.top.abs(), width, (page.height - margins.top.abs() - margins.bottom.abs()).max(12.0));
        let even = settings.even_and_odd && is_left;
        let pick = |furniture: &crate::model::Furniture| match (first && section.title_page, even) {
            (true, _) => furniture.first.clone(),
            (_, true) => furniture.even.clone(),
            _ => furniture.default.clone(),
        };
        let (header, footer) = (pick(&section.headers), pick(&section.footers));
        let context = Context { numbers: numbers.clone(), ..Context::default() };
        let frames = Frames { page, margin, column: margin, paragraph: 0.0, is_left_page: mirrored };
        let mut layers = Layers::default();
        let (mut top, mut bottom) = (margin.y, margin.bottom());
        if let Some(name) = header {
            let blocks = self.document.story(&name);
            let mut region = Region {
                x: margin.x,
                width,
                top: section.header_distance,
                bottom: f32::MAX,
                frames,
                ..Region::default()
            };
            let filled = self.fill(&Source::List(blocks), Cursor::default(), &mut region, &context);
            // A negative margin holds even when the header is higher.
            if section.margins.top >= 0.0 {
                top = top.max(filled.y);
            }
            layers.append(filled.layers);
        }
        if let Some(name) = footer {
            let blocks = self.document.story(&name);
            let mut region = Region { x: margin.x, width, top: 0.0, bottom: f32::MAX, frames, ..Region::default() };
            let filled = self.fill(&Source::List(blocks.clone()), Cursor::default(), &mut region, &context);
            let start = page.height - section.footer_distance - filled.y;
            if section.margins.bottom >= 0.0 {
                bottom = bottom.min(start);
            }
            // Again at its place: drawings in it may stand at places of the page.
            let mut region = Region { x: margin.x, width, top: start, bottom: f32::MAX, frames, ..Region::default() };
            layers.append(self.fill(&Source::List(blocks), Cursor::default(), &mut region, &context).layers);
        }
        // Whatever the header is like, some text has to fit on the page.
        if bottom - top < 20.0 {
            (top, bottom) = (margin.y, margin.bottom());
        }
        let body = Rect::new(margin.x, top, width, (bottom - top).max(20.0));
        (layers, Area { page, body, margin, is_left: mirrored })
    }

    /// The text of a page. `None`: start again with the floats that were found.
    fn body(
        &mut self,
        rest: &Rest,
        area: &Area,
        numbers: &Numbers,
        floats: &mut Vec<Float>,
        known: &mut Vec<usize>,
    ) -> Option<(Layers, Rest)> {
        let mut layers = Layers::default();
        let mut next = rest.clone();
        next.section_starts = false;
        let mut y = area.body.y;
        let mut bottom = area.body.bottom();
        let first_section = self.section.clone();
        while next.stage == Stage::Body {
            let index = next.section.min(self.document.sections.len() - 1);
            let section = Rc::new(self.document.sections[index].clone().with_columns());
            self.section = section.clone();
            let top = y;
            let part = self.columns(&next, area, (top, bottom), numbers, floats, known)?;
            let follows = self.document.sections.get(index + 1);
            let goes_on_below = part.stop == Stop::Section
                && follows.is_some_and(|f| f.start == SectionStart::Continuous && f.width == section.width && f.height == section.height);
            let part = if goes_on_below && section.columns.len() > 1 {
                self.balance(&next, area, (top, part.y), numbers, floats, known, part)
            } else {
                part
            };
            y = part.y;
            bottom -= part.notes_height;
            layers.append(part.layers);
            next.cursor = part.next;
            next.notes = part.notes;
            next.goes_on = part.stop == Stop::Full;
            match part.stop {
                Stop::Section => {
                    let more = self.source_block(&Source::Body, next.cursor.block).is_some();
                    if index + 1 >= self.document.sections.len() {
                        // Fewer sections than the text says: go on in the last one.
                        if more {
                            continue;
                        }
                        next.stage = Stage::Endnotes(0);
                        break;
                    }
                    next.section = index + 1;
                    if !goes_on_below || y >= bottom - 8.0 {
                        next.section_starts = true;
                        if !more {
                            next.stage = Stage::Endnotes(0);
                            next.section_starts = false;
                        }
                        break;
                    }
                }
                Stop::End => {
                    next.stage = Stage::Endnotes(0);
                    break;
                }
                _ => break,
            }
        }
        if matches!(next.stage, Stage::Endnotes(_)) && !next.notes.is_empty() {
            // The text is at its end, but not the footnotes: they go on on a page without text.
            next.stage = Stage::Body;
        }
        if let Stage::Endnotes(start) = next.stage {
            self.endnotes(start, &mut next, area, (y, bottom), numbers, &mut layers);
        }
        let free = (bottom - y).max(0.0);
        match first_section.align {
            PageAlign::Center => layers.shift(0.0, free / 2.0),
            PageAlign::Bottom => layers.shift(0.0, free),
            _ => {}
        }
        Some((layers, next))
    }

    /// Fill the columns of a section between two heights.
    fn columns(
        &mut self,
        rest: &Rest,
        area: &Area,
        (top, bottom): (f32, f32),
        numbers: &Numbers,
        floats: &mut Vec<Float>,
        known: &mut Vec<usize>,
    ) -> Option<Columns> {
        let section = self.section.clone();
        let context = Context {
            numbers: numbers.clone(),
            grid: section.grid,
            character_grid: section.character_grid,
            vertical: section.direction == TextDirection::Down,
            ..Context::default()
        };
        if section.direction != TextDirection::Horizontal {
            return Some(self.vertical_page(rest, area, &context));
        }
        let mut frames = Frames { page: area.page, margin: area.margin, column: area.body, paragraph: top, is_left_page: area.is_left };
        let mut all = Columns {
            next: rest.cursor.clone(),
            stop: Stop::End,
            y: top,
            any: false,
            layers: Layers::default(),
            notes: rest.notes.clone(),
            notes_height: 0.0,
        };
        let mut goes_on = rest.goes_on;
        let mut x = area.body.x;
        for (i, column) in section.columns.iter().enumerate() {
            let left = if section.rtl { 2.0 * area.body.x + area.body.width - x - column.width } else { x };
            x += column.width + column.space;
            frames.column = Rect::new(left, top, column.width, bottom - top);
            let separator = self.line_height();
            let mut region = Region {
                x: left,
                width: column.width.max(8.0),
                top,
                bottom,
                floats: std::mem::take(floats),
                frames,
                notes: Some(NoteSpace { separator, ..NoteSpace::default() }),
                is_page: true,
                can_defer: top > area.body.y + 0.5,
                goes_on,
                in_frame: false,
                known: std::mem::take(known),
            };
            let continued = !all.notes.is_empty();
            for note in std::mem::take(&mut all.notes) {
                let mut f = Filling::new(&mut region, &context);
                self.add_note(note.id, note.cursor, top, true, &mut f);
            }
            let filled = self.fill(&Source::Body, all.next, &mut region, &context);
            *floats = region.floats;
            *known = region.known;
            all.next = filled.next;
            all.stop = filled.stop;
            if filled.stop == Stop::Again {
                return None;
            }
            all.any |= filled.any;
            all.y = all.y.max(filled.y.min(bottom.max(top)));
            all.layers.append(filled.layers);
            if let Some(notes) = region.notes {
                all.notes = notes.rest;
                all.notes_height = all.notes_height.max(notes.height);
                if notes.height > 0.0 {
                    place_notes(notes.layers, notes.height, separator, &region_of(left, column.width, bottom), continued, &mut all.layers);
                }
            }
            if section.column_line && i > 0 {
                let gap = section.columns[i - 1].space / 2.0;
                let at = if section.rtl { left + column.width + gap } else { left - gap };
                let border = Border { style: LineStyle::Single, width: 0.5, space: 0.0, color: None };
                all.layers.main.push(Item::Border { from: Point { x: at, y: top }, to: Point { x: at, y: all.y }, border });
            }
            goes_on = filled.stop == Stop::Full;
            match filled.stop {
                Stop::Full | Stop::Column => {}
                _ => break,
            }
        }
        Some(all)
    }

    /// Columns above another section are equally long.
    #[allow(clippy::too_many_arguments)]
    fn balance(
        &mut self,
        rest: &Rest,
        area: &Area,
        (top, bottom): (f32, f32),
        numbers: &Numbers,
        floats: &[Float],
        known: &[usize],
        whole: Columns,
    ) -> Columns {
        let mut best = whole;
        let (mut low, mut high) = (top, bottom);
        for _ in 0..9 {
            let middle = (low + high) / 2.0;
            let (mut floats, mut known) = (floats.to_vec(), known.to_vec());
            match self.columns(rest, area, (top, middle), numbers, &mut floats, &mut known) {
                Some(tried) if tried.stop == Stop::Section && tried.y <= middle + 0.5 => {
                    high = middle;
                    best = tried;
                }
                _ => low = middle,
            }
            if high - low < 2.0 {
                break;
            }
        }
        best
    }

    /// A page whose lines run from top to bottom.
    fn vertical_page(&mut self, rest: &Rest, area: &Area, context: &Context) -> Columns {
        let body = area.body;
        let frames = Frames {
            page: Rect::new(-body.y, body.right() - area.page.width, area.page.height, area.page.width),
            margin: Rect::new(0.0, 0.0, body.height, body.width),
            column: Rect::new(0.0, 0.0, body.height, body.width),
            paragraph: 0.0,
            is_left_page: area.is_left,
        };
        let mut region = Region {
            width: body.height,
            bottom: body.width,
            frames,
            is_page: true,
            goes_on: rest.goes_on,
            ..Region::default()
        };
        let filled = self.fill(&Source::Body, rest.cursor.clone(), &mut region, context);
        let matrix = match self.section.direction {
            TextDirection::Up => Matrix::rotate(-90.0).then(Matrix::translate(body.x, body.bottom())),
            _ => Matrix::rotate(90.0).then(Matrix::translate(body.right(), body.y)),
        };
        let mut layers = Layers::default();
        layers.main.push(Item::Group { matrix, clip: None, items: filled.layers.into_ordered() });
        let stop = if filled.stop == Stop::Again { Stop::Full } else { filled.stop };
        Columns { next: filled.next, stop, y: body.bottom(), any: filled.any, layers, notes: Vec::new(), notes_height: 0.0 }
    }

    /// Endnotes stand behind the text of the last section.
    fn endnotes(&mut self, start: usize, next: &mut Rest, area: &Area, (top, bottom): (f32, f32), numbers: &Numbers, layers: &mut Layers) {
        let mut y = top;
        let (x, width) = (area.body.x, area.body.width);
        let frames = Frames { page: area.page, margin: area.margin, column: area.body, paragraph: y, is_left_page: area.is_left };
        if start == 0 && !self.endnotes.is_empty() && next.cursor.at == 0 {
            y += self.line_height();
            if y < bottom {
                separator_line(x, 144.0, y - self.line_height() / 2.0, layers);
            }
        }
        let mut i = start;
        let mut cursor = if start == 0 && next.stage == Stage::Endnotes(0) && !next.goes_on { Cursor::default() } else { next.cursor.clone() };
        if top > area.body.y + 0.5 {
            cursor = Cursor::default();
        }
        while let Some(id) = self.endnotes.get(i).copied() {
            let blocks = self.document.note(NoteKind::Endnote, id);
            let number = self.notes.text(NoteKind::Endnote, id, &self.section);
            let context = Context { numbers: numbers.clone(), note: Some(number.into()), ..Context::default() };
            let mut region = Region { x, width, top: y, bottom, frames, can_defer: y > area.body.y + 0.5, ..Region::default() };
            let filled = self.fill(&Source::List(blocks), cursor.clone(), &mut region, &context);
            layers.append(filled.layers);
            y = filled.y;
            if filled.stop == Stop::Full {
                next.stage = Stage::Endnotes(i);
                next.cursor = filled.next;
                next.goes_on = true;
                return;
            }
            cursor = Cursor::default();
            i += 1;
        }
        next.stage = Stage::Done;
    }

    /// Height of a line in the document's usual font.
    fn line_height(&mut self) -> f32 {
        let size = self.document.styles.default_run.size.unwrap_or(10.0);
        (size * 1.2).clamp(4.0, 40.0)
    }

    fn page_borders(&self, section: &Section, area: &Area, first: bool, layers: &mut Layers) {
        let borders = section.borders;
        if borders.edges == Edges::default() || !(if first { borders.first_page } else { borders.other_pages }) {
            return;
        }
        let edges = borders.edges;
        let space = |border: Option<Border>| border.map_or(0.0, |b| b.space + b.thickness() / 2.0);
        let (outer, way) = if borders.from_page { (area.page, -1.0) } else { (area.margin, 1.0) };
        let (left, right) = (outer.x - way * space(edges.left), outer.right() + way * space(edges.right));
        let (top, bottom) = (outer.y - way * space(edges.top), outer.bottom() + way * space(edges.bottom));
        let sides = [
            (edges.top, (left, top), (right, top)),
            (edges.bottom, (left, bottom), (right, bottom)),
            (edges.left, (left, top), (left, bottom)),
            (edges.right, (right, top), (right, bottom)),
        ];
        for (border, from, to) in sides {
            if let Some(border) = border {
                let (from, to) = (Point { x: from.0, y: from.1 }, Point { x: to.0, y: to.1 });
                layers.main.push(Item::Border { from, to, border });
            }
        }
    }
}

/// Nobody reads a document of this length, but a damaged file may ask for it.
const MAX_PAGES: usize = 50_000;

fn region_of(x: f32, width: f32, bottom: f32) -> Rect {
    Rect::new(x, 0.0, width, bottom)
}

/// Move footnotes to the bottom of their column, below a short line.
fn place_notes(mut notes: Layers, height: f32, separator: f32, column: &Rect, continued: bool, layers: &mut Layers) {
    let top = column.bottom() - height;
    notes.shift(0.0, top);
    let length = if continued { column.width } else { 144.0f32.min(column.width) };
    separator_line(column.x, length, top + separator / 2.0, layers);
    layers.append(notes);
}

fn separator_line(x: f32, length: f32, y: f32, layers: &mut Layers) {
    let border = Border { style: LineStyle::Single, width: 0.5, space: 0.0, color: None };
    layers.main.push(Item::Border { from: Point { x, y }, to: Point { x: x + length, y }, border });
}
