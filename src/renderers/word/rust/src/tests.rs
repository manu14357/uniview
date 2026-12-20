//! Whole documents: small ones that are written here, and damaged ones.

use crate::file::WordFile;
use crate::layout::item::{Item, TextLine};
use uniview_drawing::Rect;
use uniview_opc::testing::zip;
use uniview_text::{FixedWidths, Fonts};

const W: &str = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main' \
    xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' \
    xmlns:wp='http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing' \
    xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' \
    xmlns:wps='http://schemas.microsoft.com/office/word/2010/wordprocessingShape'";

/// 200 by 200 points with margins of 20: the text area is 160 by 160.
const PAGE: &str = "<w:pgSz w:w='4000' w:h='4000'/>\
    <w:pgMar w:top='400' w:right='400' w:bottom='400' w:left='400' w:header='100' w:footer='100' w:gutter='0'/>";

/// Lines of exactly 20 points: 8 of them fill a page.
const LINES: &str = "<w:pPr><w:spacing w:line='400' w:lineRule='exact'/><w:widowControl w:val='0'/></w:pPr>";

fn package(body: &str, parts: &[(&str, String)]) -> Vec<u8> {
    let document = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
    let mut files: Vec<(&str, &str)> = vec![("word/document.xml", &document)];
    files.extend(parts.iter().map(|(name, text)| (*name, text.as_str())));
    zip(&files)
}

fn open(body: &str, parts: &[(&str, String)]) -> WordFile {
    let mut file = WordFile::open(package(body, parts), None).unwrap();
    let mut fonts = fonts();
    while file.next_page(&mut fonts) {}
    file
}

pub fn fonts() -> Fonts {
    Fonts::new(Box::new(FixedWidths))
}

fn section(inner: &str) -> String {
    format!("<w:sectPr>{inner}{PAGE}</w:sectPr>")
}

fn p(text: &str) -> String {
    format!("<w:p>{LINES}<w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn numbered(count: usize) -> String {
    (1..=count).map(|i| p(&format!("L{i}"))).collect()
}

fn each<'a>(items: &'a [Item], found: &mut Vec<&'a TextLine>) {
    for item in items {
        match item {
            Item::Text(line) => found.push(line),
            Item::Group { items, .. } => each(items, found),
            _ => {}
        }
    }
}

fn text(line: &TextLine) -> String {
    let para = &line.para.text;
    let (from, to) = (para.position(line.line.start), para.position(line.line.end));
    para.text()[from..to].trim().to_string()
}

/// The lines of the text of every page, without headers and footers.
pub fn pages(file: &WordFile) -> Vec<Vec<String>> {
    let lines = |page: &crate::layout::Page| {
        let mut found = Vec::new();
        each(&page.body.main, &mut found);
        found.into_iter().map(text).collect()
    };
    file.layouter.pages.iter().map(lines).collect()
}

pub fn furniture(file: &WordFile, page: usize) -> Vec<String> {
    let mut found = Vec::new();
    each(&file.layouter.pages[page].furniture.main, &mut found);
    found.into_iter().map(text).collect()
}

pub fn lines(file: &WordFile, page: usize) -> Vec<&TextLine> {
    let mut found = Vec::new();
    each(&file.layouter.pages[page].body.main, &mut found);
    found
}

fn relationships(list: &[(&str, &str)]) -> (&'static str, String) {
    let entries: String = list
        .iter()
        .enumerate()
        .map(|(i, (kind, target))| {
            format!(
                "<Relationship Id='rId{}' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}' Target='{target}'/>",
                i + 1
            )
        })
        .collect();
    let space = "http://schemas.openxmlformats.org/package/2006/relationships";
    ("word/_rels/document.xml.rels", format!("<Relationships xmlns='{space}'>{entries}</Relationships>"))
}

#[test]
fn an_empty_document_has_one_page() {
    for body in ["", "<w:p/>", &section("")] {
        assert_eq!(open(body, &[]).page_count(), 1, "{body}");
    }
}

#[test]
fn a_full_page_is_followed_by_the_next() {
    let file = open(&format!("{}{}", numbered(17), section("")), &[]);
    let pages = pages(&file);
    assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), [8, 8, 1]);
    assert_eq!(pages[1][0], "L9");
    assert_eq!(lines(&file, 1)[0].y, 20.0);
}

#[test]
fn no_line_of_a_paragraph_stays_alone() {
    // Five characters of 5 points are a word; six of them with their spaces fill a line.
    let words = |count: usize| "aaaa ".repeat(count);
    let long = |text: &str| format!("<w:p><w:pPr><w:spacing w:line='400' w:lineRule='exact'/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>");
    // Seven lines, then a paragraph of three: one line would fit.
    let file = open(&format!("{}{}{}", numbered(7), long(&words(18)), section("")), &[]);
    assert_eq!(pages(&file).iter().map(Vec::len).collect::<Vec<_>>(), [7, 3]);
    // Six lines, then three: the last one would be alone on the next page.
    let file = open(&format!("{}{}{}", numbered(6), long(&words(18)), section("")), &[]);
    assert_eq!(pages(&file).iter().map(Vec::len).collect::<Vec<_>>(), [6, 3]);
}

#[test]
fn a_heading_stays_with_what_follows() {
    let heading = LINES.replace("</w:pPr>", "<w:keepNext/></w:pPr>");
    let heading = format!("<w:p>{heading}<w:r><w:t>Heading</w:t></w:r></w:p>");
    let file = open(&format!("{}{heading}{}{}", numbered(7), p("Text"), section("")), &[]);
    assert_eq!(pages(&file)[1], ["Heading", "Text"]);
}

#[test]
fn breaks_end_pages_and_columns() {
    let page_break = "<w:p><w:r><w:br w:type='page'/></w:r></w:p>";
    let file = open(&format!("{}{page_break}{}{}", p("A"), p("B"), section("")), &[]);
    assert_eq!(pages(&file).last().unwrap(), &["B"]);
    assert_eq!(file.page_count(), 2);

    let column_break = format!("<w:p>{LINES}<w:r><w:t>A</w:t><w:br w:type='column'/><w:t>B</w:t></w:r></w:p>");
    let file = open(&format!("{column_break}{}", section("<w:cols w:num='2' w:space='200'/>")), &[]);
    let lines = lines(&file, 0);
    assert_eq!(file.page_count(), 1);
    assert_eq!((lines[0].x, lines[1].x), (20.0, 105.0));
    assert_eq!(lines[0].y, lines[1].y);
}

#[test]
fn headers_know_the_number_of_pages() {
    let header = format!(
        "<w:hdr {W}><w:p><w:r><w:t xml:space='preserve'>Page </w:t></w:r><w:fldSimple w:instr=' PAGE '><w:r><w:t>9</w:t></w:r></w:fldSimple>\
         <w:r><w:t xml:space='preserve'> of </w:t></w:r><w:fldSimple w:instr=' NUMPAGES '><w:r><w:t>9</w:t></w:r></w:fldSimple></w:p></w:hdr>"
    );
    let first = format!("<w:hdr {W}><w:p><w:r><w:t>Title page</w:t></w:r></w:p></w:hdr>");
    let references = "<w:headerReference w:type='default' r:id='rId1'/><w:headerReference w:type='first' r:id='rId2'/><w:titlePg/>";
    let parts = [
        relationships(&[("header", "header1.xml"), ("header", "header2.xml")]),
        ("word/header1.xml", header),
        ("word/header2.xml", first),
    ];
    let file = open(&format!("{}{}", numbered(20), section(references)), &parts);
    assert_eq!(furniture(&file, 0), ["Title page"]);
    assert_eq!(furniture(&file, 1), ["Page 2 of 3"]);
    assert_eq!(furniture(&file, 2), ["Page 3 of 3"]);
}

#[test]
fn a_footnote_is_on_the_page_of_its_number() {
    let notes = format!(
        "<w:footnotes {W}><w:footnote w:id='1'><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space='preserve'> Note</w:t></w:r></w:p></w:footnote></w:footnotes>"
    );
    let with_note = format!("<w:p>{LINES}<w:r><w:t>Text</w:t></w:r><w:r><w:footnoteReference w:id='1'/></w:r></w:p>");
    let body = format!("{}{with_note}{}{}", numbered(3), numbered(6), section(""));
    let file = open(&body, &[relationships(&[("footnotes", "footnotes.xml")]), ("word/footnotes.xml", notes)]);
    let pages = pages(&file);
    assert!(pages[0].iter().any(|line| line == "1 Note"), "{pages:?}");
    assert!(pages[1].iter().all(|line| !line.contains("Note")));
    // The note takes room from the text.
    assert!(pages[0].len() < 9 && pages[1].len() > 1, "{pages:?}");
}

#[test]
fn the_larger_space_between_paragraphs_counts() {
    let spaced = "<w:p><w:pPr><w:spacing w:before='120' w:after='200' w:line='400' w:lineRule='exact'/></w:pPr><w:r><w:t>A</w:t></w:r></w:p>";
    let distance = |settings: &str| {
        let settings = format!("<w:settings {W}><w:compat>{settings}</w:compat></w:settings>");
        let parts = [relationships(&[("settings", "settings.xml")]), ("word/settings.xml", settings)];
        let file = open(&format!("{spaced}{spaced}{}", section("")), &parts);
        let lines = lines(&file, 0);
        lines[1].y - lines[0].y
    };
    assert_eq!(distance(""), 30.0);
    assert_eq!(distance("<w:doNotUseHTMLParagraphAutoSpacing/>"), 36.0);
}

fn table(properties: &str, rows: &str) -> String {
    let edge = |name: &str| format!("<w:{name} w:val='single' w:sz='8'/>");
    let borders: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|name| edge(name)).collect();
    format!("<w:tbl><w:tblPr>{properties}<w:tblBorders>{borders}</w:tblBorders><w:tblLayout w:type='fixed'/></w:tblPr>{rows}</w:tbl>")
}

fn cell(width: u32, properties: &str, text: &str) -> String {
    format!("<w:tc><w:tcPr><w:tcW w:w='{width}' w:type='dxa'/>{properties}</w:tcPr>{}</w:tc>", p(text))
}

#[test]
fn a_table_repeats_its_header_on_every_page() {
    let header = format!("<w:tr><w:trPr><w:tblHeader/></w:trPr>{}</w:tr>", cell(2000, "", "Head"));
    let rows: String = (1..=12).map(|i| format!("<w:tr>{}</w:tr>", cell(2000, "", &format!("R{i}")))).collect();
    let file = open(&format!("{}{}", table("", &format!("{header}{rows}")), section("")), &[]);
    let pages = pages(&file);
    assert_eq!(file.page_count(), 2);
    assert!(pages.iter().all(|page| page[0] == "Head"), "{pages:?}");
    let rows = pages.iter().flatten().filter(|line| line.starts_with('R')).count();
    assert_eq!(rows, 12);
}

#[test]
fn the_background_of_a_cell_does_not_cover_a_line() {
    let shade = "<w:shd w:val='clear' w:color='auto' w:fill='DBEAFE'/>";
    let merged = format!("<w:vMerge w:val='restart'/>{shade}");
    let rows = format!(
        "<w:tr>{}{}</w:tr><w:tr>{}{}</w:tr>",
        cell(1000, shade, "A"),
        cell(1000, &merged, "B"),
        cell(1000, shade, "C"),
        cell(1000, "<w:vMerge/>", "")
    );
    let file = open(&format!("{}{}", table("", &rows), section("")), &[]);
    let items = &file.layouter.pages[0].body.main;
    let fills: Vec<(usize, Rect)> =
        items.iter().enumerate().filter_map(|(i, item)| if let Item::Fill(rect, _) = item { Some((i, *rect)) } else { None }).collect();
    assert_eq!(fills.len(), 3);
    for (at, fill) in fills {
        assert!(fill.width > 40.0 && fill.height > 15.0, "{fill:?}");
        for item in &items[..at] {
            // Lines between rows are drawn again by the row below; upright ones only once.
            let Item::Border { from, to, .. } = item else { continue };
            let touches = from.x > fill.x - 1.0 && from.x < fill.right() + 1.0 && to.y > fill.y + 1.0 && from.y < fill.bottom() - 1.0;
            assert!(from.y == to.y || !touches, "{fill:?} covers the line from {from:?} to {to:?}");
        }
    }
}

#[test]
fn notes_may_count_again_in_every_section() {
    let note = |id: u32| format!("<w:footnote w:id='{id}'><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space='preserve'> note {id}</w:t></w:r></w:p></w:footnote>");
    let notes = format!("<w:footnotes {W}>{}</w:footnotes>", (2..5).map(note).collect::<String>());
    let parts = [relationships(&[("footnotes", "footnotes.xml")]), ("word/footnotes.xml", notes)];
    let mark = |id: u32| format!("<w:p><w:r><w:t>T</w:t></w:r><w:r><w:footnoteReference w:id='{id}'/></w:r></w:p>");
    let shown = |restart: &str| {
        let end = section(&format!("<w:footnotePr><w:numRestart w:val='{restart}'/></w:footnotePr>"));
        let body = format!("{}{}<w:p><w:pPr>{end}</w:pPr></w:p>{}{end}", mark(2), mark(3), mark(4));
        pages(&open(&body, &parts)).concat().into_iter().filter(|line| line.starts_with('T')).collect::<Vec<_>>()
    };
    assert_eq!(shown("continuous"), ["T1", "T2", "T3"]);
    assert_eq!(shown("eachSect"), ["T1", "T2", "T1"]);
}

#[test]
fn a_hidden_cell_mark_takes_no_room() {
    let empty = |mark: &str| format!("<w:tc><w:tcPr><w:tcW w:w='500' w:type='dxa'/>{mark}</w:tcPr><w:p><w:pPr><w:rPr><w:sz w:val='80'/></w:rPr></w:pPr></w:p></w:tc>");
    let top = |mark: &str| {
        let row = format!("<w:tr>{}{}</w:tr>", cell(1000, "", "A"), empty(mark));
        let file = open(&format!("{}{}", table("", &row.repeat(2)), section("")), &[]);
        let lines: Vec<f32> = lines(&file, 0).iter().filter(|line| text(line) == "A").map(|line| line.y).collect();
        lines[1] - lines[0]
    };
    assert_eq!(top("<w:hideMark/>"), 21.0);
    assert!(top("") > 40.0);
}

#[test]
fn every_row_makes_room_for_the_line_above_it() {
    let row = format!("<w:tr>{}</w:tr>", cell(2000, "", "A"));
    let file = open(&format!("{}{}", table("", &row.repeat(3)), section("")), &[]);
    let lines = lines(&file, 0);
    assert_eq!((lines[0].y, lines[1].y - lines[0].y, lines[2].y - lines[1].y), (21.0, 21.0, 21.0));
}

#[test]
fn automatic_space_is_left_out_at_the_start_and_in_cells() {
    let spaced = "<w:p><w:pPr><w:spacing w:beforeAutospacing='1' w:afterAutospacing='1' w:line='400' w:lineRule='exact'/></w:pPr>\
        <w:r><w:t>A</w:t></w:r></w:p>";
    let row = format!("<w:tr><w:tc><w:tcPr><w:tcW w:w='2000' w:type='dxa'/></w:tcPr>{spaced}{spaced}</w:tc></w:tr>");
    let file = open(&format!("{spaced}{spaced}{}{}", table("", &row.repeat(2)), section("")), &[]);
    let lines = lines(&file, 0);
    let y: Vec<f32> = lines.iter().map(|line| line.y - lines[0].y).collect();
    assert_eq!(lines[0].y, 20.0);
    // 20 for a line and 14 between two; nothing next to the lines of the table, which are 1 thick.
    assert_eq!(y[..3], [0.0, 34.0, 34.0 + 20.0 + 14.0 + 1.0]);
    assert_eq!((y[3] - y[2], y[4] - y[3]), (34.0, 21.0));
}

#[test]
fn the_text_of_a_cell_does_not_touch_its_lines() {
    let none = "<w:tblCellMar><w:left w:w='0' w:type='dxa'/><w:right w:w='0' w:type='dxa'/></w:tblCellMar>";
    let row = format!("<w:tr>{}{}</w:tr>", cell(1000, "", "A"), cell(1000, "", "B"));
    let file = open(&format!("{}{}", table(none, &row), section("")), &[]);
    let widths: Vec<f32> = lines(&file, 0).iter().map(|line| line.width).collect();
    assert_eq!(widths, [49.0, 49.0], "half of a line of 1 point on each side");
}

#[test]
fn the_mark_of_a_section_break_needs_no_page_of_its_own() {
    let body = format!("{}<w:p><w:pPr>{}</w:pPr></w:p>{}{}", numbered(8), section(""), p("next"), section(""));
    let pages = pages(&open(&body, &[]));
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[1], ["next"]);
}

#[test]
fn cells_keep_twice_their_spacing() {
    let row = format!("<w:tr>{}{}</w:tr>", cell(1000, "", "A"), cell(1000, "", "B"));
    let place = |spacing: &str| {
        let file = open(&format!("{}{}", table(spacing, &format!("{row}{row}")), section("")), &[]);
        let lines = lines(&file, 0);
        lines[2].y - lines[0].y
    };
    // 2 points on each side of a cell, and a line above each row of its own.
    let apart = place("<w:tblCellSpacing w:w='40' w:type='dxa'/>") - place("");
    assert!((3.9..=5.1).contains(&apart), "{apart}");
}

#[test]
fn text_goes_around_a_picture() {
    let anchor = "<w:drawing><wp:anchor behindDoc='0' distL='0' distR='0' distT='0' distB='0'>\
        <wp:positionH relativeFrom='margin'><wp:posOffset>0</wp:posOffset></wp:positionH>\
        <wp:positionV relativeFrom='paragraph'><wp:posOffset>0</wp:posOffset></wp:positionV>\
        <wp:extent cx='1016000' cy='508000'/><wp:wrapSquare wrapText='bothSides'/>\
        <a:graphic><a:graphicData uri='x'><wps:wsp><wps:spPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing>";
    let body = format!("<w:p>{LINES}<w:r>{anchor}<w:t>{}</w:t></w:r></w:p>{}", "aaaa ".repeat(12), section(""));
    let file = open(&body, &[]);
    let lines = lines(&file, 0);
    let starts: Vec<f32> = lines
        .iter()
        .map(|line| {
            let mut placed = uniview_text::Placed::default();
            line.para.text.place(&line.line, line.width, &mut placed);
            line.x + placed.runs.iter().map(|run| run.x).fold(f32::MAX, f32::min)
        })
        .collect();
    // The picture is 80 points wide and two lines high.
    assert_eq!(starts[..3], [100.0, 100.0, 20.0]);
}

/// A document with most of what there is, for damaging it.
fn varied() -> Vec<u8> {
    let cells = format!("<w:tr>{}{}</w:tr>", cell(1000, "<w:vMerge w:val='restart'/>", "A"), cell(1000, "<w:gridSpan w:val='2'/>", "B"));
    let nested = format!("<w:tr><w:tc>{}<w:p/></w:tc></w:tr>", table("", &cells));
    let list = "<w:p><w:pPr><w:numPr><w:ilvl w:val='0'/><w:numId w:val='1'/></w:numPr></w:pPr><w:r><w:t>Item \u{5d0}\u{5d1} 中文 👩‍👩‍👧 e\u{301}</w:t></w:r></w:p>";
    let body = format!(
        "{}{list}{}<w:p><w:r><w:footnoteReference w:id='1'/><w:br w:type='page'/><w:tab/><w:t>End</w:t></w:r></w:p>{}{}",
        numbered(10),
        table("", &format!("{cells}{nested}")),
        numbered(4),
        section("<w:headerReference w:type='default' r:id='rId1'/><w:cols w:num='2'/>")
    );
    package(
        &body,
        &[
            relationships(&[("header", "header1.xml"), ("footnotes", "footnotes.xml"), ("numbering", "numbering.xml")]),
            ("word/header1.xml", format!("<w:hdr {W}>{}</w:hdr>", p("Header"))),
            ("word/footnotes.xml", format!("<w:footnotes {W}><w:footnote w:id='1'>{}</w:footnote></w:footnotes>", p("Note"))),
            (
                "word/numbering.xml",
                format!(
                    "<w:numbering {W}><w:abstractNum w:abstractNumId='0'><w:lvl w:ilvl='0'><w:start w:val='1'/><w:numFmt w:val='upperRoman'/>\
                     <w:lvlText w:val='%1.'/></w:lvl></w:abstractNum><w:num w:numId='1'><w:abstractNumId w:val='0'/></w:num></w:numbering>"
                ),
            ),
        ],
    )
}

/// Opens, lays out and draws whatever is left of a file.
pub fn survives(bytes: Vec<u8>) -> bool {
    let Ok(mut file) = WordFile::open(bytes, None) else { return false };
    let mut fonts = fonts();
    while file.page_count() < 200 && file.next_page(&mut fonts) {}
    for page in 0..file.page_count() {
        file.draw(page, &mut fonts);
    }
    true
}

#[test]
fn a_file_that_ends_early_does_not_stop_the_engine() {
    let whole = varied();
    assert!(survives(whole.clone()));
    for end in (0..whole.len()).step_by(whole.len() / 150 + 1) {
        survives(whole[..end].to_vec());
    }
}

#[test]
fn changed_bytes_do_not_stop_the_engine() {
    let whole = varied();
    let mut seed = 0x2545_F491u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize
    };
    let mut opened = 0;
    for _ in 0..400 {
        let mut bytes = whole.clone();
        for _ in 0..1 + random() % 8 {
            let at = random() % bytes.len();
            bytes[at] = random() as u8;
        }
        opened += usize::from(survives(bytes));
    }
    assert!(opened > 50, "only {opened} of 400 still open: the rest of the engine was not tried");
}

#[test]
fn refusals_say_what_to_do() {
    for (bytes, code) in [(Vec::new(), "[empty]"), (b"hello".to_vec(), "[unsupported]"), (b"PK\x03\x04rest".to_vec(), "[damaged]")] {
        let Err(message) = WordFile::open(bytes, None).map(|_| ()) else { panic!("opened") };
        assert!(message.starts_with(code), "{message}");
    }
}

/// Programs that use the Open XML SDK often write the mark.
#[test]
fn a_document_may_start_with_a_byte_order_mark() {
    let body = format!("<w:body>{}{}</w:body>", p("One"), p("Two"));
    let text = format!("\u{feff}<?xml version='1.0' encoding='utf-8'?><w:document {W}>\r\n{body}</w:document>");
    let mut file = WordFile::open(zip(&[("word/document.xml", &text)]), None).unwrap();
    while file.next_page(&mut fonts()) {}
    assert_eq!(pages(&file), [["One", "Two"]]);
}

/// A drawing in the text that names another part.
fn object(uri: &str, content: &str) -> String {
    format!(
        "<w:p><w:r><w:drawing><wp:inline><wp:extent cx='1905000' cy='1270000'/><wp:docPr id='1' name='x'/>\
         <a:graphic xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'>\
         <a:graphicData uri='http://schemas.openxmlformats.org/drawingml/2006/{uri}'>{content}</a:graphicData></a:graphic>\
         </wp:inline></w:drawing></w:r></w:p>"
    )
}

#[test]
fn charts_are_drawn() {
    let values = "<c:ser><c:cat><c:strRef><c:strCache><c:pt idx='0'><c:v>North</c:v></c:pt><c:pt idx='1'><c:v>South</c:v></c:pt></c:strCache></c:strRef></c:cat>\
        <c:val><c:numRef><c:numCache><c:pt idx='0'><c:v>4</c:v></c:pt><c:pt idx='1'><c:v>2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>";
    let chart = format!(
        "<c:chartSpace xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart'><c:chart><c:plotArea>\
         <c:barChart><c:barDir val='col'/>{values}<c:axId val='1'/><c:axId val='2'/></c:barChart>\
         <c:catAx><c:axId val='1'/><c:axPos val='b'/></c:catAx><c:valAx><c:axId val='2'/><c:axPos val='l'/></c:valAx></c:plotArea></c:chart></c:chartSpace>"
    );
    let body = object("chart", "<c:chart xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart' r:id='rId1'/>");
    let parts = [relationships(&[("chart", "charts/chart1.xml")]), ("word/charts/chart1.xml", chart)];
    let drawn = open(&body, &parts).draw(0, &mut fonts());
    assert!(drawn.text.contains("North") && drawn.text.contains("South"), "{:?}", drawn.text);
}

#[test]
fn diagrams_are_drawn() {
    let point = |id: u8, text: &str| format!("<d:pt modelId='{id}'><d:t><a:p><a:r><a:t>{text}</a:t></a:r></a:p></d:t></d:pt>");
    let data = format!(
        "<d:dataModel xmlns:d='http://schemas.openxmlformats.org/drawingml/2006/diagram' xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'>\
         <d:ptLst><d:pt modelId='0' type='doc'/>{}{}</d:ptLst>\
         <d:cxnLst><d:cxn modelId='8' srcId='0' destId='1' srcOrd='0'/><d:cxn modelId='9' srcId='0' destId='2' srcOrd='1'/></d:cxnLst></d:dataModel>",
        point(1, "Plan"),
        point(2, "Build"),
    );
    let body = object("diagram", "<d:relIds xmlns:d='http://schemas.openxmlformats.org/drawingml/2006/diagram' r:dm='rId1'/>");
    let parts = [relationships(&[("diagramData", "diagrams/data1.xml")]), ("word/diagrams/data1.xml", data)];
    let drawn = open(&body, &parts).draw(0, &mut fonts());
    assert!(drawn.text.contains("Plan") && drawn.text.contains("Build"), "{:?}", drawn.text);
}

#[test]
fn forms_show_what_was_chosen() {
    let list = "<w:fldChar w:fldCharType='begin'><w:ffData><w:ddList><w:result w:val='1'/><w:listEntry w:val='Red'/>\
        <w:listEntry w:val='Blue'/></w:ddList></w:ffData></w:fldChar>";
    let field = |name: &str, data: &str| {
        format!("<w:r>{data}</w:r><w:r><w:instrText xml:space='preserve'> {name} </w:instrText></w:r><w:r><w:fldChar w:fldCharType='end'/></w:r>")
    };
    let begin = "<w:fldChar w:fldCharType='begin'/>";
    let body = format!(
        "<w:p>{}</w:p><w:p>{}</w:p><w:p>{}</w:p>",
        field("FORMDROPDOWN", list),
        field("MACROBUTTON NoMacro Click me", begin),
        field("EQ \\o\\ac(○,7)", begin)
    );
    assert_eq!(pages(&open(&body, &[])), [["Blue", "Click me", "⑦"]]);
}

/// Counts, sizes and circles that no real file has: the engine must neither stop nor take all memory.
#[test]
fn numbers_out_of_all_bounds() {
    let grid = |count: usize| format!("<w:tblGrid>{}</w:tblGrid>", "<w:gridCol w:w='10'/>".repeat(count));
    let span = |count: &str| cell(1000, &format!("<w:gridSpan w:val='{count}'/>"), "A");
    let look = |inner: &str| format!("<w:p><w:r><w:rPr>{inner}</w:rPr><w:t>some text here</w:t></w:r></w:p>");
    let para = |inner: &str| format!("<w:p><w:pPr>{inner}</w:pPr><w:r><w:t>some text here</w:t></w:r></w:p>");
    let page = |inner: &str| format!("{}<w:sectPr>{inner}</w:sectPr>", numbered(3));
    let mut bodies = vec![
        ("wide cells", table("", &format!("<w:tr>{}{}</w:tr>", span("2000000000"), span("-5")).repeat(20))),
        ("columns before", table("", &format!("<w:tr><w:trPr><w:gridBefore w:val='2000000000'/><w:gridAfter w:val='9999999'/></w:trPr>{}</w:tr>", span("3")))),
        ("many columns", format!("<w:tbl>{}{}</w:tbl>", grid(20_000), format!("<w:tr>{}</w:tr>", span("1")).repeat(50))),
        ("many cells", table("", &format!("<w:tr>{}</w:tr>", span("1").repeat(5_000)))),
        ("a high row", table("", &format!("<w:tr><w:trPr><w:trHeight w:val='2000000000' w:hRule='exact'/></w:trPr>{}</w:tr>", span("1")))),
        ("only headers", table("", &format!("<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>{}</w:tr>", span("1")).repeat(60))),
        ("a cell without text", "<w:tbl><w:tr><w:tc/></w:tr><w:tr/></w:tbl><w:tbl/>".into()),
        ("large letters", look("<w:sz w:val='2000000000'/><w:spacing w:val='-2000000000'/><w:w w:val='999999'/><w:position w:val='-99999999'/>")),
        ("no size", look("<w:sz w:val='0'/><w:w w:val='0'/><w:fitText w:val='1'/>")),
        ("indents", para("<w:ind w:left='2000000000' w:right='2000000000' w:firstLine='-2000000000'/><w:jc w:val='both'/>")),
        ("negative indents", para("<w:ind w:left='-2000000000' w:hanging='2000000000'/><w:spacing w:before='2000000000' w:line='-2000000000' w:lineRule='exact'/>")),
        ("no height of lines", para("<w:spacing w:line='0' w:lineRule='exact'/>").repeat(500)),
        ("a drop cap", para("<w:framePr w:dropCap='drop' w:lines='2000000000' w:w='-5' w:hSpace='99999999'/>")),
        ("a frame", para("<w:framePr w:w='1' w:h='2000000000' w:hRule='exact' w:x='-99999999' w:y='99999999' w:wrap='around'/>").repeat(30)),
        ("columns", page("<w:pgSz w:w='4000' w:h='4000'/><w:cols w:num='2000000000' w:space='99999'/>")),
        ("no page", page("<w:pgSz w:w='0' w:h='0'/><w:pgMar w:top='-9' w:left='0' w:right='0' w:bottom='0'/>")),
        ("a huge page", page("<w:pgSz w:w='2000000000' w:h='2000000000'/>")),
        ("only margins", page("<w:pgSz w:w='4000' w:h='4000'/><w:pgMar w:top='3000' w:bottom='3000' w:left='3000' w:right='3000' w:header='9000' w:footer='9000'/>")),
        ("a grid", page("<w:pgSz w:w='4000' w:h='4000'/><w:docGrid w:type='linesAndChars' w:linePitch='1' w:charSpace='-99999999'/>")),
        ("page numbers", page("<w:pgNumType w:start='2000000000' w:fmt='lowerRoman'/><w:lnNumType w:countBy='1' w:start='2000000000'/>")),
        ("a long word", p(&"a".repeat(200_000))),
        ("a tab at the end of the world", para("<w:tabs><w:tab w:val='right' w:pos='2000000000'/><w:tab w:val='left' w:pos='-2000000000'/></w:tabs>")),
        ("deep boxes", format!("{}x{}", "<w:p><w:r><w:pict><v:shape><v:textbox><w:txbxContent>".repeat(500), "</w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>".repeat(500))),
        ("deep tables", format!("{}{}{}", "<w:tbl><w:tr><w:tc>".repeat(500), p("in"), "</w:tc></w:tr></w:tbl>".repeat(500))),
        ("deep controls", format!("{}{}{}", "<w:sdt><w:sdtContent>".repeat(20_000), p("in"), "</w:sdtContent></w:sdt>".repeat(20_000))),
        ("fields without end", format!("<w:p>{}</w:p>", "<w:r><w:fldChar w:fldCharType='begin'/></w:r>".repeat(20_000))),
        ("marks of notes", format!("<w:p>{}</w:p>", "<w:r><w:footnoteReference w:id='1'/></w:r>".repeat(300))),
    ];
    let offset = "<w:r><w:drawing><wp:anchor behindDoc='0'><wp:positionH relativeFrom='page'><wp:posOffset>0</wp:posOffset></wp:positionH>\
        <wp:positionV relativeFrom='paragraph'><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx='99999999999' cy='99999999999'/>\
        <wp:wrapSquare wrapText='bothSides'/><a:graphic><a:graphicData uri='x'><wps:wsp><wps:spPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>";
    bodies.push(("no room beside a picture", format!("<w:p>{offset}<w:r><w:t>text</w:t></w:r></w:p>").repeat(20)));
    // Notes that name themselves, and lists and styles that name each other.
    let note = format!("<w:footnotes {W}><w:footnote w:id='1'><w:p><w:r><w:footnoteReference w:id='1'/><w:t>{}</w:t></w:r></w:p></w:footnote></w:footnotes>", "note ".repeat(400));
    let style = |id: &str, base: &str| {
        format!("<w:style w:type='paragraph' w:styleId='{id}'><w:basedOn w:val='{base}'/><w:link w:val='{base}'/><w:pPr><w:numPr><w:numId w:val='1'/></w:numPr></w:pPr></w:style>")
    };
    let parts = [
        relationships(&[("footnotes", "footnotes.xml"), ("numbering", "numbering.xml"), ("styles", "styles.xml"), ("header", "header1.xml")]),
        ("word/footnotes.xml", note),
        ("word/styles.xml", format!("<w:styles {W}>{}{}</w:styles>", style("a", "b"), style("b", "a"))),
        ("word/header1.xml", format!("<w:hdr {W}>{}</w:hdr>", p("Header").repeat(200))),
        (
            "word/numbering.xml",
            format!(
                "<w:numbering {W}><w:abstractNum w:abstractNumId='0'><w:numStyleLink w:val='a'/></w:abstractNum><w:abstractNum w:abstractNumId='1'>\
                 <w:styleLink w:val='a'/><w:lvl w:ilvl='0'><w:start w:val='2147483647'/><w:numFmt w:val='upperRoman'/><w:lvlText w:val='%1%2%3%4%5%6%7%8%9%9'/></w:lvl>\
                 </w:abstractNum><w:num w:numId='1'><w:abstractNumId w:val='0'/></w:num></w:numbering>"
            ),
        ),
    ];
    bodies.push(("lists in a circle", para("<w:pStyle w:val='a'/><w:numPr><w:ilvl w:val='99'/><w:numId w:val='1'/></w:numPr>").repeat(5)));
    bodies.push(("a header higher than the page", page("<w:headerReference w:type='default' r:id='rId4'/><w:pgSz w:w='4000' w:h='4000'/>")));
    for (name, body) in &bodies {
        let start = std::time::Instant::now();
        assert!(survives(package(body, &parts)), "{name}");
        println!("{name}: {} ms", start.elapsed().as_millis());
    }
}

#[test]
fn a_frame_of_several_paragraphs_is_one_box() {
    let side = |name: &str| format!("<w:{name} w:val='single' w:sz='6' w:space='1' w:color='auto'/>");
    let framed = format!(
        "<w:p><w:pPr><w:framePr w:w='2000' w:hSpace='180' w:wrap='around' w:vAnchor='text' w:hAnchor='text' w:y='1'/><w:pBdr>{}{}{}{}</w:pBdr></w:pPr><w:r><w:t>in</w:t></w:r></w:p>",
        side("top"),
        side("left"),
        side("bottom"),
        side("right")
    );
    let cells = format!("<w:tr>{}{}</w:tr>", cell(1500, "", "A"), cell(1500, "", "B"));
    let file = open(&format!("{}{}{}", framed.repeat(3), table("", &cells), section("")), &[]);
    let across = |item: &Item| matches!(item, Item::Border { from, to, .. } if from.y == to.y && from.x > 18.0 && from.x < 19.0);
    let all = &file.layouter.pages[0].body;
    let borders = all.main.iter().filter(|item| across(item)).count();
    assert_eq!(borders, 2, "{:?}", pages(&file));
    // A table would run over the frame, so it stands below.
    let lines = lines(&file, 0);
    let y = |text_wanted: &str| lines.iter().filter(|line| text(line) == text_wanted).map(|line| line.y).fold(0.0, f32::max);
    assert!(y("A") > y("in") + 10.0, "{} {}", y("A"), y("in"));
}

/// Many files have all their text in one cell, as a frame around it.
#[test]
fn a_row_or_note_of_many_pages_is_shown_to_its_end() {
    let all: Vec<String> = (1..=100).map(|i| format!("L{i}")).collect();
    let shown = |file: &WordFile| -> Vec<String> { pages(file).concat().into_iter().filter(|line| line.starts_with('L')).collect() };
    let inside = format!("<w:tc><w:tcPr><w:tcW w:w='3000' w:type='dxa'/></w:tcPr>{}</w:tc>", numbered(100));
    let row = format!("<w:tr>{inside}</w:tr>");
    let file = open(&format!("{}{}", table("", &row), section("")), &[]);
    assert_eq!(shown(&file), all);
    let nested = format!("<w:tr><w:tc>{}<w:p/></w:tc></w:tr>", table("", &row));
    assert_eq!(shown(&open(&format!("{}{}", table("", &nested), section("")), &[])), all);
    let notes = format!("<w:footnotes {W}><w:footnote w:id='1'>{}</w:footnote></w:footnotes>", numbered(100));
    let body = format!("<w:p><w:r><w:t>x</w:t><w:footnoteReference w:id='1'/></w:r></w:p>{}", section(""));
    let file = open(&body, &[relationships(&[("footnotes", "footnotes.xml")]), ("word/footnotes.xml", notes)]);
    assert_eq!(shown(&file), all);
}
