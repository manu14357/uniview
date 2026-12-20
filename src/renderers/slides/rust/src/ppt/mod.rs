//! `.ppt` and `.pps`: presentations of PowerPoint 97 to 2003 ([MS-PPT]).

use std::rc::Rc;

use uniview_cfb::{CompoundFile, Properties};
use uniview_drawing::data::Data;
use uniview_drawing::escher::{PictureStore, Record};
use uniview_drawing::media::{Media, PictureFile};
use uniview_drawing::{List, Rect};
use uniview_opc::relationships::is_safe_link;
use uniview_text::Fonts;

use self::file::{kind, utf16, Streams, TOO_OLD};
use self::style::UNIT;
use crate::deck::{tidy, Info};

mod date;
mod file;
mod slide;
mod style;
mod text;

/// More slides than this are not shown: the file is broken or a trap.
const MOST_SLIDES: usize = 20_000;

/// A slide, a master or a page of notes in the lists of the document.
#[derive(Clone, Copy, Debug)]
struct Entry {
    object: u32,
    id: u32,
}

pub struct Ppt {
    streams: Streams,
    media: Media,
    pictures: PictureStore,
    slides: Vec<Entry>,
    masters: Vec<Entry>,
    notes: Vec<Entry>,
    fonts: Vec<String>,
    /// Where the links of the document lead, by number.
    links: Vec<(u32, Rc<str>)>,
    page: Rect,
    first_number: u32,
    /// Title slides have no number, date and footer.
    plain_titles: bool,
    title: String,
    author: String,
}

impl Ppt {
    /// Why this cannot be opened, if it is a presentation from before 1997.
    pub fn too_old(file: &CompoundFile<Vec<u8>>) -> Option<String> {
        file.read("PP40").is_ok().then(|| TOO_OLD.into())
    }

    pub fn open(file: &CompoundFile<Vec<u8>>, password: Option<&str>) -> Result<Self, String> {
        let streams = Streams::open(file, password)?;
        let properties = Properties::read(file);
        let text = |value: Option<String>| tidy(value.as_deref().unwrap_or(""));
        let mut deck = Self {
            streams,
            media: Media::default(),
            pictures: PictureStore::default(),
            slides: Vec::new(),
            masters: Vec::new(),
            notes: Vec::new(),
            fonts: Vec::new(),
            links: Vec::new(),
            page: Rect::new(0.0, 0.0, 960.0, 720.0),
            first_number: 1,
            plain_titles: false,
            title: text(properties.title),
            author: text(properties.author),
        };
        deck.read_document();
        let loose = |kind| {
            let numbers = deck.streams.loose(kind).into_iter().take(MOST_SLIDES);
            numbers.map(|object| Entry { object, id: object }).collect()
        };
        if deck.slides.is_empty() {
            (deck.slides, deck.masters) = (loose(kind::SLIDE), loose(kind::MAIN_MASTER));
        }
        if deck.slides.is_empty() {
            return Err("[empty] This presentation has no slides.".into());
        }
        Ok(deck)
    }

    fn read_document(&mut self) {
        let Some(document) = self.streams.document() else { return };
        let mut lists = [Vec::new(), Vec::new(), Vec::new()];
        let mut links = Vec::new();
        for record in document.children() {
            match record.kind {
                kind::DOCUMENT_ATOM => {
                    let side = |at| record.data.i32(at) as f32 * UNIT;
                    let (width, height) = (side(0), side(4));
                    if (1.0..=20_000.0).contains(&width) && (1.0..=20_000.0).contains(&height) {
                        self.page = Rect::new(0.0, 0.0, width, height);
                    }
                    self.first_number = u32::from(record.data.u16(32));
                    self.plain_titles = record.data.u8(37) != 0;
                }
                kind::ENVIRONMENT => {
                    let list = record.child(kind::FONTS);
                    let fonts = list.iter().flat_map(Record::children).filter(|font| font.kind == kind::FONT);
                    let name = |font: Record| utf16(Data(font.data.part(0, 64))).split('\0').next().unwrap_or("").to_string();
                    self.fonts = fonts.map(name).collect();
                }
                kind::DRAWING_GROUP => {
                    if let Some(group) = record.child(0xF000) {
                        self.pictures = PictureStore::read(group.data);
                    }
                }
                kind::SLIDE_LIST => {
                    let Some(list) = lists.get_mut(usize::from(record.instance)) else { continue };
                    let entries = record.children().filter(|entry| entry.kind == kind::SLIDE_PERSIST);
                    list.extend(entries.take(MOST_SLIDES).map(|entry| Entry { object: entry.data.u32(0), id: entry.data.u32(12) }));
                }
                kind::EXTERNAL_OBJECTS => {
                    for link in record.children().filter(|object| object.kind == kind::HYPERLINK) {
                        let number = link.child(kind::HYPERLINK_ATOM).map_or(0, |atom| atom.data.u32(0));
                        let text = |instance| {
                            let found = link.children().find(|text| text.kind == kind::STRING && text.instance == instance)?;
                            Some(utf16(found.data))
                        };
                        links.push((number, text(1), text(3)));
                    }
                }
                _ => {}
            }
        }
        let [slides, masters, notes] = lists;
        let is_there = |entry: &Entry| self.streams.object(entry.object).is_some_and(|record| record.kind == kind::SLIDE);
        self.slides = slides.into_iter().filter(is_there).collect();
        (self.masters, self.notes) = (masters, notes);
        self.links = links.into_iter().filter_map(|(number, to, place)| Some((number, self.address(to, place)?))).collect();
    }

    /// A web address, or a slide of this presentation: "256,1,Its title".
    fn address(&self, to: Option<String>, place: Option<String>) -> Option<Rc<str>> {
        if let Some(to) = to.filter(|to| !to.is_empty()) {
            let whole = match place.filter(|place| !place.is_empty() && !to.contains('#')) {
                Some(place) => format!("{to}#{place}"),
                None => to,
            };
            return is_safe_link(&whole).then(|| whole.into());
        }
        let id: u32 = place?.split(',').next()?.trim().parse().ok()?;
        let index = self.slides.iter().position(|slide| slide.id == id)?;
        Some(format!("#{index}").into())
    }

    fn master(&self, id: u32) -> Option<Record<'_>> {
        let entry = self.masters.iter().find(|master| master.id == id).or(self.masters.first())?;
        self.streams.object(entry.object)
    }

    pub fn info(&self) -> Info {
        Info {
            slides: self.slides.len(),
            width: self.page.width,
            height: self.page.height,
            title: self.title.clone(),
            author: self.author.clone(),
        }
    }

    pub fn slide(&self, index: usize, fonts: &mut Fonts) -> List {
        slide::draw(self, index, fonts).unwrap_or_default()
    }

    pub fn notes(&self, index: usize) -> String {
        slide::notes(self, index).unwrap_or_default()
    }

    pub fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.media.file(None, number)
    }
}
