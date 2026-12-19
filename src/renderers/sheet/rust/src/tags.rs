//! Finds the elements of very large parts without reading them as XML: only
//! the rows and strings that are needed are looked at.

use std::borrow::Cow;

use memchr::memmem::Finder;

use crate::parts::Feed;

/// How the elements of a part are written: some programs put a prefix before
/// every name, `<x:row>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
    prefix: String,
}

impl Names {
    /// Whether the text starts with the start tag of `name`.
    pub fn opens(&self, text: &[u8], name: &str) -> bool {
        text.strip_prefix(b"<")
            .and_then(|t| t.strip_prefix(self.prefix.as_bytes()))
            .and_then(|t| t.strip_prefix(name.as_bytes()))
            .is_some_and(|t| t.first().is_none_or(|b| matches!(b, b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r')))
    }

    /// Whether the text starts with the end tag of `name`.
    pub fn closes(&self, text: &[u8], name: &str) -> bool {
        text.strip_prefix(b"</").and_then(|t| t.strip_prefix(self.prefix.as_bytes())).is_some_and(|t| t.starts_with(name.as_bytes()))
    }

    /// The beginning of a start tag of `name`.
    pub fn start(&self, name: &str) -> String {
        format!("<{}{name}", self.prefix)
    }

    /// The end tag of `name`.
    pub fn end(&self, name: &str) -> String {
        format!("</{}{name}>", self.prefix)
    }
}

/// Parts in UTF-16 are rare enough to be turned as a whole.
pub fn as_utf8(mut feed: Feed) -> Feed {
    if feed.bytes().is_empty() {
        feed.more();
    }
    match feed.bytes() {
        [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..] | [b'<', 0, ..] | [0, b'<', ..] => {
            Feed::whole(uniview_opc::xml::decode(Cow::Owned(feed.rest())).into_owned().into_bytes())
        }
        _ => feed,
    }
}

/// Move behind the start tag of the outermost element. Gives the tag as it is
/// written, and how the elements are called.
pub fn root(feed: &mut Feed) -> Option<(String, Names)> {
    loop {
        let at = loop {
            if let Some(at) = memchr::memchr(b'<', feed.bytes()) {
                break at;
            }
            let all = feed.bytes().len();
            feed.advance(all);
            if !feed.more() {
                return None;
            }
        };
        feed.advance(at);
        let comment = feed.bytes().starts_with(b"<!--");
        let end = feed.until(&Finder::new(if comment { "-->" } else { ">" }))?;
        let tag = String::from_utf8_lossy(&feed.bytes()[..end]).into_owned();
        feed.advance(end);
        if tag.starts_with("<?") || tag.starts_with("<!") {
            continue;
        }
        let name = tag[1..].split([' ', '>', '/', '\t', '\n', '\r']).next().unwrap_or("");
        let prefix = name.split_once(':').map_or(String::new(), |(prefix, _)| format!("{prefix}:"));
        return Some((tag, Names { prefix }));
    }
}

/// The attributes of a start tag: names and values as they are written.
pub struct Attributes<'a> {
    rest: &'a [u8],
}

impl<'a> Attributes<'a> {
    /// `tag` is the start tag with its brackets.
    pub fn new(tag: &'a [u8]) -> Attributes<'a> {
        let at = tag.iter().position(|b| b.is_ascii_whitespace()).unwrap_or(tag.len());
        Attributes { rest: &tag[at..] }
    }
}

impl<'a> Iterator for Attributes<'a> {
    type Item = (&'a [u8], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let rest = self.rest.trim_ascii_start();
        let equal = memchr::memchr(b'=', rest)?;
        let name = rest[..equal].trim_ascii_end();
        let value = rest[equal + 1..].trim_ascii_start();
        let quote = *value.first().filter(|b| matches!(b, b'"' | b'\''))?;
        let end = memchr::memchr(quote, &value[1..])? + 1;
        self.rest = &value[end + 1..];
        Some((name, &value[1..end]))
    }
}

/// A whole number; `None` for anything else.
pub fn integer(text: &[u8]) -> Option<u32> {
    if text.is_empty() || text.len() > 10 {
        return None;
    }
    let n = text.iter().try_fold(0u64, |n, b| b.is_ascii_digit().then(|| n * 10 + u64::from(b - b'0')))?;
    u32::try_from(n).ok()
}

/// `1` or `true`.
pub fn flag(text: &[u8]) -> bool {
    matches!(text, b"1" | b"true" | b"on")
}

/// A number. The usual short ones are read without the exact but slower way.
pub fn number(text: &[u8]) -> Option<f64> {
    const POWERS: [f64; 16] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15];
    let text = text.trim_ascii();
    let digits = text.strip_prefix(b"-").unwrap_or(text);
    if (1..=16).contains(&digits.len()) {
        let (mut n, mut places, mut point) = (0u64, 0usize, false);
        let mut plain = true;
        for &b in digits {
            match b {
                b'0'..=b'9' => {
                    n = n * 10 + u64::from(b - b'0');
                    places += usize::from(point);
                }
                b'.' if !point => point = true,
                _ => {
                    plain = false;
                    break;
                }
            }
        }
        // Below 2^53 and with an exact power of ten, one division is exact.
        if plain && n < 1 << 53 && digits != b"." {
            let v = n as f64 / POWERS[places.min(15)];
            return Some(if digits.len() < text.len() { -v } else { v });
        }
    }
    std::str::from_utf8(text).ok()?.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `B12` as row and column; digits that are missing give no row.
pub fn reference(text: &[u8]) -> Option<(Option<u32>, u32)> {
    let letters = text.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    if letters == 0 || letters > 3 {
        return None;
    }
    let col = text[..letters].iter().fold(0, |n, b| n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1) - 1;
    Some((integer(&text[letters..]).and_then(|row| row.checked_sub(1)), col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for text in ["0", "1", "-1.5", "123456.789", "0.1", "9007199254740993", "1e5", "-2.5E-3", "45000.999999", "0.000001", "12345678901234.5"] {
            assert_eq!(number(text.as_bytes()), text.parse().ok(), "{text}");
        }
        for text in ["", "-", ".", "1.2.3", "abc", "1e999", "NaN", "inf", "--1"] {
            assert_eq!(number(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn attributes_and_references() {
        let tag = b"<c r=\"AB12\"  s = '5' t=\"s\"/>";
        let all: Vec<_> = Attributes::new(tag).collect();
        assert_eq!(all, [(&b"r"[..], &b"AB12"[..]), (b"s", b"5"), (b"t", b"s")]);
        assert_eq!(reference(b"AB12"), Some((Some(11), 27)));
        assert_eq!(reference(b"AB"), Some((None, 27)));
        assert_eq!(reference(b"12"), None);
        assert_eq!(Attributes::new(b"<c r=5 s='").count(), 0);
        assert_eq!((integer(b"42"), integer(b"-1"), integer(b"99999999999")), (Some(42), None, None));
    }

    #[test]
    fn the_root_and_its_prefix() {
        let mut feed = Feed::whole(b"\xEF\xBB\xBF<?xml version='1.0'?><!-- <a> --><x:sst a='1'><x:si>".to_vec());
        let (tag, names) = root(&mut feed).unwrap();
        assert_eq!(tag, "<x:sst a='1'>");
        assert!(names.opens(feed.bytes(), "si") && !names.opens(feed.bytes(), "s"));
        assert_eq!(names.end("si"), "</x:si>");
        let utf16: Vec<u8> = "<a>é</a>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(as_utf8(Feed::whole(utf16)).bytes(), "<a>é</a>".as_bytes());
    }
}
