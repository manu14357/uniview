//! Finds the tags in a large text of XML without reading all of it.

use memchr::{memchr, memchr3};

use crate::tags::Attributes;

#[derive(Clone, Copy, Debug)]
pub struct Tag {
    pub start: usize,
    /// Behind the closing bracket.
    pub end: usize,
    /// `</x>`
    pub closing: bool,
    /// `<x/>`
    pub empty: bool,
}

impl Tag {
    /// The name with its prefix.
    pub fn full_name<'a>(&self, text: &'a str) -> &'a str {
        let inside = &text[self.start + 1 + usize::from(self.closing)..self.end - 1];
        let length = inside.bytes().position(|b| b.is_ascii_whitespace() || b == b'/').unwrap_or(inside.len());
        &inside[..length]
    }

    /// The name without its prefix. The names asked for here are the same in
    /// no two parts of OpenDocument.
    pub fn name<'a>(&self, text: &'a str) -> &'a str {
        let name = self.full_name(text);
        name.split_once(':').map_or(name, |(_, name)| name)
    }

    pub fn attributes<'a>(&self, text: &'a str) -> Attributes<'a> {
        Attributes::new(&text.as_bytes()[self.start..self.end])
    }
}

/// The first tag from `at` on that ends before `end`.
pub fn tag(text: &str, mut at: usize, end: usize) -> Option<Tag> {
    let bytes = &text.as_bytes()[..end];
    loop {
        let start = at + memchr(b'<', bytes.get(at..)?)?;
        let skipped = match bytes.get(start + 1)? {
            b'?' => Some("?>"),
            b'!' if bytes[start..].starts_with(b"<!--") => Some("-->"),
            b'!' if bytes[start..].starts_with(b"<![CDATA[") => Some("]]>"),
            b'!' => Some(">"),
            _ => None,
        };
        if let Some(close) = skipped {
            at = start + memchr::memmem::find(&bytes[start..], close.as_bytes())? + close.len();
            continue;
        }
        // A bracket inside of quotes does not end the tag.
        let mut close = start + 1;
        loop {
            close += memchr3(b'>', b'"', b'\'', &bytes[close..])?;
            match bytes[close] {
                b'>' => break,
                quote => close += 2 + memchr(quote, &bytes[close + 1..])?,
            }
        }
        return Some(Tag { start, end: close + 1, closing: bytes[start + 1] == b'/', empty: bytes[close - 1] == b'/' });
    }
}

/// Where an element ends whose first tag is `open`.
pub fn element_end(text: &str, open: &Tag, end: usize) -> usize {
    if open.empty {
        return open.end;
    }
    let name = open.full_name(text);
    let (mut at, mut depth) = (open.end, 1);
    while let Some(tag) = tag(text, at, end) {
        at = tag.end;
        if tag.full_name(text) == name && !tag.empty {
            depth = if tag.closing { depth - 1 } else { depth + 1 };
            if depth == 0 {
                return at;
            }
        }
    }
    end
}

/// The text of a cell that has nothing but one plain paragraph, which most
/// have, and the place behind the cell; `at` is behind its first tag.
pub fn plain_cell(text: &str, at: usize) -> Option<(&str, usize)> {
    let inside = text[at..].strip_prefix("<text:p>")?;
    let length = memchr(b'<', inside.as_bytes())?;
    let (inside, rest) = inside.split_at(length);
    let rest = rest.strip_prefix("</text:p></table:")?;
    let close = rest.strip_prefix("table-cell>").or_else(|| rest.strip_prefix("covered-table-cell>"))?;
    let spaces = inside.contains("  ") || inside.contains(['\n', '\t', '\r']) || inside.starts_with(' ') || inside.ends_with(' ');
    (!spaces).then_some((inside, text.len() - close.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_elements() {
        let text = "x<!-- <a> --><t:a b='1>2' c=\"it's\"><t:a/><![CDATA[<t:a>]]></t:a></t:a><z/>";
        let first = tag(text, 0, text.len()).unwrap();
        assert_eq!((first.name(text), first.closing, first.empty), ("a", false, false));
        assert_eq!(first.attributes(text).count(), 2);
        assert_eq!(&text[element_end(text, &first, text.len())..], "</t:a><z/>");
        for cut in 0..text.len() {
            let mut at = 0;
            while let Some(tag) = tag(text, at, cut) {
                assert!(element_end(text, &tag, cut) <= cut);
                at = tag.end;
            }
        }
    }

    #[test]
    fn cells_of_one_paragraph() {
        let text = "<text:p>a &amp; b</text:p></table:table-cell><next>";
        assert_eq!(plain_cell(text, 0), Some(("a &amp; b", text.len() - 6)));
        for other in ["<text:p>a  b</text:p></table:table-cell>", "<text:p>a<text:s/></text:p></table:table-cell>", "<text:p>a</text:p><text:p>", "<text:p>a"] {
            assert_eq!(plain_cell(other, 0), None);
        }
    }
}
