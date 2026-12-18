//! The tags of an XML file with their attributes, which is all FreeCAD keeps
//! its documents in; text between tags is not needed.

use std::borrow::Cow;

pub struct Tag<'a> {
    pub name: &'a [u8],
    attributes: &'a [u8],
    /// `</name>`
    pub closing: bool,
    /// `<name/>`
    pub empty: bool,
}

impl<'a> Tag<'a> {
    pub fn attribute(&self, key: &str) -> Option<Cow<'a, str>> {
        let mut rest = self.attributes;
        loop {
            let start = rest.iter().position(|b| !b.is_ascii_whitespace())?;
            rest = &rest[start..];
            let equals = rest.iter().position(|b| *b == b'=')?;
            let name = rest[..equals].trim_ascii_end();
            rest = &rest[equals + 1..];
            let open = rest.iter().position(|b| *b == b'"' || *b == b'\'')?;
            let quote = rest[open];
            rest = &rest[open + 1..];
            let close = rest.iter().position(|b| *b == quote)?;
            if name == key.as_bytes() {
                return Some(unescape(&rest[..close]));
            }
            rest = &rest[close + 1..];
        }
    }
}

fn unescape(raw: &[u8]) -> Cow<'_, str> {
    let text = String::from_utf8_lossy(raw);
    if !text.contains('&') {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = &*text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|end| *end <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let named = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| entity.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match named {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

pub struct Tags<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Tags<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn skip_past(&mut self, end: &[u8]) -> Option<()> {
        let rest = self.data.get(self.at..)?;
        self.at += rest.windows(end.len()).position(|w| w == end)? + end.len();
        Some(())
    }
}

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    fn next(&mut self) -> Option<Tag<'a>> {
        loop {
            let data = self.data;
            let start = self.at + data.get(self.at..)?.iter().position(|b| *b == b'<')?;
            let rest = &data[start..];
            self.at = start + 1;
            if rest.starts_with(b"<!--") {
                self.skip_past(b"-->")?;
                continue;
            }
            if rest.starts_with(b"<![CDATA[") {
                self.skip_past(b"]]>")?;
                continue;
            }
            if rest.starts_with(b"<?") || rest.starts_with(b"<!") {
                self.skip_past(b">")?;
                continue;
            }
            // The end of the tag is the first `>` outside quotes.
            let mut quote = 0u8;
            let mut end = None;
            for (i, b) in rest.iter().enumerate().skip(1) {
                match (*b, quote) {
                    (b'"' | b'\'', 0) => quote = *b,
                    (q, open) if open != 0 && q == open => quote = 0,
                    (b'>', 0) => {
                        end = Some(i);
                        break;
                    }
                    _ => {}
                }
            }
            let end = end?;
            self.at = start + end + 1;
            let inner = &rest[1..end];
            let closing = inner.first() == Some(&b'/');
            let inner = if closing { &inner[1..] } else { inner };
            let empty = inner.last() == Some(&b'/');
            let inner = if empty { &inner[..inner.len() - 1] } else { inner };
            let split = inner.iter().position(u8::is_ascii_whitespace).unwrap_or(inner.len());
            return Some(Tag { name: &inner[..split], attributes: &inner[split..], closing, empty });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tags_and_attributes() {
        let text = br#"<?xml version='1.0'?><!-- a > b --><Doc a="1 > 2"><Property name="Label" type='x'><String value="A &amp; B &#65;"/></Property></Doc>"#;
        let tags: Vec<_> = Tags::new(text).collect();
        let names: Vec<_> = tags.iter().map(|t| (String::from_utf8_lossy(t.name).into_owned(), t.closing, t.empty)).collect();
        assert_eq!(names[0], ("Doc".into(), false, false));
        assert_eq!(tags[0].attribute("a").as_deref(), Some("1 > 2"));
        assert_eq!(tags[1].attribute("type").as_deref(), Some("x"));
        assert_eq!(tags[2].attribute("value").as_deref(), Some("A & B A"));
        assert!(tags[2].empty && tags[3].closing && tags[4].closing);
        assert_eq!(tags.len(), 5);
    }
}
