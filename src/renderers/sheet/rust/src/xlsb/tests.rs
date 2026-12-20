use uniview_opc::testing::{Random, Zip};

use super::*;
use crate::conditional::Test;
use crate::grid::Value;
use crate::style::Fill;

/// A record: its number, its length and its data.
fn record(id: u16, data: &[u8]) -> Vec<u8> {
    let mut out = match id {
        0..=0x7F => vec![id as u8],
        _ => vec![(id & 0x7F) as u8 | 0x80, (id >> 7) as u8],
    };
    let length = data.len();
    out.extend([(length & 0x7F) as u8 | 0x80, (length >> 7) as u8]);
    out.extend(data);
    out
}

fn ints(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

fn words(numbers: &[u16]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

fn wide(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    [ints(&[units.len() as u32]), words(&units)].concat()
}

/// A cell with the data behind its column and format.
fn cell(id: u16, col: u32, xf: u32, data: &[u8]) -> Vec<u8> {
    record(id, &[&ints(&[col, xf]), data].concat())
}

fn row(index: u32, height: u16, flags: u8) -> Vec<u8> {
    record(0, &[&ints(&[index, 1])[..], &words(&[height]), &[0, flags, 0], &ints(&[0])].concat())
}

const RED: [u8; 8] = [5, 0, 0, 0, 0xFF, 0, 0, 0xFF];
const AUTO: [u8; 8] = [1, 0, 0, 0, 0, 0, 0, 0xFF];

fn rels(list: &[(&str, &str, &str)]) -> Vec<u8> {
    let each = list.iter().map(|(id, kind, target)| {
        let mode = if target.contains("://") { " TargetMode='External'" } else { "" };
        format!("<Relationship Id='{id}' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}' Target='{target}'{mode}/>")
    });
    format!("<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>{}</Relationships>", each.collect::<String>()).into_bytes()
}

fn styles_part() -> Vec<u8> {
    let font = |bold: u16, color: [u8; 8]| [&words(&[240, 0, bold, 0])[..], &[0, 2, 0, 0], &color, &[0], &wide("Arial")].concat();
    let fill = |kind: u32| [&ints(&[kind])[..], &RED, &AUTO, &[0; 48]].concat();
    let xf = |format: u16, font: u16, fill: u16, bits: u16| [&words(&[0, format, font, fill, 0])[..], &[0, 0], &words(&[bits, 0])].concat();
    let bold = [&words(&[0x19, 6, 700])[..], &words(&[2, 12]), &RED].concat();
    [
        record(0x2C, &[words(&[170]), wide("0.0\" kg\"")].concat()),
        record(0x2B, &font(400, AUTO)),
        record(0x2B, &font(700, RED)),
        record(0x2D, &fill(0)),
        record(0x2D, &fill(1)),
        record(0x2E, &[&[0][..], &[1, 0], &RED, &[0; 40]].concat()),
        record(0x272, &ints(&[1])),
        record(0x2F, &xf(9, 1, 1, 0)),
        record(0x273, &[]),
        record(0x269, &ints(&[2])),
        record(0x2F, &xf(0, 0, 0, 0)),
        record(0x2F, &xf(170, 1, 1, 2 | 1 << 3 | 0x40)),
        record(0x26A, &[]),
        record(0x1FB, &[&words(&[0, 0, 2])[..], &bold].concat()),
    ]
    .concat()
}

fn sheet_part() -> Vec<u8> {
    let number = 2.25f64.to_le_bytes();
    let pane = [&0f64.to_le_bytes()[..], &1f64.to_le_bytes(), &ints(&[1, 0, 2]), &[1]].concat();
    let greater_than_two = [&ints(&[3])[..], &[0x1E, 2, 0], &ints(&[0])].concat();
    let rule = [&ints(&[1, 0, 0, 1, 5, 0, 0])[..], &words(&[0]), &ints(&[3, 0, 0, u32::MAX]), &greater_than_two].concat();
    let limit = |kind: u32| record(0x1D7, &[&ints(&[kind])[..], &[0; 8], &ints(&[0, 1, 0])].concat());
    [
        record(0x93, &[&[0; 3][..], &RED, &[0; 12]].concat()),
        record(0x94, &ints(&[0, 9, 0, 9])),
        record(0x89, &[&words(&[0x20 | 8])[..], &ints(&[0, 0, 0]), &[0; 12]].concat()),
        record(0x97, &pane),
        record(0x1E5, &[&ints(&[2560])[..], &words(&[8, 400, 1]), &ints(&[0])].concat()),
        record(0x3C, &[&ints(&[1, 2, 5120, 0])[..], &words(&[3])].concat()),
        record(0x91, &[]),
        row(0, 600, 0x20),
        cell(7, 0, 1, &ints(&[1])),
        cell(5, 1, 1, &number),
        record(0x0D, &[ints(&[1]), ints(&[40 << 2 | 2])].concat()), // the cell to the right, in short
        cell(4, 4, 0, &[1]),
        cell(3, 5, 0, &[0x07]),
        row(2, 300, 0x10),
        cell(9, 0, 0, &[&number[..], &[0, 0], &ints(&[0, 0])].concat()),
        cell(8, 1, 0, &[&wide("done")[..], &[0, 0], &ints(&[0, 0])].concat()),
        cell(0x3E, 2, 0, &[&[1][..], &wide("ab"), &ints(&[1]), &words(&[1, 1])].concat()),
        record(0x92, &[]),
        record(0x10, &[0; 16]), // no cell behind the rows
        record(0xA1, &ints(&[0, 2, 0, 2])),
        record(0xA3, &[&ints(&[1])[..], &[0, 0]].concat()),
        record(0xA5, &[0; 8]),
        record(0xA4, &[]),
        record(0xA3, &[&ints(&[2])[..], &[1, 0]].concat()),
        record(0xA4, &[]),
        record(0xA2, &[]),
        record(0xB0, &ints(&[4, 5, 0, 1])),
        record(0x1CD, &ints(&[1, 0, 1, 0, 9, 0, 0])),
        record(0x1CF, &rule),
        record(0x1D0, &[]),
        record(0x1CF, &[&ints(&[3, 2, u32::MAX, 2, 0, 0, 0])[..], &words(&[0]), &ints(&[0, 0, 0, u32::MAX])].concat()),
        record(0x1D5, &[]),
        limit(2),
        limit(3),
        record(0x234, &RED),
        record(0x234, &AUTO),
        record(0x1D6, &[]),
        record(0x1D0, &[]),
        record(0x1EE, &[ints(&[0, 0, 0, 0]), wide("web"), wide(""), wide("tip"), wide("")].concat()),
        record(0x1EE, &[ints(&[1, 1, 0, 0]), wide("file"), wide(""), wide(""), wide("")].concat()),
        record(0x1EE, &[ints(&[2, 2, 0, 0]), ints(&[u32::MAX]), wide("One!B2"), wide(""), wide("")].concat()),
    ]
    .concat()
}

fn files() -> Vec<(&'static str, Vec<u8>)> {
    let name = [&ints(&[0])[..], &[0], &ints(&[u32::MAX]), &wide("Total"), &ints(&[15])[..], &[0x3B, 0, 0], &ints(&[1, 2]), &words(&[0, 1]), &ints(&[0])].concat();
    let workbook = [
        record(0x99, &ints(&[1, 0])),
        record(0x9E, &ints(&[0, 0, 0, 0, 600, 0, 1, 0])),
        record(0x9C, &[ints(&[0, 1]), wide("rId1"), wide("One")].concat()),
        record(0x9C, &[ints(&[1, 2]), wide("rId9"), wide("Two")].concat()),
        record(0x16A, &ints(&[1, 0, 0, 0])),
        record(0x27, &name),
    ]
    .concat();
    let strings = [record(0x9F, &ints(&[2, 2])), record(0x13, &[&[0][..], &wide("first")].concat()), record(0x13, &[&[0][..], &wide("zwei €")].concat())].concat();
    let table = [
        record(0x157, &[ints(&[0, 2, 0, 2, 0, 1, 1, 0]), vec![0; 40]].concat()),
        record(0x201, &[&words(&[5])[..], &wide("TableStyleLight1")].concat()),
        record(0x158, &[]),
    ]
    .concat();
    let notes = [
        record(0x278, &wide("Ann")),
        record(0x27B, &[ints(&[0, 3, 3, 1, 1]), vec![0; 16]].concat()),
        record(0x27D, &[&[0][..], &wide("Ann:\nlook here")].concat()),
        record(0x27C, &[]),
    ]
    .concat();
    vec![
        ("[Content_Types].xml", b"<Types/>".to_vec()),
        ("_rels/.rels", rels(&[("rId1", "officeDocument", "xl/workbook.bin")])),
        ("xl/workbook.bin", workbook),
        ("xl/_rels/workbook.bin.rels", rels(&[("rId1", "worksheet", "worksheets/sheet1.bin"), ("s", "styles", "styles.bin"), ("t", "sharedStrings", "sharedStrings.bin")])),
        ("xl/styles.bin", styles_part()),
        ("xl/sharedStrings.bin", strings),
        ("xl/worksheets/sheet1.bin", sheet_part()),
        ("xl/worksheets/_rels/sheet1.bin.rels", rels(&[("web", "hyperlink", "https://example.com/"), ("file", "hyperlink", "file://server/x"), ("t", "table", "../tables/table1.bin"), ("c", "comments", "../comments1.bin")])),
        ("xl/tables/table1.bin", table),
        ("xl/comments1.bin", notes),
    ]
}

fn pack(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    files.iter().fold(Zip::default(), |zip, (name, data)| zip.deflated(name, data)).finish()
}

fn read(data: Vec<u8>, index: usize) -> Result<(Book, Sheet), String> {
    let (mut book, mut source) = crate::open::open(data, "xlsb", None)?;
    let (mut sheet, reader) = source.sheet(index, &mut book);
    if let Some(mut reader) = reader {
        while !reader.read(&mut sheet, &mut book) {}
    }
    Ok((book, sheet))
}

fn value(sheet: &Sheet, at: &str) -> Value {
    let at = Range::parse(at).unwrap();
    sheet.grid.cell(at.r0, at.c0).map_or(Value::Blank, |cell| cell.value())
}

#[test]
fn every_kind_of_cell() {
    let (book, sheet) = read(pack(&files()), 0).unwrap();
    assert_eq!([value(&sheet, "A1"), value(&sheet, "B1"), value(&sheet, "C1")], [Value::Shared(1), Value::Number(2.25), Value::Number(40.0)]);
    assert_eq!([value(&sheet, "E1"), value(&sheet, "F1"), value(&sheet, "A3")], [Value::Bool(true), Value::Error(7), Value::Number(2.25)]);
    assert_eq!(book.shared.table.get(1), "zwei €");
    let Value::Own(text) = value(&sheet, "B3") else { panic!() };
    assert_eq!(sheet.strings.get(text), "done");
    let Value::Own(text) = value(&sheet, "C3") else { panic!() };
    assert_eq!((sheet.strings.get(text), sheet.strings.runs(text).len()), ("ab", 2));
}

#[test]
fn the_workbook_and_how_cells_look() {
    let (book, _) = read(pack(&files()), 0).unwrap();
    let names: Vec<(&str, Visibility)> = book.sheets.iter().map(|s| (s.name.as_str(), s.visibility)).collect();
    assert_eq!(names, [("One", Visibility::Visible), ("Two", Visibility::Hidden)]);
    assert_eq!((book.date1904, book.active), (true, 1));
    assert_eq!((&*book.names[0].name, &*book.names[0].place), ("Total", "'One'!A2:B3"));
    let look = book.styles.look(1, std::iter::empty());
    assert_eq!((look.font.bold, look.font.size, &*look.font.name), (true, 12.0, "Arial"));
    assert_eq!((look.fill, look.border.top.kind), (Fill::Solid(crate::color::Color::Rgb(0xFF0000)), 1));
    assert_eq!((look.align.h as u8, look.align.v as u8, look.align.wrap), (2, 1, true));
    assert_eq!(book.styles.formats[look.format as usize].number(1.25, false).text, "1.3 kg");
    assert_eq!(book.styles.dxfs[0].bold, Some(true));
    assert_eq!(book.styles.dxfs[0].fill, Some(Fill::Solid(crate::color::Color::Rgb(0xFF0000))));
}

#[test]
fn what_surrounds_the_cells() {
    let (_, sheet) = read(pack(&files()), 0).unwrap();
    assert_eq!((sheet.view.gridlines, sheet.view.headings, sheet.view.zeros, sheet.view.right_to_left, sheet.view.frozen), (false, true, false, true, (1, 0)));
    assert_eq!((sheet.default_width, sheet.default_height, sheet.tab), (Some(10.0), Some(20.0), crate::color::Color::Rgb(0xFF0000)));
    assert_eq!((sheet.columns[0].width, sheet.columns[0].hidden), (Some(20.0), true));
    let rows: Vec<_> = sheet.grid.rows().iter().map(|r| (r.index, r.format.height, r.format.hidden)).collect();
    assert_eq!(rows, [(0, Some(30.0), false), (2, None, true)]);
    assert_eq!(sheet.merges, [Range { r0: 4, c0: 0, r1: 5, c1: 1 }]);
    assert_eq!((sheet.filters[0].active.as_slice(), sheet.filters[0].hidden.as_slice()), (&[1][..], &[2][..]));
    let links: Vec<_> = sheet.links.iter().map(|l| (l.address.as_deref(), l.place.as_deref())).collect();
    assert_eq!(links, [(Some("https://example.com/"), None), (None, Some("One!B2"))], "files are no links");
    assert_eq!((sheet.tables[0].style.as_str(), sheet.tables[0].first_column, sheet.tables[0].row_stripes), ("TableStyleLight1", true, true));
    assert_eq!((sheet.comments[0].author.as_str(), sheet.comments[0].text.as_str()), ("Ann", "look here"));
    let tests: Vec<&Test> = sheet.conditionals[0].rules.iter().map(|rule| &rule.test).collect();
    assert!(matches!(tests[..], [Test::Cell(crate::formula::Op::Greater, _), Test::Scale(stops)] if stops.len() == 2), "{tests:?}");
}

#[test]
fn missing_parts_leave_the_others() {
    for lost in ["xl/workbook.bin", "xl/styles.bin", "xl/sharedStrings.bin", "xl/_rels/workbook.bin.rels", "_rels/.rels", "xl/comments1.bin"] {
        let files: Vec<_> = files().into_iter().filter(|(name, _)| *name != lost).collect();
        let found = read(pack(&files), 0);
        if lost != "xl/workbook.bin" {
            assert_eq!(value(&found.unwrap().1, "B1"), Value::Number(2.25), "without {lost}");
        }
    }
}

#[test]
fn damaged_parts_never_stop_the_reader() {
    let files = files();
    let mut random = Random(7);
    for round in 0..1200 {
        let mut files = files.clone();
        let data = &mut files[[2, 4, 5, 6, 8, 9][round % 6]].1;
        *data = random.damaged(data);
        let _ = read(pack(&files), 0);
    }
}
