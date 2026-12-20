//! Fills an area with paragraphs and tables, from the top until it is full:
//! a column of a page as well as a cell, a header or a note.

use super::floats::{free_parts, Float, Frames};
use super::item::{Item, LayerMark, Layers, TextLine};
use super::para::{Context, Mark, Para, BREAK_CLEAR, BREAK_COLUMN, BREAK_LINE, BREAK_PAGE};
use super::table::TableCursor;
use super::Layouter;
use crate::document::Blocks;
use crate::model::{Block, NoteKind};
use crate::props::{Border, Edges, Rgb};
use std::rc::Rc;
use uniview_drawing::{Point, Rect};
use uniview_text::{Line, LineEnd};

/// A place in a list of blocks, from which the layout can go on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cursor {
    pub block: usize,
    /// Where the next line of a paragraph starts.
    pub at: usize,
    pub table: Option<Rc<TableCursor>>,
}

impl Cursor {
    pub fn block(block: usize) -> Cursor {
        Cursor { block, ..Cursor::default() }
    }

    fn is_start(&self) -> bool {
        self.at == 0 && self.table.is_none()
    }
}

#[derive(Clone)]
pub enum Source {
    Body,
    List(Blocks),
}

/// Room for footnotes at the bottom of a column.
#[derive(Clone, Default)]
pub struct NoteSpace {
    /// The notes, from y = 0.
    pub layers: Layers,
    pub height: f32,
    /// Notes that go on on the next page.
    pub rest: Vec<NoteRest>,
    /// Height of the line above the notes.
    pub separator: f32,
}

#[derive(Clone, PartialEq)]
pub struct NoteRest {
    pub id: i32,
    pub cursor: Cursor,
}

#[derive(Clone, Copy)]
struct NoteMark(LayerMark, f32, usize);

impl NoteSpace {
    fn mark(&self) -> NoteMark {
        NoteMark(self.layers.mark(), self.height, self.rest.len())
    }

    fn take_back(&mut self, mark: NoteMark) {
        self.layers.take_back(mark.0);
        self.height = mark.1;
        self.rest.truncate(mark.2);
    }
}

/// The area to fill.
#[derive(Clone, Default)]
pub struct Region {
    pub x: f32,
    pub width: f32,
    pub top: f32,
    pub bottom: f32,
    pub floats: Vec<Float>,
    pub frames: Frames,
    pub notes: Option<NoteSpace>,
    /// Page and column breaks count here.
    pub is_page: bool,
    /// What does not fit may go to the next area although this one is empty.
    pub can_defer: bool,
    /// The area starts where the one before was full, not at a break.
    pub goes_on: bool,
    /// Inside a frame, which does not make another one.
    pub in_frame: bool,
    /// Floats that made the page start again.
    pub known: Vec<usize>,
}

impl Region {
    /// Where the text has to end: the notes are below that.
    fn limit(&self) -> f32 {
        self.bottom - self.notes.as_ref().map_or(0.0, |notes| notes.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Everything is placed.
    End,
    Full,
    Page,
    Column,
    /// The last paragraph of a section was placed.
    Section,
    /// A float takes room above what was placed: start again with it.
    Again,
}

pub struct Filled {
    pub next: Cursor,
    pub stop: Stop,
    /// Below the last line and the space after it.
    pub y: f32,
    pub layers: Layers,
    /// Notes that the content refers to, if the area has no room for notes itself.
    pub notes: Vec<i32>,
    /// Something was placed.
    pub any: bool,
}

/// What counts of a paragraph for the one after it.
struct Before {
    after: f32,
    /// Left to the program, which leaves it out at the end of a cell.
    auto_after: bool,
    contextual: bool,
    style: Option<Rc<str>>,
    keep_next: bool,
    borders: Edges<Option<Border>>,
    between: Option<Border>,
    shade: Option<Rgb>,
    indent: (f32, f32),
    /// Bottom of its last line.
    bottom: f32,
}

#[derive(Clone)]
struct Checkpoint {
    cursor: Cursor,
    y: f32,
    layers: LayerMark,
    floats: usize,
    notes: Option<NoteMark>,
    cell_notes: usize,
    any: bool,
}

/// The state while an area is filled.
pub(super) struct Filling<'a> {
    pub region: &'a mut Region,
    pub context: &'a Context,
    pub layers: Layers,
    pub y: f32,
    pub any: bool,
    /// Notes met in an area without room for them.
    pub notes: Vec<i32>,
    before: Option<Before>,
}

/// What placing a block came to.
pub(super) enum Progress {
    Done,
    /// The area is full, or a break ends it; go on at the cursor.
    Stop(Stop, Cursor),
    /// Not even the start of the block fits.
    NoRoom,
}

/// Rounding errors must not push a line to the next page.
const EPSILON: f32 = 0.05;

impl<'a> Filling<'a> {
    pub fn new(region: &'a mut Region, context: &'a Context) -> Self {
        let y = region.top;
        Filling { region, context, layers: Layers::default(), y, any: false, notes: Vec::new(), before: None }
    }

    fn checkpoint(&self, cursor: &Cursor) -> Checkpoint {
        Checkpoint {
            cursor: cursor.clone(),
            y: self.y,
            layers: self.layers.mark(),
            floats: self.region.floats.len(),
            notes: self.region.notes.as_ref().map(NoteSpace::mark),
            cell_notes: self.notes.len(),
            any: self.any,
        }
    }

    fn back_to(&mut self, point: &Checkpoint) {
        self.y = point.y;
        self.layers.take_back(point.layers);
        self.region.floats.truncate(point.floats);
        if let (Some(notes), Some(mark)) = (&mut self.region.notes, point.notes) {
            notes.take_back(mark);
        }
        self.notes.truncate(point.cell_notes);
        self.any = point.any;
    }

    pub fn limit(&self) -> f32 {
        self.region.limit()
    }

    /// Whether what does not fit can wait for the next area.
    pub fn can_wait(&self) -> bool {
        self.any || self.region.can_defer
    }

    /// The space after the last paragraph comes before whatever is next.
    pub fn end_paragraphs(&mut self) {
        if let Some(before) = self.before.take() {
            self.y += before.after;
        }
    }

    /// The block before was a table whose last row has to stay with what follows.
    pub fn keep_with_next(&mut self, keep: bool) {
        self.before = Some(Before {
            after: 0.0,
            auto_after: false,
            contextual: false,
            style: None,
            keep_next: keep,
            borders: Edges::default(),
            between: None,
            shade: None,
            indent: (0.0, 0.0),
            bottom: self.y,
        });
    }
}

/// Lines beside each other, as one step down the page.
struct Row {
    top: f32,
    height: f32,
    baseline: f32,
    lines: Vec<Line>,
    end: usize,
    ends_with: LineEnd,
    notes: Option<NoteMark>,
    cell_notes: usize,
}

impl Layouter {
    pub fn source_block(&mut self, source: &Source, index: usize) -> Option<Block> {
        match source {
            Source::Body => self.document.block(index),
            Source::List(blocks) => blocks.get(index).cloned(),
        }
    }

    /// Fill the area, starting at `cursor`.
    pub fn fill(&mut self, source: &Source, cursor: Cursor, region: &mut Region, context: &Context) -> Filled {
        self.depth += 1;
        let mut f = Filling::new(region, context);
        let (next, stop) = if self.depth <= MAX_DEPTH { self.fill_blocks(source, cursor, &mut f) } else { (cursor, Stop::End) };
        self.depth -= 1;
        let mut y = f.y;
        if let Some(before) = &f.before {
            let drops = stop == Stop::Full || stop == Stop::End && before.auto_after && !f.region.is_page;
            y += if drops { 0.0 } else { before.after };
        }
        Filled { next, stop, y, layers: f.layers, notes: f.notes, any: f.any }
    }

    fn fill_blocks(&mut self, source: &Source, mut cursor: Cursor, f: &mut Filling<'_>) -> (Cursor, Stop) {
        // Where the chain of blocks starts that have to stay with the next one.
        let mut chain: Option<Checkpoint> = None;
        while let Some(block) = self.source_block(source, cursor.block) {
            if !f.before.as_ref().is_some_and(|before| before.keep_next) {
                chain = None;
            }
            let here = f.checkpoint(&cursor);
            let start = chain.get_or_insert(here);
            let start = start.clone();
            let mut next = Cursor::block(cursor.block + 1);
            let mut ends_section = false;
            let progress = match block {
                Block::Paragraph(p) => {
                    let para = self.para(&p, f.context);
                    ends_section = para.ends_section;
                    if para.frame.is_some() && !f.region.in_frame {
                        self.frame(source, &para, &mut next, f)
                    } else {
                        self.paragraph(source, &para, &cursor, f)
                    }
                }
                Block::Table(table) => {
                    f.end_paragraphs();
                    self.table(&table, &cursor, f)
                }
            };
            match progress {
                Progress::Done => {}
                Progress::Stop(stop, at) => {
                    // The rest of the paragraph is only its mark: that stays here.
                    return (at, stop);
                }
                Progress::NoRoom => {
                    if start.any || f.region.can_defer {
                        f.back_to(&start);
                        return (start.cursor, Stop::Full);
                    }
                    return (cursor, Stop::Full);
                }
            }
            cursor = next;
            if ends_section && f.region.is_page {
                return (cursor, Stop::Section);
            }
        }
        (cursor, Stop::End)
    }

    fn paragraph(&mut self, source: &Source, para: &Rc<Para>, cursor: &Cursor, f: &mut Filling<'_>) -> Progress {
        if para.hidden {
            return Progress::Done;
        }
        let at_start = cursor.is_start();
        if para.page_break_before && at_start && f.region.is_page && f.can_wait() && !self.page_is_empty(f) {
            return Progress::Stop(Stop::Page, cursor.clone());
        }
        let top = f.y + if at_start { self.space_between(para, f) } else { 0.0 };
        let joined = at_start && f.before.as_ref().is_some_and(|before| is_same_box(before, para));
        let mut y = top;
        if joined {
            if let Some(between) = para.border_between {
                y += between.thickness() + between.space * 2.0;
            }
        } else if let Some(border) = para.borders.top {
            y += border.thickness() + border.space;
        }

        // Drawings first: the lines have to go around them.
        let from = para.text.position(cursor.at);
        let to = page_break_after(para, from);
        if let Err(stop) = self.anchors(para, from, to, y, f) {
            return Progress::Stop(stop, cursor.clone());
        }

        let notes_at_start = f.region.notes.as_ref().map(NoteSpace::mark);
        let cell_notes = f.notes.len();
        let (mut rows, mut y_next) = (Vec::<Row>::new(), y);
        let mut at = cursor.at;
        // A paragraph that is only the mark of a section break never starts a page of its own.
        let only_mark = para.ends_section && para.text.text().is_empty();
        let full = loop {
            let Some(row) = self.row(para, at, y_next, f) else { break false };
            let must = rows.is_empty() && (only_mark || !f.can_wait());
            let bottom = row.top + row.height;
            let fits = bottom <= f.limit() + EPSILON && self.notes_fit(para, at, row.end, bottom, must, f);
            if !fits && !must {
                break true;
            }
            (at, y_next) = (row.end, bottom);
            let ends_with = row.ends_with;
            rows.push(row);
            match ends_with {
                LineEnd::Wrapped | LineEnd::Break(BREAK_LINE) => {}
                LineEnd::Break(BREAK_CLEAR) => {
                    let below = f.region.floats.iter().filter(|float| float.rect.y < y_next).map(|float| float.rect.bottom());
                    y_next = below.fold(y_next, f32::max);
                }
                LineEnd::Break(_) if !f.region.is_page => {}
                _ => break false,
            }
        };
        if full {
            let keep = self.rows_to_keep(para, cursor.at, &rows, f);
            if keep < rows.len() {
                if let Some(row) = rows.get(keep) {
                    let (notes, count) = (row.notes, row.cell_notes);
                    if let (Some(space), Some(mark)) = (&mut f.region.notes, notes) {
                        space.take_back(mark);
                    }
                    f.notes.truncate(count);
                }
                rows.truncate(keep);
            }
            if rows.is_empty() {
                if let (Some(space), Some(mark)) = (&mut f.region.notes, notes_at_start) {
                    space.take_back(mark);
                }
                f.notes.truncate(cell_notes);
                return Progress::NoRoom;
            }
        }
        let (end, ends_with) = rows.last().map_or((at, LineEnd::Paragraph), |row| (row.end, row.ends_with));
        self.commit(source, para, cursor, top, joined, rows, f);
        match ends_with {
            LineEnd::Paragraph => Progress::Done,
            LineEnd::Break(number @ (BREAK_PAGE | BREAK_COLUMN)) if !full && f.region.is_page => {
                let stop = if number == BREAK_PAGE { Stop::Page } else { Stop::Column };
                let only_mark = para.text.position(end) >= para.text.text().len();
                if only_mark && !self.document.settings.split_pages_with_rules {
                    if para.ends_section {
                        return Progress::Done;
                    }
                    return Progress::Stop(stop, Cursor::block(cursor.block + 1));
                }
                Progress::Stop(stop, Cursor { block: cursor.block, at: end, table: None })
            }
            _ if full => Progress::Stop(Stop::Full, Cursor { block: cursor.block, at: end, table: None }),
            _ => Progress::Done,
        }
    }

    fn page_is_empty(&self, f: &Filling<'_>) -> bool {
        !f.any && !f.region.can_defer
    }

    /// Space between the last block and this paragraph.
    fn space_between(&self, para: &Para, f: &Filling<'_>) -> f32 {
        let Some(before) = &f.before else {
            // At the top of a page that follows a full one, the space is left out.
            let goes_on = f.region.goes_on && !f.any && f.region.is_page;
            let starts = !f.any && (!f.region.is_page || self.pages.is_empty());
            return if goes_on || starts && para.auto_space.0 { 0.0 } else { para.before };
        };
        let same_style = before.style == para.style;
        let after = if before.contextual && same_style { 0.0 } else { before.after };
        let space = if para.contextual && same_style { 0.0 } else { para.before };
        // As on web pages, the larger one counts, unless the file asks for the way of Word 97.
        if self.document.settings.no_html_spacing { after + space } else { after.max(space) }
    }

    /// How many of the lines that fit stay on this page.
    fn rows_to_keep(&self, para: &Para, from: usize, rows: &[Row], f: &Filling<'_>) -> usize {
        let mut keep = rows.len();
        if !f.can_wait() {
            return if para.widow_control && keep > 2 && self.one_line_left(para, rows, f) { keep - 1 } else { keep };
        }
        if para.keep_lines && from == 0 {
            return 0;
        }
        if para.widow_control {
            if keep > 0 && self.one_line_left(para, rows, f) {
                keep -= 1;
            }
            if from == 0 && keep < 2 {
                return 0;
            }
        }
        keep
    }

    fn one_line_left(&self, para: &Para, rows: &[Row], f: &Filling<'_>) -> bool {
        let Some(last) = rows.last().filter(|row| row.ends_with == LineEnd::Wrapped) else { return false };
        para.text.line(last.end, f.region.width).is_some_and(|line| line.ends_with == LineEnd::Paragraph)
    }

    /// The next line, or its parts on both sides of a drawing.
    fn row(&self, para: &Para, at: usize, y: f32, f: &Filling<'_>) -> Option<Row> {
        let region = &f.region;
        let mut top = y;
        let mut height = para.text.line(at, region.width)?.height;
        // The height of the line decides what it touches, and the other way round.
        for _ in 0..200 {
            let parts = if region.floats.is_empty() {
                Ok(vec![(region.x, region.x + region.width)])
            } else {
                free_parts(&region.floats, top, height, region.x, region.x + region.width)
            };
            let parts = match parts {
                Ok(parts) => parts,
                Err(next) => {
                    top = next;
                    continue;
                }
            };
            let mut lines = Vec::with_capacity(1);
            let mut next = at;
            let parts_in_order: Vec<_> =
                if para.text.props().rtl { parts.into_iter().rev().collect() } else { parts };
            for (left, right) in parts_in_order {
                let line = para.text.line_between(next, region.width, left - region.x, right - region.x)?;
                next = line.end;
                let goes_on = line.ends_with == LineEnd::Wrapped;
                lines.push(line);
                if !goes_on || next >= para.text.len() {
                    break;
                }
            }
            let tallest = lines.iter().map(|line| line.height).fold(0.0, f32::max);
            if tallest > height + 0.5 && !region.floats.is_empty() {
                height = tallest;
                continue;
            }
            let baseline = lines.iter().map(|line| line.baseline).fold(0.0, f32::max);
            let last = lines.last()?;
            return Some(Row {
                top,
                height: tallest,
                baseline,
                end: last.end,
                ends_with: last.ends_with,
                lines,
                notes: region.notes.as_ref().map(NoteSpace::mark),
                cell_notes: f.notes.len(),
            });
        }
        None
    }

    /// Make room for the footnotes of a line. `false`: there is not enough.
    fn notes_fit(&mut self, para: &Para, from: usize, to: usize, line: f32, must: bool, f: &mut Filling<'_>) -> bool {
        if para.marks.is_empty() {
            return true;
        }
        let (from, to) = (para.text.position(from), para.text.position(to));
        let last = to >= para.text.text().len();
        for (at, mark) in &para.marks {
            let Mark::Note { kind, id } = mark else { continue };
            if *at < from || *at >= to && !last {
                continue;
            }
            if *kind == NoteKind::Endnote {
                if !self.endnotes.contains(id) {
                    self.endnotes.push(*id);
                }
            } else if f.region.notes.is_none() {
                f.notes.push(*id);
            } else if !self.add_note(*id, Cursor::default(), line, must, f) {
                return false;
            }
        }
        true
    }

    /// Put a footnote below the others. `above` is where the text ends now.
    pub(super) fn add_note(&mut self, id: i32, cursor: Cursor, above: f32, must: bool, f: &mut Filling<'_>) -> bool {
        let (limit, x, width) = (f.region.limit(), f.region.x, f.region.width);
        let frames = f.region.frames;
        let Some(notes) = &mut f.region.notes else { return true };
        let separator = if notes.height == 0.0 { notes.separator } else { 0.0 };
        let room = limit - separator - above;
        // Later notes wait when an earlier one goes on on the next page.
        if room <= 0.0 || !notes.rest.is_empty() {
            if must || !notes.rest.is_empty() {
                notes.rest.push(NoteRest { id, cursor });
                return true;
            }
            return false;
        }
        let blocks = self.document.note(NoteKind::Footnote, id);
        let number = self.notes.text(NoteKind::Footnote, id, &self.section);
        let context = Context { note: Some(number.into()), ..Context { table: None, back: None, ..f.context.clone() } };
        let mut region = Region { x, width, top: 0.0, bottom: room, frames, can_defer: !must, ..Region::default() };
        let filled = self.fill(&Source::List(blocks), cursor.clone(), &mut region, &context);
        let Some(notes) = &mut f.region.notes else { return true };
        if !filled.any && filled.stop == Stop::Full {
            if must {
                notes.rest.push(NoteRest { id, cursor });
            }
            return must;
        }
        let mut layers = filled.layers;
        layers.shift(0.0, notes.height + separator);
        notes.layers.append(layers);
        notes.height += separator + filled.y;
        if filled.stop == Stop::Full {
            notes.rest.push(NoteRest { id, cursor: filled.next });
        }
        true
    }

    /// Put the drawings of a part of the paragraph on the page.
    fn anchors(&mut self, para: &Para, from: usize, to: usize, y: f32, f: &mut Filling<'_>) -> Result<(), Stop> {
        for (at, mark) in &para.marks {
            let Mark::Anchor(anchor) = mark else { continue };
            if *at < from || *at >= to {
                continue;
            }
            let frames = Frames {
                paragraph: y,
                column: Rect::new(f.region.x, f.region.top, f.region.width, 0.0),
                ..f.region.frames
            };
            let rect = frames.anchor(anchor);
            let id = Rc::as_ptr(anchor) as usize;
            let float = Float::of_anchor(anchor, id, rect);
            let item = Item::Drawing { anchor: anchor.clone(), rect };
            if anchor.behind {
                f.layers.behind.push((anchor.order, item));
            } else {
                f.layers.front.push((anchor.order, item));
            }
            let Some(float) = float else { continue };
            let known = f.region.floats.iter().position(|other| other.id == id);
            let above = float.rect.y < y - 1.0 && float.rect.bottom() > f.region.top && f.any;
            match known {
                Some(known) => f.region.floats[known] = float,
                None => {
                    f.region.floats.push(float);
                    if above && f.region.is_page && !f.region.known.contains(&id) && f.region.known.len() < 20 {
                        f.region.known.push(id);
                        return Err(Stop::Again);
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn commit(
        &mut self,
        source: &Source,
        para: &Rc<Para>,
        cursor: &Cursor,
        top: f32,
        joined: bool,
        rows: Vec<Row>,
        f: &mut Filling,
    ) {
        let region = &f.region;
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return };
        let text_top = first.top;
        let text_bottom = last.top + last.height;
        let is_end = last.ends_with == LineEnd::Paragraph;
        let borders = para.borders;
        let hang = para.first_line.min(0.0);
        let reach = |border: Option<Border>| border.map_or(0.0, |b| b.space + b.thickness() / 2.0);
        let (left, right) = (
            region.x + para.indent.0 + if para.text.props().rtl { 0.0 } else { hang } - reach(borders.left),
            region.x + region.width - para.indent.1 - if para.text.props().rtl { hang } else { 0.0 } + reach(borders.right),
        );
        let has_border = borders != Edges::default();
        // Boxes of paragraphs that look the same are one box.
        let goes_on = is_end && (has_border || para.shade.is_some()) && self.next_is_same_box(source, cursor.block, para, f);
        let is_first = cursor.at == 0 && !joined;
        let box_top = if joined {
            f.before.as_ref().map_or(top, |before| before.bottom)
        } else {
            text_top - borders.top.map_or(0.0, |b| b.space + b.thickness())
        };
        let mut bottom = text_bottom;
        if is_end && !goes_on {
            bottom += borders.bottom.map_or(0.0, |b| b.space + b.thickness());
        }
        if let Some(shade) = para.shade {
            let box_top = if joined || !is_first { box_top } else { box_top.max(top) };
            f.layers.main.push(Item::Fill(Rect::new(left, box_top, right - left, bottom - box_top), shade));
        }
        let back = para.shade.or(f.context.back);
        let (x, width) = (region.x, region.width);
        for position in &para.bars {
            let border = Border { style: crate::props::LineStyle::Single, width: 0.75, space: 0.0, color: None };
            let (from, to) = (Point { x: x + position, y: text_top }, Point { x: x + position, y: text_bottom });
            f.layers.main.push(Item::Border { from, to, border });
        }
        for row in rows {
            for line in row.lines {
                let text = TextLine { para: para.clone(), line, x, y: row.top, width, baseline: row.baseline, back };
                f.layers.main.push(Item::Text(text));
            }
        }
        let mut edge = |border: Option<Border>, x1: f32, y1: f32, x2: f32, y2: f32| {
            if let Some(border) = border {
                f.layers.main.push(Item::Border { from: Point { x: x1, y: y1 }, to: Point { x: x2, y: y2 }, border });
            }
        };
        let half = |border: Option<Border>| border.map_or(0.0, |b| b.thickness() / 2.0);
        edge(borders.left, left, box_top, left, bottom);
        edge(borders.right, right, box_top, right, bottom);
        if is_first {
            edge(borders.top, left, box_top + half(borders.top), right, box_top + half(borders.top));
        } else if joined {
            let middle = (box_top + text_top) / 2.0;
            edge(para.border_between, left, middle, right, middle);
        }
        if is_end && !goes_on {
            edge(borders.bottom, left, bottom - half(borders.bottom), right, bottom - half(borders.bottom));
        }
        f.any = true;
        f.y = bottom;
        f.before = Some(Before {
            after: if is_end { para.after } else { 0.0 },
            auto_after: para.auto_space.1,
            contextual: para.contextual,
            style: para.style.clone(),
            keep_next: para.keep_next && is_end,
            borders,
            between: para.border_between,
            shade: para.shade,
            indent: para.indent,
            bottom,
        });
    }

    fn next_is_same_box(&mut self, source: &Source, block: usize, para: &Para, f: &Filling<'_>) -> bool {
        let Some(Block::Paragraph(next)) = self.source_block(source, block + 1) else { return false };
        let next = self.para(&next, f.context);
        let same_borders = next.borders == para.borders && next.indent == para.indent;
        same_borders && next.shade == para.shade && !next.hidden && next.frame == para.frame && !next.page_break_before
    }

    /// Paragraphs in a frame, and dropped capitals: they stand beside the text.
    fn frame(&mut self, source: &Source, para: &Rc<Para>, next: &mut Cursor, f: &mut Filling<'_>) -> Progress {
        let Some(frame) = para.frame else { return Progress::Done };
        let first = next.block - 1;
        let mut blocks = Vec::new();
        let mut widest = 0.0f32;
        while let Some(block @ Block::Paragraph(_)) = self.source_block(source, first + blocks.len()) {
            let Block::Paragraph(p) = &block else { break };
            let para = self.para(p, f.context);
            if para.frame != Some(frame) || blocks.len() >= 1000 {
                break;
            }
            widest = widest.max(para.text.widths().0);
            let ends_section = para.ends_section;
            blocks.push(block);
            if ends_section {
                break;
            }
        }
        *next = Cursor::block(first + blocks.len());
        let width = frame.width.filter(|w| *w > 0.0).unwrap_or(widest + 0.1).min(f.region.frames.page.width.max(20.0));
        let mut region = Region {
            width,
            bottom: f32::MAX,
            frames: f.region.frames,
            in_frame: true,
            ..Region::default()
        };
        let filled = self.fill(&Source::List(Rc::new(blocks)), Cursor::default(), &mut region, f.context);
        let height = match frame.height {
            Some(crate::props::RowHeight::Exactly(height)) => height,
            Some(crate::props::RowHeight::AtLeast(height)) => height.max(filled.y),
            None => filled.y,
        };
        let top = f.y + f.before.as_ref().map_or(0.0, |before| before.after);
        let mut rect = if frame.drop > 0 {
            let x = if frame.drop_in_margin { f.region.x - width - frame.space_x } else { f.region.x };
            Rect::new(x, top, width, height)
        } else {
            let frames = Frames {
                paragraph: top,
                column: Rect::new(f.region.x, f.region.top, f.region.width, 0.0),
                ..f.region.frames
            };
            frames.rect((frame.x, frame.from_x), (frame.y, frame.from_y), width, height)
        };
        if rect.bottom() > f.limit() && rect.y >= top - 0.1 && f.can_wait() && frame.drop > 0 {
            return Progress::NoRoom;
        }
        rect.x = rect.x.max(0.0);
        let mut layers = filled.layers;
        layers.shift(rect.x, rect.y);
        f.layers.append(layers);
        f.any = true;
        let space = Edges { top: frame.space_y, right: frame.space_x, bottom: frame.space_y, left: frame.space_x };
        if !(frame.drop > 0 && frame.drop_in_margin) {
            f.region.floats.push(Float {
                id: Rc::as_ptr(para) as usize,
                rect: super::floats::grown(rect, space),
                side: crate::model::WrapSide::Both,
                whole_width: !frame.wrap && frame.drop == 0,
                outline: Vec::new(),
            });
        }
        Progress::Done
    }
}

/// Deeper nesting of cells, frames and notes is not laid out.
const MAX_DEPTH: u32 = 20;

fn is_same_box(before: &Before, para: &Para) -> bool {
    (before.borders != Edges::default() || before.shade.is_some())
        && before.borders == para.borders
        && before.between == para.border_between
        && before.indent == para.indent
        && before.shade == para.shade
}

/// Position of the first page break of the paragraph behind `from`.
fn page_break_after(para: &Para, from: usize) -> usize {
    para.page_breaks.iter().copied().find(|at| *at >= from).map_or(usize::MAX, |at| at + 1)
}
