//! Opening a mail file of any kind.

use std::ops::Range;

use uniview_cfb::{is_compound_file, CompoundFile, Kind};

use crate::message::{Message, MAX_PARTS};
use crate::transfer::line_at;
use crate::{html, mime, msg, tnef};

/// An opened file: one message, or the many of an mbox file.
pub struct Mailbox {
    /// The messages of an mbox file, which are read when they are shown.
    rest: Vec<u8>,
    ranges: Vec<Range<usize>>,
    /// Number of the message that is read.
    current: usize,
    message: Message,
}

impl Mailbox {
    /// Open a file by what is in it; its name may be wrong. Errors are for the
    /// reader, with a code in front.
    pub fn open(data: Vec<u8>) -> Result<Mailbox, String> {
        if data.iter().all(u8::is_ascii_whitespace) {
            return Err("[empty] This file is empty.".to_owned());
        }
        let one = |message| Mailbox { rest: Vec::new(), ranges: vec![0..0], current: 0, message: finished(message) };
        if is_compound_file(&data) {
            let file = CompoundFile::open(data).map_err(|error| error.to_string())?;
            return match Kind::of(&file) {
                Kind::Outlook => Ok(one(msg::parse(file))),
                Kind::Unknown => Err("[damaged] This Outlook file is damaged: the message in it cannot be found.".to_owned()),
                _ => Err("[unsupported] This is not an email but an Office document.".to_owned()),
            };
        }
        if let Some(message) = tnef::parse(&data, 0) {
            return Ok(one(message));
        }
        let ranges = split_mbox(&data);
        if ranges.len() > 1 {
            let message = read(&data, &ranges[0]).unwrap_or_default();
            return Ok(Mailbox { rest: data, ranges, current: 0, message: finished(message) });
        }
        let data = strip_emlx(data);
        mime::parse(data).map(one).ok_or_else(|| "[damaged] This file does not look like an email: it has no sender, subject or date.".to_owned())
    }

    pub fn count(&self) -> usize {
        self.ranges.len()
    }

    /// The message with this number; only the last one asked for is kept.
    pub fn message(&mut self, number: usize) -> &Message {
        if number != self.current {
            if let Some(range) = self.ranges.get(number) {
                self.message = finished(read(&self.rest, range).unwrap_or_default());
                self.current = number;
            }
        }
        &self.message
    }
}

fn finished(mut message: Message) -> Message {
    message.name_attachments();
    if let Some(page) = &message.html {
        message.html = Some(html::embed_pictures(page, &mut message.attachments));
    }
    message
}

fn read(data: &[u8], range: &Range<usize>) -> Option<Message> {
    let mut message = Vec::with_capacity(range.len());
    let mut at = range.start;
    // A line "From " in the text was marked so that it starts no message.
    while at < range.end {
        let (_, next) = line_at(&data[..range.end], at);
        let line = &data[at..next];
        let quotes = line.iter().take_while(|&&b| b == b'>').count();
        let marked = quotes > 0 && line[quotes..].starts_with(b"From ");
        message.extend_from_slice(&line[usize::from(marked)..]);
        at = next;
    }
    mime::parse(message)
}

/// The messages of an mbox file: each starts with a line "From ", a sender and a date.
fn split_mbox(data: &[u8]) -> Vec<Range<usize>> {
    let mut starts = Vec::new();
    if !data.starts_with(b"From ") {
        return Vec::new();
    }
    let mut at = 0;
    let mut blank = true;
    while at < data.len() && starts.len() < MAX_PARTS {
        let (line, next) = line_at(data, at);
        if blank && line.starts_with(b"From ") && line.contains(&b':') {
            let (header, _) = line_at(data, next);
            // The next line has to be a header.
            if header.iter().take_while(|&&b| b != b':').all(|b| (33..127).contains(b)) && header.contains(&b':') {
                starts.push(at);
            }
        }
        blank = line.is_empty();
        at = next;
    }
    let ends = starts.iter().skip(1).copied().chain([data.len()]);
    starts.iter().copied().zip(ends).map(|(start, end)| start..end).collect()
}

/// Apple's Mail keeps a message behind a line with its length, and in front of a list of notes.
fn strip_emlx(mut data: Vec<u8>) -> Vec<u8> {
    let (line, start) = line_at(&data, 0);
    let length = std::str::from_utf8(line).ok().and_then(|line| line.trim().parse::<usize>().ok());
    if let Some(length) = length {
        data.truncate(start.saturating_add(length));
        data.drain(..start);
    }
    data
}
