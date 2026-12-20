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
    pub const INFO_LIST: u16 = 0x07D0;
    pub const FONTS: u16 = 0x07D5;
    pub const COLOR_SCHEME: u16 = 0x07F0;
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
pub const TOO_OLD: &str =
    "[unsupported] This presentation was made with PowerPoint 95 or older. Save it as .pptx in a newer PowerPoint and open that.";

/// A file is saved quickly by adding what changed: this many times at most.
const MOST_EDITS: usize = 10_000;
/// More slides, masters and so on are not in any presentation.
const MOST_OBJECTS: usize = 1 << 20;
/// Numbers from here on are ours, for objects that have lost theirs.
const LOOSE: u32 = 0x8000_0000;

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
        let main = read("PowerPoint Document").map(|main| main.into_owned()).ok_or(DAMAGED)?;
        let pictures = read("Pictures").map(|pictures| pictures.into_owned()).unwrap_or_default();
        let current = read("Current User").unwrap_or_default();
        let mut streams = Self { main, pictures, places: HashMap::new(), document: 0 };
        let protection = streams.directory(Data(&current).u32(16) as usize).unwrap_or(0);
        if let Some(key) = streams.key(protection, password)? {
            streams.decrypt(&key);
        }
        if streams.document().is_none() && !streams.search() {
            // Older versions wrote other records.
            let is_old = Data(&streams.main).u16(2) < 0x03E8 && streams.main.len() > 64;
            return Err(if is_old { TOO_OLD } else { DAMAGED }.into());
        }
        Ok(streams)
    }

    /// Read where everything is, the newest edit first. Gives the number of the
    /// object that says how the file is protected, 0 if it is not.
    fn directory(&mut self, newest: usize) -> Option<u32> {
        let main = Data(&self.main);
        let mut protection = None;
        let (mut at, mut left) = (newest, MOST_EDITS);
        while let Some(edit) = Record::at(main, at).filter(|edit| edit.kind == kind::EDIT && left > 0) {
            left -= 1;
            if protection.is_none() {
                self.document = edit.data.u32(16);
                protection = Some(if edit.data.len() >= 32 { edit.data.u32(28) } else { 0 });
            }
            if let Some(list) = Record::at(main, edit.data.u32(12) as usize).filter(|list| list.kind == kind::DIRECTORY) {
                places(list.data, &mut self.places);
            }
            let before = edit.data.u32(8) as usize;
            if before >= at {
                // The way back is lost, but not the lists themselves.
                lists(main, at).into_iter().rev().for_each(|list| places(list.data, &mut self.places));
            }
            if before == 0 || before >= at {
                break;
            }
            at = before;
        }
        protection
    }

    fn key(&self, protection: u32, password: Option<&str>) -> Result<Option<BinaryKey>, String> {
        let found = self.object(protection).filter(|record| protection != 0 && record.kind == kind::PROTECTION);
        let Some(info) = found else { return Ok(None) };
        BinaryKey::open(info.data.0, password).map(Some).map_err(|error| error.to_string())
    }

    /// Each object has a key of its own, from its number.
    fn decrypt(&mut self, key: &BinaryKey) {
        for (number, at) in &self.places {
            let end = at.saturating_add(8);
            let Some(head) = self.main.get_mut(*at..end) else { continue };
            if Data(head).u16(2) == kind::PROTECTION {
                continue;
            }
            let mut cipher = key.cipher(*number);
            cipher.apply(head);
            let length = Data(head).u32(4) as usize;
            let to = end.saturating_add(length).min(self.main.len());
            cipher.apply(&mut self.main[end..to]);
        }
        // Every field of a picture starts the cipher again.
        let mut at = 0usize;
        while let Some(head) = self.pictures.get_mut(at..at.saturating_add(8)) {
            key.cipher(0).apply(head);
            let (instance, kind, length) = (Data(head).u16(0) >> 4, Data(head).u16(2), Data(head).u32(4) as usize);
            let end = (at + 8).saturating_add(length).min(self.pictures.len());
            let fixed = if matches!(kind, 0xF01A..=0xF01C) { 34 } else { 1 };
            let sums: &[usize] = if instance & 1 != 0 { &[16, 16] } else { &[16] };
            let mut field = at + 8;
            for size in sums.iter().copied().chain([fixed, usize::MAX]) {
                let to = field.saturating_add(size).min(end);
                key.cipher(0).apply(&mut self.pictures[field..to]);
                field = to;
            }
            at = end;
        }
    }

    /// For files that have lost their list: take the objects as they come.
    fn search(&mut self) -> bool {
        let main = Data(&self.main);
        let (mut at, mut count) = (0, 0);
        self.places.clear();
        self.document = 0;
        while let Some(record) = Record::at(main, at) {
            if matches!(record.kind, kind::DOCUMENT | kind::SLIDE | kind::MAIN_MASTER) && count < MOST_OBJECTS as u32 {
                self.places.insert(LOOSE + count, at);
                if record.kind == kind::DOCUMENT {
                    self.document = LOOSE + count;
                }
                count += 1;
            }
            at = at.saturating_add(8).saturating_add(main.u32(at + 4) as usize);
        }
        self.document != 0
    }

    /// The object with this number.
    pub fn object(&self, number: u32) -> Option<Record<'_>> {
        Record::at(Data(&self.main), *self.places.get(&number)?)
    }

    pub fn document(&self) -> Option<Record<'_>> {
        self.object(self.document).filter(|record| record.kind == kind::DOCUMENT)
    }

    /// All objects of one kind in the order they were written, for files
    /// without a list.
    pub fn loose(&self, kind: u16) -> Vec<u32> {
        let mut found: Vec<(usize, u32)> = self.places.iter().map(|(number, at)| (*at, *number)).collect();
        found.sort_unstable();
        let numbers = found.into_iter().map(|(_, number)| number);
        numbers.filter(|number| self.object(*number).is_some_and(|record| record.kind == kind)).collect()
    }
}

/// All lists of places in the first part of the stream.
fn lists(main: Data, end: usize) -> Vec<Record> {
    let (mut at, mut found) = (0, Vec::new());
    while let Some(record) = Record::at(main, at).filter(|_| at < end && found.len() < MOST_EDITS) {
        if record.kind == kind::DIRECTORY {
            found.push(record);
        }
        at = at.saturating_add(8).saturating_add(main.u32(at + 4) as usize);
    }
    found
}

/// Runs of places, each with the number of its first object.
fn places(list: Data, places: &mut HashMap<u32, usize>) {
    let mut at = 0;
    while at + 4 <= list.len() && places.len() < MOST_OBJECTS {
        let head = list.u32(at);
        let (first, count) = (head & 0xF_FFFF, (head >> 20) as usize);
        at += 4;
        for number in (first..).take(count.min((list.len() - at) / 4)) {
            places.entry(number).or_insert(list.u32(at) as usize);
            at += 4;
        }
    }
}

/// Text in 16-bit letters.
pub fn utf16(data: Data) -> String {
    let units: Vec<u16> = (0..data.len() / 2).map(|i| data.u16(i * 2)).collect();
    String::from_utf16_lossy(&units)
}
