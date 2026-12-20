//! Lays a document out on pages, one after the other.

mod cascade;
mod floats;
mod flow;
mod grid;
pub mod item;
pub mod math;
pub mod para;
mod page;
mod table;

pub use flow::{Cursor, Region, Source};
pub use page::Page;

use crate::document::Document;
use crate::model::{Block, LineNumbers, NoteRestart, Paragraph, Section, Table};
use cascade::Cascade;
use grid::{Grid, TableStyles};
use item::{Item, Layers};
use para::{Context, Mark, NoteNumbers, Para, ParaMaker};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use uniview_text::Fonts;

/// Where the program that saved the file started a page, in the pages made here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedBreak {
    pub page: usize,
    /// Lines of the page that come before it: 0 if the page starts there here too.
    pub above: usize,
    /// Lines that come after it.
    pub below: usize,
}

pub struct Layouter {
    pub document: Document,
    pub fonts: Fonts,
    pub pages: Vec<Page>,
    /// Number of pages, as long as it is not known: what the file says.
    total: u32,
    rest: page::Rest,
    stuck: u32,
    section: Rc<Section>,
    cascade: Cascade,
    table_styles: TableStyles,
    notes: NoteNumbers,
    /// In the order in which the text refers to them.
    endnotes: Vec<i32>,
    /// Paragraphs of the current page: one that moves to the next page or is
    /// measured before it is placed is not made again.
    /// What they were made from is kept with them, so that its address stays its own.
    paragraphs: HashMap<ParaKey, (Rc<Paragraph>, Rc<Para>)>,
    grids: HashMap<(usize, u32), (Rc<Table>, Rc<Grid>)>,
    depth: u32,
    line_number: u32,
}

/// The paragraph, the part of the table style, and the background around it.
type ParaKey = (usize, usize, u32);

impl Layouter {
    pub fn new(document: Document, fonts: Fonts) -> Layouter {
        let total = document.saved_pages.unwrap_or(1);
        Layouter {
            document,
            fonts,
            pages: Vec::new(),
            total,
            rest: page::Rest::default(),
            stuck: 0,
            section: Rc::new(Section::default().with_columns()),
            cascade: Cascade::default(),
            table_styles: TableStyles::default(),
            notes: NoteNumbers::default(),
            endnotes: Vec::new(),
            paragraphs: HashMap::new(),
            grids: HashMap::new(),
            depth: 0,
            line_number: 0,
        }
    }

    /// The paragraph in fonts, made once per page.
    pub fn para(&mut self, p: &Rc<Paragraph>, context: &Context) -> Rc<Para> {
        let table = context.table.as_ref().map_or(0, |table| Rc::as_ptr(table) as usize);
        let back = context.back.map_or(0, |c| 1 << 24 | u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2));
        let key = (Rc::as_ptr(p) as usize, table, back);
        if let Some((_, para)) = self.paragraphs.get(&key) {
            return para.clone();
        }
        let section = self.section.clone();
        let mut maker = ParaMaker {
            document: &self.document,
            fonts: &mut self.fonts,
            cascade: &mut self.cascade,
            notes: &mut self.notes,
            section: &section,
        };
        let mut para = maker.make(p, context);
        if para.says_total {
            para.origin = Some((p.clone(), context.clone()));
        }
        let para = Rc::new(para);
        // Headers are made for every page, with its number.
        if !para.says_page && !para.says_total {
            self.paragraphs.insert(key, (p.clone(), para.clone()));
        }
        para
    }

    /// The next page starts without what was kept for this one. Only the paragraph
    /// that goes on there is kept: one of many pages would be made again for each.
    pub fn forget_paragraphs(&mut self) {
        let next = &self.rest.cursor;
        let goes_on = if next.at > 0 && !self.is_done() { self.document.block(next.block) } else { None };
        match goes_on {
            Some(Block::Paragraph(p)) => self.paragraphs.retain(|_, (known, _)| Rc::ptr_eq(known, &p)),
            _ => self.paragraphs.clear(),
        }
        if self.grids.len() > 64 {
            self.grids.clear();
        }
    }

    /// Now the number of pages is known: write it where the text says it.
    fn correct_totals(&mut self) {
        let total = self.pages.len() as i64;
        self.total = total as u32;
        let mut by_section: HashMap<usize, i64> = HashMap::new();
        self.pages.iter().for_each(|page| *by_section.entry(page.section).or_default() += 1);
        let mut pages = std::mem::take(&mut self.pages);
        for page in &mut pages {
            let section_pages = by_section.get(&page.section).copied().unwrap_or(1);
            let changed = page.numbers.pages != total || page.numbers.section_pages != section_pages;
            (page.numbers.pages, page.numbers.section_pages) = (total, section_pages);
            if changed {
                let numbers = (total, section_pages);
                let corrected = self.correct(&mut page.furniture, numbers) | self.correct(&mut page.body, numbers);
                page.version += u32::from(corrected);
            }
        }
        self.pages = pages;
    }

    fn correct(&mut self, layers: &mut Layers, numbers: (i64, i64)) -> bool {
        let Layers { behind, main, front } = layers;
        let items = main.iter_mut().chain(behind.iter_mut().chain(front).map(|(_, item)| item));
        items.fold(false, |any, item| self.correct_item(item, numbers) | any)
    }

    fn correct_item(&mut self, item: &mut Item, (pages, section_pages): (i64, i64)) -> bool {
        match item {
            Item::Group { items, .. } => {
                items.iter_mut().fold(false, |any, item| self.correct_item(item, (pages, section_pages)) | any)
            }
            // A longer number may change where lines end, so only single lines are done again.
            Item::Text(text) if text.para.says_total && text.line.start == 0 && text.line.end == text.para.text.len() => {
                let Some((p, mut context)) = text.para.origin.clone() else { return false };
                (context.numbers.pages, context.numbers.section_pages) = (pages, section_pages);
                let para = self.para(&p, &context);
                let Some(line) = para.text.line(0, text.width) else { return false };
                (text.line, text.para) = (line, para);
                true
            }
            _ => false,
        }
    }

    /// Numbers in the margin, beside the lines of the text.
    fn number_lines(&mut self, numbers: &LineNumbers, section_starts: bool, layers: &mut Layers) {
        if numbers.restart == NoteRestart::Page || section_starts && numbers.restart == NoteRestart::Section || self.line_number == 0 {
            self.line_number = numbers.start;
        }
        let font = self.fonts.font("Times New Roman", false, false);
        let mut found = Vec::new();
        for item in &layers.main {
            let Item::Text(text) = item else { continue };
            if text.para.no_line_number {
                continue;
            }
            if numbers.every > 0 && self.line_number % numbers.every == 0 {
                found.push((self.line_number, text.x - numbers.distance, text.y, text.baseline));
            }
            self.line_number += 1;
        }
        for (number, right, y, baseline) in found {
            let shown = number.to_string();
            let width = self.fonts.text_width(font, 10.0, &shown);
            layers.main.push(Item::Label { text: shown, font, size: 10.0, x: right - width, baseline: y + baseline, width });
        }
    }

    /// For measuring how close the layout is to that of the program that saved the file.
    pub fn saved_breaks(&self) -> Vec<SavedBreak> {
        /// Top and bottom of a line, and what tells it from all others.
        type Seen = (f32, f32, (*const para::Para, usize));
        fn look(items: &[Item], down: f32, lines: &mut Vec<Seen>, found: &mut Vec<f32>) {
            for item in items {
                match item {
                    Item::Group { matrix, items, .. } => look(items, down + matrix.f, lines, found),
                    Item::Text(text) => {
                        let para = &text.para;
                        let (from, to) = (para.text.position(text.line.start), para.text.position(text.line.end));
                        let last = text.line.end >= para.text.len();
                        let top = down + text.y;
                        let here = |at: usize| at >= from && (at < to || last);
                        found.extend(para.marks.iter().filter(|(at, mark)| matches!(mark, Mark::SavedPage) && here(*at)).map(|_| top));
                        lines.push((top, top + text.line.height, (Rc::as_ptr(para), text.line.start)));
                    }
                    _ => {}
                }
            }
        }
        let mut breaks = Vec::new();
        let mut earlier = HashSet::new();
        for (page, laid_out) in self.pages.iter().enumerate() {
            let (mut lines, mut found) = (Vec::new(), Vec::new());
            look(&laid_out.body.main, 0.0, &mut lines, &mut found);
            // Every cell of a split row has its own mark, and the header rows
            // that a table repeats stand above it.
            lines.retain(|(_, _, line)| !earlier.contains(line));
            breaks.extend(found.into_iter().map(|top| {
                let above = lines.iter().filter(|(_, bottom, _)| *bottom <= top + 0.5).count();
                SavedBreak { page, above, below: lines.len() - above }
            }));
            earlier.extend(lines.into_iter().map(|(_, _, line)| line));
        }
        breaks
    }
}
