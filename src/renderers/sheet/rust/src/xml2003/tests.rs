use uniview_opc::testing::Random;

use super::*;
use crate::grid::{Range, Value};
use crate::style::Fill;

fn file(tables: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\">\
         <ExcelWorkbook xmlns=\"urn:schemas-microsoft-com:office:excel\"><ActiveSheet>1</ActiveSheet></ExcelWorkbook>\
         <Styles><Style ss:ID=\"Default\" ss:Name=\"Normal\"><Font ss:FontName=\"Verdana\" ss:Size=\"12\"/></Style>\
         <Style ss:ID=\"s1\"><Alignment ss:Horizontal=\"Center\" ss:WrapText=\"1\"/><Borders><Border ss:Position=\"Left\" ss:LineStyle=\"Continuous\" ss:Weight=\"2\" ss:Color=\"#0000FF\"/></Borders>\
         <Font ss:Bold=\"1\" ss:Color=\"#FF0000\"/><Interior ss:Color=\"#FFFF00\" ss:Pattern=\"Solid\"/><NumberFormat ss:Format=\"Percent\"/></Style>\
         <Style ss:ID=\"d\"><NumberFormat ss:Format=\"yyyy\\-mm\\-dd\"/></Style></Styles>{tables}</Workbook>"
    )
}

const SHEETS: &str = "<Worksheet ss:Name=\"One &amp; two\"><Table ss:DefaultRowHeight=\"15\"><Column ss:Width=\"75\" ss:Span=\"1\"/><Column ss:Index=\"5\" ss:Hidden=\"1\"/>\
    <Row ss:Height=\"30\"><Cell ss:StyleID=\"s1\"><Data ss:Type=\"Number\">0.5</Data></Cell><Cell ss:Index=\"3\" ss:MergeAcross=\"1\" ss:MergeDown=\"2\"><Data ss:Type=\"String\">a&#10;b</Data></Cell><Cell ss:HRef=\"https://example.com/\"><Data ss:Type=\"String\">link</Data></Cell></Row>\
    <Row ss:Index=\"4\"><Cell ss:StyleID=\"d\"><Data ss:Type=\"DateTime\">2024-01-02T00:00:00.000</Data></Cell><Cell><Data ss:Type=\"Boolean\">1</Data></Cell><Cell><Data ss:Type=\"Error\">#N/A</Data></Cell>\
    <Cell ss:HRef=\"#Two!R3C2\"><ss:Data ss:Type=\"String\" xmlns=\"http://www.w3.org/TR/REC-html40\">x<B>bold</B>y</ss:Data><Comment ss:Author=\"Ann\"><ss:Data xmlns=\"http://www.w3.org/TR/REC-html40\"><B>Ann:</B> note</ss:Data></Comment></Cell></Row></Table>\
    <WorksheetOptions xmlns=\"urn:schemas-microsoft-com:office:excel\"><DoNotDisplayGridlines/><FreezePanes/><SplitHorizontal>1</SplitHorizontal><DisplayRightToLeft/></WorksheetOptions><AutoFilter x:Range=\"R1C1:R4C2\"/></Worksheet>\
    <Worksheet ss:Name=\"Two\"><Table/><WorksheetOptions><Visible>SheetHidden</Visible></WorksheetOptions></Worksheet>";

fn read(data: Vec<u8>) -> Result<(Book, Sheet), String> {
    let (mut book, mut source) = crate::open::open(data, "xls", None)?;
    let (mut sheet, reader) = source.sheet(0, &mut book);
    if let Some(mut reader) = reader {
        while !reader.read(&mut sheet, &mut book) {}
    }
    Ok((book, sheet))
}

#[test]
fn values_and_styles() {
    let (book, sheet) = read(file(SHEETS).into_bytes()).unwrap();
    let cell = |r, c| *sheet.grid.cell(r, c).unwrap();
    let text = |r, c| match cell(r, c).value() {
        Value::Own(n) => sheet.strings.get(n).to_string(),
        value => format!("{value:?}"),
    };
    assert_eq!([text(0, 2), text(0, 4), text(3, 3)], ["a\nb", "link", "xboldy"]);
    assert_eq!([cell(0, 0).value(), cell(3, 0).value()], [Value::Number(0.5), Value::Number(45_293.0)]);
    assert_eq!([cell(3, 1).value(), cell(3, 2).value()], [Value::Bool(true), Value::Error(0x2A)]);
    let Value::Own(at) = cell(3, 3).value() else { panic!() };
    assert_eq!(sheet.strings.runs(at).iter().map(|run| run.start).collect::<Vec<_>>(), [0, 1, 5]);
    let look = book.styles.look(cell(0, 0).xf, std::iter::empty());
    assert_eq!((&*look.font.name, look.font.size, look.font.bold, look.font.color), ("Verdana", 12.0, true, Color::Rgb(0xFF0000)));
    assert_eq!((look.border.left.kind, look.fill.clone()), (2, Fill::Solid(Color::Rgb(0xFFFF00))));
    assert_eq!(&*book.styles.default_font().name, "Verdana");
    let shown = |r, c, n: f64| book.styles.formats[book.styles.xf(cell(r, c).xf).format as usize].number(n, false).text;
    assert_eq!([shown(0, 0, 0.5), shown(3, 0, 45_293.0)], ["50.00%", "2024-01-02"]);
}

#[test]
fn the_sheet_around_the_cells() {
    let (book, sheet) = read(file(SHEETS).into_bytes()).unwrap();
    assert_eq!(sheet.merges, [Range { r0: 0, c0: 2, r1: 2, c1: 3 }]);
    let links: Vec<_> = sheet.links.iter().map(|l| (l.address.as_deref(), l.place.as_deref())).collect();
    assert_eq!(links, [(Some("https://example.com/"), None), (None, Some("Two!B3"))]);
    assert_eq!((sheet.comments[0].author.as_str(), sheet.comments[0].text.as_str()), ("Ann", "note"));
    assert_eq!((sheet.view.gridlines, sheet.view.right_to_left, sheet.view.frozen), (false, true, (1, 0)));
    assert_eq!((sheet.columns.len(), sheet.columns[0].width, sheet.columns[1].hidden), (2, Some(100.0), true));
    assert_eq!((sheet.filters.len(), sheet.grid.rows()[0].format.height), (1, Some(30.0)));
    let sheets: Vec<_> = book.sheets.iter().map(|s| (s.name.as_str(), s.visibility)).collect();
    assert_eq!((book.active, &sheets[..]), (1, &[("One & two", Visibility::Visible), ("Two", Visibility::Hidden)][..]));
}

#[test]
fn other_encodings_and_files_without_sheets() {
    let wide: Vec<u8> = file(SHEETS).encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(read([&[0xFF, 0xFE][..], &wide].concat()).is_ok());
    assert!(read(file("").into_bytes()).err().unwrap().starts_with("[damaged]"));
}

#[test]
fn damaged_files_never_stop_the_reader() {
    let text = file(SHEETS).into_bytes();
    let mut random = Random(3);
    for _ in 0..2000 {
        let _ = read(random.damaged(&text));
    }
}
