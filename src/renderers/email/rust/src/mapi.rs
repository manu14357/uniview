//! Outlook's own form of a message: numbered properties. Both `.msg` files and
//! `winmail.dat` hold them, only packed differently.

use uniview_cfb::text::{decode_code_page, decode_utf16_le};

use crate::header::Headers;
use crate::message::{Address, Attachment, Detail, Message};
use crate::rtf::{self, Converted};
use crate::smime::{self, Cms};
use crate::{charset, date, html, mime};

pub mod tag {
    pub const MESSAGE_CLASS: u16 = 0x001a;
    pub const SUBJECT: u16 = 0x0037;
    pub const SUBMIT_TIME: u16 = 0x0039;
    pub const FROM_NAME: u16 = 0x0042;
    pub const REPLY_TO_NAMES: u16 = 0x0050;
    pub const FROM_ADDRESS: u16 = 0x0065;
    pub const TRANSPORT_HEADERS: u16 = 0x007d;
    pub const SENDER_NAME: u16 = 0x0c1a;
    pub const SENDER_ADDRESS: u16 = 0x0c1f;
    pub const RECIPIENT_TYPE: u16 = 0x0c15;
    pub const DISPLAY_BCC: u16 = 0x0e02;
    pub const DISPLAY_CC: u16 = 0x0e03;
    pub const DISPLAY_TO: u16 = 0x0e04;
    pub const DELIVERY_TIME: u16 = 0x0e06;
    pub const NORMALIZED_SUBJECT: u16 = 0x0e1d;
    pub const BODY: u16 = 0x1000;
    pub const RTF_COMPRESSED: u16 = 0x1009;
    pub const HTML: u16 = 0x1013;
    pub const DISPLAY_NAME: u16 = 0x3001;
    pub const EMAIL_ADDRESS: u16 = 0x3003;
    pub const CREATION_TIME: u16 = 0x3007;
    pub const SMTP_ADDRESS: u16 = 0x39fe;
    pub const ATTACH_DATA: u16 = 0x3701;
    pub const ATTACH_FILE_NAME: u16 = 0x3704;
    pub const ATTACH_LONG_NAME: u16 = 0x3707;
    pub const ATTACH_LONG_PATH: u16 = 0x370d;
    pub const ATTACH_MIME: u16 = 0x370e;
    pub const ATTACH_CONTENT_ID: u16 = 0x3712;
    pub const ATTACH_LOCATION: u16 = 0x3713;
    pub const ATTACH_HIDDEN: u16 = 0x7ffe;
    pub const INTERNET_CODE_PAGE: u16 = 0x3fde;
    pub const MESSAGE_CODE_PAGE: u16 = 0x3ffd;
    pub const SENDER_SMTP: u16 = 0x5d01;
    pub const FROM_SMTP: u16 = 0x5d02;
    pub const COMPANY: u16 = 0x3a16;
    pub const JOB_TITLE: u16 = 0x3a17;
    pub const BUSINESS_PHONE: u16 = 0x3a08;
    pub const HOME_PHONE: u16 = 0x3a09;
    pub const MOBILE_PHONE: u16 = 0x3a1c;
}

/// Numbers of named properties, which have another tag in every file.
pub mod named {
    pub const LOCATION: u32 = 0x8208;
    pub const START: u32 = 0x820d;
    pub const END: u32 = 0x820e;
    pub const TASK_START: u32 = 0x8104;
    pub const TASK_DUE: u32 = 0x8105;
    pub const CONTACT_EMAIL: u32 = 0x8083;
    pub const CONTACT_ADDRESS: u32 = 0x801b;

    pub const ALL: [u32; 7] = [LOCATION, START, END, TASK_START, TASK_DUE, CONTACT_EMAIL, CONTACT_ADDRESS];
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(i64),
    /// A Windows file time.
    Time(u64),
    Text(String),
    /// Text in a code page that another property names.
    Narrow(Vec<u8>),
    Bytes(Vec<u8>),
}

impl Value {
    /// From a number packed in eight bytes, by its MAPI type.
    pub fn fixed(kind: u16, bytes: [u8; 8]) -> Option<Value> {
        let long = i64::from_le_bytes(bytes);
        Some(match kind {
            0x0002 => Value::Number(long as i16 as i64),
            0x0003 | 0x000a => Value::Number(long as i32 as i64),
            0x000b => Value::Number((long & 0xffff != 0) as i64),
            0x0014 => Value::Number(long),
            0x0040 => Value::Time(long as u64),
            _ => return None,
        })
    }

    /// From a stream of bytes, by its MAPI type.
    pub fn variable(kind: u16, bytes: Vec<u8>) -> Option<Value> {
        Some(match kind {
            0x001f => Value::Text(decode_utf16_le(&bytes)),
            0x001e => Value::Narrow(bytes),
            0x0102 => Value::Bytes(bytes),
            _ => return None,
        })
    }
}

/// The properties of a message, a recipient or an attachment.
#[derive(Debug, Clone, Default)]
pub struct Bag {
    pub values: Vec<(u16, Value)>,
    pub named: Vec<(u32, Value)>,
    /// The code page of narrow texts, when another bag named it.
    pub code_page: Option<u16>,
}

impl Bag {
    pub fn get(&self, tag: u16) -> Option<&Value> {
        self.values.iter().find(|(key, _)| *key == tag).map(|(_, value)| value)
    }

    pub fn number(&self, tag: u16) -> Option<i64> {
        match self.get(tag)? {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn code_page(&self) -> u16 {
        let page = |tag| self.number(tag).and_then(|page| u16::try_from(page).ok()).filter(|&page| page != 0);
        page(tag::MESSAGE_CODE_PAGE).or(self.code_page).or_else(|| page(tag::INTERNET_CODE_PAGE)).unwrap_or(1252)
    }

    fn text_of(&self, value: &Value) -> Option<String> {
        let text = match value {
            Value::Text(text) => text.clone(),
            // UTF-8 is often only claimed.
            Value::Narrow(bytes) if self.code_page() == 65001 => charset::guess(bytes),
            Value::Narrow(bytes) => decode_code_page(bytes, self.code_page()),
            _ => return None,
        };
        let text = text.split('\0').next().unwrap_or("");
        (!text.trim().is_empty()).then(|| text.to_owned())
    }

    pub fn text(&self, tag: u16) -> Option<String> {
        self.text_of(self.get(tag)?)
    }

    fn named(&self, number: u32) -> Option<&Value> {
        self.named.iter().find(|(key, _)| *key == number).map(|(_, value)| value)
    }

    fn time(&self, tag: u16) -> Option<f64> {
        match self.get(tag)? {
            Value::Time(time) => date::from_file_time(*time),
            _ => None,
        }
    }

    /// An address, unless it is the path of an Exchange directory such as `/O=EXCHANGELABS/...`.
    fn address(&self, tags: &[u16]) -> String {
        tags.iter().filter_map(|&tag| self.text(tag)).find(|text| text.contains('@') && !text.starts_with('/')).unwrap_or_default()
    }

    /// The HTML body, in the character set that the message or the page names.
    fn html(&self) -> Option<String> {
        let bytes = match self.get(tag::HTML)? {
            Value::Bytes(bytes) | Value::Narrow(bytes) => bytes,
            value => return self.text_of(value),
        };
        let page = self.number(tag::INTERNET_CODE_PAGE).and_then(|page| u16::try_from(page).ok());
        // These are made of plain letters, so they cannot be told from them.
        let hidden = page.filter(|page| matches!(page, 50220..=50229 | 65000));
        let text = match (hidden, std::str::from_utf8(bytes)) {
            (Some(page), _) => decode_code_page(bytes, page),
            (None, Ok(text)) => text.trim_start_matches('\u{feff}').to_owned(),
            (None, Err(_)) => match (page.filter(|&page| page != 0 && page != 65001), charset::of_html(bytes)) {
                (Some(page), _) => decode_code_page(bytes, page),
                (None, named) => charset::decode(bytes, named.as_deref()),
            },
        };
        Some(text.trim_end_matches('\0').to_owned())
    }
}

/// Put a message together. `recipients` and `attachments` have been read already.
pub fn to_message(bag: &Bag, recipients: &[Bag], attachments: Vec<Attachment>) -> Message {
    let class = bag.text(tag::MESSAGE_CLASS).unwrap_or_default().to_ascii_uppercase();
    let mut message = Message { attachments, ..Message::default() };

    let subject = bag.text(tag::SUBJECT).or_else(|| bag.text(tag::NORMALIZED_SUBJECT)).unwrap_or_default();
    // A prefix such as "RE: " is marked by a 1 and its length in front.
    let start = if subject.starts_with('\u{1}') { subject.char_indices().nth(2).map_or(subject.len(), |(at, _)| at) } else { 0 };
    message.subject = subject[start..].trim().to_owned();

    let from = Address::new(
        &bag.text(tag::FROM_NAME).or_else(|| bag.text(tag::SENDER_NAME)).unwrap_or_default(),
        &bag.address(&[tag::FROM_SMTP, tag::FROM_ADDRESS, tag::SENDER_SMTP, tag::SENDER_ADDRESS]),
    );
    if !from.is_empty() {
        message.from.push(from);
    }
    for recipient in recipients {
        let name = recipient.text(tag::DISPLAY_NAME).unwrap_or_default();
        let address = Address::new(&name, &recipient.address(&[tag::SMTP_ADDRESS, tag::EMAIL_ADDRESS, tag::DISPLAY_NAME]));
        let list = match recipient.number(tag::RECIPIENT_TYPE).unwrap_or(1) & 15 {
            2 => &mut message.cc,
            3 => &mut message.bcc,
            _ => &mut message.to,
        };
        if !address.is_empty() && !list.contains(&address) {
            list.push(address);
        }
    }
    if recipients.is_empty() {
        let names = |tag: u16| -> Vec<Address> {
            let text = bag.text(tag).unwrap_or_default();
            let names = text.split(';').map(|name| if name.contains('@') { Address::new("", name) } else { Address::new(name, "") });
            names.filter(|address| !address.is_empty()).collect()
        };
        message.to = names(tag::DISPLAY_TO);
        message.cc = names(tag::DISPLAY_CC);
        message.bcc = names(tag::DISPLAY_BCC);
    }
    message.date = bag.time(tag::SUBMIT_TIME).or_else(|| bag.time(tag::DELIVERY_TIME));

    // The headers it arrived with know what Outlook did not keep.
    if let Some(text) = bag.text(tag::TRANSPORT_HEADERS) {
        let (headers, _) = Headers::parse(text.as_bytes());
        message.reply_to = headers.addresses("reply-to");
        let sent = headers.addresses("from");
        if message.from.first().is_none_or(|from| from.address.is_empty()) && !sent.is_empty() {
            message.from = sent;
        }
        message.date = message.date.or_else(|| date::parse(&headers.text("date")?));
        if message.to.is_empty() && message.cc.is_empty() {
            message.to = headers.addresses("to");
            message.cc = headers.addresses("cc");
        }
    }
    if message.reply_to.is_empty() {
        let names = bag.text(tag::REPLY_TO_NAMES).unwrap_or_default();
        message.reply_to = names.split(';').filter(|name| name.contains('@')).map(|name| Address::new("", name)).collect();
    }
    // A draft was never sent.
    message.date = message.date.or_else(|| bag.time(tag::CREATION_TIME));

    message.text = bag.text(tag::BODY).map(|text| text.replace("\r\n", "\n"));
    message.html = bag.html().filter(|page| !html::is_blank(page));
    if message.html.is_none() {
        if let Some(Value::Bytes(packed)) = bag.get(tag::RTF_COMPRESSED) {
            match rtf::unpack(packed).map(|text| rtf::convert(&text)) {
                Some(Converted::Html(page)) if !html::is_blank(&page) => message.html = Some(page),
                Some(Converted::Text(text)) => message.text = message.text.or(Some(text)),
                _ => {}
            }
        }
    }

    add_details(bag, &class, &mut message.details);
    if class.starts_with("IPM.NOTE.SMIME") && message.attachments.len() == 1 {
        open_signed(&mut message);
    } else if class.starts_with("IPM.NOTE.RPMSG") || message.attachments.iter().any(|a| a.name.eq_ignore_ascii_case("message.rpmsg")) {
        message.notes.push("This message is protected by its sender's company. Only Outlook can open it for the recipients.".to_owned());
    }
    message
}

/// Outlook keeps a signed message as a wrapper with the real one attached.
fn open_signed(message: &mut Message) {
    let wrapped = message.attachments[0].content.read();
    let inside = match smime::open(&wrapped) {
        Cms::Signed(inside) => inside,
        Cms::Encrypted => {
            message.notes.push("This message is encrypted. Only the recipient's mail program can open it.".to_owned());
            return;
        }
        Cms::Other => wrapped,
    };
    if let Some(opened) = mime::parse(inside).filter(|opened| opened.html.is_some() || opened.text.is_some()) {
        message.html = opened.html;
        message.text = opened.text;
        message.attachments = opened.attachments;
        message.notes.extend(opened.notes);
    }
}

fn add_details(bag: &Bag, class: &str, details: &mut Vec<(&'static str, Detail)>) {
    let mut add = |label: &'static str, value: Option<&Value>| {
        let detail = match value {
            Some(Value::Time(time)) => {
                date::from_file_time(*time).map(if class.starts_with("IPM.TASK") { Detail::Day } else { Detail::Time })
            }
            Some(value) => bag.text_of(value).map(|text| Detail::Text(text.trim().to_owned())),
            None => None,
        };
        details.extend(detail.map(|detail| (label, detail)));
    };
    if class.starts_with("IPM.APPOINTMENT") || class.starts_with("IPM.SCHEDULE.MEETING") {
        add("Where", bag.named(named::LOCATION));
        add("Start", bag.named(named::START));
        add("End", bag.named(named::END));
    } else if class.starts_with("IPM.TASK") {
        add("Start", bag.named(named::TASK_START));
        add("Due", bag.named(named::TASK_DUE));
    } else if class.starts_with("IPM.CONTACT") {
        add("Name", bag.get(tag::DISPLAY_NAME));
        add("Company", bag.get(tag::COMPANY));
        add("Job title", bag.get(tag::JOB_TITLE));
        add("Email", bag.named(named::CONTACT_EMAIL));
        add("Business phone", bag.get(tag::BUSINESS_PHONE));
        add("Mobile phone", bag.get(tag::MOBILE_PHONE));
        add("Home phone", bag.get(tag::HOME_PHONE));
        add("Address", bag.named(named::CONTACT_ADDRESS));
    }
}

/// Name and other facts of an attachment; its content comes from the caller.
pub fn describe_attachment(bag: &Bag, attachment: &mut Attachment) {
    let texts = |tags: &[u16]| tags.iter().find_map(|&tag| bag.text(tag));
    if let Some(name) = texts(&[tag::ATTACH_LONG_NAME, tag::ATTACH_FILE_NAME, tag::DISPLAY_NAME]) {
        attachment.name = name;
    }
    if let Some(mime) = bag.text(tag::ATTACH_MIME) {
        attachment.mime = mime.trim().to_ascii_lowercase();
    }
    let id = bag.text(tag::ATTACH_CONTENT_ID).unwrap_or_default();
    attachment.content_id = id.trim().trim_matches(['<', '>']).to_owned();
    attachment.location = bag.text(tag::ATTACH_LOCATION).unwrap_or_default();
    attachment.inline = !attachment.content_id.is_empty();
    // Outlook hides what it shows elsewhere, such as the pictures of a signature.
    attachment.shown = bag.number(tag::ATTACH_HIDDEN).unwrap_or(0) != 0;
}
