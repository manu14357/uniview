use uniview_cfb::{CompoundFile, Properties, PropertySet, Value, Writer};

/// A property set stream with values given as their type and bytes.
fn set(properties: &[(u32, u16, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0xfe, 0xff];
    out.resize(24, 0);
    out.extend(1u32.to_le_bytes());
    out.resize(44, 0);
    out.extend(48u32.to_le_bytes());
    let mut places = Vec::new();
    let mut values = Vec::new();
    let table = 8 + properties.len() * 8;
    for (id, kind, bytes) in properties {
        places.extend(id.to_le_bytes());
        places.extend(((table + values.len()) as u32).to_le_bytes());
        values.extend((*kind as u32).to_le_bytes());
        values.extend(bytes);
        values.resize(values.len().next_multiple_of(4), 0);
    }
    out.extend(((table + values.len()) as u32).to_le_bytes());
    out.extend((properties.len() as u32).to_le_bytes());
    out.extend(places);
    out.extend(values);
    out
}

fn narrow(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u32 + 1).to_le_bytes().to_vec();
    out.extend(bytes);
    out.push(0);
    out
}

fn wide(text: &str) -> Vec<u8> {
    let mut out = (text.encode_utf16().count() as u32 + 1).to_le_bytes().to_vec();
    out.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    out
}

#[test]
fn reads_the_summary_in_its_code_page() {
    let summary = set(&[
        (1, 2, 1251u16.to_le_bytes().to_vec()),
        (2, 30, narrow(b"\xcf\xf0\xe8\xe2\xe5\xf2")),
        (4, 31, wide("Zoë 日本")),
        (5, 30, narrow(b"  ")),
        (13, 64, 133_000_000_000_000_000u64.to_le_bytes().to_vec()),
        (14, 3, 7u32.to_le_bytes().to_vec()),
    ]);
    let document = set(&[(1, 2, 65001u16.to_le_bytes().to_vec()), (15, 30, narrow("Würth & Co".as_bytes()))]);
    let file = Writer::new()
        .stream("\u{5}SummaryInformation", &summary)
        .stream("\u{5}DocumentSummaryInformation", &document)
        .finish();
    let properties = Properties::read(&CompoundFile::open(file).unwrap());
    assert_eq!(properties.title.as_deref(), Some("Привет"));
    assert_eq!(properties.author.as_deref(), Some("Zoë 日本"));
    assert_eq!(properties.keywords, None);
    assert_eq!(properties.company.as_deref(), Some("Würth & Co"));
    assert_eq!(properties.modified, Some(133_000_000_000_000_000));
    assert_eq!(properties.pages, Some(7));
    assert_eq!(properties.code_page, Some(1251));
}

#[test]
fn a_file_without_properties_has_none() {
    let file = CompoundFile::open(Writer::new().stream("Workbook", b"x").finish()).unwrap();
    assert_eq!(Properties::read(&file), Properties::default());
}

#[test]
fn lies_about_lengths_and_places_do_no_harm() {
    let good = set(&[
        (1, 2, 1252u16.to_le_bytes().to_vec()),
        (2, 30, narrow(b"Title")),
        (9, 5, 1.5f64.to_le_bytes().to_vec()),
    ]);
    assert_eq!(PropertySet::parse(&good).get(9), Some(&Value::Real(1.5)));
    for length in 0..good.len() {
        PropertySet::parse(&good[..length]);
    }
    for at in 0..good.len() {
        for value in [0, 0x7f, 0xff] {
            let mut bad = good.clone();
            bad[at] = value;
            PropertySet::parse(&bad);
        }
    }
}
