use uniview_opc::testing::{zip, Zip};

use super::*;
use crate::conditional::Test;
use crate::drawing::{Anchor, Drawing};
use crate::formula::Op;
use crate::grid::{Range, Value};

const MAIN: &str = "xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main' xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";

fn rels(list: &[(&str, &str, &str)]) -> String {
    let each = list.iter().map(|(id, kind, target)| {
        let mode = if target.contains("://") { " TargetMode='External'" } else { "" };
        format!("<Relationship Id='{id}' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}' Target='{target}'{mode}/>")
    });
    format!("<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>{}</Relationships>", each.collect::<String>())
}

/// A workbook with one sheet, and parts besides.
fn workbook(sheet: &str, more: &[(&str, &str)]) -> Vec<u8> {
    let root = rels(&[("rId1", "officeDocument", "xl/workbook.xml")]);
    let main = format!("<workbook {MAIN}><sheets><sheet name='One' sheetId='1' r:id='rId1'/></sheets></workbook>");
    let main_rels = rels(&[("rId1", "worksheet", "worksheets/sheet1.xml"), ("rId2", "sharedStrings", "sharedStrings.xml")]);
    let sheet = format!("<worksheet {MAIN} xmlns:x14='http://schemas.microsoft.com/office/spreadsheetml/2009/9/main' xmlns:xm='http://schemas.microsoft.com/office/excel/2006/main'>{sheet}</worksheet>");
    let mut files = vec![
        ("[Content_Types].xml", "<Types/>"),
        ("_rels/.rels", root.as_str()),
        ("xl/workbook.xml", main.as_str()),
        ("xl/_rels/workbook.xml.rels", main_rels.as_str()),
        ("xl/worksheets/sheet1.xml", sheet.as_str()),
    ];
    files.extend(more);
    zip(&files)
}

fn read(bytes: Vec<u8>) -> (Book, Sheet) {
    let (mut book, mut source) = open(Parts::open(bytes).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    let (mut sheet, reader) = source.sheet(0, &mut book);
    if let Some(mut reader) = reader {
        while !reader.read(&mut sheet, &mut book) {}
    }
    (book, sheet)
}

fn value(sheet: &Sheet, at: &str) -> Value {
    let at = Range::parse(at).unwrap();
    sheet.grid.cell(at.r0, at.c0).map_or(Value::Blank, |cell| cell.value())
}

fn own<'a>(sheet: &'a Sheet, at: &str) -> &'a str {
    match value(sheet, at) {
        Value::Own(n) => sheet.strings.get(n),
        value => panic!("{at} is {value:?}"),
    }
}

#[test]
fn every_kind_of_cell() {
    let (mut book, sheet) = read(workbook(
        "<dimension ref='A1:J9'/><sheetData>\
         <row r='1'><c r='A1'><v>1.5</v></c><c r='B1' t='s'><v>1</v></c><c r='C1' t='b'><v>1</v></c><c r='D1' t='e'><v>#N/A</v></c>\
         <c r='E1' t='str'><f>A1&amp;\"x\"</f><v>a &amp; b</v></c><c r='F1' t='inlineStr'><is><t>in</t></is></c>\
         <c r='G1' t='d'><v>2024-05-17T12:00:00Z</v></c><c r='H1' s='3'/><c r='I1'><f>NA()</f></c><c r='J1'><v><![CDATA[7]]></v></c></row>\
         <row><c><v>1</v></c><c><v>2</v></c></row>\
         <row r='5' ht='30' customHeight='1' hidden='1' s='2' customFormat='1'/><row r='4'><c r='B4'><v>4</v></c></row></sheetData>",
        &[("xl/sharedStrings.xml", "<sst><si><t>zero</t></si><si><t>one</t></si></sst>")],
    ));
    assert_eq!((value(&sheet, "A1"), value(&sheet, "B1"), value(&sheet, "C1")), (Value::Number(1.5), Value::Shared(1), Value::Bool(true)));
    assert_eq!((value(&sheet, "D1"), value(&sheet, "G1"), value(&sheet, "J1")), (Value::Error(0x2A), Value::Number(45429.5), Value::Number(7.0)));
    assert_eq!((own(&sheet, "E1"), own(&sheet, "F1")), ("a & b", "in"));
    assert_eq!((value(&sheet, "A2"), value(&sheet, "B2"), value(&sheet, "B4")), (Value::Number(1.0), Value::Number(2.0), Value::Number(4.0)));
    let row = sheet.grid.row(4).unwrap().format;
    assert_eq!((row.height, row.hidden, row.xf), (Some(30.0), true, 2));
    assert_eq!(sheet.claimed_rows, 9);
    book.shared.need(1, &mut book.styles);
    assert_eq!(book.shared.table.get(1), "one");
}

#[test]
fn what_stands_around_the_rows() {
    let (_, sheet) = read(workbook(
        "<sheetPr><tabColor rgb='FF00FF00'/></sheetPr><sheetViews><sheetView showGridLines='0' rightToLeft='1' showZeros='0' topLeftCell='A3' workbookViewId='0'>\
         <pane xSplit='1' ySplit='2' topLeftCell='B10' state='frozen'/></sheetView></sheetViews>\
         <sheetFormatPr defaultRowHeight='18' defaultColWidth='12.5' zeroHeight='1'/><cols><col min='2' max='3' width='20' customWidth='1'/><col min='5' max='16384' hidden='1'/></cols>\
         <sheetData><row r='1'><c r='A1'><f>HYPERLINK(\"https://example.com/?a=1&amp;b=2\",\"go\")</f><v>0</v></c><c r='B1'><f>HYPERLINK(\"javascript:x\")</f></c></row></sheetData>\
         <autoFilter ref='A1:C9'><filterColumn colId='1'><filters><filter val='x'/></filters></filterColumn><filterColumn colId='2' hiddenButton='1'/></autoFilter>\
         <mergeCells><mergeCell ref='A1:B2'/><mergeCell ref='C3'/><mergeCell ref='1A'/></mergeCells>\
         <hyperlinks><hyperlink ref='A2' r:id='rId1' tooltip='tip'/><hyperlink ref='A3' location=\"'Two'!A1\"/><hyperlink ref='A4' r:id='rId2'/><hyperlink ref='A5' r:id='gone'/></hyperlinks>",
        &[("xl/worksheets/_rels/sheet1.xml.rels", &rels(&[("rId1", "hyperlink", "https://example.com"), ("rId2", "hyperlink", "file://c/secret")]))],
    ));
    assert_eq!(sheet.tab, crate::color::Color::Rgb(0xFF00));
    let view = &sheet.view;
    assert_eq!((view.gridlines, view.right_to_left, view.zeros, view.frozen), (false, true, false, (4, 1)));
    assert_eq!((sheet.default_height, sheet.default_width, sheet.rest_hidden), (Some(18.0), Some(12.5), true));
    assert_eq!((sheet.columns.len(), sheet.columns[0].width, sheet.columns[1].last), (2, Some(20.0), 16383));
    assert_eq!(sheet.merges, [Range::parse("A1:B2").unwrap()]);
    let links: Vec<_> = sheet.links.iter().map(|l| (l.range.r0, l.address.as_deref(), l.place.as_deref())).collect();
    assert_eq!(links, [(0, Some("https://example.com/?a=1&b=2"), None), (1, Some("https://example.com"), None), (2, None, Some("'Two'!A1"))]);
    assert_eq!((&sheet.filters[0].active[..], &sheet.filters[0].hidden[..]), (&[1][..], &[2][..]));
}

#[test]
fn conditional_formats_old_and_new() {
    let (book, sheet) = read(workbook(
        "<sheetData/><conditionalFormatting sqref='B2:B9 D2'><cfRule type='cellIs' dxfId='3' priority='2' operator='greaterThan' stopIfTrue='1'><formula>$A$1</formula></cfRule>\
         <cfRule type='colorScale' priority='1'><colorScale><cfvo type='min'/><cfvo type='percentile' val='50'/><cfvo type='max'/><color rgb='FFF8696B'/><color rgb='FFFFEB84'/><color rgb='FF63BE7B'/></colorScale></cfRule>\
         <cfRule type='dataBar' priority='5'><dataBar><cfvo type='min'/><cfvo type='max'/><color rgb='FF638EC6'/></dataBar><extLst><ext><x14:id>{AB}</x14:id></ext></extLst></cfRule>\
         <cfRule type='containsText' priority='6' operator='containsText' text='ab'/><cfRule type='strange' priority='7'/></conditionalFormatting>\
         <extLst><ext uri='{78C0D931-6437-407d-A8EE-F0AAD7539E65}'><x14:conditionalFormattings><x14:conditionalFormatting><x14:cfRule type='dataBar' id='{AB}'>\
         <x14:dataBar minLength='0' maxLength='100' gradient='0' axisPosition='middle'><x14:cfvo type='autoMin'/><x14:cfvo type='num'><xm:f>10</xm:f></x14:cfvo><x14:negativeFillColor rgb='FF00FF00'/></x14:dataBar></x14:cfRule><xm:sqref>B2:B9</xm:sqref></x14:conditionalFormatting>\
         <x14:conditionalFormatting><x14:cfRule type='expression' priority='9'><xm:f>A1&gt;1</xm:f><x14:dxf><font><b/></font></x14:dxf></x14:cfRule><xm:sqref>E1:E5</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst>",
        &[],
    ));
    let rules = &sheet.conditionals[0].rules;
    assert_eq!((sheet.conditionals.len(), rules.len(), sheet.conditionals[0].ranges.len()), (2, 4, 2));
    assert!(matches!(rules[0].test, Test::Cell(Op::Greater, _)) && rules[0].stop && rules[0].dxf == Some(3));
    assert!(matches!(&rules[1].test, Test::Scale(points) if points.len() == 3 && points[1].1 == 0xFFEB84));
    let Test::Bar(bar) = &rules[2].test else { panic!() };
    assert!(bar.middle && bar.axis && !bar.gradient && bar.negative == 0xFF00 && bar.color == 0x638EC6, "{bar:?}");
    assert!(matches!(rules[3].test, Test::Formula(_)));
    let own = sheet.conditionals[1].rules[0].dxf.unwrap();
    assert_eq!(book.styles.dxfs[own as usize].bold, Some(true));
}

#[test]
fn parts_of_a_sheet() {
    let drawing = "<xdr:wsDr xmlns:xdr='http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing' xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart'>\
        <xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>9525</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>3</xdr:col><xdr:row>5</xdr:row></xdr:to>\
        <xdr:pic><xdr:nvPicPr><xdr:cNvPr id='1' name='p' descr='A cat'/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed='rId1'/><a:srcRect l='25000'/></xdr:blipFill><xdr:spPr><a:xfrm rot='5400000' flipH='1'/></xdr:spPr></xdr:pic></xdr:twoCellAnchor>\
        <xdr:oneCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:row>0</xdr:row></xdr:from><xdr:ext cx='952500' cy='95250'/><xdr:graphicFrame><a:graphic><a:graphicData><c:chart r:id='rId2'/></a:graphicData></a:graphic></xdr:graphicFrame></xdr:oneCellAnchor>\
        <xdr:absoluteAnchor><xdr:pos x='0' y='9525'/><xdr:ext cx='9525' cy='9525'/><xdr:pic><xdr:blipFill><a:blip r:link='rId3'/></xdr:blipFill></xdr:pic></xdr:absoluteAnchor></xdr:wsDr>";
    let (_, sheet) = read(workbook(
        "<sheetData/>",
        &[
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                &rels(&[
                    ("rId1", "drawing", "../drawings/drawing1.xml"),
                    ("rId2", "table", "../tables/table1.xml"),
                    ("rId3", "comments", "../comments1.xml"),
                    ("rId4", "threadedComment", "../threadedComments/t1.xml"),
                ]),
            ),
            ("xl/drawings/drawing1.xml", drawing),
            ("xl/drawings/_rels/drawing1.xml.rels", &rels(&[("rId1", "image", "../media/image1.png"), ("rId2", "chart", "../charts/chart1.xml"), ("rId3", "image", "http://tracker.example/x.png")])),
            ("xl/tables/table1.xml", "<table ref='A1:C5' totalsRowCount='1'><autoFilter ref='A1:C4'/><tableStyleInfo name='TableStyleMedium2' showRowStripes='1'/></table>"),
            ("xl/comments1.xml", "<comments><authors><author>Ann</author></authors><commentList><comment ref='B2' authorId='0'><text><r><t>Ann:</t></r><r><t>\nhello</t></r></text></comment><comment ref='C3' authorId='0'><text><t>[Threaded comment]</t></text></comment></commentList></comments>"),
            ("xl/threadedComments/t1.xml", "<ThreadedComments><threadedComment ref='C3' personId='{1}' id='{a}'><text>first</text></threadedComment><threadedComment ref='C3' personId='{2}' id='{b}' parentId='{a}'><text>second</text></threadedComment></ThreadedComments>"),
        ],
    ));
    assert_eq!((sheet.drawings.len(), sheet.drawings[0].alt.as_str()), (3, "A cat"));
    assert!(matches!(&sheet.drawings[1], Drawing { anchor: Anchor::Sized(_, w, h), .. } if (*w, *h) == (100.0, 10.0)));
    let table = &sheet.tables[0];
    assert_eq!((table.header_rows, table.total_rows, table.row_stripes, table.style.as_str()), (1, 1, true, "TableStyleMedium2"));
    assert_eq!(sheet.filters.len(), 1);
    assert_eq!((sheet.comments[0].text.as_str(), sheet.comments[0].author.as_str()), ("hello", "Ann"));
    assert!(sheet.comments[1].text.starts_with("first") && sheet.comments[1].text.ends_with("second"));
}

#[test]
fn prefixes_and_strict_files() {
    let root = rels(&[("rId1", "officeDocument", "xl/workbook.xml")]).replace("schemas.openxmlformats.org/officeDocument/2006", "purl.oclc.org/ooxml/officeDocument");
    let strict = "xmlns:x='http://purl.oclc.org/ooxml/spreadsheetml/main' xmlns:r='http://purl.oclc.org/ooxml/officeDocument/relationships'";
    let (_, sheet) = read(zip(&[
        ("[Content_Types].xml", "<Types/>"),
        ("_rels/.rels", &root),
        ("xl/workbook.xml", &format!("<x:workbook {strict}><x:sheets><x:sheet name='a' r:id='rId1'/></x:sheets></x:workbook>")),
        ("xl/_rels/workbook.xml.rels", &rels(&[("rId1", "worksheet", "worksheets/a.xml")])),
        ("xl/worksheets/a.xml", &format!("<x:worksheet {strict}><x:sheetData><x:row r='1'><x:c r='A1'><x:v>5</x:v></x:c><x:c r='B1' t='inlineStr'><x:is><x:r><x:t>ri</x:t></x:r><x:r><x:rPr><x:b/></x:rPr><x:t>ch</x:t></x:r></x:is></x:c></x:row></x:sheetData><x:mergeCells><x:mergeCell ref='A1:B2'/></x:mergeCells></x:worksheet>")),
    ]));
    assert_eq!(value(&sheet, "A1"), Value::Number(5.0));
    assert_eq!(own(&sheet, "B1"), "rich");
    assert_eq!(sheet.merges.len(), 1);
}

#[test]
fn files_without_what_they_need() {
    let open = |files: &[(&str, &str)]| open(Parts::open(zip(files)).unwrap()).map(|(book, _)| book.sheets.len());
    assert!(open(&[("a.txt", "hello")]).unwrap_err().starts_with("[unsupported]"));
    assert!(open(&[("word/document.xml", ""), ("[Content_Types].xml", "")]).unwrap_err().starts_with("[unsupported]"));
    assert!(open(&[("[Content_Types].xml", ""), ("xl/workbook.xml", "<workbook/>")]).unwrap_err().starts_with("[damaged]"));
    assert_eq!(open(&[("xl/workbook.xml", ""), ("xl/worksheets/sheet1.xml", "")]), Ok(1), "the list is lost, the sheets are not");
    // A sheet that is named but missing does not stop the others.
    let (_, sheet) = read(zip(&[("xl/workbook.xml", &format!("<workbook {MAIN}><sheets><sheet name='x' r:id='rId9'/></sheets></workbook>"))]));
    assert_eq!(sheet.grid.cell_count(), 0);
}

#[test]
fn a_large_sheet_comes_in_pieces() {
    let rows: String = (1..=50_000).map(|r| format!("<row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c><c r=\"B{r}\"><v>0.5</v></c></row>")).collect();
    let sheet = format!("<worksheet {MAIN}><sheetData>{rows}</sheetData><mergeCells><mergeCell ref=\"A1:A2\"/></mergeCells></worksheet>");
    let bytes = Zip::default()
        .deflated("xl/workbook.xml", format!("<workbook {MAIN}><sheets><sheet name='x' r:id='rId1'/></sheets></workbook>").as_bytes())
        .deflated("xl/worksheets/sheet1.xml", sheet.as_bytes())
        .finish();
    let (mut book, mut source) = open(Parts::open(bytes).unwrap()).map_err(|_| ()).unwrap();
    let (mut sheet, reader) = source.sheet(0, &mut book);
    let mut reader = reader.unwrap();
    assert!(!reader.read(&mut sheet, &mut book));
    let first = sheet.grid.used_rows();
    assert!(first > 1000 && first < 20_000, "{first}");
    while !reader.read(&mut sheet, &mut book) {}
    assert_eq!((sheet.grid.used_rows(), sheet.grid.cell_count(), sheet.merges.len()), (50_000, 100_000, 1));
}

#[test]
fn the_cells_another_document_shows() {
    let root = rels(&[("rId1", "officeDocument", "xl/workbook.xml")]);
    let main = format!("<workbook {MAIN}><sheets><sheet name='A' sheetId='1' r:id='rId1'/></sheets><oleSize ref='B2:C9'/></workbook>");
    let (book, sheets, _) = super::read(&Parts::open(zip(&[("_rels/.rels", &root), ("xl/workbook.xml", &main)])).unwrap(), "xl/workbook.xml").unwrap();
    assert_eq!((book.shown, sheets.len()), (Range::parse("B2:C9"), 1));
}
