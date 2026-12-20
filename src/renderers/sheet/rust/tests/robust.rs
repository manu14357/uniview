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
