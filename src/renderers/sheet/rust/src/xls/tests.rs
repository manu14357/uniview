use super::*;
use crate::grid::Value;

/// Records one after the other, from their numbers and data.
pub fn stream(records: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let each = |(id, data): &(u16, Vec<u8>)| [&id.to_le_bytes()[..], &(data.len() as u16).to_le_bytes(), data].concat();
    records.iter().flat_map(each).collect()
}

fn words(list: &[u16]) -> Vec<u8> {
    list.iter().flat_map(|n| n.to_le_bytes()).collect()
}

const BEGINNING: [u16; 8] = [0x0600, 5, 0, 0, 0, 0, 0, 0];

/// A workbook whose sheets have these records.
fn workbook(globals: &[(u16, Vec<u8>)], sheets: &[&[(u16, Vec<u8>)]]) -> Vec<u8> {
    let mut first = vec![(0x809, words(&BEGINNING))];
    first.extend(globals.iter().cloned());
    let list = |starts: &[usize]| -> Vec<(u16, Vec<u8>)> {
        let entry = |(i, at): (usize, &usize)| (0x85, [&(*at as u32).to_le_bytes()[..], &[0, 0, 2, 0, b'S', b'0' + i as u8]].concat());
        starts.iter().enumerate().map(entry).collect()
    };
    let whole = |starts: &[usize]| stream(&[first.clone(), list(starts), vec![(EOF, vec![])]].concat());
    let part = |sheet: &&[(u16, Vec<u8>)]| stream(&[vec![(0x809, words(&[0x0600, 0x10, 0, 0, 0, 0, 0, 0]))], sheet.to_vec(), vec![(EOF, vec![])]].concat());
    let parts: Vec<Vec<u8>> = sheets.iter().map(part).collect();
    let mut at = whole(&vec![0; sheets.len()]).len();
    let starts: Vec<usize> = parts.iter().map(|part| { at += part.len(); at - part.len() }).collect();
    [whole(&starts), parts.concat()].concat()
}

fn read(file: Vec<u8>) -> (Book, Sheet) {
    let (mut book, mut source) = open_stream(file).unwrap_or_else(|e| panic!("{e}"));
    let (mut sheet, reader) = source.sheet(0, &mut book);
    if let Some(mut reader) = reader {
        while !reader.read(&mut sheet, &mut book) {}
    }
    (book, sheet)
}

fn value(sheet: &Sheet, row: u32, col: u32) -> Value {
    sheet.grid.cell(row, col).map_or(Value::Blank, |cell| cell.value())
}

fn text<'a>(sheet: &'a Sheet, row: u32, col: u32) -> &'a str {
    match value(sheet, row, col) {
        Value::Own(n) => sheet.strings.get(n),
        value => panic!("{value:?}"),
    }
}

/// Place, format and the rest of a cell's record.
fn cell(row: u16, col: u16, rest: &[u8]) -> Vec<u8> {
    [&words(&[row, col, 0])[..], rest].concat()
}

#[test]
fn every_kind_of_cell_without_records_for_rows() {
    let table = [&[2, 0, 0, 0, 2, 0, 0, 0][..], &[1, 0, 0, b'a', 1, 0, 1, 0xAC, 0x20]].concat();
    let formula = |result: [u8; 8]| [&result[..], &[0; 8]].concat();
    let file = workbook(
        &[(0xFC, table)],
        &[&[
            (0xFD, cell(0, 0, &[1, 0, 0, 0])),
            (0x203, cell(0, 1, &1.5f64.to_le_bytes())),
            (0x27E, cell(0, 2, &[2 | 7 << 2, 0, 0, 0])),
            (0x205, cell(0, 3, &[1, 0])),
            (0x205, cell(0, 4, &[0x2A, 1])),
            (0x204, cell(0, 5, &[2, 0, 0, b'h', b'i'])),
            (0x06, cell(1, 0, &formula([0, 0, 0, 0, 0, 0, 0xFF, 0xFF]))),
            (0x207, vec![2, 0, 0, b'o', b'k']),
            (0x06, cell(1, 1, &formula([1, 0, 1, 0, 0, 0, 0xFF, 0xFF]))),
            (0x06, cell(1, 2, &formula([2, 0, 7, 0, 0, 0, 0xFF, 0xFF]))),
            (0x06, cell(1, 3, &formula(2.5f64.to_le_bytes()))),
            (0xBD, [&words(&[2, 1, 0, 2 | 4 << 2, 0, 0, 2 | 5 << 2, 0])[..], &words(&[2])].concat()),
            (0x203, cell(3, 0, &f64::NAN.to_le_bytes())),
        ]],
    );
    let (book, sheet) = read(file);
    let row = |r: u32, count: u32| (0..count).map(|c| value(&sheet, r, c)).collect::<Vec<_>>();
    assert_eq!(row(0, 5), [Value::Shared(1), Value::Number(1.5), Value::Number(7.0), Value::Bool(true), Value::Error(0x2A)]);
    assert_eq!((book.shared.table.get(1), text(&sheet, 0, 5), text(&sheet, 1, 0)), ("€", "hi", "ok"));
    assert_eq!(row(1, 4)[1..], [Value::Bool(true), Value::Error(7), Value::Number(2.5)]);
    assert_eq!(row(2, 3), [Value::Blank, Value::Number(4.0), Value::Number(5.0)]);
    assert_eq!(value(&sheet, 3, 0), Value::Error(0x24));
}

#[test]
fn how_a_sheet_is_seen_is_known_before_its_rows() {
    let file = workbook(
        &[],
        &[&[
            (0x7D, words(&[1, 2, 2560, 0, 1])),
            (0x208, words(&[4, 0, 1, 600, 0, 0, 0x60, 0])),
            (0x203, cell(4, 0, &1f64.to_le_bytes())),
            (0x809, words(&[0x0600, 0x20])), // a chart, whose records are not those of the sheet
            (0x203, cell(9, 9, &9f64.to_le_bytes())),
            (EOF, vec![]),
            (0x23E, words(&[0x0048, 0, 0, 0, 0])),
            (0x41, words(&[2, 3, 3, 2, 0])),
            (0xE5, words(&[2, 0, 1, 0, 1, 5, 5, 5, 5])),
        ]],
    );
    let (mut book, mut source) = open_stream(file).unwrap();
    let (sheet, _) = source.sheet(0, &mut book);
    assert_eq!((sheet.view.frozen, sheet.view.gridlines, sheet.view.right_to_left), ((3, 2), false, true));
    assert_eq!(sheet.merges, [Range { r0: 0, c0: 0, r1: 1, c1: 1 }]);
    assert!(sheet.columns[0].hidden && sheet.columns[0].width == Some(10.0));
}

#[test]
fn parts_inside_of_a_sheet_are_passed_over() {
    let chart = [(0x809, words(&[0x0600, 0x20])), (0x203, cell(9, 9, &9f64.to_le_bytes())), (EOF, vec![])];
    let file = workbook(&[], &[&[&chart[..], &[(0x203, cell(1, 1, &1f64.to_le_bytes()))]].concat()]);
    let (_, sheet) = read(file);
    assert_eq!((value(&sheet, 9, 9), value(&sheet, 1, 1)), (Value::Blank, Value::Number(1.0)));
}

#[test]
fn sheets_are_found_when_their_list_is_lost() {
    let good = workbook(&[], &[&[(0x203, cell(0, 0, &3f64.to_le_bytes()))]]);
    let lost: Vec<(u16, Vec<u8>)> = records(&good, 0).filter(|r| r.id != 0x85).map(|r| (r.id, r.data.to_vec())).collect();
    let (book, sheet) = read(stream(&lost));
    assert_eq!((book.sheets[0].name.as_str(), value(&sheet, 0, 0)), ("Sheet1", Value::Number(3.0)));
}

#[test]
fn cell_formats() {
    let font = [&words(&[240, 2, 10, 700, 0])[..], &[1, 0, 0, 0, 5, 0], b"Arial"].concat();
    // Centred, wrapped, turned by 45 degrees; thin lines; a yellow fill.
    let mut xf = [&words(&[0, 0x2A, 0])[..], &[2 | 8 | 1 << 4, 45, 0, 0]].concat();
    xf.extend((0x1111u32 | 8 << 16 | 8 << 23).to_le_bytes());
    xf.extend((8u32 | 8 << 7 | 1 << 26).to_le_bytes());
    xf.extend((13u16 | 64 << 7).to_le_bytes());
    let code = [&words(&[0x2A, 3])[..], &[0], b"0.0"].concat();
    let (book, _) = read(workbook(&[(0x31, font), (0x41E, code), (0xE0, xf)], &[&[]]));
    let look = book.styles.look(0, std::iter::empty());
    assert!(look.font.bold && look.font.italic && look.font.underline == 1 && look.font.size == 12.0);
    assert_eq!(look.font.color, crate::color::Color::Rgb(0xFF0000));
    assert_eq!(look.fill, crate::style::Fill::Solid(crate::color::Color::Rgb(0xFFFF00)));
    assert_eq!((look.align.rotation, look.align.wrap, look.align.h), (45, true, crate::style::Horizontal::Center));
    assert_eq!((look.border.left.kind, look.border.bottom.kind), (1, 1));
    assert_eq!(book.styles.formats[look.format as usize].number(1.25, false).copied(), "1.3");
}

#[test]
fn links_and_notes() {
    let wide = |text: &str| text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let link = |flags: u32, rest: Vec<u8>| [&words(&[1, 1, 0, 0])[..], &[0; 16], &2u32.to_le_bytes(), &flags.to_le_bytes(), &rest].concat();
    let address = |text: &str| {
        let text = wide(text);
        [&[0xE0, 0xC9, 0xEA, 0x79][..], &[0; 12], &(text.len() as u32).to_le_bytes(), &text].concat()
    };
    let place = wide("S0!B2");
    let object = [&words(&[0x15, 0x12, 25, 7])[..], &[0; 14]].concat();
    let (_, sheet) = read(workbook(
        &[],
        &[&[
            (0x1B8, link(3, address("https://example.com/a"))),
            (0x1B8, link(3, address("javascript:alert(1)"))),
            (0x1B8, link(8, [&(place.len() as u32 / 2).to_le_bytes()[..], &place].concat())),
            (0x5D, object),
            (0x1B6, [&words(&[0, 0, 0, 0, 0, 8, 0, 0])[..], &[0; 2]].concat()),
            (0x3C, [&[0][..], b"Ann: Hey"].concat()),
            (0x1C, [&words(&[3, 2, 0, 7, 3])[..], &[0], b"Ann"].concat()),
        ]],
    ));
    let links: Vec<_> = sheet.links.iter().map(|l| (l.address.as_deref(), l.place.as_deref())).collect();
    assert_eq!(links, [(Some("https://example.com/a"), None), (None, Some("S0!B2"))]);
    let note = &sheet.comments[0];
    assert_eq!((note.row, note.col, note.author.as_str(), note.text.as_str()), (3, 2, "Ann", "Hey"));
}

#[test]
fn damaged_streams_do_no_harm() {
    let font = [&words(&[240, 2, 10, 700, 0])[..], &[1, 0, 0, 0, 5, 0], b"Arial"].concat();
    let file = workbook(
        &[(0x31, font), (0xE0, vec![0; 20]), (0xFC, vec![1, 0, 0, 0, 1, 0, 0, 0, 3, 0, 8, 1, 0, b'a', b'b', b'c', 1, 0, 0, 0])],
        &[&[
            (0x208, words(&[0, 0, 1, 300, 0, 0, 0x40, 0])),
            (0xFD, cell(0, 0, &[0; 4])),
            (0xBD, words(&[1, 0, 0, 5, 6, 0, 5, 6, 1])),
            (0x1B0, words(&[1, 0, 0, 5, 0, 0, 1, 0, 5, 0, 0])),
            (0x1B1, [&[1, 5][..], &words(&[3, 0]), &[0; 6], &[0x1E, 1, 0]].concat()),
            (0xE5, words(&[1, 0, 2, 0, 2])),
            (0x23E, words(&[0xB6, 0, 0, 0, 0])),
        ]],
    );
    assert_eq!(read(file.clone()).1.conditionals[0].rules.len(), 1);
    let mut random = uniview_opc::testing::Random(0xB1FF);
    for _ in 0..20_000 {
        if let Ok((mut book, mut source)) = open_stream(random.damaged(&file)) {
            let (mut sheet, reader) = source.sheet(0, &mut book);
            if let Some(mut reader) = reader {
                while !reader.read(&mut sheet, &mut book) {}
            }
        }
    }
}
