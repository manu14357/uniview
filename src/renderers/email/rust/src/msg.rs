//! Outlook messages saved as `.msg`: a compound file with a stream for every
//! long property and a table of the short ones.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_cfb::{CompoundFile, EntryKind, Kind, Writer, ROOT};

use crate::mapi::{self, named, tag, Bag, Value};
use crate::message::{Attachment, Content, Detail, Message, MAX_PARTS};

type File = Rc<CompoundFile<Vec<u8>>>;

const PROPERTIES: &str = "__properties_version1.0";
const NAMES: &str = "__nameid_version1.0";
/// Class of Outlook's message files.
const MESSAGE_CLASS_ID: [u8; 16] = [0x0b, 0x0d, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];

pub fn parse(file: CompoundFile<Vec<u8>>) -> Message {
    let file = Rc::new(file);
    let names = read_names(&file);
    let mut bag = read_bag(&file, ROOT, 32, &names);
    bag.code_page = Some(bag.code_page());
    let mut recipients = Vec::new();
    let mut attachments = Vec::new();
    let mut links = Vec::new();
    for (id, entry) in file.children(ROOT).filter(|(_, entry)| entry.kind == EntryKind::Storage).take(MAX_PARTS) {
        if starts_with(&entry.name, "__recip_version1.0_") {
            let mut recipient = read_bag(&file, id, 8, &names);
            recipient.code_page = bag.code_page;
            recipients.push(recipient);
        } else if starts_with(&entry.name, "__attach_version1.0_") {
            let mut properties = read_bag(&file, id, 8, &names);
            properties.code_page = bag.code_page;
            match read_attachment(&file, id, &properties) {
                Some(attachment) => attachments.push(attachment),
                None => links.extend(properties.text(tag::ATTACH_LONG_PATH)),
            }
        }
    }
    let mut message = mapi::to_message(&bag, &recipients, attachments);
    message.details.extend(links.into_iter().map(|link| ("Linked file", Detail::Text(link))));
    message
}

fn starts_with(name: &str, start: &str) -> bool {
    name.get(..start.len()).is_some_and(|found| found.eq_ignore_ascii_case(start))
}

/// Read the properties in a storage, except the data of an attachment. The
/// table starts behind a header whose size depends on the kind of storage.
fn read_bag(file: &File, storage: u32, header: usize, names: &HashMap<u16, u32>) -> Bag {
    let mut values = Vec::new();
    if let Some(table) = file.child(storage, PROPERTIES) {
        let table = file.read_entry(table);
        for entry in table.get(header..).unwrap_or(&[]).as_chunks::<16>().0 {
            let kind = u16::from_le_bytes([entry[0], entry[1]]);
            let tag = u16::from_le_bytes([entry[2], entry[3]]);
            let mut bytes = [0; 8];
            bytes.copy_from_slice(&entry[8..]);
            values.extend(Value::fixed(kind, bytes).map(|value| (tag, value)));
        }
    }
    let mut left = file.data().len();
    for (id, entry) in file.children(storage).filter(|(_, entry)| entry.kind == EntryKind::Stream) {
        // __substg1.0_ and the number and type of the property.
        let Some(number) = entry.name.get(12..20).and_then(|digits| u32::from_str_radix(digits, 16).ok()) else { continue };
        let (tag, kind) = ((number >> 16) as u16, number as u16);
        if entry.name.len() == 20 && tag != tag::ATTACH_DATA {
            values.extend(Value::variable(kind, read_within(file, id, &mut left)).map(|value| (tag, value)));
        }
    }
    let named = values.iter().filter_map(|(tag, value)| Some((*names.get(tag)?, value.clone())));
    Bag { named: named.collect(), values, code_page: None }
}

/// Read a stream, and take its size off what is `left`. All streams together
/// are no larger than the file, unless it was made to fill the memory.
fn read_within(file: &File, id: u32, left: &mut usize) -> Vec<u8> {
    let data = file.read_range(id, 0, *left).into_owned();
    *left -= data.len();
    data
}

/// The numbers of the named properties that are used here, by their tags in this file.
fn read_names(file: &File) -> HashMap<u16, u32> {
    let Ok(table) = file.read(&format!("{NAMES}/__substg1.0_00030102")) else { return HashMap::new() };
    let entries = table.as_chunks::<8>().0.iter().filter_map(|entry| {
        let number = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
        let (kind, index) = (entry[4], u16::from_le_bytes([entry[6], entry[7]]));
        // The others are named by a text.
        (kind & 1 == 0 && named::ALL.contains(&number)).then_some((0x8000u16.checked_add(index)?, number))
    });
    entries.collect()
}

fn read_attachment(file: &File, storage: u32, properties: &Bag) -> Option<Attachment> {
    let mut attachment;
    if let Some(stream) = file.child(storage, "__substg1.0_37010102") {
        attachment = Attachment::new("", "", Stream { file: file.clone(), id: stream });
        mapi::describe_attachment(properties, &mut attachment);
        return Some(attachment);
    }
    let object = file.child(storage, "__substg1.0_3701000D")?;
    if file.child(object, PROPERTIES).is_some() {
        let mut inside = read_bag(file, object, 24, &HashMap::new());
        inside.code_page = properties.code_page;
        attachment = Attachment::new("", "", Embedded { file: file.clone(), storage: object, message: true });
        mapi::describe_attachment(properties, &mut attachment);
        let subject = inside.text(tag::SUBJECT).map(|text| text.trim_start_matches(|c: char| c < ' ').to_owned());
        let name = subject.filter(|_| !attachment.name.to_ascii_lowercase().ends_with(".msg")).unwrap_or(attachment.name);
        // Not every subject is a file name.
        let name = name.replace(['/', '\\'], "-");
        attachment.name = if name.to_ascii_lowercase().ends_with(".msg") { name } else { format!("{name}.msg") };
        attachment.mime = "application/vnd.ms-outlook".to_owned();
        return Some(attachment);
    }
    // A document or picture of another program, placed in the text.
    attachment = match read_package(file, object) {
        Some((name, data)) => Attachment::new(&name, "", data),
        None => {
            let embedded = Embedded { file: file.clone(), storage: object, message: false };
            let extension = match CompoundFile::open(embedded.read()).map(|file| Kind::of(&file)) {
                Ok(Kind::Excel | Kind::ExcelOld) => "xls",
                Ok(Kind::Word) => "doc",
                Ok(Kind::PowerPoint) => "ppt",
                _ => return None,
            };
            Attachment::new(&format!("Embedded document.{extension}"), "", embedded)
        }
    };
    let name = std::mem::take(&mut attachment.name);
    mapi::describe_attachment(properties, &mut attachment);
    attachment.name = name;
    Some(attachment)
}

/// The file in a "package", with which Windows puts any file into a document.
fn read_package(file: &File, storage: u32) -> Option<(String, Vec<u8>)> {
    let data = file.read_entry(file.child(storage, "\u{1}Ole10Native")?);
    let text = |at: usize| {
        let rest = data.get(at..)?;
        let length = rest.iter().position(|&b| b == 0)?;
        Some((String::from_utf8_lossy(&rest[..length]).into_owned(), at + length + 1))
    };
    let long = |at: usize| Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize);
    let (label, at) = text(6)?;
    let (_, at) = text(at)?;
    let at = at + 8 + long(at + 4)?;
    let size = long(at)?;
    Some((label, data.get(at + 4..at.checked_add(4 + size)?)?.to_vec()))
}

struct Stream {
    file: File,
    id: u32,
}

impl Content for Stream {
    fn size(&self) -> usize {
        self.file.entry(self.id).map_or(0, |entry| entry.size.min(self.file.data().len() as u64) as usize)
    }

    fn read(&self) -> Vec<u8> {
        self.file.read_entry(self.id).into_owned()
    }
}

/// A message or document inside the message, given as a file of its own.
struct Embedded {
    file: File,
    storage: u32,
    message: bool,
}

impl Embedded {
    /// Streams below a storage, with their paths.
    fn streams(&self, storage: u32) -> Vec<(String, u32)> {
        let mut streams = Vec::new();
        let mut open = vec![(String::new(), storage)];
        while let Some((path, id)) = open.pop() {
            for (child, entry) in self.file.children(id) {
                let path = format!("{path}{}", entry.name);
                match entry.kind {
                    EntryKind::Storage => open.push((format!("{path}/"), child)),
                    EntryKind::Stream => streams.push((path, child)),
                }
            }
        }
        streams
    }
}

impl Content for Embedded {
    fn size(&self) -> usize {
        let whole = self.file.data().len() as u64;
        let sizes = self.streams(self.storage).into_iter().filter_map(|(_, id)| Some(self.file.entry(id)?.size));
        sizes.fold(0u64, u64::saturating_add).min(whole) as usize
    }

    fn read(&self) -> Vec<u8> {
        let mut writer = Writer::new();
        let mut left = self.file.data().len();
        if self.message {
            writer = writer.class_id(MESSAGE_CLASS_ID);
            // The names of the properties are only kept once, at the top.
            if let Some(names) = self.file.child(ROOT, NAMES) {
                for (path, id) in self.streams(names) {
                    writer = writer.stream(&format!("{NAMES}/{path}"), &read_within(&self.file, id, &mut left));
                }
            }
        } else if let Some(entry) = self.file.entry(self.storage) {
            writer = writer.class_id(entry.class_id);
        }
        for (path, id) in self.streams(self.storage) {
            let data = read_within(&self.file, id, &mut left);
            if self.message && path.eq_ignore_ascii_case(PROPERTIES) {
                // The header of a message on its own is eight bytes longer.
                let (header, table) = data.split_at(data.len().min(24));
                writer = writer.stream(&path, &[header, &[0; 8], table].concat());
            } else {
                writer = writer.stream(&path, &data);
            }
        }
        writer.finish()
    }
}
