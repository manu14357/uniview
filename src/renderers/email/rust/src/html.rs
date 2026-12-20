//! The HTML of a message: pictures put into it, and text made into it.

use std::collections::HashMap;

use crate::message::Attachment;
use crate::mime::content_id_of;
use crate::transfer::encode_base64;

/// A page can show a picture many times; this is the most that it may grow to.
const MAX_PICTURES: usize = 64 << 20;

/// Pictures that every browser shows.
pub fn is_web_picture(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/jpg" | "image/pjpeg" | "image/x-png" | "image/gif" | "image/webp" | "image/bmp" | "image/svg+xml" | "image/avif" | "image/x-icon"
    )
}

/// The type of a picture by its first bytes, as the name is often wrong.
fn picture_type(data: &[u8], mime: &str) -> Option<&'static str> {
    Some(match data {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'B', b'M', ..] => "image/bmp",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ if mime == "image/svg+xml" => "image/svg+xml",
        _ if mime == "image/avif" => "image/avif",
        _ if mime == "image/x-icon" => "image/x-icon",
        _ => return None,
    })
}

/// Put the pictures that the page refers to into it, as `data:` addresses. The
/// frame the page is shown in may not read anything from outside.
pub fn embed_pictures(html: &str, attachments: &mut [Attachment]) -> String {
    let mut out = String::with_capacity(html.len());
    let mut urls: Vec<Option<String>> = attachments.iter().map(|_| None).collect();
    let index = Index::of(attachments);
    let mut grown = 0;
    let mut rest = html;
    while let Some(at) = next_address(rest) {
        let (before, address) = rest.split_at(at);
        out.push_str(before);
        let quote = before.chars().next_back().filter(|c| matches!(c, '"' | '\''));
        let ends = |c: char| match quote {
            Some(quote) => c == quote,
            None => c.is_whitespace() || matches!(c, '"' | '\'' | '>' | ')'),
        };
        let length = address.find(ends).unwrap_or(address.len());
        let (address, after) = address.split_at(length);
        rest = after;
        let found = index.find(address);
        let url = found.and_then(|i| {
            if urls[i].is_none() {
                let data = attachments[i].content.read();
                let mut url = String::new();
                if let Some(mime) = picture_type(&data, &attachments[i].mime) {
                    url = format!("data:{mime};base64,");
                    encode_base64(&data, &mut url);
                }
                urls[i] = Some(url);
            }
            urls[i].as_deref().filter(|url| !url.is_empty() && grown + url.len() <= MAX_PICTURES).map(|url| (i, url))
        });
        match url {
            Some((i, url)) => {
                grown += url.len();
                attachments[i].shown = true;
                out.push_str(url);
            }
            None => out.push_str(address),
        }
    }
    out.push_str(rest);
    out
}

/// Where the next address of a picture starts: behind `src=`, `background=` or
/// `url(`, and at any `cid:`.
fn next_address(html: &str) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let here = &bytes[at..];
        let starts = |word: &[u8]| here.len() >= word.len() && here[..word.len()].eq_ignore_ascii_case(word);
        let skip = match bytes[at] | 0x20 {
            b'c' if starts(b"cid:") => return Some(at),
            b's' if starts(b"src") => 3,
            b'b' if starts(b"background") => 10,
            b'u' if starts(b"url(") => 4,
            _ => {
                at += 1;
                continue;
            }
        };
        let blanks = |from: usize| bytes[from.min(bytes.len())..].iter().take_while(|b| b.is_ascii_whitespace()).count();
        let mut next = at + skip;
        if skip != 4 {
            next += blanks(next);
            if bytes.get(next) != Some(&b'=') {
                at = next.max(at + 1);
                continue;
            }
            next += 1;
        }
        next += blanks(next);
        if matches!(bytes.get(next), Some(b'"' | b'\'')) {
            next += 1;
        }
        return Some(next.min(bytes.len()));
    }
    None
}

/// The attachments by what a page calls them. The first of several counts.
#[derive(Default)]
struct Index {
    ids: HashMap<String, usize>,
    names: HashMap<String, usize>,
    places: HashMap<String, usize>,
}

impl Index {
    fn of(attachments: &[Attachment]) -> Index {
        let mut index = Index::default();
        for (i, attachment) in attachments.iter().enumerate() {
            index.ids.entry(attachment.content_id.to_ascii_lowercase()).or_insert(i);
            index.names.entry(attachment.name.to_ascii_lowercase()).or_insert(i);
            index.places.entry(attachment.location.clone()).or_insert(i);
        }
        index
    }

    /// The attachment an address means: by Content-ID, or by its place or name
    /// when a web page was saved as a mail.
    fn find(&self, address: &str) -> Option<usize> {
        let address = address.trim().replace("&amp;", "&");
        let named = |name: &str| self.names.get(&name.to_ascii_lowercase()).copied();
        if let Some(id) = address.get(..4).filter(|start| start.eq_ignore_ascii_case("cid:")).and(address.get(4..)) {
            let id = content_id_of(id);
            if id.is_empty() {
                return None;
            }
            return self.ids.get(&id.to_ascii_lowercase()).copied().or_else(|| named(id.split('@').next().unwrap_or("")));
        }
        if address.is_empty() || address.starts_with("data:") || address.starts_with('#') {
            return None;
        }
        self.places.get(&address).copied().or_else(|| {
            let relative = !address.contains(':') && !address.starts_with("//");
            if relative { named(&content_id_of(address.rsplit('/').next().unwrap_or(""))) } else { None }
        })
    }
}

/// Whether a page shows nothing: programs send an empty one next to the text.
pub fn is_blank(html: &str) -> bool {
    if ["<img", "<hr", "<table", "background"].iter().any(|word| find_ignoring_case(html, word).is_some()) {
        return false;
    }
    let mut rest = html;
    if let Some(body) = find_ignoring_case(html, "<body") {
        rest = &html[body..];
    }
    let says = |text: &str| !text.replace("&nbsp;", " ").replace("&#160;", " ").trim().is_empty();
    while let Some(open) = rest.find('<') {
        if says(&rest[..open]) {
            return false;
        }
        let tag = &rest[open..];
        let skipped = ["style", "title", "script"].iter().find(|name| {
            tag.get(1..1 + name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name))
        });
        let end = match skipped {
            Some(name) => find_ignoring_case(tag, &format!("</{name}")).map(|at| at + 2),
            None if tag.starts_with("<!--") => tag.find("-->"),
            None => Some(0),
        };
        // A tag that nothing ends hides the rest.
        let Some(close) = end.and_then(|end| Some(end + tag[end..].find('>')? + 1)) else { return true };
        rest = &tag[close..];
    }
    !says(rest)
}

/// Position of an ASCII word, without regard to case.
pub fn find_ignoring_case(text: &str, word: &str) -> Option<usize> {
    let (text, word) = (text.as_bytes(), word.as_bytes());
    let first = word.first()?.to_ascii_lowercase();
    (0..(text.len() + 1).saturating_sub(word.len()))
        .find(|&at| text[at].to_ascii_lowercase() == first && text[at..at + word.len()].eq_ignore_ascii_case(word))
}

/// Text as a piece of a page, with its lines and spaces.
pub fn from_text(text: &str) -> String {
    format!("<div style=\"white-space:pre-wrap\">{}</div>", escape(text))
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    push_escaped(&mut out, text);
    out
}

pub fn push_escaped(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(at) = rest.find(['&', '<', '>', '"']) {
        out.push_str(&rest[..at]);
        out.push_str(match rest.as_bytes()[at] {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => "&quot;",
        });
        rest = &rest[at + 1..];
    }
    out.push_str(rest);
}

/// `text/enriched`, a forgotten rival of HTML: only its text.
pub fn strip_enriched(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('<') {
            out.push('<');
            rest = after;
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.eq_ignore_ascii_case("param") {
            let close = find_ignoring_case(rest, "</param>").map_or(rest.len(), |at| at + 8);
            rest = &rest[close..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn pictures() -> Vec<Attachment> {
        let mut one = Attachment::new("image001.png", "image/png", PNG.to_vec());
        one.content_id = "image001.png@01D9".into();
        let mut two = Attachment::new("two.gif", "application/octet-stream", b"GIF89a".to_vec());
        two.location = "http://example.com/a/two.gif?x=1&y=2".into();
        vec![one, two, Attachment::new("text.txt", "text/plain", b"hi".to_vec())]
    }

    #[test]
    fn puts_pictures_into_the_page() {
        let mut list = pictures();
        let html = embed_pictures(
            "<IMG SRC = 'cid:image001.png%4001D9'><td background=cid:IMAGE001.PNG@01d9><p style=\"background:url(cid:image001.png@01D9)\">\
             <img src=\"http://example.com/a/two.gif?x=1&amp;y=2\">",
            &mut list,
        );
        assert_eq!(html.matches("data:image/png;base64,iVBORw0KGgo=").count(), 3, "{html}");
        assert!(html.contains("<img src=\"data:image/gif;base64,R0lGODlh\">"), "{html}");
        assert!(list[0].shown && list[1].shown && !list[2].shown);
    }

    #[test]
    fn finds_pictures_by_name_and_leaves_the_rest() {
        let mut list = pictures();
        let page = "<img src=\"cid:gone\"><img src=\"cid:text.txt\"><img src=\"https://x.com/two.gif\"><img src=\"\"><a href=\"#src=\">src</a>";
        assert_eq!(embed_pictures(page, &mut list), page);
        assert!(embed_pictures("<img src=cid:two.gif@x>", &mut list).contains("data:image/gif"));
        assert!(embed_pictures("<img src=\"page_files/two.gif\">", &mut list).contains("data:image/gif"));
        for broken in ["src", "src=", "src=\"", "url(", "cid:", "background = ", "SRC='cid:é"] {
            assert_eq!(embed_pictures(broken, &mut list), broken);
        }
    }

    #[test]
    fn knows_an_empty_page() {
        assert!(is_blank("<html><head><title>x</title><style>p{}</style></head><body><p>&nbsp;</p><br></body></html>"));
        assert!(is_blank(""));
        assert!(is_blank("<!-- > note --><div>\n</div>"));
        assert!(is_blank(&"<p>&nbsp;</p>".repeat(20)));
        assert!(is_blank("<p></p><style>p{}"));
        assert!(!is_blank("<p>hi</p>"));
        assert!(!is_blank("<body><img src=x></body>"));
        assert!(!is_blank("plain"));
    }

    #[test]
    fn strips_enriched_text() {
        assert_eq!(strip_enriched("<bold>Now</bold> <<b> <color><param>red</param>is</color>"), "Now <b> is");
    }
}
