use uniview_opc::testing::Random;

use super::*;
use crate::color::Color;
use crate::grid::{Range, Value};
use crate::style::{Fill, Horizontal};

fn read(data: &[u8]) -> (Book, Sheet) {
    assert!(is_page(data));
    let (mut book, mut source) = crate::open::open(data.to_vec(), "xls", None).unwrap();
    let (mut sheet, reader) = source.sheet(0, &mut book);
    let mut reader = reader.unwrap();
    while !reader.read(&mut sheet, &mut book) {}
    (book, sheet)
}

/// The texts of a range, as the sheet has them.
fn texts(sheet: &Sheet, range: &str) -> Vec<String> {
    let r = Range::parse(range).unwrap();
    let text = |row, col| match sheet.grid.cell(row, col).map_or(Value::Blank, |cell| cell.value()) {
        Value::Own(n) => sheet.strings.get(n).to_string(),
        Value::Number(n) => format!("={n}"),
        Value::Blank => String::new(),
        value => format!("{value:?}"),
    };
    (r.r0..=r.r1).flat_map(|row| (r.c0..=r.c1).map(move |col| (row, col))).map(|(row, col)| text(row, col)).collect()
}

#[test]
fn a_page_saved_by_excel() {
    let page = r##"<html xmlns:x="urn:schemas-microsoft-com:office:excel"><head><meta charset=windows-1252><style><!--
        td {mso-number-format:General;font-size:11.0pt;font-family:Calibri, sans-serif;vertical-align:bottom;white-space:nowrap}
        .xl65 {mso-number-format:"\#\,\#\#0\.00";background:yellow;border:.5pt solid windowtext}
        .xl66 {mso-number-format:"\@";}
        --></style><!--[if gte mso 9]><xml><x:ExcelWorkbook><x:Name>My &amp; sheet</x:Name></x:ExcelWorkbook></xml><![endif]--></head>
        <body><table border=0><col width=100><col width=64 span=2 style='display:none'>
        <tr height=20 style='height:15.0pt'><td class=xl65 align=right x:num="1234.5">1,234.50</td><td class=xl66>00123</td><td>00123</td><td x:err="#N/A">#N/A</td></tr>
        <tr style='display:none'><td class=xl65>7</td><td x:str>5</td></tr></table></body></html>"##;
    let (book, sheet) = read(page.as_bytes());
    assert_eq!(book.sheets[0].name, "My & sheet");
    assert_eq!(texts(&sheet, "A1:D2"), ["=1234.5", "00123", "00123", "Error(42)", "=7", "5", "", ""]);
    let look = |row, col| book.styles.look(sheet.grid.cell(row, col).unwrap().xf, std::iter::empty());
    assert_eq!((look(0, 0).fill.clone(), look(0, 0).border.left.kind), (Fill::Solid(Color::Rgb(0xFFFF00)), 1));
    assert_eq!([look(0, 1).align.h, look(0, 2).align.h, look(1, 1).align.h], [Horizontal::General, Horizontal::Right, Horizontal::General]);
    let columns: Vec<_> = sheet.columns.iter().map(|c| (c.width, c.hidden)).collect();
    assert_eq!(columns[..3], [(Some(100.0), false), (Some(64.0), true), (Some(64.0), true)]);
    assert_eq!(sheet.grid.rows().iter().map(|r| (r.format.height, r.format.hidden)).collect::<Vec<_>>(), [(Some(15.0), false), (None, true)]);
}

#[test]
fn tables_of_web_programs() {
    let page = "\u{feff}<h1>Report &ndash; 2024</h1><p>by Ann</p><TABLE BORDER=1><TR><TH COLSPAN=2>Both<TH ROWSPAN=2>Down\
        <TR bgcolor=#eeeeee><TD>a<br>b<TD><b>bold</b> <a href='https://example.com/?a=1&amp;b=2'>link</a>\
        <TR><TD>1,234<TD>&nbsp;<TD><a href='javascript:x()'>no</a></TABLE>after";
    let (book, sheet) = read(page.as_bytes());
    assert_eq!(texts(&sheet, "A1:A2"), ["Report – 2024", "by Ann"]);
    assert_eq!(texts(&sheet, "A3:C6"), ["Both", "", "Down", "a\nb", "bold link", "", "1,234", "", "no", "after", "", ""]);
    assert_eq!(sheet.merges, [Range { r0: 2, c0: 0, r1: 2, c1: 1 }, Range { r0: 2, c0: 2, r1: 3, c1: 2 }]);
    assert_eq!(sheet.links.iter().map(|link| link.address.as_deref()).collect::<Vec<_>>(), [Some("https://example.com/?a=1&b=2")]);
    let look = |row, col| book.styles.look(sheet.grid.cell(row, col).unwrap().xf, std::iter::empty());
    assert!(look(2, 0).font.bold && look(2, 0).align.h == Horizontal::Center && look(2, 0).border.top.kind == 1);
    assert!(look(3, 0).align.wrap && look(3, 0).fill == Fill::Solid(Color::Rgb(0xEEEEEE)));
    assert_eq!((look(4, 0).align.h, look(4, 1).border.left.kind), (Horizontal::Right, 1));
}

#[test]
fn tables_in_tables() {
    let inner = "<table><tr><td>1<td>2<tr><td>3<td>4</table>";
    let (_, sheet) = read(format!("<table><tr><td>{inner}</td><td>right</td></tr><tr><td>next</table>").as_bytes());
    assert_eq!(texts(&sheet, "A1:C3"), ["1", "2", "right", "3", "4", "", "next", "", ""]);
    let (_, sheet) = read(format!("<table><tr><td colspan=3>title{inner}tail</td></tr></table>").as_bytes());
    assert_eq!(texts(&sheet, "A1:B4"), ["title", "", "1", "2", "3", "4", "tail", ""]);
    read("<table><tr><td>".repeat(5000).as_bytes());
}

#[test]
fn character_sets() {
    let page = |charset: &str, text: &[u8]| [format!("<meta content=\"text/html; charset={charset}\"><table><tr><td>").as_bytes(), text].concat();
    for (charset, bytes, text) in [("windows-1251", &[0xC4, 0xE0][..], "Да"), ("gb2312", &[0xD6, 0xD0], "中"), ("utf-8", "é中".as_bytes(), "é中"), ("", &[0xE9], "é")] {
        assert_eq!(texts(&read(&page(charset, bytes)).1, "A1"), [text], "{charset}");
    }
    let wide: Vec<u8> = "\u{feff}<table><tr><td>é".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(texts(&read(&wide).1, "A1"), ["é"]);
    assert!(!is_page(b"a,b\n<table>") && !is_page(b"<a>"));
}

#[test]
fn damaged_pages_never_stop_the_reader() {
    let page = "<style>td{color:red;mso-number-format:\"\\#\\,\\#\\#0\"}.a{border:1px solid red}</style><table border=1><col span=3 width=50><tr height=20><td class=a rowspan=2 colspan=3>a<b>é</b><td x:num='1'>1<table><tr><td>x</table></table>";
    let mut random = Random(17);
    for _ in 0..3000 {
        let damaged = random.damaged(page.as_bytes());
        // With too many strange bytes it is no text any more.
        if is_page(&damaged) && crate::open::open(damaged.clone(), "xls", None).is_ok() {
            read(&damaged);
        }
    }
}
