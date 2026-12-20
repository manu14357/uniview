//! What an email comes down to, whatever file it was read from.

use std::cell::OnceCell;

/// Parts or recipients beyond this are not read: no real mail has as many.
pub const MAX_PARTS: usize = 10_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Address {
    pub name: String,
    pub address: String,
}

impl Address {
    pub fn new(name: &str, address: &str) -> Address {
        let clean = |text: &str| text.chars().filter(|&c| !c.is_control() && !turns_text(c)).collect::<String>().trim().to_owned();
        let (name, address) = (clean(name), clean(address));
        // Outlook puts quotes around an address that it did not know.
        let name = name.trim_matches('\'');
        Address {
            name: if name.eq_ignore_ascii_case(&address) { String::new() } else { name.to_owned() },
            address,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.address.is_empty()
    }
}

/// The content of an attachment, which is decoded when somebody wants it.
pub trait Content {
    fn size(&self) -> usize;
    fn read(&self) -> Vec<u8>;
}

impl Content for Vec<u8> {
    fn size(&self) -> usize {
        self.len()
    }

    fn read(&self) -> Vec<u8> {
        self.clone()
    }
}

pub struct Attachment {
    pub name: String,
    pub mime: String,
    /// Content-ID without its brackets, by which the HTML body refers to pictures.
    pub content_id: String,
    /// Address under which a saved web page refers to it.
    pub location: String,
    /// The message is meant to show it in its text.
    pub inline: bool,
    /// It is shown in the body already, so the list leaves it out.
    pub shown: bool,
    pub content: Box<dyn Content>,
    pub size: OnceCell<usize>,
}

impl Attachment {
    pub fn new(name: &str, mime: &str, content: impl Content + 'static) -> Attachment {
        Attachment {
            name: name.to_owned(),
            mime: mime.trim().to_ascii_lowercase(),
            content_id: String::new(),
            location: String::new(),
            inline: false,
            shown: false,
            content: Box::new(content),
            size: OnceCell::new(),
        }
    }

    pub fn size(&self) -> usize {
        *self.size.get_or_init(|| self.content.size())
    }
}

#[derive(Default)]
pub struct Message {
    pub subject: String,
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    /// Milliseconds since 1970 in UTC.
    pub date: Option<f64>,
    pub html: Option<String>,
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    /// Further facts with their names, such as the place of a meeting.
    pub details: Vec<(&'static str, Detail)>,
    /// What the reader should know, such as that the message is encrypted.
    pub notes: Vec<String>,
}

pub enum Detail {
    Text(String),
    /// Milliseconds since 1970 in UTC; the page writes it in the reader's way.
    Time(f64),
    /// A day, as its start in UTC: the same day wherever the reader is.
    Day(f64),
}

impl Message {
    /// Give every attachment a name that is safe to show and to save under.
    pub fn name_attachments(&mut self) {
        for (i, attachment) in self.attachments.iter_mut().enumerate() {
            if attachment.mime.is_empty() || !attachment.mime.contains('/') {
                attachment.mime = mime_of(&attachment.name).unwrap_or("application/octet-stream").to_owned();
            }
            let mut name = safe_name(&attachment.name);
            if name.is_empty() {
                name = format!("attachment-{}", i + 1);
            }
            if !name.contains('.') {
                if let Some(extension) = extension_of(&attachment.mime) {
                    name = format!("{name}.{extension}");
                }
            }
            attachment.name = name;
        }
    }
}

/// Characters that turn the reading direction of what follows, with which
/// `exe.txt` can be made to look like `txt.exe`, and one address like another.
fn turns_text(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Letters of a file name that are kept.
const MAX_NAME: usize = 200;

/// A file name without folders, and without characters that nobody sees.
fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).find(|part| !part.trim().is_empty()).unwrap_or("");
    let hidden = |c: char| c.is_control() || turns_text(c) || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}');
    let name: String = last.chars().filter(|&c| !hidden(c)).map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let name = name.trim().trim_end_matches('.');
    let length = name.chars().count();
    if length <= MAX_NAME {
        return name.to_owned();
    }
    // The ending says what the file is, so it must not get lost.
    let ending = name.rfind('.').map_or("", |at| &name[at..]);
    let ending = if ending.chars().count() <= 20 { ending } else { "" };
    let start = name.chars().take(MAX_NAME - 1 - ending.chars().count());
    format!("{}…{ending}", start.collect::<String>())
}

const TYPES: [(&str, &str); 24] = [
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("svg", "image/svg+xml"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("txt", "text/plain"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("csv", "text/csv"),
    ("ics", "text/calendar"),
    ("vcf", "text/vcard"),
    ("eml", "message/rfc822"),
    ("msg", "application/vnd.ms-outlook"),
    ("rtf", "application/rtf"),
    ("zip", "application/zip"),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    ("txt", "message/delivery-status"),
];

pub fn mime_of(name: &str) -> Option<&'static str> {
    let (_, extension) = name.rsplit_once('.')?;
    TYPES.iter().find(|(known, _)| extension.eq_ignore_ascii_case(known)).map(|(_, mime)| *mime)
}

fn extension_of(mime: &str) -> Option<&'static str> {
    TYPES.iter().find(|(_, known)| *known == mime).map(|(extension, _)| *extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(safe_name("C:\\Users\\a\\plan.pdf"), "plan.pdf");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("photo\u{202e}gnp.exe"), "photognp.exe");
        assert_eq!(safe_name("a:b?.txt "), "a_b_.txt");
        assert_eq!(safe_name("日本.txt"), "日本.txt");
        assert_eq!(safe_name(".."), "");
        assert_eq!(safe_name(&format!("{}.pdf.exe", "a".repeat(300))), format!("{}….exe", "a".repeat(195)));
        assert_eq!(safe_name(&"é".repeat(300)).chars().count(), 200);
    }

    #[test]
    fn an_address_cannot_be_turned_round() {
        let address = Address::new("Bank\u{202e}", "\u{2067}moc.knab@x.com");
        assert_eq!((address.name.as_str(), address.address.as_str()), ("Bank", "moc.knab@x.com"));
    }

    #[test]
    fn attachments_without_a_name_get_one() {
        let mut message = Message::default();
        message.attachments.push(Attachment::new("", "image/PNG", vec![]));
        message.attachments.push(Attachment::new("scan", "image/tiff", vec![]));
        message.attachments.push(Attachment::new("plan.pdf", "", vec![]));
        message.attachments.push(Attachment::new("", "", vec![]));
        message.name_attachments();
        let names: Vec<_> = message.attachments.iter().map(|a| (a.name.as_str(), a.mime.as_str())).collect();
        assert_eq!(
            names,
            [
                ("attachment-1.png", "image/png"),
                ("scan.tif", "image/tiff"),
                ("plan.pdf", "application/pdf"),
                ("attachment-4", "application/octet-stream"),
            ]
        );
    }
}
