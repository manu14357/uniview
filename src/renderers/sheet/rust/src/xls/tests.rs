use super::*;
use crate::grid::Value;

/// Records one after the other, from their numbers and data.
pub fn stream(records: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let each = |(id, data): &(u16, Vec<u8>)| [&id.to_le_bytes()[..], &(data.len() as u16).to_le_bytes(), data].concat();
    records.iter().flat_map(each).collect()
}

pub fn words(list: &[u16]) -> Vec<u8> {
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
    let (mut book, mut source) = open_stream(file, None).unwrap_or_else(|e| panic!("{e}"));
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
    let (mut book, mut source) = open_stream(file, None).unwrap();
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
        if let Ok((mut book, mut source)) = open_stream(random.damaged(&file), None) {
            let (mut sheet, reader) = source.sheet(0, &mut book);
            if let Some(mut reader) = reader {
                while !reader.read(&mut sheet, &mut book) {}
            }
        }
    }
}

/// What the page gets for every drawing of a sheet.
fn drawn(file: Vec<u8>, sheet: usize) -> Vec<Vec<String>> {
    let (book, source) = open_stream(file, None).unwrap();
    let mut fonts = Fonts::new(Box::new(uniview_text::FixedWidths));
    let mut document = crate::document::Document::new(book, source, 0.0, &mut fonts);
    document.head(sheet, &mut fonts);
    while !document.more(sheet, &mut fonts) {}
    let count = document.head(sheet, &mut fonts).matches("\"anchor\"").count();
    (0..count).map(|n| uniview_drawing::list::describe(&document.draw(sheet, n, (300.0, 200.0), &mut fonts).finish())).collect()
}

fn says(list: &[String], text: &str) -> bool {
    list.iter().any(|line| line.contains(text))
}

/// The record in front of a shape: its kind and number.
fn object(kind: u16, id: u16) -> (u16, Vec<u8>) {
    (0x5D, words(&[0x15, 18, kind, id, 0, 0, 0, 0, 0, 0, 0]))
}

#[test]
fn shapes_with_text_that_goes_on_in_other_records() {
    use super::drawing::tests::{page, shape};
    let data = page(&[shape(5, 1, &[(0x181, 0x0000_FF00)]), shape(6, 1, &[])]);
    let (first, second) = data.split_at(data.len() / 2);
    let letters = |text: &str| (0x3C, [&[0][..], text.as_bytes()].concat());
    let sheet = [
        (0xEC, first.to_vec()),
        object(2, 1),
        (0x1B6, words(&[1 << 1 | 1 << 4, 0, 0, 0, 0, 5, 16, 0, 0])),
        letters("Hel"),
        letters("lo"),
        (0x3C, words(&[0, 0, 0, 0, 5, 0, 0, 0])),
        (0x3C, second.to_vec()), // the drawing again
        object(2, 2),
    ];
    let lists = drawn(workbook(&[], &[&sheet]), 0);
    assert_eq!(lists.len(), 2);
    assert!(says(&lists[0], "text \"Hello\"") && says(&lists[0], "00ff00"), "{:?}", lists[0]);
    assert!(!says(&lists[1], "text") && says(&lists[1], "ffffff"), "{:?}", lists[1]);
}

#[test]
fn charts_show_the_cells_of_their_sheet() {
    use super::chart::tests::{bars, chart};
    use super::drawing::tests::{page, shape};
    let numbers = |row: u16| (0x203, cell(row, 1, &(f64::from(row) * 6.0).to_le_bytes()));
    let mut sheet = vec![(0x204, cell(1, 0, &[4, 0, 0, b'W', b'e', b's', b't'])), numbers(1), numbers(2), numbers(3)];
    sheet.push((0xEC, page(&[shape(5, 201, &[])])));
    sheet.push(object(5, 1));
    sheet.extend(chart(bars(), vec![]));
    let sources = (0x17, words(&[1, 0, 0, 0]));
    let lists = drawn(workbook(&[sources], &[&sheet]), 0);
    assert_eq!(lists.len(), 1);
    for text in ["Both", "Upwards", "First", "A & B", "West", "20"] {
        assert!(says(&lists[0], &format!("{text:?}")), "{text} in {:?}", lists[0]);
    }
    assert!(says(&lists[0], "0000ff"), "the colour of the first series: {:?}", lists[0]);
}

#[test]
fn damaged_files_with_drawings() {
    use super::chart::tests::{bars, chart};
    use super::drawing::tests::{page, shape};
    let mut sheet = vec![(0x203, cell(1, 1, &2f64.to_le_bytes())), (0xEC, page(&[shape(5, 201, &[]), shape(6, 2, &[])]))];
    sheet.push(object(5, 1));
    sheet.extend(chart(bars(), vec![]));
    sheet.push(object(2, 2));
    sheet.push((0x1B6, words(&[0x12, 0, 0, 0, 0, 2, 16, 0, 0])));
    sheet.push((0x3C, vec![0, b'h', b'i']));
    let file = workbook(&[(0x17, words(&[1, 0, 0, 0]))], &[&sheet]);
    assert_eq!(drawn(file.clone(), 0).len(), 2);
    let mut random = uniview_opc::testing::Random(0xD00D);
    for _ in 0..600 {
        let damaged = random.damaged(&file);
        if open_stream(damaged.clone(), None).is_ok() {
            drawn(damaged, 0);
        }
    }
}

/// What a file says about its protection with RC4 and the password "secret".
const HEADER: [u8; 52] = [
    1, 0, 1, 0, 1, 8, 15, 22, 29, 36, 43, 50, 57, 64, 71, 78, 85, 92, 99, 106, 233, 55, 177, 150, 119, 164, 83, 149, 117, 20, 25,
    201, 17, 246, 236, 204, 129, 162, 222, 250, 176, 102, 141, 68, 4, 204, 211, 29, 51, 142, 180, 1,
];

#[test]
fn protected_files_open_with_their_password() {
    let plain = workbook(&[(0x2F, [&[1, 0][..], &HEADER].concat())], &[&[(0x204, cell(0, 0, &[3, 0, 0, b'y', b'e', b's']))]]);
    let mut file = plain.clone();
    // The cipher is its own inverse; the first record says that the file is protected.
    records::decrypt(&mut file, true, Some("secret")).unwrap();
    assert_ne!(file, plain);
    let open = |password| open_stream(file.clone(), password).map(|(mut book, mut source)| {
        let (mut sheet, reader) = source.sheet(0, &mut book);
        let mut reader = reader.unwrap();
        while !reader.read(&mut sheet, &mut book) {}
        text(&sheet, 0, 0).to_string()
    });
    assert_eq!(open(Some("secret")).as_deref(), Ok("yes"));
    assert_eq!(open(None), Err("[password] This file is protected with a password.".into()));
    for wrong in ["", "Secret", "secret ", "sécret"] {
        assert_eq!(open(Some(wrong)), Err("[password] The password is not correct.".into()), "{wrong:?}");
    }
}
