//! The table of shared strings, read only as far as cells refer to it.

use std::borrow::Cow;

use memchr::memmem::Finder;
use uniview_opc::xml::{unescape, Reader};

use crate::xlsx::styles::FontParts;
use crate::tags::{self, Names};
use crate::grid::{Run, Strings, NO_XF};
use crate::parts::Feed;
use crate::style::Styles;

#[derive(Default)]
pub struct SharedStrings {
    pub table: Strings,
    /// What is not read yet, and how the elements are called.
    rest: Option<(Feed, Names)>,
}

impl SharedStrings {
    /// All strings are known from the start, as in `.xls`.
    pub fn complete(table: Strings) -> SharedStrings {
        SharedStrings { table, rest: None }
    }

    pub fn new(feed: Option<Feed>) -> SharedStrings {
        let rest = feed.and_then(|feed| {
            let mut feed = tags::as_utf8(feed);
            let (_, names) = tags::root(&mut feed)?;
            Some((feed, names))
        });
        SharedStrings { table: Strings::default(), rest }
    }

    /// Read on until string `at` is there, or the table ends.
    pub fn need(&mut self, at: u32, styles: &mut Styles) {
        while self.table.len() <= at {
            let Some((feed, names)) = &mut self.rest else { return };
            if !next(feed, names, &mut self.table, styles) {
                self.rest = None;
            }
        }
    }
}

fn next(feed: &mut Feed, names: &Names, table: &mut Strings, styles: &mut Styles) -> bool {
    // Move to the next tag that begins an item.
    loop {
        match memchr::memchr(b'<', feed.bytes()) {
            Some(at) => {
                feed.advance(at);
                if feed.bytes().len() < 64 {
                    feed.more();
                }
                if names.opens(feed.bytes(), "si") {
                    break;
                }
                if feed.bytes().starts_with(b"</") {
                    return false;
                }
                feed.advance(1);
            }
            None => {
                let all = feed.bytes().len();
                feed.advance(all);
                if !feed.more() {
                    return false;
                }
            }
        }
    }
    let Some(tag) = feed.until(&Finder::new(">")) else { return false };
    if feed.bytes()[tag - 2] == b'/' {
        feed.advance(tag);
        table.push("");
        return true;
    }
    let end = names.end("si");
    let length = feed.until(&Finder::new(&end)).unwrap_or(feed.bytes().len());
    let item = String::from_utf8_lossy(&feed.bytes()[..length]);
    push_item(&item, names, table, styles);
    feed.advance(length);
    true
}

/// Add a `<si>` or `<is>` element with everything in it.
pub fn push_item(item: &str, names: &Names, table: &mut Strings, styles: &mut Styles) -> u32 {
    match plain(item, names) {
        Some(text) => table.push(&text),
        None => {
            let (text, runs) = rich(item, |font| {
                // Runs repeat their fonts: look among the last ones.
                let from = styles.fonts.len().saturating_sub(64);
                let at = styles.fonts[from..].iter().position(|f| *f == font).map(|i| i + from);
                at.unwrap_or_else(|| {
                    styles.fonts.push(font);
                    styles.fonts.len() - 1
                }) as u32
            }, &styles.colors.clone());
            table.push_rich(&text, runs)
        }
    }
}

/// The text of an item that has nothing but one `<t>`.
pub fn plain<'a>(item: &'a str, names: &Names) -> Option<Cow<'a, str>> {
    let inside = &item[item.find('>')? + 1..];
    let inside = inside.trim_start();
    if !names.opens(inside.as_bytes(), "t") {
        return None;
    }
    let tag = inside.find('>')?;
    if inside.as_bytes()[tag - 1] == b'/' {
        return inside[tag + 1..].trim_start().starts_with("</").then_some(Cow::Borrowed(""));
    }
    let text = &inside[tag + 1..];
    let end = text.find('<')?;
    let rest = &text[end..];
    // Straight after `</t>` comes the end of the item.
    let rest = rest.get(rest.find('>')? + 1..)?.trim_start();
    rest.starts_with("</").then(|| excel_escapes(unescape(&text[..end], false)))
}

/// The text and fonts of an item of several runs. Furigana is left out.
fn rich(item: &str, mut font: impl FnMut(crate::style::Font) -> u32, colors: &crate::color::Colors) -> (String, Vec<Run>) {
    let mut reader = Reader::new(item);
    let (mut text, mut runs) = (String::new(), Vec::new());
    reader.root();
    while let Some(tag) = reader.child(1) {
        match tag.name {
            "t" => text.push_str(&excel_escapes(reader.text())),
            "r" => {
                let mut run = Run { start: text.len() as u32, font: NO_XF };
                while let Some(tag) = reader.child(2) {
                    match tag.name {
                        "rPr" => run.font = font(FontParts::read(&mut reader, colors).font()),
                        "t" => text.push_str(&excel_escapes(reader.text())),
                        _ => {}
                    }
                }
                if text.len() as u32 > run.start {
                    runs.push(run);
                }
            }
            _ => {}
        }
    }
    (text, runs)
}

/// `_x000D_` stands for a character that XML does not allow.
pub fn excel_escapes(text: Cow<'_, str>) -> Cow<'_, str> {
    if !text.contains("_x") {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = &*text;
    // The first half of a character that takes two codes, such as an emoji.
    let mut half = None;
    while let Some(at) = rest.find("_x") {
        half = half.filter(|_| at == 0);
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let code = rest.get(2..7).filter(|code| code.ends_with('_')).and_then(|code| u32::from_str_radix(&code[..4], 16).ok());
        match code {
            Some(code) => {
                // A carriage return only doubles the end of line.
                let whole = half.take().and_then(|half| char::decode_utf16([half, code as u16]).next()?.ok());
                half = Some(code as u16).filter(|code| (0xD800..0xDC00).contains(code));
                match whole.or(char::from_u32(code)) {
                    Some('\n' | '\t') => out.push(code as u8 as char),
                    Some(c) if !c.is_control() => out.push(c),
                    _ => {}
                }
                rest = &rest[7..];
            }
            None => {
                half = None;
                out.push_str("_x");
                rest = &rest[2..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> (SharedStrings, Styles) {
        let mut styles = Styles::basic();
        let mut strings = SharedStrings::new(Some(Feed::whole(text.as_bytes().to_vec())));
        strings.need(u32::MAX - 1, &mut styles);
        (strings, styles)
    }

    #[test]
    fn plain_and_rich_items() {
        let (strings, styles) = table(
            "<?xml version='1.0'?>\n<sst xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main' count='7'>\n\
             <si><t>one</t></si><si><t xml:space='preserve'> a &amp; b </t></si><si/><si><t/></si>\
             <si><r><t>plain </t></r><r><rPr><b/><sz val='9'/><rFont val='Arial'/></rPr><t>bold</t></r></si>\
             <si><t>漢字</t><rPh sb='0' eb='2'><t>かんじ</t></rPh></si><si><t>a_x000D_\nb_x0041__xZZ_</t></si><si><t>_xD83D__xDE00_</t></si></sst>",
        );
        let all: Vec<&str> = (0..strings.table.len()).map(|i| strings.table.get(i)).collect();
        assert_eq!(all, ["one", " a & b ", "", "", "plain bold", "漢字", "a\nbA_xZZ_", "😀"]);
        let runs = strings.table.runs(4);
        assert_eq!((runs[0].font, runs[1].start), (NO_XF, 6));
        assert_eq!(&*styles.font(runs[1].font).name, "Arial");
    }

    #[test]
    fn prefixes_and_broken_ends() {
        let (strings, _) = table("<x:sst xmlns:x='http://schemas.openxmlformats.org/spreadsheetml/2006/main'><x:si><x:t>a</x:t></x:si><x:si><x:t>b");
        assert_eq!((strings.table.get(0), strings.table.get(1)), ("a", "b"));
        for text in ["", "<sst", "<sst>", "<sst><si", "<sst><si>", "<sst><si><t", "<sst><<<>>si>"] {
            table(text);
        }
    }

    #[test]
    fn only_what_is_needed_is_read() {
        let text: String = (0..10_000).map(|i| format!("<si><t>{i}</t></si>")).collect();
        let mut strings = SharedStrings::new(Some(Feed::whole(format!("<sst>{text}</sst>").into_bytes())));
        let mut styles = Styles::basic();
        strings.need(5, &mut styles);
        assert_eq!((strings.table.len(), strings.table.get(5)), (6, "5"));
        strings.need(9_999, &mut styles);
        assert_eq!(strings.table.get(9_999), "9999");
        strings.need(10_000, &mut styles);
        assert_eq!(strings.table.len(), 10_000);
    }
}
