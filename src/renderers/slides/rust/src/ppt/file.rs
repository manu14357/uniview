//! The container of a `.ppt`: a stream of records, and a list of where the
//! newest version of each slide, master and so on is in it.

use std::collections::HashMap;

use uniview_cfb::{BinaryKey, CompoundFile};
use uniview_drawing::data::Data;
use uniview_drawing::escher::Record;

/// Records by their kind.
pub mod kind {
    pub const DOCUMENT: u16 = 0x03E8;
    pub const DOCUMENT_ATOM: u16 = 0x03E9;
    pub const SLIDE: u16 = 0x03EE;
    pub const SLIDE_ATOM: u16 = 0x03EF;
    pub const NOTES: u16 = 0x03F0;
    pub const ENVIRONMENT: u16 = 0x03F2;
    pub const SLIDE_PERSIST: u16 = 0x03F3;
    pub const MAIN_MASTER: u16 = 0x03F8;
    pub const EXTERNAL_OBJECTS: u16 = 0x0409;
    pub const DRAWING_GROUP: u16 = 0x040B;
    pub const DRAWING: u16 = 0x040C;
    pub const FONTS: u16 = 0x07D5;
    pub const INFO_LIST: u16 = 0x07D0;
    pub const COLOR_SCHEME: u16 = 0x07F0;
    pub const OBJECT_REFERENCE: u16 = 0x0BC1;
    pub const PLACEHOLDER: u16 = 0x0BC3;
    pub const OUTLINE_TEXT: u16 = 0x0F9E;
    pub const TEXT_HEADER: u16 = 0x0F9F;
    pub const TEXT_CHARS: u16 = 0x0FA0;
    pub const TEXT_STYLE: u16 = 0x0FA1;
    pub const MASTER_STYLE: u16 = 0x0FA3;
    pub const USUAL_CHARS: u16 = 0x0FA4;
    pub const USUAL_PARAGRAPH: u16 = 0x0FA5;
    pub const TEXT_RULER: u16 = 0x0FA6;
    pub const TEXT_BYTES: u16 = 0x0FA8;
    pub const TEXT_STYLE_9: u16 = 0x0FAC;
    pub const OUTLINE_STYLE_9: u16 = 0x0FAE;
    pub const OUTLINE_HEAD_9: u16 = 0x0FAF;
    pub const FONT: u16 = 0x0FB7;
    pub const STRING: u16 = 0x0FBA;
    pub const HYPERLINK_ATOM: u16 = 0x0FD3;
    pub const HYPERLINK: u16 = 0x0FD7;
    pub const SLIDE_NUMBER: u16 = 0x0FD8;
    pub const HEADERS: u16 = 0x0FD9;
    pub const HEADERS_ATOM: u16 = 0x0FDA;
    pub const LINK_RANGE: u16 = 0x0FDF;
    pub const SLIDE_LIST: u16 = 0x0FF0;
    pub const LINK: u16 = 0x0FF2;
    pub const LINK_ATOM: u16 = 0x0FF3;
    pub const EDIT: u16 = 0x0FF5;
    pub const DATE: u16 = 0x0FF7;
    pub const USER_DATE: u16 = 0x0FF8;
    pub const HEADER: u16 = 0x0FF9;
    pub const FOOTER: u16 = 0x0FFA;
    pub const FORMATTED_DATE: u16 = 0x1015;
    pub const TAGS: u16 = 0x1388;
    pub const TAG: u16 = 0x138A;
    pub const TAG_DATA: u16 = 0x138B;
    pub const DIRECTORY: u16 = 0x1772;
    pub const PROTECTION: u16 = 0x2F14;
}

const DAMAGED: &str = "[damaged] This presentation is damaged and cannot be read. Try to get a fresh copy of it.";
const TOO_OLD: &str =
    "[unsupported] This presentation was made with PowerPoint 95 or older. Save it as .pptx in a newer PowerPoint and open that.";

/// A file is saved quickly by adding what changed: this many times at most.
const MOST_EDITS: usize = 10_000;
/// More slides, masters and so on are not in any presentation.
const MOST_OBJECTS: usize = 1 << 20;

/// The streams of a presentation, without protection.
pub struct Streams {
    main: Vec<u8>,
    pub pictures: Vec<u8>,
    /// Where each object is in the main stream.
    places: HashMap<u32, usize>,
    document: u32,
}

impl Streams {
    pub fn open(file: &CompoundFile<Vec<u8>>, password: Option<&str>) -> Result<Self, String> {
        // Files for PowerPoint 95 and 97 at once have the new one in a folder.
        let read = |name: &str| file.read(&format!("PP97_DUALSTORAGE/{name}")).or_else(|_| file.read(name)).ok();
        let Some(main) = read("PowerPoint Document").map(|main| main.into_owned()) else { return Err(DAMAGED.into()) };
        let pictures = read("Pictures").map(|pictures| pictures.into_owned()).unwrap_or_default();
        let current = read("Current User").unwrap_or_default();
        if main.is_empty() {
            return Err(DAMAGED.into());
        }
        let mut streams = Self { main, pictures, places: HashMap::new(), document: 0 };
        let newest = Data(&current).u32(16) as usize;
        let key = match streams.directory(newest) {
            Some(protection) => streams.key(protection, password)?,
            None => None,
        };
        if let Some(key) = key {
            streams.decrypt(&key);
        }
        if streams.document().is_none() && !streams.search() {
            return Err(if file.has("PP40") || streams.main.len() < 64 { TOO_OLD } else { DAMAGED }.into());
        }
        Ok(streams)
    }

    /// Read where everything is, the newest edit first. Gives the number of the
    /// object that says how the file is protected, 0 if it is not.
    fn directory(&mut self, newest: usize) -> Option<u32> {
        let main = Data(&self.main);
        let mut protection = None;
        let (mut at, mut seen) = (newest, 0);
        while let Some(edit) = Record::at(main, at).filter(|edit| edit.kind == kind::EDIT && seen < MOST_EDITS) {
            seen += 1;
            if protection.is_none() {
                self.document = edit.data.u32(16);
                protection = Some(if edit.data.len() >= 32 { edit.data.u32(28) } else { 0 });
            }
            if let Some(list) = Record::at(main, edit.data.u32(12) as usize).filter(|list| list.kind == kind::DIRECTORY) {
                places(list.data, &mut self.places);
            }
            let before = edit.data.u32(8) as usize;
            if before == 0 || before >= at {
                break;
            }
            at = before;
        }
        protection
    }

    fn key(&self, protection: u32, password: Option<&str>) -> Result<Option<BinaryKey>, String> {
        let found = self.places.get(&protection).and_then(|at| Record::at(Data(&self.main), *at));
        let Some(info) = found.filter(|record| protection != 0 && record.kind == kind::PROTECTION) else { return Ok(None) };
        BinaryKey::open(info.data.0, password).map(Some).map_err(|error| error.to_string())
    }

    /// Each object has a key of its own, from its number.
    fn decrypt(&mut self, key: &BinaryKey) {
        for (number, at) in &self.places {
            let Some(head) = self.main.get_mut(*at..at.saturating_add(8)) else { continue };
            if Record::at(Data(head), 0).is_some_and(|record| record.kind == kind::PROTECTION) {
                continue;
            }
            let mut cipher = key.cipher(*number);
            cipher.apply(head);
            let length = Data(head).u32(4) as usize;
            let end = at.saturating_add(8).saturating_add(length).min(self.main.len());
            cipher.apply(&mut self.main[at + 8..end]);
        }
        // Every field of a picture starts the cipher again.
        let mut at = 0;
        while at + 8 <= self.pictures.len() {
            key.cipher(0).apply(&mut self.pictures[at..at + 8]);
            let head = Data(&self.pictures[at..at + 8]);
            let (instance, kind, length) = (head.u16(0) >> 4, head.u16(2), head.u32(4) as usize);
            let end = (at + 8).saturating_add(length).min(self.pictures.len());
            let mut field = at + 8;
            let fixed = if matches!(kind, 0xF01A..=0xF01C) { 34 } else { 1 };
            let sums: &[usize] = if instance & 1 != 0 { &[16, 16] } else { &[16] };
            for size in sums.iter().copied().chain([fixed, usize::MAX]) {
                let to = field.saturating_add(size).min(end);
                key.cipher(0).apply(&mut self.pictures[field..to]);
                field = to;
            }
            at = end;
        }
    }

    /// For files that have lost their list: take the objects as they come. The
    /// number of an object is then not known, only its order.
    fn search(&mut self) -> bool {
        let main = Data(&self.main);
        let (mut at, mut found) = (0, false);
        while let Some(record) = Record::at(main, at) {
            if record.kind == kind::DOCUMENT {
                (self.document, found) = (u32::MAX, true);
                self.places.insert(u32::MAX, at);
            }
            at = at.saturating_add(8).saturating_add(main.u32(at + 4) as usize);
        }
        found
    }

    /// The object with this number.
    pub fn object(&self, number: u32) -> Option<Record<'_>> {
        Record::at(Data(&self.main), *self.places.get(&number)?)
    }

    pub fn document(&self) -> Option<Record<'_>> {
        self.object(self.document).filter(|record| record.kind == kind::DOCUMENT)
    }

    /// All slides in the order they were written, for files without a list.
    pub fn loose_slides(&self) -> Vec<u32> {
        let mut found: Vec<(usize, u32)> = self.places.iter().map(|(number, at)| (*at, *number)).collect();
        found.sort_unstable();
        let slides = found.into_iter().map(|(_, number)| number);
        slides.filter(|number| self.object(*number).is_some_and(|record| record.kind == kind::SLIDE)).collect()
    }
}

/// Runs of places, each with the number of its first object.
fn places(list: Data, places: &mut HashMap<u32, usize>) {
    let mut at = 0;
    while at + 4 <= list.len() && places.len() < MOST_OBJECTS {
        let head = list.u32(at);
        let (first, count) = (head & 0xF_FFFF, head >> 20);
        at += 4;
        for i in 0..count {
            if at + 4 > list.len() {
                return;
            }
            places.entry(first + i).or_insert(list.u32(at) as usize);
            at += 4;
        }
    }
}

/// Text in 16-bit letters.
pub fn utf16(data: Data) -> String {
    let units: Vec<u16> = (0..data.len() / 2).map(|i| data.u16(i * 2)).collect();
    String::from_utf16_lossy(&units)
}
