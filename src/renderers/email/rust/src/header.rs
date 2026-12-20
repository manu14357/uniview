//! The headers of a message or part: fields, words in other character sets,
//! parameters and addresses.

use crate::charset;
use crate::message::{Address, MAX_PARTS};
use crate::transfer::{decode_base64, decode_quoted_printable, line_at};
use uniview_cfb::text::decode_label;

/// The fields of a header block. Names are compared without case.
pub struct Headers<'a> {
    fields: Vec<(&'a [u8], Vec<u8>)>,
}

impl<'a> Headers<'a> {
    /// Read the headers; gives also where the body starts.
    pub fn parse(data: &'a [u8]) -> (Headers<'a>, usize) {
        let mut fields: Vec<(&[u8], Vec<u8>)> = Vec::new();
        let mut at = 0;
        while at < data.len() {
            let (line, next) = line_at(data, at);
            if line.is_empty() {
                return (Headers { fields }, next);
            }
            if matches!(line[0], b' ' | b'\t') {
                if let Some((_, value)) = fields.last_mut() {
                    value.extend_from_slice(line);
                } else if line.iter().any(|b| !b.is_ascii_whitespace()) {
                    return (Headers { fields }, at); // text without any headers
                }
            } else if let Some((name, value)) = split_field(line) {
                if fields.len() < MAX_PARTS {
                    fields.push((name, value.to_vec()));
                }
            } else if fields.is_empty() {
                return (Headers { fields }, at);
            }
            // Another line without a name is a mistake in the middle: skipped.
            at = next;
        }
        (Headers { fields }, data.len())
    }

    pub fn raw(&self, name: &str) -> Option<&[u8]> {
        self.fields.iter().find(|(field, _)| field.eq_ignore_ascii_case(name.as_bytes())).map(|(_, value)| &value[..])
    }

    /// A field as text, its encoded words decoded.
    pub fn text(&self, name: &str) -> Option<String> {
        let text = decode_words(self.raw(name)?);
        Some(text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|text| !text.is_empty())
    }

    /// The addresses of all fields of this name.
    pub fn addresses(&self, name: &str) -> Vec<Address> {
        let fields = self.fields.iter().filter(|(field, _)| field.eq_ignore_ascii_case(name.as_bytes()));
        fields.flat_map(|(_, value)| parse_addresses(value)).take(MAX_PARTS).collect()
    }

    /// Whether these look like the headers of a mail, not of any text.
    pub fn is_mail(&self) -> bool {
        ["from", "to", "subject", "date", "received", "message-id", "mime-version", "content-type", "return-path", "sender", "cc", "bcc", "x-mailer", "delivered-to"]
            .iter()
            .any(|name| self.raw(name).is_some())
    }
}

fn split_field(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = line.iter().position(|&b| b == b':')?;
    let (name, value) = (line[..colon].trim_ascii_end(), &line[colon + 1..]);
    let valid = !name.is_empty() && name.iter().all(|b| (33..127).contains(b));
    valid.then_some((name, value.trim_ascii_start()))
}

/// A field with parameters, such as `Content-Type: text/plain; charset=utf-8`.
#[derive(Debug, Default)]
pub struct Parameters {
    /// The part in front of the parameters, in lower case.
    pub value: String,
    parameters: Vec<(String, String)>,
}

impl Parameters {
    pub fn parse(field: &[u8]) -> Parameters {
        let mut pieces = split_outside_quotes(field, b';').into_iter();
        let value = String::from_utf8_lossy(pieces.next().unwrap_or(&[])).trim().to_ascii_lowercase();
        let mut plain: Vec<(String, String)> = Vec::new();
        // Long or foreign values come in numbered sections: name*0*=, name*1=.
        let mut sections: Vec<(String, u32, bool, Vec<u8>)> = Vec::new();
        for piece in pieces.take(MAX_PARTS) {
            let Some(equals) = piece.iter().position(|&b| b == b'=') else { continue };
            let name = String::from_utf8_lossy(&piece[..equals]).trim().to_ascii_lowercase();
            let value = unquote(piece[equals + 1..].trim_ascii());
            match name.split_once('*') {
                None => plain.push((name, decode_words(&value).trim().to_owned())),
                Some((name, rest)) => {
                    let encoded = rest.is_empty() || rest.ends_with('*');
                    let number = rest.trim_end_matches('*').parse().unwrap_or(0);
                    sections.push((name.to_owned(), number, encoded, value));
                }
            }
        }
        sections.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        let mut parameters = Vec::new();
        for group in sections.chunk_by(|a, b| a.0 == b.0) {
            parameters.push((group[0].0.clone(), join_sections(group)));
        }
        // The plain value stands by for programs that know no other; it comes second.
        parameters.extend(plain);
        Parameters { value, parameters }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.parameters.iter().find(|(key, value)| key == name && !value.is_empty()).map(|(_, value)| value.as_str())
    }
}

fn join_sections(group: &[(String, u32, bool, Vec<u8>)]) -> String {
    let mut charset = None;
    let mut bytes = Vec::new();
    for (i, (_, _, encoded, value)) in group.iter().enumerate() {
        let mut value = &value[..];
        if *encoded && i == 0 {
            // charset'language'text
            let mut quotes = value.iter().enumerate().filter(|(_, &b)| b == b'\'').map(|(at, _)| at);
            if let (Some(first), Some(second)) = (quotes.next(), quotes.next()) {
                charset = Some(String::from_utf8_lossy(&value[..first]).into_owned());
                value = &value[second + 1..];
            }
        }
        if *encoded {
            bytes.extend(decode_percent(value));
        } else {
            bytes.extend_from_slice(value);
        }
    }
    let text = charset::decode(&bytes, charset.as_deref());
    // Some programs put encoded words in the sections.
    if text.contains("=?") { decode_words(text.as_bytes()) } else { text }
}

pub fn decode_percent(text: &[u8]) -> Vec<u8> {
    let hex = |at: usize| text.get(at).and_then(|&b| (b as char).to_digit(16));
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        match (text[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high << 4 | low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// Cut at a separator that is not inside quotes.
fn split_outside_quotes(text: &[u8], separator: u8) -> Vec<&[u8]> {
    let mut pieces = Vec::new();
    let (mut start, mut quoted, mut at) = (0, false, 0);
    while at < text.len() {
        match text[at] {
            b'\\' if quoted => at += 1,
            b'"' => quoted = !quoted,
            byte if byte == separator && !quoted => {
                pieces.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    pieces.push(&text[start.min(text.len())..]);
    pieces
}

fn unquote(text: &[u8]) -> Vec<u8> {
    let Some(rest) = text.strip_prefix(b"\"") else { return text.to_vec() };
    let mut out = Vec::with_capacity(rest.len());
    let mut at = 0;
    while at < rest.len() && rest[at] != b'"' {
        // Windows paths are not escaped, whatever the rules say.
        if rest[at] == b'\\' && matches!(rest.get(at + 1), Some(b'"' | b'\\')) {
            at += 1;
        }
        out.push(rest[at]);
        at += 1;
    }
    out
}

/// Decode a header text with its encoded words, `=?utf-8?Q?caf=C3=A9?=`.
/// Neighbours in one character set are joined before they are decoded, because
/// some programs cut them in the middle of a character.
pub fn decode_words(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut held: Option<(String, Vec<u8>)> = None;
    let flush = |held: &mut Option<(String, Vec<u8>)>, out: &mut String| {
        if let Some((charset, bytes)) = held.take() {
            out.push_str(&charset::decode(&bytes, Some(&charset)));
        }
    };
    let mut at = 0;
    let mut plain_from = 0;
    while at < raw.len() {
        let word = if raw[at] == b'=' { encoded_word(&raw[at..]) } else { None };
        let Some((charset, bytes, length)) = word else {
            at += 1;
            continue;
        };
        let between = &raw[plain_from..at];
        // Blanks between two encoded words are not part of the text.
        if held.is_none() || !between.trim_ascii().is_empty() {
            flush(&mut held, &mut out);
            out.push_str(&charset::guess(between));
        }
        match &mut held {
            Some((name, all)) if name.eq_ignore_ascii_case(&charset) => all.extend(bytes),
            _ => {
                flush(&mut held, &mut out);
                held = Some((charset, bytes));
            }
        }
        at += length;
        plain_from = at;
    }
    flush(&mut held, &mut out);
    out.push_str(&charset::guess(&raw[plain_from.min(raw.len())..]));
    out
}

/// An encoded word at the start of `text`: its character set, bytes and length.
fn encoded_word(text: &[u8]) -> Option<(String, Vec<u8>, usize)> {
    let rest = text.strip_prefix(b"=?")?;
    let first = rest.iter().take(80).position(|&b| b == b'?')?;
    // A language may follow the name: utf-8*en.
    let charset = String::from_utf8_lossy(&rest[..first]);
    let charset = charset.split('*').next().unwrap_or("").to_owned();
    // Not a character set at all: the text stays as it is. This comes before
    // the word is read, which may go on to the end of a very long field.
    if charset.contains(' ') && decode_label(b"", &charset).is_none() {
        return None;
    }
    let encoding = rest.get(first + 1)?.to_ascii_lowercase();
    if charset.is_empty() || rest.get(first + 2) != Some(&b'?') || !matches!(encoding, b'b' | b'q') {
        return None;
    }
    let content = &rest[first + 3..];
    // In Q, "?=" can also be a question mark before a code: "?=20". The word
    // ends where no code follows. A word that was cut off ends with the line.
    let mut end = None;
    for at in 0..content.len() {
        if content[at..].starts_with(b"?=") {
            let code = content.get(at + 2..at + 4).is_some_and(|two| two.iter().all(u8::is_ascii_hexdigit));
            if !(encoding == b'q' && code && content[at + 2..].windows(2).any(|w| w == b"?=")) {
                end = Some(at);
                break;
            }
        }
    }
    let (content, closed) = match end {
        Some(end) => (&content[..end], 2),
        None => (content, 0),
    };
    let bytes = if encoding == b'b' { decode_base64(content) } else { decode_quoted_printable(content, true) };
    Some((charset, bytes, 2 + first + 3 + content.len() + closed))
}

/// Read a list of addresses, with names, comments and groups.
pub fn parse_addresses(raw: &[u8]) -> Vec<Address> {
    let mut list = Vec::new();
    let mut current = Building::default();
    let mut at = 0;
    while at < raw.len() && list.len() < MAX_PARTS {
        let byte = raw[at];
        at += 1;
        match byte {
            // A quote that nothing closes is only a letter.
            b'"' if !raw[at..].contains(&b'"') => {}
            b'"' => {
                let start = at;
                while at < raw.len() && raw[at] != b'"' {
                    at += if raw[at] == b'\\' { 2 } else { 1 };
                }
                let end = at.min(raw.len());
                current.name.extend(unquote(&[b"\"", &raw[start..end]].concat()));
                at = end + 1;
            }
            b'(' => {
                let (start, mut depth) = (at, 1);
                while at < raw.len() && depth > 0 {
                    match raw[at] {
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        b'\\' => at += 1,
                        _ => {}
                    }
                    at += 1;
                }
                let end = at.min(raw.len());
                current.comment = raw[start..end].strip_suffix(b")").unwrap_or(&raw[start..end]).to_vec();
            }
            b'<' => {
                let end = raw[at..].iter().position(|&b| b == b'>').map_or(raw.len(), |length| at + length);
                // An old route stands in front of the address: @a,@b:user@c.
                let inside = &raw[at..end];
                let route = if inside.starts_with(b"@") { inside.iter().position(|&b| b == b':') } else { None };
                current.address = Some(inside[route.map_or(0, |colon| colon + 1)..].to_vec());
                at = end + 1;
            }
            // "Team: a@x, b@x;" names a group. Its members are what counts.
            b':' if !current.name.contains(&b'@') => {
                let group = std::mem::take(&mut current);
                if raw[at..].trim_ascii().first().is_none_or(|&b| b == b';') {
                    list.extend(group.finish());
                }
            }
            b',' | b';' => list.extend(std::mem::take(&mut current).finish()),
            _ => current.name.push(byte),
        }
    }
    list.extend(current.finish());
    list
}

#[derive(Default)]
struct Building {
    name: Vec<u8>,
    address: Option<Vec<u8>>,
    comment: Vec<u8>,
}

impl Building {
    fn finish(self) -> Option<Address> {
        let text = |raw: &[u8]| decode_words(raw).split_whitespace().collect::<Vec<_>>().join(" ");
        let (name, comment) = (text(&self.name), text(&self.comment));
        let address = match &self.address {
            Some(address) => Address::new(if name.is_empty() { &comment } else { &name }, &text(address)),
            // Without brackets, the address stands alone, or with a name in a comment.
            None if name.contains('@') => Address::new(&comment, &name.replace(' ', "")),
            None => Address::new(&name, ""),
        };
        Some(address).filter(|address| !address.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> String {
        decode_words(text.as_bytes())
    }

    #[test]
    fn decodes_encoded_words() {
        assert_eq!(words("=?utf-8?Q?caf=C3=A9_au_lait?="), "café au lait");
        assert_eq!(words("=?UTF-8?b?Y2Fmw6k=?= and =?iso-8859-1?q?th=E9?="), "café and thé");
        assert_eq!(words("=?iso-2022-jp?B?GyRCJDMbKEI=?="), "こ");
        assert_eq!(words("=?utf-8*en?q?hi?="), "hi");
        assert_eq!(words("no words = here =? or ?= here"), "no words = here =? or ?= here");
        assert_eq!(words("Ren\u{e9}"), "René");
    }

    #[test]
    fn joins_neighbours_cut_inside_a_character() {
        assert_eq!(words("=?utf-8?B?5pel5g==?=\r\n =?utf-8?B?nKw=?="), "日本");
        assert_eq!(words("=?utf-8?Q?=E6=97?= =?utf-8?Q?=A5?="), "日");
        assert_eq!(words("=?utf-8?Q?a?= =?iso-8859-1?Q?=E9?="), "aé");
        assert_eq!(words("=?utf-8?Q?a?= b =?utf-8?Q?c?="), "a b c");
    }

    #[test]
    fn decodes_words_that_break_the_rules() {
        assert_eq!(words("=?utf-8?Q?two words?="), "two words");
        assert_eq!(words("=?utf-8?Q?cut off"), "cut off");
        assert_eq!(words("=?utf-8?Q?really?=20yes?="), "really? yes");
        assert_eq!(words("=?utf-8?Q?one?==?utf-8?Q?two?="), "onetwo");
        assert_eq!(words("=?x-unknown?Q?=E9?="), "é");
        assert_eq!(words("=?utf-8?X?abc?="), "=?utf-8?X?abc?=");
        assert_eq!(words("=?"), "=?");
        assert_eq!(words("=?utf-8?Q?"), "");
    }

    #[test]
    fn reads_parameters() {
        let p = Parameters::parse(b"Multipart/Mixed; boundary=\"a;b\\\"c\"; Charset = UTF-8 ;x");
        assert_eq!(p.value, "multipart/mixed");
        assert_eq!(p.get("boundary"), Some("a;b\"c"));
        assert_eq!(p.get("charset"), Some("UTF-8"));
        assert_eq!(p.get("x"), None);
        let name = |text: &str| Parameters::parse(text.as_bytes()).get("filename").unwrap_or("").to_owned();
        assert_eq!(name("attachment; filename=my file.pdf"), "my file.pdf");
        assert_eq!(name("attachment; filename*=UTF-8''na%C3%AFve%20plan.pdf"), "naïve plan.pdf");
        assert_eq!(name("a; filename*1=\" b.txt\"; filename*0*=utf-8'en'%C3%A9"), "é b.txt");
        assert_eq!(name("a; filename=\"plain.pdf\"; filename*=UTF-8''best.pdf"), "best.pdf");
        assert_eq!(name("a; filename=\"=?utf-8?B?w6kudHh0?=\""), "é.txt");
        assert_eq!(name("a; filename*=iso-2022-jp''%1B%24B%243%1B%28B.txt"), "こ.txt");
        assert_eq!(name("a; filename=\"C:\\temp\\x.doc\""), "C:\\temp\\x.doc");
        assert_eq!(name("a; filename=\"not closed.doc"), "not closed.doc");
    }

    fn addresses(text: &str) -> Vec<(String, String)> {
        parse_addresses(text.as_bytes()).into_iter().map(|a| (a.name, a.address)).collect()
    }

    fn pair(name: &str, address: &str) -> (String, String) {
        (name.to_owned(), address.to_owned())
    }

    #[test]
    fn reads_addresses() {
        assert_eq!(
            addresses("a@x.com, \"Doe, Jane\" <jane@x.com>, Bob <bob@x.com>, carl@x.com (Carl C.)"),
            [pair("", "a@x.com"), pair("Doe, Jane", "jane@x.com"), pair("Bob", "bob@x.com"), pair("Carl C.", "carl@x.com")]
        );
        assert_eq!(addresses("=?utf-8?Q?M=C3=BCller=2C_Eva?= <eva@x.com>"), [pair("Müller, Eva", "eva@x.com")]);
        assert_eq!(addresses("\"=?utf-8?Q?M=C3=BCller?=\" <eva@x.com>"), [pair("Müller", "eva@x.com")]);
        assert_eq!(addresses("\"a@x.com\" <a@x.com>"), [pair("", "a@x.com")]);
        assert_eq!(addresses("<@relay,@other:a@x.com>"), [pair("", "a@x.com")]);
    }

    #[test]
    fn reads_groups_and_broken_addresses() {
        assert_eq!(addresses("Team: a@x.com, B <b@x.com>;"), [pair("", "a@x.com"), pair("B", "b@x.com")]);
        assert_eq!(addresses("undisclosed-recipients:;"), [pair("undisclosed-recipients", "")]);
        assert_eq!(addresses("Only A Name"), [pair("Only A Name", "")]);
        assert_eq!(addresses("\"open <a@x.com>"), [pair("open", "a@x.com")]);
        assert_eq!(addresses("Ann <a@x.com"), [pair("Ann", "a@x.com")]);
        assert_eq!(addresses(" , ,; <>"), []);
        assert_eq!(addresses("a (b (c) \\) d"), [pair("a", "")]);
    }

    #[test]
    fn reads_fields() {
        let data = b"Subject: one\r\n two\r\nBad line\r\nX : y\r\nTO: a@x\r\nto: b@x\r\n\r\nBody";
        let (headers, body) = Headers::parse(data);
        assert_eq!(&data[body..], b"Body");
        assert_eq!(headers.text("subject").unwrap(), "one two");
        assert_eq!(headers.text("x").unwrap(), "y");
        assert_eq!(headers.addresses("To").len(), 2);
        let (headers, body) = Headers::parse(b"\nText: not a header");
        assert!(headers.raw("text").is_none() && body == 1);
        assert_eq!(Headers::parse(b"Just text\nmore").1, 0);
    }
}
