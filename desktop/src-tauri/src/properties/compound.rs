//! Compound files (OLE2): Inventor, Solid Edge, SolidWorks up to 2014, old
//! Office documents and mails of Outlook. Their property sets are described in
//! [MS-OLEPS]; each program adds sets of its own.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use super::{Groups, CUSTOM, DOCUMENT};

pub const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
/// No set of properties is larger. A saved picture can be in it.
const LARGEST: u64 = 16 << 20;
const MOST: usize = 2_000;

/// What the numbers in a set mean.
type Names = &'static [(u32, &'static str)];

const SUMMARY: Names = &[
    (2, "Title"), (3, "Subject"), (4, "Author"), (5, "Keywords"), (6, "Comments"), (7, "Template"), (8, "Last saved by"), (9, "Revision"),
    (11, "Printed"), (12, "Created"), (13, "Last saved"), (14, "Pages"), (15, "Words"), (18, "Program"),
];
const COMPANY: Names = &[(2, "Category"), (7, "Slides"), (14, "Manager"), (15, "Company")];
const INVENTOR: Names = &[
    (4, "Created"), (5, "Part number"), (7, "Project"), (9, "Cost center"), (10, "Checked by"), (11, "Checked"), (12, "Engineering approved by"),
    (13, "Engineering approved"), (17, "User status"), (20, "Material"), (23, "Catalog link"), (29, "Description"), (30, "Vendor"),
    (32, "Kind of document"), (34, "Manufacturing approved by"), (35, "Manufacturing approved"), (37, "Standard"), (41, "Designer"), (42, "Engineer"),
    (43, "Authority"), (47, "Standard revision"), (48, "Manufacturer"), (49, "Standards organization"), (52, "Size designation"), (55, "Stock number"),
    (57, "Weld material"), (67, "Last saved with"),
];

/// The sets, by the start of their identifiers. Those without a list have names for their properties.
const SETS: [(u32, &str, Names); 9] = [
    (0xf29f_85e0, DOCUMENT, SUMMARY),
    (0xd5cd_d502, DOCUMENT, COMPANY),
    (0xd5cd_d505, CUSTOM, &[]),
    (0x3d38_de39, DOCUMENT, SUMMARY),
    (0x8cf5_8000, DOCUMENT, COMPANY),
    (0x3285_3f0f, "Inventor", INVENTOR),
    (0x9929_adb8, CUSTOM, &[]),
    (0xcc02_4fca, "Solid Edge", &[]),
    (0xf0d6_d0b1, "Solid Edge", &[]),
];

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

pub fn read(path: &Path, groups: &mut Groups) -> Option<()> {
    let mut file = cfb::CompoundFile::open(File::open(path).ok()?).ok()?;
    let names: Vec<_> = file.read_storage("/").ok()?.filter(|entry| entry.is_stream()).map(|entry| (entry.name().to_string(), entry.path().to_path_buf(), entry.len())).collect();
    for (name, path, length) in names {
        if name.starts_with('\u{5}') && length <= LARGEST {
            if let Some(data) = stream(&mut file, &path) {
                sets(&data, groups);
            }
        }
    }
    outlook(&mut file, groups);
    Some(())
}

fn stream<F: Read + Seek>(file: &mut cfb::CompoundFile<F>, path: &Path) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    file.open_stream(path).ok()?.take(LARGEST).read_to_end(&mut data).ok()?;
    Some(data)
}

/// The sets of a stream: mostly one, and two for the company and what the user has added.
fn sets(data: &[u8], groups: &mut Groups) -> Option<()> {
    let count = u32_at(data, 24)?.min(8) as usize;
    for i in 0..count {
        let id = u32_at(data, 28 + 20 * i)?;
        let start = u32_at(data, 44 + 20 * i)? as usize;
        if let Some((_, title, known)) = SETS.iter().find(|(own, _, _)| *own == id) {
            set(data.get(start..)?, title, known, groups);
        }
    }
    Some(())
}

fn set(data: &[u8], title: &'static str, known: Names, groups: &mut Groups) -> Option<()> {
    let count = (u32_at(data, 4)? as usize).min(MOST);
    let places: Vec<(u32, usize)> = (0..count).filter_map(|i| Some((u32_at(data, 8 + 8 * i)?, u32_at(data, 12 + 8 * i)? as usize))).collect();
    let page = places.iter().find(|(id, _)| *id == 1).and_then(|(_, at)| u16_at(data, at + 4)).unwrap_or(1252);
    let own = places.iter().find(|(id, _)| *id == 0).and_then(|(_, at)| dictionary(data, *at, page)).unwrap_or_default();
    for (id, at) in places {
        if id < 2 || id >= 0x8000_0000 {
            continue;
        }
        let name = match known.iter().find(|(number, _)| *number == id) {
            Some((_, name)) => name.to_string(),
            None if known.is_empty() => match own.iter().find(|(number, _)| *number == id) {
                // Inventor names the set itself there, and gives numbers to what other sets hold.
                Some((255, _)) => continue,
                Some((_, name)) if !name.starts_with('{') && !name.starts_with('_') => name.clone(),
                _ => continue,
            },
            None => continue,
        };
        match value(data, at, page) {
            Some(Content::Text(text)) => groups.add(title, &name, &text),
            Some(Content::Time(time)) => groups.time(title, &name, time),
            None => {}
        }
    }
    Some(())
}

/// The names of the properties that the user has added, by their numbers.
fn dictionary(data: &[u8], at: usize, page: u16) -> Option<Vec<(u32, String)>> {
    let count = (u32_at(data, at)? as usize).min(MOST);
    let mut names = Vec::new();
    let mut at = at + 4;
    for _ in 0..count {
        let (id, length) = (u32_at(data, at)?, u32_at(data, at + 4)? as usize);
        at += 8;
        let size = if page == 1200 { length.checked_mul(2)? } else { length };
        names.push((id, letters(data.get(at..at.checked_add(size)?)?, page)));
        at += if page == 1200 { size.next_multiple_of(4) } else { size };
    }
    Some(names)
}

/// Text in a code page. Those of Asia are rare here: what is not plain is left out then.
fn letters(data: &[u8], page: u16) -> String {
    let text: String = match page {
        1200 => char::decode_utf16(data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]))).map(|c| c.unwrap_or('\u{fffd}')).collect(),
        65001 => String::from_utf8_lossy(data).into_owned(),
        _ => String::from_utf8(data.to_vec()).unwrap_or_else(|_| data.iter().map(|b| if page == 1252 || *b < 128 { char::from(*b) } else { '\u{fffd}' }).collect()),
    };
    text.split('\0').next().unwrap_or_default().to_string()
}

enum Content {
    Text(String),
    Time(i64),
}

fn value(data: &[u8], at: usize, page: u16) -> Option<Content> {
    let kind = u32_at(data, at)?;
    let at = at + 4;
    let eight = || Some(<[u8; 8]>::try_from(data.get(at..at.checked_add(8)?)?).unwrap());
    let text = |size: usize, page| Some(Content::Text(letters(data.get(at + 4..(at + 4).checked_add(size)?)?, page)));
    let number = |number: String| Some(Content::Text(number));
    match kind {
        2 => number((u16_at(data, at)? as i16).to_string()),
        3 | 22 => number((u32_at(data, at)? as i32).to_string()),
        19 | 23 => number(u32_at(data, at)?.to_string()),
        4 => number(f32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?).to_string()),
        5 => number(f64::from_le_bytes(eight()?).to_string()),
        8 | 30 => text(u32_at(data, at)? as usize, page),
        31 => text((u32_at(data, at)? as usize).checked_mul(2)?, 1200),
        11 => Some(Content::Text(if u16_at(data, at)? == 0 { "No" } else { "Yes" }.into())),
        64 => Some(Content::Time(since_1970(u64::from_le_bytes(eight()?)))),
        _ => None,
    }
}

/// Windows counts tenths of microseconds since 1601.
fn since_1970(time: u64) -> i64 {
    (time / 10_000) as i64 - 11_644_473_600_000
}

/// A mail of Outlook has a stream for each of its properties.
fn outlook<F: Read + Seek>(file: &mut cfb::CompoundFile<F>, groups: &mut Groups) {
    for (id, name) in [("0037", "Subject"), ("0C1A", "From"), ("0C1F", "Address"), ("0E04", "To"), ("0E03", "Copy to")] {
        if let Some(data) = stream(file, Path::new(&format!("/__substg1.0_{id}001F"))) {
            groups.add("Mail", name, &letters(&data, 1200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::text;
    use super::*;

    /// A stream with one set. Texts are in UTF-16.
    fn stream_of(id: u32, names: &[(u32, &str)], values: &[(u32, &str)]) -> Vec<u8> {
        let wide = |text: &str| -> Vec<u8> { text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() };
        let padded = |mut data: Vec<u8>| {
            data.resize(data.len().next_multiple_of(4), 0);
            data
        };
        let mut parts = vec![(1, [2u32.to_le_bytes(), 1200u32.to_le_bytes()].concat())];
        if !names.is_empty() {
            let mut list = (names.len() as u32).to_le_bytes().to_vec();
            for (id, name) in names {
                let name = wide(name);
                list.extend([id.to_le_bytes(), (name.len() as u32 / 2).to_le_bytes()].concat());
                list.extend(padded(name));
            }
            parts.push((0, list));
        }
        for (id, value) in values {
            let value = wide(value);
            parts.push((*id, [31u32.to_le_bytes().to_vec(), (value.len() as u32 / 2).to_le_bytes().to_vec(), padded(value)].concat()));
        }
        let mut data = vec![0; 24];
        data.extend([1, id, 0, 0, 0, 48].iter().flat_map(|n: &u32| n.to_le_bytes()));
        let mut at = 8 + 8 * parts.len();
        data.extend([0u32, parts.len() as u32].iter().flat_map(|n| n.to_le_bytes()));
        for (id, part) in &parts {
            data.extend([*id, at as u32].iter().flat_map(|n| n.to_le_bytes()));
            at += part.len();
        }
        parts.into_iter().for_each(|(_, part)| data.extend(part));
        data
    }

    #[test]
    fn reads_the_sets_of_inventor() {
        let mut groups = Groups::default();
        sets(&stream_of(0x3285_3f0f, &[(255, "Property Set Name")], &[(5, "PMP-0042"), (20, "Steel"), (255, "Design Tracking Properties"), (99, "x")]), &mut groups);
        sets(&stream_of(0x9929_adb8, &[(255, "Property Set Name"), (2, "Coating"), (3, "{GUID}")], &[(2, "Zinc"), (3, "y"), (255, "z")]), &mut groups);
        assert_eq!(text(&groups.0, "Inventor", "Part number"), Some("PMP-0042"));
        assert_eq!(text(&groups.0, CUSTOM, "Coating"), Some("Zinc"));
        assert_eq!(groups.0.iter().map(|group| group.items.len()).sum::<usize>(), 3);
    }

    #[test]
    fn never_reads_outside_of_a_damaged_set() {
        let data = stream_of(0x3285_3f0f, &[(2, "Name")], &[(5, "PMP-0042"), (20, "Steel")]);
        for end in 0..data.len() {
            sets(&data[..end], &mut Groups::default());
        }
        for at in 0..data.len() {
            let mut data = data.clone();
            data[at] = 0xff;
            sets(&data, &mut Groups::default());
        }
    }

    #[test]
    fn counts_from_1601() {
        assert_eq!(since_1970(116_444_736_000_000_000), 0);
    }
}
