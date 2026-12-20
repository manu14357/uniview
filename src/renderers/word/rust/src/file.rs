//! An open document, whatever kind of file it came from.

use crate::document::Document;
use crate::draw::{self, Shared};
use crate::layout::item::Item;
use crate::layout::para::Mark;
use crate::layout::{Layouter, SavedBreak};
use crate::{doc, docx, rtf};
use uniview_cfb::{decrypt_office, is_compound_file, CompoundFile, Kind, Properties};
use uniview_drawing::media::PictureFile;
use uniview_drawing::Encoded;
use uniview_opc::Package;
use uniview_text::{FixedWidths, Fonts};

/// CSS pixels in a point.
const PX: f32 = 96.0 / 72.0;

const OTHER_KIND: &str =
    "[unsupported] This file is not a Word document, although its name says so. Rename it to what it is, and open it again.";

/// Size of a page in CSS pixels, and how often it changed after it was made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageInfo {
    pub width: f32,
    pub height: f32,
    pub version: u32,
}

pub struct WordFile {
    pub title: String,
    pub author: String,
    pub(crate) layouter: Layouter,
    shared: Shared,
    /// Pages whose bookmarks are known.
    scanned: usize,
    /// Pages that were drawn while one of their links led to a page that was
    /// not made yet.
    open_links: Vec<usize>,
}

impl WordFile {
    /// Open a file. Errors are `[code] Message for a person.`
    pub fn open(bytes: Vec<u8>, password: Option<&str>) -> Result<Self, String> {
        if is_compound_file(&bytes) {
            return Self::open_compound(bytes, password);
        }
        if rtf::is_rtf(&bytes) {
            let rtf = rtf::open(&bytes);
            return Ok(Self::new(rtf.document, Some(rtf.title), Some(rtf.author)));
        }
        let package = Package::open(bytes)?;
        let properties = package.properties();
        let document = docx::open(package)?;
        Ok(Self::new(document, properties.title, properties.author))
    }

    fn open_compound(bytes: Vec<u8>, password: Option<&str>) -> Result<Self, String> {
        let file = CompoundFile::open(bytes).map_err(|error| error.to_string())?;
        match Kind::of(&file) {
            Kind::Protected => {
                let open = decrypt_office(&file, password).map_err(|error| error.to_string())?;
                Self::open(open, None)
            }
            Kind::RightsManaged => {
                Err("[password] This file is protected by the rights management of an organisation. Open it in Word.".into())
            }
            Kind::Word => {
                let mut document = doc::open(&file, password)?;
                let properties = Properties::read(&file);
                document.saved_pages = properties.pages;
                Ok(Self::new(document, properties.title, properties.author))
            }
            _ => Err(OTHER_KIND.into()),
        }
    }

    fn new(document: Document, title: Option<String>, author: Option<String>) -> Self {
        // The real fonts are lent for every call: all documents share them.
        let layouter = Layouter::new(document, Fonts::new(Box::new(FixedWidths)));
        WordFile {
            title: title.unwrap_or_default(),
            author: author.unwrap_or_default(),
            layouter,
            shared: Shared::default(),
            scanned: 0,
            open_links: Vec::new(),
        }
    }

    fn with_fonts<T>(&mut self, fonts: &mut Fonts, work: impl FnOnce(&mut Self) -> T) -> T {
        std::mem::swap(&mut self.layouter.fonts, fonts);
        let result = work(self);
        std::mem::swap(&mut self.layouter.fonts, fonts);
        result
    }

    /// Lay out one more page. `false`: all pages are there.
    pub fn next_page(&mut self, fonts: &mut Fonts) -> bool {
        let more = self.with_fonts(fonts, |file| file.layouter.next_page());
        self.find_bookmarks();
        if self.layouter.is_done() {
            for index in self.open_links.drain(..) {
                if let Some(page) = self.layouter.pages.get_mut(index) {
                    page.version += 1;
                }
            }
        }
        more
    }

    pub fn is_done(&self) -> bool {
        self.layouter.is_done()
    }

    pub fn page_count(&self) -> usize {
        self.layouter.pages.len()
    }

    /// The pages from `first` on.
    pub fn pages(&self, first: usize) -> impl Iterator<Item = PageInfo> + '_ {
        self.layouter.pages.iter().skip(first).map(|page| PageInfo {
            width: page.width * PX,
            height: page.height * PX,
            version: page.version,
        })
    }

    /// How many pages the program counted that saved the file.
    pub fn saved_pages(&self) -> Option<u32> {
        self.layouter.document.saved_pages
    }

    /// Where the program that saved the file started pages.
    pub fn saved_breaks(&self) -> Vec<SavedBreak> {
        self.layouter.saved_breaks()
    }

    fn find_bookmarks(&mut self) {
        let Shared { bookmarks, .. } = &mut self.shared;
        for (index, page) in self.layouter.pages.iter().enumerate().skip(self.scanned) {
            each_text(&page.body.main, &mut |text| {
                let para = &text.para;
                if para.marks.is_empty() {
                    return;
                }
                let (from, to) = (para.text.position(text.line.start), para.text.position(text.line.end));
                let last = text.line.end >= para.text.len();
                for (at, mark) in &para.marks {
                    if let Mark::Bookmark(name) = mark {
                        if *at >= from && (*at < to || last) {
                            bookmarks.entry(name.clone()).or_insert(index);
                        }
                    }
                }
            });
        }
        self.scanned = self.layouter.pages.len();
    }

    /// Everything on a page that was laid out, ready to be painted.
    pub fn draw(&mut self, index: usize, fonts: &mut Fonts) -> Encoded {
        if index >= self.layouter.pages.len() {
            return Encoded::default();
        }
        self.with_fonts(fonts, |file| {
            // Drawing lays out text boxes, for which the layout is borrowed.
            let pages = std::mem::take(&mut file.layouter.pages);
            let (list, has_open_links) = draw::page(&mut file.layouter, &mut file.shared, &pages[index]);
            file.layouter.pages = pages;
            if has_open_links && !file.layouter.is_done() {
                file.open_links.push(index);
            }
            list
        })
    }

    pub fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.shared.pictures.media.file(self.layouter.document.package(), number)
    }
}

fn each_text(items: &[Item], found: &mut impl FnMut(&crate::layout::item::TextLine)) {
    for item in items {
        match item {
            Item::Text(text) => found(text),
            Item::Group { items, .. } => each_text(items, found),
            _ => {}
        }
    }
}
