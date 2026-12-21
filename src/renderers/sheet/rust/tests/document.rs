//! What the page is told about a workbook.

mod common;
use common::{area, pack, parts, with_drawings, workbook, Open};
use uniview_cfb::Writer;

fn one(sheet: &str) -> Open {
    let mut open = Open::new(workbook(&[sheet]), "xlsx").unwrap();
    open.read(0);
    open
}

#[test]
fn the_list_of_sheets_and_the_first_one() {
    let open = Open::new(workbook(&["<sheetData/>", "<sheetData/>", "<sheetData/>"]), "xlsx").unwrap();
    assert_eq!(open.document.list(), r#"[{"name":"S0","hidden":false},{"name":"S1","hidden":false},{"name":"S2","hidden":true}]"#);
    assert_eq!((open.document.first(0), open.document.first(1), open.document.first(99)), (0, 1, 0));
}

#[test]
fn texts_of_a_block_are_those_that_are_shown() {
    let mut open = one("<sheetData><row r='1'><c r='A1' t='s'><v>0</v></c><c r='B1' s='1'><v>1234.5</v></c><c r='C1' s='2'><v>36526</v></c><c r='D1' t='b'><v>1</v></c><c r='E1' t='e'><v>#N/A</v></c></row></sheetData>");
    let block = open.tile(0, area(0, 0, 63, 31));
    let texts: Vec<&str> = (0..5).map(|col| block.text(0, col)).collect();
    assert_eq!(texts, ["Plain", "1,234.50", "1/1/2000", "TRUE", "#N/A"]);
    assert_eq!([block.flags(0, 0), block.flags(0, 1), block.flags(0, 3)], [0, 1, 2]);
    assert!(block.json.contains("\"fill\":\"#ffff00\""), "{}", block.json);
}

#[test]
fn a_number_that_does_not_fit_becomes_hashes_but_text_does_not() {
    let mut open = one("<cols><col min='1' max='2' width='3' customWidth='1'/></cols><sheetData><row r='1'><c r='A1' s='1'><v>1234567.5</v></c><c r='B1' t='inlineStr'><is><t>a long text</t></is></c></row></sheetData>");
    let block = open.tile(0, area(0, 0, 63, 31));
    assert_eq!(block.flags(0, 0) & 8, 8);
    assert_eq!(block.text(0, 1), "a long text");
    assert_eq!(block.flags(0, 1) & 8, 0);
}

#[test]
fn rich_text_tells_where_each_look_begins() {
    let mut open = one("<sheetData><row r='1'><c r='A1' t='s'><v>1</v></c></row></sheetData>");
    let block = open.tile(0, area(0, 0, 63, 31));
    assert_eq!(block.text(0, 0), "Two looks");
    assert!(block.json.contains("\"runs\"") && block.json.contains("#ff0000"), "{}", block.json);
}

#[test]
fn wrapped_text_makes_its_row_higher() {
    let text = "several words that do not fit on a line of this column";
    let mut open = one(&format!("<sheetData><row r='1'><c r='A1' s='3' t='inlineStr'><is><t>{text}</t></is></c></row><row r='2'><c r='A2'><v>1</v></c></row></sheetData>"));
    let block = open.tile(0, area(0, 0, 63, 31));
    assert!(block.text(0, 0).contains('\n'));
    assert_eq!(block.text(0, 0).split_whitespace().collect::<Vec<_>>().join(" "), text);
    let heights = open.document.heights(0);
    assert!(heights[1] > heights[3] * 3, "{heights:?}");
}

#[test]
fn text_that_reaches_into_a_block_comes_with_it() {
    let long = "x".repeat(400);
    let mut open = one(&format!("<sheetData><row r='1'><c r='AF1' t='inlineStr'><is><t>{long}</t></is></c></row></sheetData>"));
    let block = open.tile(0, area(0, 32, 63, 63));
    assert_eq!(block.text(0, 31), long);
    assert_eq!(block.flags(0, 31) & 16, 16);
}

#[test]
fn heights_are_given_in_runs() {
    let open = one("<sheetData><row r='2' ht='30' customHeight='1'><c r='A2'><v>1</v></c></row><row r='3' ht='30' customHeight='1'/><row r='5' hidden='1'/></sheetData>");
    let heights = open.document.heights(0);
    let usual = heights[1];
    assert_eq!(heights, [0, usual, 1, 40, 3, usual, 4, 0, 5, usual]);
}

#[test]
fn the_bar_shows_the_whole_value() {
    let mut open = one("<sheetData><row r='1'><c r='A1' s='1'><v>1234.56789</v></c><c r='B1' s='4'><v>0.125</v></c><c r='C1' s='2'><v>36526</v></c><c r='D1' t='s'><v>1</v></c></row></sheetData>");
    let values: Vec<String> = (0..5).map(|col| open.document.cell(0, 0, col)).collect();
    assert_eq!(values, ["1234.56789", "12.5%", "1/1/2000", "Two looks", ""]);
    assert_eq!(open.document.cell(9, 0, 0), "");
}

#[test]
fn copies_as_tab_separated_text() {
    let mut open = one("<sheetData><row r='1'><c r='A1' s='1'><v>1234.5</v></c><c r='C1' t='inlineStr'><is><t>a \"b\"\nc</t></is></c></row><row r='3'><c r='B3'><v>7</v></c></row></sheetData>");
    assert_eq!(open.document.copy(0, area(0, 0, 2, 2)), "1,234.50\t\t\"a \"\"b\"\"\nc\"\r\n\t\t\r\n\t7\t");
    // Selecting whole columns copies what is used, not a million lines.
    assert_eq!(open.document.copy(0, area(0, 0, 1_048_575, 16_383)).lines().count(), 4);
}

#[test]
fn rows_hidden_by_a_filter_are_not_copied() {
    let rows = "<sheetData><row r='1'><c r='A1'><v>1</v></c></row><row r='2' hidden='1'><c r='A2'><v>2</v></c></row><row r='3'><c r='A3'><v>3</v></c></row></sheetData>";
    assert_eq!(one(rows).document.copy(0, area(0, 0, 2, 0)), "1\r\n2\r\n3");
    let filter = "<autoFilter ref='A1:A3'><filterColumn colId='0'><filters><filter val='3'/></filters></filterColumn></autoFilter>";
    assert_eq!(one(&format!("{rows}{filter}")).document.copy(0, area(0, 0, 2, 0)), "1\r\n3");
}

#[test]
fn places_that_links_lead_to() {
    let open = Open::new(workbook(&["<sheetData/>", "<sheetData/>"]), "xlsx").unwrap();
    assert_eq!(open.document.place("#S1!B3", 0), Some([1, 2, 1, 2, 1]));
    assert_eq!(open.document.place("C4:D5", 1), Some([1, 3, 2, 4, 3]));
    assert_eq!(open.document.place("Total", 0), Some([1, 1, 1, 2, 2]));
    assert_eq!(open.document.place("Nowhere!A1", 0), None);
}

#[test]
fn text_files_are_sheets_as_well() {
    let mut open = Open::new("name;amount\nÄpfel;1,5\n日本;2\n".into(), "csv").unwrap();
    open.read(0);
    let block = open.tile(0, area(0, 0, 63, 31));
    assert_eq!([block.text(0, 1), block.text(1, 0), block.text(1, 1), block.text(2, 0)], ["amount", "Äpfel", "1,5", "日本"]);
    assert_eq!(block.flags(2, 1) & 1, 1);
    assert_eq!(open.document.cell(0, 1, 0), "Äpfel");
    assert_eq!(open.document.copy(0, area(1, 0, 2, 1)), "Äpfel\t1,5\r\n日本\t2");
    let mut open = Open::new("a,\"two\r\nlines\"\n".into(), "csv").unwrap();
    open.read(0);
    assert_eq!(open.tile(0, area(0, 0, 63, 31)).text(0, 1), "two lines");
}

#[test]
fn protected_workbooks_say_so() {
    let info = [4, 0, 4, 0, 0x40, 0, 0, 0];
    let broken = Writer::new().stream("EncryptionInfo", &info).stream("EncryptedPackage", &[0; 64]).finish();
    assert!(Open::new(broken, "xlsx").err().unwrap().starts_with('['));
    let managed = Writer::new().stream("EncryptedPackage", &[0; 64]).finish();
    assert!(Open::new(managed, "xlsx").err().unwrap().starts_with("[unsupported]"));
    let word = Writer::new().stream("WordDocument", &[0; 64]).finish();
    assert!(Open::new(word, "xls").err().unwrap().starts_with("[unsupported]"));
}

#[test]
fn a_million_cells_are_there_before_all_is_read() {
    let mut rows = String::from("<dimension ref='A1:J100000'/><sheetData>");
    for r in 1..=100_000 {
        rows += &format!("<row r='{r}'>");
        for c in "ABCDEFGHIJ".chars() {
            rows += &format!("<c r='{c}{r}'><v>{r}</v></c>");
        }
        rows += "</row>";
    }
    rows += "</sheetData>";
    let mut open = Open::new(workbook(&[&rows]), "xlsx").unwrap();
    let head = open.document.head(0, &mut open.fonts);
    assert!(head.contains("\"complete\":false") && head.contains("\"drawnRows\":100000"), "{head}");
    assert_eq!(open.tile(0, area(0, 0, 63, 31)).text(9, 9), "10");
    let head = open.read(0);
    assert!(head.contains("\"complete\":true") && head.contains("\"rows\":100000"), "{head}");
    assert_eq!(open.tile(0, area(99_968, 0, 100_031, 31)).text(99_999, 9), "100000");
}

#[test]
fn a_text_file_can_have_more_rows_than_a_spreadsheet() {
    let rows: String = (1..=1_500_000).map(|n| format!("{n},x\n")).collect();
    let mut open = Open::new(rows.into_bytes(), "csv").unwrap();
    let head = open.read(0);
    assert!(head.contains("\"rows\":1500000") && head.contains("\"maxRows\":100000000"), "{head}");
    assert_eq!(open.tile(0, area(1_499_968, 0, 1_500_031, 31)).text(1_499_999, 0), "1500000");
    assert_eq!(open.document.copy(0, area(1_499_998, 0, 99_999_999, 16_383)).lines().count(), 2);
}

#[test]
fn shapes_pictures_and_charts_over_the_cells() {
    let cells = "<sheetData><row r='1'><c r='B1' t='s'><v>0</v></c></row><row r='2'><c r='A2' t='inlineStr'><is><t>North</t></is></c><c r='B2'><v>3</v></c></row>\
        <row r='3'><c r='A3' t='inlineStr'><is><t>South</t></is></c><c r='B3'><v>8</v></c></row></sheetData>";
    let mut open = Open::new(pack(&with_drawings(cells)), "xlsx").unwrap();
    assert!(open.read(0).contains(r#""alt":"A green box""#));
    let lists = open.drawn(0);
    let says = |n: usize, text: &str| assert!(lists[n].iter().any(|line| line.contains(text)), "{text} in {:?}", lists[n]);
    assert_eq!(lists.len(), 3);
    says(0, "00aa00");
    says(0, "text \"In a shape\"");
    says(1, "image");
    // The chart has no values; they are those of the cells, with an axis up to 10.
    ["\"Plain\"", "\"North\"", "\"South\"", "\"10\""].iter().for_each(|text| says(2, text));
    assert!(open.document.picture(0).is_some());
    assert!(open.document.picture(99).is_none());
}

#[test]
fn formats_that_hide_hide_true_and_false_too() {
    let list = parts(&["<sheetData><row r='1'><c r='A1' s='1' t='b'><v>1</v></c><c r='B1' t='b'><v>0</v></c><c r='C1' s='1' t='e'><v>#N/A</v></c></row></sheetData>".into()]);
    let hide = |(name, text): (String, String)| (name, text.replace("#,##0.00;[Red]-#,##0.00", ";;;"));
    let list: Vec<_> = list.into_iter().map(hide).collect();
    let mut open = Open::new(pack(&list), "xlsx").unwrap();
    open.read(0);
    let block = open.tile(0, area(0, 0, 63, 31));
    assert_eq!([0, 1, 2].map(|col| block.text(0, col)), ["", "FALSE", "#N/A"]);
}

#[test]
fn a_bar_hides_its_number_when_either_rule_says_so() {
    let mut open = one("<sheetData><row r='1'><c r='A1'><v>5</v></c></row></sheetData>\
        <conditionalFormatting sqref='A1'><cfRule type='dataBar' priority='1'><dataBar showValue='0'><cfvo type='num' val='0'/><cfvo type='num' val='10'/><color rgb='FF638EC6'/></dataBar>\
        <extLst><ext xmlns:x14='http://schemas.microsoft.com/office/spreadsheetml/2009/9/main'><x14:id>{A}</x14:id></ext></extLst></cfRule></conditionalFormatting>\
        <extLst><ext xmlns:x14='http://schemas.microsoft.com/office/spreadsheetml/2009/9/main'><x14:conditionalFormattings><x14:conditionalFormatting xmlns:xm='http://schemas.microsoft.com/office/excel/2006/main'>\
        <x14:cfRule type='dataBar' id='{A}'><x14:dataBar minLength='0' maxLength='100' gradient='0'><x14:cfvo type='num'><xm:f>0</xm:f></x14:cfvo><x14:cfvo type='num'><xm:f>10</xm:f></x14:cfvo></x14:dataBar></x14:cfRule>\
        <xm:sqref>A1</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst>");
    let block = open.tile(0, area(0, 0, 63, 31));
    assert_eq!(block.text(0, 0), "");
    assert!(block.json.contains("\"gradient\":false") && block.json.contains("\"to\":0.5"), "{}", block.json);
}

#[test]
fn conditional_formats_look_at_names_and_other_sheets() {
    let rule = |formula: &str| format!("<cfRule type='expression' priority='1' dxfId='0'><formula>{formula}</formula></cfRule>");
    let sheet = |formula: &str| {
        let rule = rule(formula);
        format!("<sheetData><row r='1'><c r='A1'><v>4</v></c></row><row r='2'><c r='A2'><v>9</v></c></row></sheetData><conditionalFormatting sqref='A1:A2'>{rule}</conditionalFormatting>")
    };
    let other = "<sheetData><row r='2'><c r='B2'><v>9</v></c></row><row r='3'><c r='C3'><v>5</v></c></row></sheetData>";
    for formula in ["COUNTIF(Total,A1)&gt;0", "A1&gt;S1!$C$3", "COUNTIF('S1'!$A$1:$C$9,A1)=1", "A1=SUM(Total)-5"] {
        let mut list = parts(&[sheet(formula), other.into()]);
        let styles = list.iter_mut().find(|(name, _)| name == "xl/styles.xml").unwrap();
        styles.1 = styles.1.replace("</styleSheet>", "<dxfs count='1'><dxf><fill><patternFill><bgColor rgb='FF00FF00'/></patternFill></fill></dxf></dxfs></styleSheet>");
        let mut open = Open::new(pack(&list), "xlsx").unwrap();
        open.read(0);
        let block = open.tile(0, area(0, 0, 63, 31));
        assert_ne!(block.cells[0].3, block.cells[1].3, "{formula}: {}", block.json);
        assert!(block.json.contains("#00ff00"), "{formula}");
    }
}

/// Cells with groups of sparklines in the extension of the sheet.
fn with_sparklines(cells: &str, groups: &str) -> String {
    format!("{cells}<extLst><ext uri='{{05C60535-1F16-4fd2-B633-F4F36F0B64E0}}'><x14:sparklineGroups xmlns:x14='a' xmlns:xm='b'>{groups}</x14:sparklineGroups></ext></extLst>")
}

/// The parts of two sheets with one more name.
fn with_name(sheets: [String; 2], name: &str, place: &str) -> Vec<(String, String)> {
    let mut parts = parts(&sheets);
    let workbook = parts.iter_mut().find(|(name, _)| name == "xl/workbook.xml").unwrap();
    workbook.1 = workbook.1.replace("<definedNames>", &format!("<definedNames><definedName name='{name}'>{place}</definedName>"));
    parts
}

#[test]
fn sparklines_show_the_values_of_their_cells() {
    let cells = "<sheetData><row r='1'><c r='A1'><v>1</v></c><c r='B1'><v>-1</v></c><c r='C1' t='e'><v>#N/A</v></c><c r='D1'><v>3</v></c></row>\
        <row r='2' hidden='1'><c r='A2'><v>99</v></c></row><row r='3'><c r='A3'><v>5</v></c></row></sheetData>\
        <mergeCells count='1'><mergeCell ref='F1:G90'/></mergeCells>";
    let group = |looks: &str, lines: &[(&str, &str)]| {
        let line = |(place, cell): &(&str, &str)| format!("<x14:sparkline><xm:f>{place}</xm:f><xm:sqref>{cell}</xm:sqref></x14:sparkline>");
        let lines: String = lines.iter().map(line).collect();
        format!("<x14:sparklineGroup {looks}><x14:colorSeries rgb='FF112233'/><x14:colorAxis rgb='FF000000'/><x14:colorLow rgb='FFFF0000'/><x14:sparklines>{lines}</x14:sparklines></x14:sparklineGroup>")
    };
    let groups = [
        group("type='column' displayEmptyCellsAs='gap' displayXAxis='1' low='1'", &[("A1:D1", "E1"), ("Gone!A1:B1", "E2"), ("", "E3")]),
        group("displayEmptyCellsAs='span' lineWeight='1.5'", &[("S0!A1:A3", "F1"), ("Other", "J200")]),
        group("displayHidden='1'", &[("'S0'!A1:A3", "H1")]),
    ];
    let other = "<sheetData><row r='7'><c r='A7'><v>4</v></c><c r='B7'><v>6</v></c></row></sheetData>";
    let parts = with_name([with_sparklines(cells, &groups.concat()), other.into()], "Other", "S1!$A$7:$B$7");
    let mut open = Open::new(pack(&parts), "xlsx").unwrap();
    let head = open.read(0);
    assert!(head.contains("\"drawnRows\":200,\"drawnCols\":10"), "{head}");
    let json = open.tile(0, area(0, 0, 63, 31)).json;
    let column = r##""spark":{"line":false,"color":"#112233","zero":0.25,"points":[0.5,0,null,1],"axis":"#000000","marks":[[1,"#ff0000"]]}"##;
    assert!(json.contains(column), "{json}");
    // The hidden row does not count, unless the file says so.
    assert!(json.contains(r##""spark":{"line":true,"color":"#112233","zero":0,"weight":1.5,"points":[0,1]}"##), "{json}");
    assert!(json.contains(r#""weight":0.75,"points":[0,1,0.0408]"#), "{json}");
    assert_eq!(json.matches("\"spark\"").count(), 3);
    // The merged area reaches into the block below with what it shows.
    assert_eq!(open.tile(0, area(64, 0, 127, 31)).json.matches("\"spark\"").count(), 1);
    assert!(open.tile(0, area(192, 0, 255, 31)).json.contains(r#""points":[0,1]"#));
    assert!(!open.tile(1, area(0, 0, 63, 31)).json.contains("spark"));
}

#[test]
fn conditional_formats_look_at_parts_of_tables() {
    let cells = "<sheetData><row r='1'><c r='A1'><v>25</v></c></row></sheetData>\
        <conditionalFormatting sqref='A1'><cfRule type='dataBar' priority='1'><dataBar minLength='0' maxLength='100'><cfvo type='num' val='0'/><cfvo type='formula' val='Income'/><color rgb='FF638EC6'/></dataBar></cfRule></conditionalFormatting>";
    let other = "<sheetData><row r='3'><c r='B3'><v>60</v></c></row><row r='4'><c r='B4'><v>40</v></c></row><row r='5'><c r='B5'><v>1000</v></c></row></sheetData>";
    let mut parts = with_name([cells.into(), other.into()], "Income", "SUM(tblIncome[The&#10;amount])");
    parts.extend([
        ("xl/worksheets/_rels/sheet1.xml.rels".into(), "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'><Relationship Id='t' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/table' Target='../tables/table1.xml'/></Relationships>".into()),
        ("xl/tables/table1.xml".into(), "<table name='x' displayName='tblIncome' ref='A2:B5' totalsRowCount='1'><tableColumns><tableColumn name='Item'/><tableColumn name='The_x000a_amount'/></tableColumns></table>".into()),
    ]);
    let mut open = Open::new(pack(&parts), "xlsx").unwrap();
    open.read(0);
    let json = open.tile(0, area(0, 0, 63, 31)).json;
    assert!(json.contains("\"from\":0,\"to\":0.25"), "{json}");
}
