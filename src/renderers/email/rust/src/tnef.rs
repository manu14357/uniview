//! `winmail.dat`: what Outlook sends to other programs when a message is in
//! its own format (TNEF).

use uniview_cfb::text::decode_utf16_le;

use crate::mapi::{self, tag, Bag, Value};
use crate::message::{Attachment, Message, MAX_PARTS};

const SIGNATURE: [u8; 4] = [0x78, 0x9f, 0x3e, 0x22];
const MAX_DEPTH: usize = 8;
const ATTACHED_MESSAGE: [u8; 4] = [0x07, 0x03, 0x02, 0x00];

pub fn is_tnef(data: &[u8]) -> bool {
    data.starts_with(&SIGNATURE)
}

/// Read the message in a `winmail.dat`. Its recipients are in the mail around
/// it. None when the bytes are something else.
pub fn parse(data: &[u8], depth: usize) -> Option<Message> {
    if !is_tnef(data) || depth > MAX_DEPTH {
        return None;
    }
    let mut reader = Reader { data, at: 6 };
    let mut message = Gathered::default();
    let mut recipients = Vec::new();
    let mut attachments: Vec<Gathered> = Vec::new();
    let mut page = None;
    while let Some((id, content)) = reader.attribute() {
        match id {
            0x9007 => page = content.first_chunk::<4>().map(|b| u32::from_le_bytes(*b) as u16),
            0x8004 => message.simple.push((tag::SUBJECT, Value::Narrow(content.to_vec()))),
            0x8008 => message.simple.push((tag::MESSAGE_CLASS, Value::Narrow(content.to_vec()))),
            0x800c => message.simple.push((tag::BODY, Value::Narrow(content.to_vec()))),
            0x9003 => message.add(Reader { data: content, at: 0 }.properties()),
            0x9004 => {
                let mut rows = Reader { data: content, at: 0 };
                let count = rows.long().unwrap_or(0) as usize;
                for _ in 0..count.min(MAX_PARTS) {
                    recipients.push(rows.properties());
                    if rows.at >= content.len() {
                        break;
                    }
                }
            }
            0x9002 if attachments.len() < MAX_PARTS => attachments.push(Default::default()),
            0x8010 | 0x800f | 0x9005 => {
                if attachments.is_empty() {
                    attachments.push(Default::default());
                }
                if let Some(attachment) = attachments.last_mut() {
                    match id {
                        0x8010 => attachment.simple.push((tag::ATTACH_FILE_NAME, Value::Narrow(content.to_vec()))),
                        0x800f => attachment.data = Some(content.to_vec()),
                        _ => attachment.add(Reader { data: content, at: 0 }.properties()),
                    }
                }
            }
            _ => {}
        }
    }
    let page = page.filter(|&page| page != 0);
    let bag = message.into_bag(page);
    recipients.iter_mut().for_each(|recipient| recipient.code_page = page);
    let attachments = attachments.into_iter().filter_map(|mut gathered| {
        let data = gathered.data.take();
        let properties = gathered.into_bag(page);
        let mut object = None;
        if let Some(Value::Bytes(bytes)) = properties.get(tag::ATTACH_DATA) {
            // An object starts with the id of its interface.
            let rest = bytes.get(16..).unwrap_or(&[]);
            object = Some(if bytes.starts_with(&ATTACHED_MESSAGE) || is_tnef(rest) { rest.to_vec() } else { bytes.clone() });
        }
        let data = object.or(data)?;
        let message = is_tnef(&data);
        let mut attachment = Attachment::new("", "", data);
        mapi::describe_attachment(&properties, &mut attachment);
        if message {
            attachment.name = format!("{}.dat", if attachment.name.is_empty() { "message" } else { &attachment.name });
            attachment.mime = "application/ms-tnef".to_owned();
        }
        Some(attachment)
    });
    let attachments = attachments.collect();
    Some(mapi::to_message(&bag, &recipients, attachments))
}

/// What the attributes say of the message, or of one attachment.
#[derive(Default)]
struct Gathered {
    /// From attributes for one fact each, which every program writes.
    simple: Vec<(u16, Value)>,
    /// From lists of properties, the last one first. They say it better than the simple ones.
    listed: Vec<(u16, Value)>,
    named: Vec<(u32, Value)>,
    data: Option<Vec<u8>>,
}

impl Gathered {
    fn add(&mut self, list: Bag) {
        self.listed.extend(list.values.into_iter().rev());
        self.named.extend(list.named);
    }

    /// With the best values in front, where they are looked for.
    fn into_bag(self, code_page: Option<u16>) -> Bag {
        Bag { values: self.listed.into_iter().rev().chain(self.simple).collect(), named: self.named, code_page }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, length: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(length)?;
        let bytes = self.data.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn short(&mut self) -> Option<u16> {
        self.bytes(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn long(&mut self) -> Option<u32> {
        self.bytes(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// The next attribute of the file: its number and content.
    fn attribute(&mut self) -> Option<(u16, &'a [u8])> {
        self.bytes(1)?;
        let id = self.long()? as u16;
        let length = self.long()? as usize;
        // The last one of a file that was cut off is still worth reading.
        let length = length.min(self.data.len() - self.at);
        let content = self.bytes(length)?;
        self.at = (self.at + 2).min(self.data.len()); // a checksum, often wrong
        Some((id, content))
    }

    /// A list of MAPI properties.
    fn properties(&mut self) -> Bag {
        let mut bag = Bag::default();
        let count = self.long().unwrap_or(0) as usize;
        for _ in 0..count.min(MAX_PARTS) {
            if self.property(&mut bag).is_none() {
                break;
            }
        }
        bag
    }

    fn property(&mut self, bag: &mut Bag) -> Option<()> {
        let (kind, tag) = (self.short()?, self.short()?);
        let mut name = None;
        if tag >= 0x8000 {
            self.bytes(16)?;
            if self.long()? == 0 {
                name = Some(self.long()?);
            } else {
                let length = self.long()? as usize;
                self.padded(length)?;
            }
        }
        let several = kind & 0x1000 != 0;
        let kind = kind & 0x0fff;
        let variable = matches!(kind, 0x000d | 0x001e | 0x001f | 0x0102);
        let count = if several || variable { self.long()? } else { 1 };
        for i in 0..count {
            let value = if variable {
                let length = self.long()? as usize;
                let bytes = self.padded(length)?;
                match kind {
                    0x001f => Some(Value::Text(decode_utf16_le(bytes))),
                    0x000d => Some(Value::Bytes(bytes.to_vec())),
                    _ => Value::variable(kind, bytes.to_vec()),
                }
            } else {
                let length = match kind {
                    0x0002 | 0x0003 | 0x0004 | 0x000a | 0x000b => 4,
                    0x0005..=0x0007 | 0x0014 | 0x0040 => 8,
                    0x0048 => 16,
                    _ => return None, // without its length, nothing behind it can be read
                };
                let mut bytes = [0; 8];
                self.bytes(length)?.iter().zip(&mut bytes).for_each(|(from, to)| *to = *from);
                Value::fixed(kind, bytes)
            };
            if let (0, Some(value)) = (i, value) {
                bag.named.extend(name.map(|name| (name, value.clone())));
                bag.values.push((tag, value));
            }
        }
        Some(())
    }

    /// Bytes filled up to a multiple of four.
    fn padded(&mut self, length: usize) -> Option<&'a [u8]> {
        let bytes = self.bytes(length)?;
        self.at = self.at.next_multiple_of(4).min(self.data.len());
        Some(bytes)
    }
}
