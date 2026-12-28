//! PDF documents: the list `/Info`, or else the description in XML that newer programs write.

use super::{time_of, Groups, DOCUMENT};

/// The list is mostly at one of the ends of a file. In between, no more than this is looked through.
const MOST: usize = 64 << 20;

const NAMES: [(&str, &str); 8] = [
    ("Title", "Title"), ("Author", "Author"), ("Subject", "Subject"), ("Keywords", "Keywords"), ("Creator", "Program"), ("Producer", "PDF made with"),
    ("CreationDate", "Created"), ("ModDate", "Last saved"),
];

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    let first = *what.first()?;
    let mut at = 0;
    while let Some(next) = data[at..].iter().position(|b| *b == first) {
        at += next;
        if data[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
    None
}

fn find_last(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).rposition(|window| window == what)
}

pub fn read(data: &[u8], groups: &mut Groups) -> Option<()> {
    if let Some(version) = data.get(5..8).and_then(|version| std::str::from_utf8(version).ok()) {
        groups.add(DOCUMENT, "File format", &format!("PDF {version}"));
    }
    let part = &data[..data.len().min(MOST)];
    let end = &data[data.len().saturating_sub(MOST)..];
    if let Some(list) = info(part, end) {
        for (key, name) in NAMES {
            let Some(text) = value(list, key) else { continue };
            match time_of(&text).filter(|_| key.ends_with("Date")) {
                Some(at) => groups.time(DOCUMENT, name, at),
                None => groups.add(DOCUMENT, name, &text),
            }
        }
        return Some(());
    }
    let start = find(part, b"<x:xmpmeta").or_else(|| find(part, b"<rdf:RDF"))?;
    let xml = String::from_utf8_lossy(&part[start..(start + 256 * 1024).min(part.len())]);
    for (key, name) in [("dc:title", "Title"), ("dc:creator", "Author"), ("dc:description", "Subject"), ("pdf:Keywords", "Keywords"), ("xmp:CreatorTool", "Program"), ("pdf:Producer", "PDF made with"), ("xmp:CreateDate", "Created"), ("xmp:ModifyDate", "Last saved")] {
        let Some(text) = element(&xml, key) else { continue };
        match time_of(&text).filter(|_| key.ends_with("Date")) {
            Some(at) => groups.time(DOCUMENT, name, at),
            None => groups.add(DOCUMENT, name, &text),
        }
    }
    Some(())
}

/// The object that the last `/Info 12 0 R` names, if it is not packed with others.
fn info<'a>(part: &'a [u8], end: &'a [u8]) -> Option<&'a [u8]> {
    let at = find_last(end, b"/Info ").or_else(|| find_last(end, b"/Info\n"))?;
    let digits = |b: &&u8| b.is_ascii_digit();
    let number: Vec<u8> = end[at + 6..].iter().take_while(digits).copied().collect();
    let name = [&number[..], b" 0 obj"].concat();
    let object = |data: &'a [u8]| {
        let mut from = data.len();
        // `12 0 obj` also ends `112 0 obj`.
        while let Some(at) = find_last(&data[..from], &name) {
            if at == 0 || !data[at - 1].is_ascii_digit() {
                return Some(&data[at..]);
            }
            from = at + name.len() - 1;
        }
        None
    };
    let list = object(end).or_else(|| object(part))?;
    Some(&list[..find(list, b"endobj").unwrap_or(list.len().min(16 * 1024))])
}

/// The text after `/Title`, in round brackets or as numbers in pointed ones.
fn value(list: &[u8], key: &str) -> Option<String> {
    let at = find(list, format!("/{key}").as_bytes())? + key.len() + 1;
    let rest = &list[at..];
    let rest = &rest[rest.iter().position(|b| !b.is_ascii_whitespace())?..];
    let bytes = match rest.first()? {
        b'(' => round(&rest[1..]),
        b'<' => {
            let digits: Vec<u8> = rest[1..].iter().take_while(|b| **b != b'>').filter(|b| b.is_ascii_hexdigit()).copied().collect();
            digits.chunks(2).filter_map(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok()).collect()
        }
        _ => return None,
    };
    Some(match bytes.strip_prefix(&[0xfe, 0xff]) {
        Some(wide) => String::from_utf16_lossy(&wide.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect::<Vec<_>>()),
        None => String::from_utf8(bytes).unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect()),
    })
}

fn round(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut at = 0;
    while let Some(&byte) = text.get(at) {
        at += 1;
        match byte {
            b'\\' => {
                let Some(&next) = text.get(at) else { break };
                at += 1;
                match next {
                    b'n' => out.push(b'\n'),
                    b'r' | b't' | b'b' | b'f' => out.push(b' '),
                    b'0'..=b'7' => {
                        let more = text[at..].iter().take(2).take_while(|b| (b'0'..=b'7').contains(b)).count();
                        let digits = &text[at - 1..at + more];
                        out.push(digits.iter().fold(0u32, |sum, digit| sum * 8 + u32::from(digit - b'0')) as u8);
                        at += more;
                    }
                    b'\r' | b'\n' => {}
                    _ => out.push(next),
                }
            }
            b')' if depth == 0 => break,
            b'(' | b')' => {
                depth += if byte == b'(' { 1 } else { -1 };
                out.push(byte);
            }
            _ => out.push(byte),
        }
    }
    out
}

/// The text in an element, or in the first one of a list in it.
fn element(xml: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<{name}>"))? + name.len() + 2;
    let mut text = &xml[start..start + xml[start..].find(&format!("</{name}>"))?];
    if let Some(at) = text.find("<rdf:li") {
        let from = at + text[at..].find('>')? + 1;
        text = &text[from..from + text[from..].find('<')?];
    }
    Some(text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&"))
}

#[cfg(test)]
mod tests {
    use super::super::tests::text;
    use super::*;

    #[test]
    fn reads_the_list_of_a_document() {
        let file = b"%PDF-1.7\n112 0 obj\n<</Title (wrong)>>\nendobj\n12 0 obj\n<< /Title (Pump \\(large\\) \\101) /Author <FEFF00C40062> /CreationDate (D:20240121231126Z) >>\nendobj\ntrailer << /Info 12 0 R >>";
        let mut groups = Groups::default();
        read(file, &mut groups).unwrap();
        assert_eq!(text(&groups.0, DOCUMENT, "Title"), Some("Pump (large) A"));
        assert_eq!(text(&groups.0, DOCUMENT, "Author"), Some("Äb"));
        assert_eq!(text(&groups.0, DOCUMENT, "File format"), Some("PDF 1.7"));
        assert_eq!(groups.0[0].items.len(), 4);
    }

    #[test]
    fn reads_the_description_in_xml() {
        let file = b"%PDF-1.5\n<x:xmpmeta><dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Pump &amp; motor</rdf:li></rdf:Alt></dc:title><xmp:CreatorTool>Word</xmp:CreatorTool></x:xmpmeta>";
        let mut groups = Groups::default();
        read(file, &mut groups).unwrap();
        assert_eq!(text(&groups.0, DOCUMENT, "Title"), Some("Pump & motor"));
        assert_eq!(text(&groups.0, DOCUMENT, "Program"), Some("Word"));
    }
}
