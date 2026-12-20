//! Damaged files: no panic, no endless loop, and as much as can be had.

mod common;
use std::time::{Duration, Instant};

use common::{area, pack, parts, with_drawings, Open};
use uniview_opc::testing::Random;

const RICH: &str = "<sheetViews><sheetView showGridLines='0' rightToLeft='1'><pane xSplit='1' ySplit='2' state='frozen'/></sheetView></sheetViews>\
<sheetFormatPr defaultRowHeight='15'/><cols><col min='1' max='3' width='12.5' customWidth='1'/><col min='5' max='5' hidden='1'/></cols>\
<sheetData><row r='1' ht='20' customHeight='1'><c r='A1' t='s'><v>0</v></c><c r='B1' t='s'><v>1</v></c><c r='C1' s='1'><f>SUM(A2:A9)</f><v>-12.5</v></c></row>\
<row r='2'><c r='A2'><v>1</v></c><c r='B2' s='2'><v>44000</v></c><c r='C2' t='inlineStr'><is><t>inline 日本 😀 e\u{301}</t></is></c><c r='D2' t='e'><v>#REF!</v></c></row>\
<row r='3'><c r='A3'><v>2</v></c><c r='B3' s='3' t='str'><v>words that are wrapped in their cell</v></c></row>\
<row r='70'><c r='A70'><v>3</v></c></row></sheetData>\
<autoFilter ref='A1:C9'/><mergeCells><mergeCell ref='A5:C7'/></mergeCells>\
<conditionalFormatting sqref='A2:A70'><cfRule type='colorScale' priority='1'><colorScale><cfvo type='min'/><cfvo type='max'/><color rgb='FFFF0000'/><color rgb='FF00FF00'/></colorScale></cfRule>\
<cfRule type='dataBar' priority='2'><dataBar><cfvo type='min'/><cfvo type='max'/><color rgb='FF638EC6'/></dataBar></cfRule>\
<cfRule type='iconSet' priority='3'><iconSet iconSet='3Arrows'><cfvo type='percent' val='0'/><cfvo type='percent' val='33'/><cfvo type='percent' val='67'/></iconSet></cfRule>\
<cfRule type='expression' priority='4' dxfId='0'><formula>AND(A2&gt;1,MOD(ROW(),2)=0)</formula></cfRule></conditionalFormatting>\
<hyperlinks><hyperlink ref='A3' location='S1!A1' display='there'/></hyperlinks>";

/// Ask for everything that the page would ask for.
fn look_at(data: Vec<u8>, kind: &str) -> bool {
    let started = Instant::now();
    let Ok(mut open) = Open::new(data, kind) else { return false };
    open.document.list();
    for sheet in 0..3 {
        open.read(sheet);
        open.document.heights(sheet);
        open.document.merges(sheet);
        for place in [area(0, 0, 63, 31), area(64, 0, 127, 31), area(1_048_512, 16_352, 1_048_575, 16_383)] {
            open.tile(sheet, place);
        }
        open.document.copy(sheet, area(0, 0, 100, 20));
        open.document.cell(sheet, 0, 1);
        open.drawn(sheet);
    }
    assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    true
}

fn rich() -> Vec<(String, String)> {
    parts(&[RICH.into(), "<sheetData><row><c><v>1</v></c></row></sheetData>".into()])
}

#[test]
fn bytes_of_the_archive_changed_or_cut() {
    let file = pack(&rich());
    assert!(look_at(file.clone(), "xlsx"));
    for at in 0..file.len() / 7 {
        look_at(file[..at * 7].to_vec(), "xlsx");
    }
    let mut random = Random(0x5EED);
    for _ in 0..1500 {
        look_at(random.damaged(&file), "xlsx");
    }
}

#[test]
fn bytes_of_the_parts_changed_or_cut() {
    let parts = rich();
    let mut random = Random(0xC0FFEE);
    let mut opened = 0;
    for _ in 0..4000 {
        let mut damaged = parts.clone();
        let at = random.below(damaged.len());
        let text = random.damaged(damaged[at].1.as_bytes());
        damaged[at].1 = String::from_utf8_lossy(&text).into_owned();
        opened += usize::from(look_at(pack(&damaged), "xlsx"));
    }
    assert!(opened > 3000, "only {opened} of 4000 were opened");
}

#[test]
fn damaged_drawings_and_charts() {
    let parts = with_drawings("<sheetData><row r='2'><c r='B2'><v>3</v></c></row></sheetData>");
    assert!(look_at(pack(&parts), "xlsx"));
    let last = parts.len() - 5;
    let mut random = Random(0xC4A7);
    for round in 0..2000 {
        let mut damaged = parts.clone();
        let text = &mut damaged[last + round % 5].1;
        *text = String::from_utf8_lossy(&random.damaged(text.as_bytes())).into_owned();
        look_at(pack(&damaged), "xlsx");
    }
    for missing in last..parts.len() {
        let mut parts = parts.clone();
        parts.remove(missing);
        assert!(look_at(pack(&parts), "xlsx"));
    }
}

/// Numbers of the file exchanged for the worst ones there are.
#[test]
fn extreme_numbers() {
    let sheet = rich()[0].1.clone();
    let digits: Vec<(usize, usize)> = {
        let bytes = sheet.as_bytes();
        let starts = (1..bytes.len()).filter(|&i| bytes[i].is_ascii_digit() && !bytes[i - 1].is_ascii_digit());
        starts.map(|i| (i, i + bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count())).collect()
    };
    for (start, end) in digits {
        for extreme in ["0", "-1", "4294967295", "99999999999999999999", "1e308", "NaN", "-1e-320"] {
            let mut parts = rich();
            parts[0].1 = format!("{}{extreme}{}", &sheet[..start], &sheet[end..]);
            look_at(pack(&parts), "xlsx");
        }
    }
}

#[test]
fn missing_parts_leave_the_others() {
    for missing in ["xl/styles.xml", "xl/sharedStrings.xml", "xl/worksheets/sheet1.xml", "[Content_Types].xml"] {
        let parts: Vec<_> = rich().into_iter().filter(|(name, _)| name != missing).collect();
        assert!(look_at(pack(&parts), "xlsx"), "without {missing}");
    }
}

#[test]
fn text_files_of_any_bytes() {
    let mut random = Random(77);
    let alphabet = b"a1,;\t\"\r\n\xC3\xA4\xFF|'= ";
    for _ in 0..3000 {
        let text: Vec<u8> = (0..random.below(200)).map(|_| alphabet[random.below(alphabet.len())]).collect();
        look_at(text, "csv");
    }
}

/// Everything that shows of a workbook with drawings.
fn shown(data: Vec<u8>) -> (Vec<String>, Vec<Vec<String>>) {
    let mut open = Open::new(data, "xlsx").unwrap();
    open.read(0);
    let texts = open.tile(0, area(0, 0, 63, 31)).cells.into_iter().map(|cell| cell.2).collect();
    (texts, open.drawn(0))
}

const CELLS: &str = "<sheetData><row r='1'><c r='A1' t='s'><v>1</v></c><c r='B1' s='1'><v>1234.5</v></c></row><row r='2'><c r='B2'><v>3</v></c></row></sheetData>";

#[test]
fn every_part_may_have_a_mark_or_be_utf16() {
    use uniview_opc::testing::Zip;
    let parts = with_drawings(CELLS);
    let expected = shown(pack(&parts));
    assert_eq!(expected.0, ["Two looks", "1,234.50", "3"]);
    assert!(expected.1.iter().all(|list| !list.is_empty()));
    let encodings: [fn(&str) -> Vec<u8>; 3] = [
        |text| format!("\u{feff}<?xml version='1.0' encoding='UTF-8'?>\r\n{text}").into_bytes(),
        |text| format!("\u{feff}<?xml version='1.0' encoding='UTF-16'?>{text}").encode_utf16().flat_map(u16::to_le_bytes).collect(),
        |text| format!("\u{feff}{text}").encode_utf16().flat_map(u16::to_be_bytes).collect(),
    ];
    for (n, encode) in encodings.iter().enumerate() {
        let zip = parts.iter().fold(Zip::default(), |zip, (name, text)| {
            if name.ends_with(".svg") { zip.stored(name, text.as_bytes()) } else { zip.deflated(name, &encode(text)) }
        });
        assert_eq!(shown(zip.finish()), expected, "encoding {n}");
    }
}

#[test]
fn other_ways_to_name_parts_and_elements() {
    let parts = with_drawings(CELLS);
    let expected = shown(pack(&parts));
    let changed = |change: &dyn Fn(&str, &str) -> (String, String)| {
        shown(pack(&parts.iter().map(|(name, text)| change(name, text)).collect::<Vec<_>>()))
    };
    // Names of parts from the root, with another case, or with backslashes.
    let from_root = |name: &str, text: &str| {
        let text = text.replace("Target='../", "Target='/xl/").replace("Target='worksheets/", "Target='/xl/worksheets/").replace("Target='s", "Target='/xl/s");
        (name.to_string(), text)
    };
    assert_eq!(changed(&from_root), expected);
    let case = |name: &str, text: &str| (name.replace("sheet0.xml", "Sheet0.xml").replace("charts/", "Charts/"), text.to_string());
    assert_eq!(changed(&case), expected);
    let backslashes = |name: &str, text: &str| (name.replace('/', "\\"), text.to_string());
    assert_eq!(changed(&backslashes), expected);
    // The namespaces of the strict kind.
    let strict = |name: &str, text: &str| {
        let text = text.replace("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "http://purl.oclc.org/ooxml/officeDocument/relationships");
        (name.to_string(), text.replace("http://schemas.openxmlformats.org/spreadsheetml/2006/main", "http://purl.oclc.org/ooxml/spreadsheetml/main"))
    };
    assert_eq!(changed(&strict), expected);
    // A prefix before each name of the main part.
    let prefixed = |name: &str, text: &str| {
        if !text.contains("spreadsheetml/2006/main") {
            return (name.to_string(), text.to_string());
        }
        let text = text.replace("</", "\u{1}").replace('<', "<x:").replace('\u{1}', "</x:").replace("xmlns='", "xmlns:x='");
        (name.to_string(), text)
    };
    assert_eq!(changed(&prefixed), expected);
}

#[test]
fn absurd_sizes_and_areas() {
    let all = "A1:XFD1048576";
    let merges: String = (1..4000).map(|i| format!("<mergeCell ref='A{i}:XFD{}'/>", 1_048_576 - i)).collect();
    let sheets = [
        format!("<dimension ref='{all}'/><sheetData><row r='1048576'><c r='XFD1048576'><v>1</v></c></row></sheetData><mergeCells><mergeCell ref='{all}'/><mergeCell ref='{all}'/></mergeCells>"),
        format!("<sheetData><row r='1'><c r='A1'><v>1</v></c></row></sheetData><mergeCells>{merges}</mergeCells>"),
        "<sheetFormatPr defaultRowHeight='0' zeroHeight='1'/><cols><col min='1' max='16384' width='0' customWidth='1'/></cols><sheetData><row r='1' ht='99999999'><c r='A1'><v>1</v></c></row></sheetData>".into(),
        "<sheetFormatPr defaultColWidth='1e9' defaultRowHeight='1e9'/><cols><col min='9' max='1' width='-5'/><col min='0' max='99999999' width='1e30'/></cols><sheetData><row r='0'><c r='A0'><v>1</v></c></row><row r='99999999'><c r='ZZZZ1'><v>1</v></c></row></sheetData>".into(),
        format!("<sheetData/><conditionalFormatting sqref='{all}'><cfRule type='duplicateValues' priority='1' dxfId='0'/><cfRule type='top10' rank='4000000000' priority='2'/><cfRule type='expression' priority='3'><formula>COUNTIF({all},A1)&gt;SUM({all})</formula></cfRule></conditionalFormatting>"),
        format!("<sheetViews><sheetView><pane xSplit='99999' ySplit='9999999' state='frozen' topLeftCell='ZZZ9999999'/></sheetView></sheetViews><sheetData/><autoFilter ref='{all}'/><hyperlinks><hyperlink ref='{all}' location='S0!A1'/></hyperlinks>"),
    ];
    for (n, sheet) in sheets.into_iter().enumerate() {
        assert!(look_at(pack(&parts(&[sheet])), "xlsx"), "sheet {n}");
    }
}

#[test]
fn sparklines_of_absurd_places() {
    let line = |place: &str, cell: &str| format!("<x14:sparkline><xm:f>{place}</xm:f><xm:sqref>{cell}</xm:sqref></x14:sparkline>");
    let all = "S0!A1:XFD1048576";
    let odd = [("A1:XFC1048575", "A1"), (all, "A1:XFD1048576"), ("A:A", "XFD1048576"), ("Gone!A1", "B1"), ("#REF!", "B2"), ("Loop", "B3"), ("S1!1:1048576", "B4"), ("A1", "ZZZZ9"), ("", "B5"), ("B6", "B6")];
    let lines: String = odd.iter().map(|(place, cell)| line(place, cell)).collect();
    let many: String = (0..3000).map(|i| line(all, &format!("C{}", i + 1))).collect();
    let group = |looks: &str| format!("<x14:sparklineGroup {looks}><x14:sparklines>{lines}{many}</x14:sparklines></x14:sparklineGroup>");
    let groups = [
        "lineWeight='NaN'",
        "type='column' minAxisType='custom' manualMin='NaN' maxAxisType='custom' manualMax='1e999'",
        "type='stacked' minAxisType='custom' manualMin='5' maxAxisType='custom' manualMax='-5' rightToLeft='1'",
        "type='odd' lineWeight='-1' high='1' low='1'",
    ];
    let groups: String = groups.into_iter().map(group).collect();
    let cells = "<row r='1'><c r='A1'><v>NaN</v></c><c r='B1'><v>1e308</v></c><c r='C1'><v>-1e308</v></c></row><row r='1048576'><c r='XFD1048576'><v>1</v></c></row>";
    let end = format!("<extLst><ext><x14:sparklineGroups xmlns:x14='a' xmlns:xm='b'>{groups}</x14:sparklineGroups></ext></extLst>");
    let mut parts = parts(&[format!("<sheetData>{cells}</sheetData><mergeCells><mergeCell ref='A1:XFD1048576'/></mergeCells>{end}"), "<sheetData/>".into()]);
    for (_, text) in &mut parts {
        *text = text.replace("<definedNames>", "<definedNames><definedName name='Loop'>Loop</definedName>");
    }
    assert!(look_at(pack(&parts), "xlsx"));
    let sheet = parts[0].1.clone();
    let start = sheet.find("<extLst>").unwrap();
    let mut random = Random(0x5A5A);
    for _ in 0..200 {
        let end = start + random.below(2000);
        parts[0].1 = String::from_utf8_lossy(&random.damaged(sheet[..end].as_bytes())).into_owned();
        look_at(pack(&parts), "xlsx");
    }
}
