//! Messages as they travel: `.eml`, and what is inside other mail files.

use std::ops::Range;
use std::rc::Rc;

use crate::header::{decode_percent, Headers, Parameters};
use crate::message::{Attachment, Content, Message, MAX_PARTS};
use crate::smime::{self, Cms};
use crate::transfer::{find_uuencoded, line_at, Encoding};
use crate::{charset, date, html, tnef};

/// Parts inside parts beyond this are not opened; a real mail has three or four.
const MAX_DEPTH: usize = 24;

/// Read a message. None when the bytes are no mail at all.
pub fn parse(data: Vec<u8>) -> Option<Message> {
    let data = normalized(data);
    let (headers, _) = Headers::parse(&data);
    if !headers.is_mail() {
        return None;
    }
    Some(parse_at_depth(Rc::new(data), 0))
}

/// Line ends of old Macs, and files saved as UTF-16, as the rest expects them.
fn normalized(mut data: Vec<u8>) -> Vec<u8> {
    if data.starts_with(b"\xff\xfe") {
        data = charset::guess(&data).into_bytes();
    }
    if data.starts_with(b"\xef\xbb\xbf") {
        data.drain(..3);
    }
    if !data.contains(&b'\n') {
        data.iter_mut().filter(|byte| **byte == b'\r').for_each(|byte| *byte = b'\n');
    }
    // A line of a mailbox, and empty lines, that were saved with the message.
    let mut at = 0;
    while at < data.len() {
        let (line, next) = line_at(&data, at);
        if !line.trim_ascii().is_empty() && !line.starts_with(b"From ") && !line.starts_with(b">From ") {
            break;
        }
        at = next;
    }
    data.drain(..at);
    data
}

fn parse_at_depth(data: Rc<Vec<u8>>, depth: usize) -> Message {
    let (headers, _) = Headers::parse(&data);
    let mut message = Message {
        subject: headers.text("subject").unwrap_or_default(),
        from: headers.addresses("from"),
        to: headers.addresses("to"),
        cc: headers.addresses("cc"),
        bcc: headers.addresses("bcc"),
        reply_to: headers.addresses("reply-to"),
        date: headers.text("date").and_then(|text| date::parse(&text)),
        ..Message::default()
    };
    if message.from.is_empty() {
        message.from = headers.addresses("sender");
    }
    if message.date.is_none() {
        // Every server that passed the message on wrote when, behind the last ";".
        let received = headers.text("received");
        message.date = received.and_then(|text| date::parse(text.rsplit(';').next()?));
    }
    let mut walker = Walker { data: data.clone(), attachments: Vec::new(), notes: Vec::new(), parts: 0, depth };
    let body = walker.part(0..data.len(), "text/plain", depth);
    message.attachments = walker.attachments;
    message.notes = walker.notes;
    message.html = body.html;
    message.text = body.text;
    message
}

/// Text of a part, in the forms the mail offers.
#[derive(Default)]
struct Body {
    html: Option<String>,
    text: Option<String>,
}

impl Body {
    fn is_empty(&self) -> bool {
        self.html.is_none() && self.text.is_none()
    }

    fn into_html(self) -> String {
        self.html.unwrap_or_else(|| html::from_text(&self.text.unwrap_or_default()))
    }
}

/// The bytes of an attachment, still encoded, in the message they came with.
struct Encoded {
    data: Rc<Vec<u8>>,
    range: Range<usize>,
    encoding: Encoding,
}

impl Content for Encoded {
    fn size(&self) -> usize {
        self.encoding.decoded_size(&self.data[self.range.clone()])
    }

    fn read(&self) -> Vec<u8> {
        self.encoding.decode(&self.data[self.range.clone()])
    }
}

struct Walker {
    data: Rc<Vec<u8>>,
    attachments: Vec<Attachment>,
    notes: Vec<String>,
    parts: usize,
    depth: usize,
}

impl Walker {
    /// Read a part with its headers, and add its attachments.
    fn part(&mut self, range: Range<usize>, default_type: &str, depth: usize) -> Body {
        self.parts += 1;
        if self.parts > MAX_PARTS {
            return Body::default();
        }
        let data = self.data.clone();
        let (headers, start) = Headers::parse(&data[range.clone()]);
        let body = range.start + start..range.end;
        let content_type = Parameters::parse(headers.raw("content-type").unwrap_or(default_type.as_bytes()));
        let disposition = Parameters::parse(headers.raw("content-disposition").unwrap_or(b""));
        let encoding = Encoding::named(&headers.text("content-transfer-encoding").unwrap_or_default());
        let mut mime = match content_type.value.as_str() {
            "" | "text" => "text/plain",
            value => value,
        };

        if mime.starts_with("multipart/") && depth < MAX_DEPTH {
            return self.multipart(body, &content_type, encoding, depth);
        }
        let name = disposition.get("filename").or_else(|| content_type.get("name")).unwrap_or("");
        if mime == "application/octet-stream" && disposition.value != "attachment" && name.is_empty() {
            let (line, _) = line_at(&data, body.start.min(data.len()));
            if line.starts_with(b"<html") || line.starts_with(b"<!DOCTYPE html") {
                mime = "text/html";
            }
        }
        let attached = disposition.value == "attachment";
        let is_text = matches!(mime, "text/plain" | "text/html" | "text/enriched" | "text/richtext" | "text/x-amp-html");
        // A text with a name is a file, except where a program names the body.
        if is_text && !attached && (name.is_empty() || (disposition.value.is_empty() && self.parts <= 3)) {
            return self.text(body, mime, &content_type, encoding);
        }

        let content = Encoded { data: data.clone(), range: body.clone(), encoding };
        match mime {
            "application/ms-tnef" | "application/vnd.ms-tnef" => {
                if let Some(opened) = tnef::parse(&content.read(), self.depth + 1) {
                    self.attachments.extend(opened.attachments);
                    return Body { html: opened.html, text: opened.text };
                }
            }
            // The second fork of a file from an old Mac: nothing anybody can open.
            "application/applefile" => return Body::default(),
            "application/pkcs7-mime" | "application/x-pkcs7-mime" => match smime::open(&content.read()) {
                Cms::Signed(inside) => return self.inside(inside, depth),
                Cms::Encrypted => self.note("This message is encrypted. Only the recipient's mail program can open it."),
                Cms::Other => {}
            },
            "application/pgp-encrypted" => {
                self.note("This message is encrypted with PGP. Only the recipient can open it.");
                return Body::default();
            }
            _ => {}
        }

        let mut attachment = Attachment::new(name, mime, content);
        if name.is_empty() {
            attachment.name = match mime {
                "message/rfc822" | "message/global" => {
                    let (inner, _) = Headers::parse(&data[body.clone()]);
                    // Not every subject is a file name.
                    let subject = inner.text("subject").unwrap_or_else(|| "message".to_owned());
                    format!("{}.eml", subject.replace(['/', '\\'], "-"))
                }
                "text/calendar" => "invite.ics".to_owned(),
                _ => headers.text("content-description").unwrap_or_default(),
            };
        }
        let id = headers.text("content-id").unwrap_or_default();
        attachment.content_id = id.trim_matches(['<', '>', ' ']).to_owned();
        attachment.location = headers.text("content-location").unwrap_or_default();
        attachment.inline = disposition.value == "inline";
        self.attachments.push(attachment);
        Body::default()
    }

    /// Read a message that was wrapped in another format, such as a signature.
    fn inside(&mut self, data: Vec<u8>, depth: usize) -> Body {
        if depth >= MAX_DEPTH {
            return Body::default();
        }
        let opened = parse_at_depth(Rc::new(normalized(data)), depth + 1);
        self.attachments.extend(opened.attachments);
        self.notes.extend(opened.notes);
        Body { html: opened.html, text: opened.text }
    }

    fn note(&mut self, text: &str) {
        self.notes.push(text.to_owned());
    }

    fn text(&mut self, range: Range<usize>, mime: &str, content_type: &Parameters, encoding: Encoding) -> Body {
        let raw = &self.data.clone()[range];
        let bytes = encoding.decode(raw);
        if mime == "text/html" {
            let named = content_type.get("charset").map(str::to_owned).or_else(|| charset::of_html(&bytes));
            let text = charset::decode(&bytes, named.as_deref());
            return if html::is_blank(&text) { Body::default() } else { Body { html: Some(text), text: None } };
        }
        if mime == "text/x-amp-html" {
            return Body::default(); // needs scripts, and the plain HTML is there too
        }
        let mut bytes = bytes;
        let (mut between, mut from) = (Vec::new(), 0);
        while let Some(file) = find_uuencoded(&bytes, from).filter(|_| self.attachments.len() < MAX_PARTS) {
            self.attachments.push(Attachment::new(&file.name, "", file.data));
            between.extend_from_slice(&bytes[from..file.start]);
            from = file.end;
        }
        if from > 0 {
            between.extend_from_slice(&bytes[from..]);
            bytes = between;
        }
        let mut text = charset::decode(&bytes, content_type.get("charset"));
        if mime != "text/plain" {
            text = html::strip_enriched(&text);
        }
        if content_type.get("format").is_some_and(|format| format.eq_ignore_ascii_case("flowed")) {
            text = unflow(&text, content_type.get("delsp").is_some_and(|value| value.eq_ignore_ascii_case("yes")));
        }
        let text = text.replace("\r\n", "\n");
        Body { text: Some(text).filter(|text| !text.trim().is_empty()), html: None }
    }

    fn multipart(&mut self, range: Range<usize>, content_type: &Parameters, encoding: Encoding, depth: usize) -> Body {
        // The rules forbid it, but some programs encode the whole of the parts.
        if encoding == Encoding::Base64 && !self.data[range.clone()].windows(3).any(|w| w == b"\n--") {
            let header = format!("Content-Type: {}; boundary=\"{}\"\n\n", content_type.value, content_type.get("boundary").unwrap_or(""));
            let inside = [header.as_bytes(), &encoding.decode(&self.data[range])].concat();
            return self.inside(inside, depth);
        }
        let parts = split_parts(&self.data, range.clone(), content_type.get("boundary"));
        if parts.is_empty() {
            let text = charset::guess(&self.data[range]);
            return Body { text: Some(text).filter(|text| !text.trim().is_empty()), html: None };
        }
        let kind = &content_type.value["multipart/".len()..];
        let default_type = if kind == "digest" { "message/rfc822" } else { "text/plain" };
        match kind {
            "alternative" => self.alternative(parts, depth),
            "related" => {
                // The first part is the page, the others are its pictures.
                let mut body = Body::default();
                for part in parts {
                    let before = self.attachments.len();
                    let other = self.part(part, default_type, depth + 1);
                    if body.is_empty() || (body.html.is_none() && other.html.is_some()) {
                        body = other;
                    } else if !other.is_empty() {
                        body = join(body, other);
                    }
                    for attachment in &mut self.attachments[before..] {
                        attachment.inline |= !attachment.content_id.is_empty() && attachment.mime.starts_with("image/");
                    }
                }
                body
            }
            _ => {
                let mut body = Body::default();
                for part in parts {
                    let before = self.attachments.len();
                    let other = self.part(part, default_type, depth + 1);
                    if !other.is_empty() {
                        body = join(body, other);
                        continue;
                    }
                    // Apple's Mail puts pictures between two pieces of text.
                    if let [picture] = &mut self.attachments[before..] {
                        let placed = picture.inline && html::is_web_picture(&picture.mime) && picture.content_id.is_empty();
                        if placed {
                            picture.content_id = format!("part-{before}@uniview");
                            let html = format!("<p><img src=\"cid:{}\" alt=\"\"></p>", picture.content_id);
                            body = join(body, Body { html: Some(html), text: None });
                        }
                    }
                }
                body
            }
        }
    }

    /// The same text in several forms, the best one last.
    fn alternative(&mut self, parts: Vec<Range<usize>>, depth: usize) -> Body {
        let mut best = Body::default();
        for part in parts {
            let other = self.part(part, "text/plain", depth + 1);
            best.html = other.html.or(best.html);
            best.text = best.text.or(other.text);
        }
        best
    }
}

/// Put one piece of a message below the other.
fn join(first: Body, second: Body) -> Body {
    if first.is_empty() {
        return second;
    }
    let text = match (&first.text, &second.text) {
        (Some(a), Some(b)) => Some(format!("{}\n\n{b}", a.trim_end())),
        (a, b) => a.clone().or_else(|| b.clone()),
    };
    if first.html.is_none() && second.html.is_none() {
        return Body { html: None, text };
    }
    let (first, second) = (first.into_html(), second.into_html());
    // Keep the second piece inside the page of the first.
    let end = html::find_ignoring_case(&first, "</body").unwrap_or(first.len());
    Body { html: Some(format!("{}{second}{}", &first[..end], &first[end..])), text }
}

/// The parts between the boundary lines, each with its headers.
fn split_parts(data: &[u8], range: Range<usize>, boundary: Option<&str>) -> Vec<Range<usize>> {
    let body = &data[range.clone()];
    let found = boundary.map(|boundary| split_at(body, boundary.trim_end().as_bytes())).unwrap_or_default();
    let parts = if found.is_empty() {
        // The header names another boundary than the lines do, or none.
        first_boundary(body).map(|boundary| split_at(body, &boundary)).unwrap_or_default()
    } else {
        found
    };
    parts.into_iter().map(|part| range.start + part.start..range.start + part.end).take(MAX_PARTS).collect()
}

/// The first line that looks like a boundary and is followed by a header.
fn first_boundary(body: &[u8]) -> Option<Vec<u8>> {
    let mut at = 0;
    while at < body.len() {
        let (line, next) = line_at(body, at);
        if let Some(boundary) = line.strip_prefix(b"--").filter(|rest| rest.len() > 2 && !rest.contains(&b' ')) {
            let (header, _) = line_at(body, next);
            if header.to_ascii_lowercase().starts_with(b"content-") {
                return Some(boundary.to_vec());
            }
        }
        at = next;
    }
    None
}

fn split_at(body: &[u8], boundary: &[u8]) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    if boundary.is_empty() {
        return parts;
    }
    let delimiter = [b"--", boundary].concat();
    let finder = Finder::new(&delimiter);
    let mut start = None;
    let mut from = 0;
    while let Some(at) = finder.find(body, from) {
        from = at + delimiter.len();
        // The boundary stands at the start of a line, with nothing behind it.
        let after = &body[from..];
        let closing = after.starts_with(b"--");
        let rest = line_at(after, 0).0;
        let alone = rest.trim_ascii().is_empty() || closing;
        if !(at == 0 || body[at - 1] == b'\n') || !alone {
            continue;
        }
        if let Some(start) = start.take() {
            // The line end in front of the boundary belongs to it.
            let mut end = at.saturating_sub(1);
            if end > 0 && body.get(end - 1) == Some(&b'\r') {
                end -= 1;
            }
            parts.push(start..end.max(start));
        }
        if closing || parts.len() >= MAX_PARTS {
            return parts;
        }
        from += line_at(after, 0).1;
        start = Some(from.min(body.len()));
    }
    // Nothing closed the last part: the mail was cut off.
    if let Some(start) = start.filter(|&start| start < body.len()) {
        parts.push(start..body.len());
    }
    parts
}

/// Finds a word in a long text by looking only at every few bytes (Horspool):
/// attachments of many megabytes are passed over quickly.
struct Finder<'a> {
    word: &'a [u8],
    steps: [usize; 256],
}

impl<'a> Finder<'a> {
    fn new(word: &'a [u8]) -> Self {
        let mut steps = [word.len().max(1); 256];
        for (i, &byte) in word.iter().enumerate().take(word.len().saturating_sub(1)) {
            steps[byte as usize] = word.len() - 1 - i;
        }
        Finder { word, steps }
    }

    fn find(&self, text: &[u8], from: usize) -> Option<usize> {
        let mut at = from;
        while let Some(window) = text.get(at..at + self.word.len()) {
            if window == self.word {
                return Some(at);
            }
            at += self.steps[window[window.len() - 1] as usize];
        }
        None
    }
}

/// Join the lines that a program broke only for the way (`format=flowed`).
fn unflow(text: &str, delete_space: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open: Option<usize> = None;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let quotes = line.bytes().take_while(|&b| b == b'>').count();
        let content = &line[quotes..];
        let content = content.strip_prefix(' ').unwrap_or(content);
        if open == Some(quotes) && content != "-- " {
            out.push_str(content);
        } else {
            if !out.is_empty() || open.is_some() {
                out.push('\n');
            }
            if quotes > 0 {
                out.push_str(&line[..quotes]);
                out.push(' ');
            }
            out.push_str(content);
        }
        open = (content.ends_with(' ') && content != "-- ").then_some(quotes);
        if open.is_some() && delete_space {
            out.pop();
        }
    }
    out
}

/// A `cid:` address as a Content-ID.
pub fn content_id_of(address: &str) -> String {
    String::from_utf8_lossy(&decode_percent(address.as_bytes())).trim_matches(['<', '>']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_flowed_lines() {
        assert_eq!(unflow("One two \r\nthree\r\nfour", false), "One two three\nfour");
        assert_eq!(unflow("> a \n> b\n>> c\nd", false), "> a b\n>> c\nd");
        assert_eq!(unflow("日本 \n語", true), "日本語");
        assert_eq!(unflow("-- \nName", false), "-- \nName");
        assert_eq!(unflow(" >not a quote \nmore", false), ">not a quote more");
    }

    #[test]
    fn splits_parts_only_at_whole_lines() {
        let body = b"before\r\n--ab\r\none\r\n--abc\r\ntext --ab\r\n--ab  \r\n\r\ntwo\r\n--ab--\r\nafter --ab\r\n--ab\r\nno";
        let parts: Vec<&[u8]> = split_at(body, b"ab").into_iter().map(|range| &body[range]).collect();
        assert_eq!(parts, [&b"one\r\n--abc\r\ntext --ab"[..], b"\r\ntwo"]);
        assert_eq!(split_at(b"--ab\ncut", b"ab"), [5..8]);
        assert_eq!(split_at(b"--ab\n--ab--", b"ab"), [5..5]);
        assert_eq!(split_at(b"nothing", b"ab"), []);
    }

    #[test]
    fn finds_words() {
        let text = b"aabaabaaab aab";
        for word in [&b"a"[..], b"aab", b"aaab", b" aab", b"b a"] {
            let mut from = 0;
            while let Some(at) = Finder::new(word).find(text, from) {
                let naive = text[from..].windows(word.len()).position(|w| w == word).unwrap() + from;
                assert_eq!(at, naive);
                from = at + 1;
            }
            assert!(!text[from.min(text.len())..].windows(word.len()).any(|w| w == word));
        }
    }
}
