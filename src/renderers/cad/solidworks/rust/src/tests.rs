//! Files made here from the parts of the format that are read.

use super::*;
use crate::document::Document;
use crate::outlines::{each_edge, Edge};
use crate::sample::{drawing, drawing_with, BEND, LAYERS, SHEET, VERSION};
use crate::testing::{block_file, compound, Bytes};

const NEWER: u32 = 16000;
/// All that differ in how something is kept: SolidWorks 2008 to 2024.
const VERSIONS: [u32; 14] = [3800, 4100, 4400, 4700, 5000, 7000, 8000, 9000, 10000, VERSION, 13000, 14000, NEWER, 17000];
/// The middle of the sheet, where the scene has its origin.
const MIDDLE: [f64; 2] = [SHEET[0] / 2.0, SHEET[1] / 2.0];

fn open(file: &[u8]) -> SolidWorksDrawing {
    SolidWorksDrawing::read(file).unwrap_or_else(|error| panic!("{error}"))
}

fn error(streams: &[(&str, &[u8])]) -> &'static str {
    SolidWorksDrawing::read(&block_file(streams)).err().expect("an error")
}

/// Whether a line of the scene goes through a place on the sheet.
fn passes(scene: &SheetScene, [x, y]: [f64; 2]) -> bool {
    let near = |p: [f32; 2]| (f64::from(p[0]) + MIDDLE[0] - x).hypot(f64::from(p[1]) + MIDDLE[1] - y) < 0.01;
    scene.segments.iter().any(|segment| near(segment.start) || near(segment.end))
}

#[test]
fn reads_sheets_layers_and_version() {
    let info = open(&drawing(VERSION)).info();
    assert!(info.starts_with(r#"{"version":"SolidWorks 2018","units":4,"#), "{info}");
    assert!(info.contains(r#""layouts":["Plate","Section"]"#), "{info}");
    for (name, off) in LAYERS.into_iter().zip([false, false, false, true]).chain([(NO_LAYER, false)]) {
        assert!(info.contains(&format!(r##"{{"name":"{name}","color":"#000000","off":{off},"frozen":false}}"##)), "{info}");
    }
    // Of older files only a part is known.
    assert!(Document::read(&Container::open(&drawing(3800)).unwrap().stream("Contents", "DisplayLists").unwrap(), 3400).is_none());
    for (version, year) in [(3800, 2008), (4400, 2010), (8000, 2015), (NEWER, 2023)] {
        assert!(open(&drawing(version)).info().contains(&format!("SolidWorks {year}")));
    }
}

#[test]
fn draws_each_sheet_with_its_views() {
    for version in VERSIONS {
        let file = open(&drawing(version));
        let plate = file.compile("Plate");
        assert!(!plate.segments.is_empty(), "nothing in version {version}");
        assert_eq!((plate.origin(), plate.bounds()), (vec![210.0, 148.5], vec![-210.0, -148.5, 210.0, 148.5]));
        assert_eq!((plate.skipped, plate.pictures.len()), (0, 1));
        // The frame, a hole from above, an edge from the front and one of the isometric view.
        for place in [[10.0, 10.0], [125.0 + 65.0 + 4.5, 225.0], [45.0, 107.0], [313.0 + 115.0 / 2f64.sqrt(), 190.0 - 45.0 / 6f64.sqrt()]] {
            assert!(passes(&plate, place), "nothing at {place:?} in version {version}");
        }
        let section = file.compile("Section");
        assert!(passes(&section, [50.0, 189.0]) && !passes(&plate, [50.0, 189.0]));
        assert!(section.labels.contains("SECTION A-A") && !plate.labels.contains("SECTION"), "labels in version {version}");
        // A sheet that is not there is the first one.
        assert_eq!(file.compile("Other").segments.len(), plate.segments.len());
    }
}

#[test]
fn draws_sketches_and_bend_lines_of_newer_files() {
    for version in VERSIONS {
        for sheet in ["Plate", "Section"] {
            let scene = open(&drawing(version)).compile(sheet);
            assert_eq!(BEND.iter().all(|end| passes(&scene, *end)), version >= 13000, "{sheet} in version {version}");
            assert_eq!((scene.skipped, &*scene.notes()), (0, "[]"));
        }
    }
    // Sketches that cannot be read are counted: here with a command nobody knows.
    let file = drawing(NEWER);
    let mark: Vec<u8> = Bytes::default().text("Default").u32s(&[0, 0, u32::MAX]).0;
    let last = file.windows(mark.len()).rposition(|bytes| bytes == mark).unwrap() + mark.len();
    let mut broken = file.clone();
    broken[last + 6] = 0xee;
    let scene = open(&broken).compile("Section");
    assert_eq!((scene.skipped, &*scene.notes()), (1, r#"["1 object of this sheet cannot be read and is not shown."]"#));
}

/// The list of sketch pictures: each with its sheet, the name of its stream
/// and, for some, a byte of opacity for each of its two by two pixels.
fn sketch_pictures(version: u32, all: &[(u32, &str, Option<[u8; 4]>)]) -> Vec<u8> {
    let start = Bytes::default().zeros(40).u32s(&[all.len() as u32]).class("moSketchBitmap_c");
    let add = |bytes: Bytes, (i, (sheet, name, opacity)): (usize, &(u32, &str, Option<[u8; 4]>))| {
        let bytes = if i > 0 { bytes.u16(0x8121) } else { bytes }.zeros(90);
        let bytes = if i > 0 { bytes.u16(0x8023) } else { bytes.class("moSketchBitmapData_c") };
        let bytes = bytes.f64s(&[0.1, 0.05, 0.0, 0.01, 0.02, 0.0]).u32s(&[2, 2, 0]).text(name);
        let bytes = bytes.zeros(if version < 7000 { 20 } else { 24 }).raw(&[opacity.is_some().into()]);
        let bytes = bytes.raw(opacity.as_ref().map_or(&[], |opacity| &opacity[..]));
        // At half its size in a view, and moved with that.
        let placings = bytes.zeros(if version < 8000 { 4 } else { 8 }).raw(&[0]).f64s(&[0.0, 0.01, 0.0, 0.5]).raw(&[0, 0]).f64s(&[0.1, 0.0, 0.0, 1.0]);
        placings.raw(&[0]).u32s(&[*sheet])
    };
    all.iter().enumerate().fold(start, add).text("").zeros(9).0
}

#[test]
fn takes_out_the_pictures_in_sketches() {
    let colors = |length: usize| Bytes::default().raw(&[0xff, 0xff]).u32s(&[length as u32]).raw(&(1..=length as u8).collect::<Vec<_>>()).0;
    let file = block_file(&[("ModelStamps", &[]), ("Contents/SketchBitmap7", &colors(16)), ("Contents/SketchBitmap8", &colors(12)), ("Contents/SketchBitmap9", &colors(5))]);
    let file = Container::open(&file).unwrap();
    for version in [6000, 7000, 12800] {
        let all = [(1, "SketchBitmap7", Some([0, 1, 2, 255])), (2, "SketchBitmap8", None), (2, "SketchBitmap9", None), (1, "SketchBitmap5", None)];
        let data = sketch_pictures(version, &all);
        let found = pictures::sketched(&file, &data, 10, version);
        assert_eq!(found.iter().map(|(sheet, picture)| (*sheet, picture.is_some())).collect::<Vec<_>>(), [(1, true), (2, true), (2, false), (1, false)]);
        let picture = |i: usize| found[i].1.as_ref().unwrap();
        assert!(picture(0).corners.iter().zip([0.15, 0.035, 0.16, 0.055]).all(|(a, b)| (a - b).abs() < 1e-12));
        assert_eq!(pictures::size(&picture(0).file), Some([2, 2]));
        // Two rows, each after a zero. The fourth of four bytes is not used.
        let has = |i: usize, rows: &[u8]| picture(i).file.windows(rows.len()).any(|bytes| bytes == rows);
        assert!(has(0, &[0, 1, 2, 3, 0, 5, 6, 7, 1, 0, 9, 10, 11, 2, 13, 14, 15, 255]));
        assert!(has(1, &[0, 1, 2, 3, 255, 4, 5, 6, 255, 0, 7, 8, 9, 255, 10, 11, 12, 255]));
        // Data that stops early, or a count that is far too large.
        for end in 0..data.len() {
            pictures::sketched(&file, &data[..end], 10, version);
        }
        let mut broken = data.clone();
        broken[40..44].fill(0xff);
        assert_eq!(pictures::sketched(&file, &broken, 10, version).len(), 5);
    }
}

#[test]
fn reads_commands_without_content() {
    let data = Bytes::default().u16(2).u32s(&[24, 22]).u32s(&[24, 16]).u16(7).0;
    let mut reader = uniview_solidworks::bytes::Reader::new(&data, 0);
    let list = commands::List::read(&mut reader, VERSION).unwrap();
    assert_eq!((list.len(), reader.u16()), (2, Some(7)));
}

#[test]
fn finds_the_objects_of_older_files() {
    let item = |bytes: Bytes, number: u32| {
        let corners = [0.1, 0.2, 0.0, 0.3, 0.1, 0.0];
        bytes.raw(&[0, 1, 0, 0]).u32s(&[number, 0]).raw(&[0, 1, 0, 0, 0, 0, 0x55]).f64s(&corners).zeros(40)
    };
    let list = item(Bytes::default().u32s(&[2]).raw(&[0xff, 0xff, 0, 0, 9, 0]).raw(b"CRectItem"), 2);
    let list = item(list.u16(0x8001), 5);
    let bitmap = Bytes::default().raw(b"BM").u32s(&[60]).zeros(54);
    let file = compound(&[("CONTENTS", "Embedding 2", &bitmap.0), ("Workbook", "Embedding 5", &[1; 9]), ("OleItems", "Contents", &list.0)]);
    let found = pictures::embedded(&Container::open(&file).unwrap());
    // The other one is a table of another program.
    assert_eq!(notes(1, 0, 0, 0, 0), ["1 picture or embedded table (Excel) of this sheet cannot be shown."]);
    let [Object::Picture(picture), Object::Unknown(Some(_))] = &found[..] else { panic!("not a picture and something else") };
    assert_eq!(picture.corners, [0.1, 0.1, 0.3, 0.2]);
}

/// A workbook that shows the cells B2 to D5 of its second sheet.
fn workbook(range: &str) -> Vec<u8> {
    const KINDS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let rels = |list: &[(&str, &str)]| {
        let each = list.iter().zip(1..).map(|((kind, target), i)| format!("<Relationship Id='r{i}' Type='{KINDS}/{kind}' Target='{target}'/>"));
        format!("<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>{}</Relationships>", each.collect::<String>())
    };
    let book = format!("<workbook xmlns='{MAIN}' xmlns:r='{KINDS}'><bookViews><workbookView activeTab='1'/></bookViews><sheets><sheet name='A' sheetId='1' r:id='r1'/><sheet name='B' sheetId='2' r:id='r2'/></sheets><oleSize ref='{range}'/></workbook>");
    let styles = format!("<styleSheet xmlns='{MAIN}'><fonts><font><sz val='10'/><name val='Arial'/></font><font><b/><sz val='15'/><name val='Arial'/></font></fonts>\
        <fills><fill><patternFill/></fill><fill><patternFill patternType='solid'><fgColor rgb='FFFFCC00'/></patternFill></fill></fills>\
        <borders><border/><border><left style='thin'/><right style='thin'/><top style='thin'/><bottom style='medium'/></border></borders>\
        <cellXfs><xf/><xf fontId='1' borderId='1'><alignment horizontal='center' vertical='center'/></xf><xf numFmtId='2' fillId='1'/><xf><alignment wrapText='1' vertical='top'/></xf></cellXfs></styleSheet>");
    // The third column is 100 pixels wide, the others 50. The rows are 20 high, but the last one 40.
    let sheet = format!("<worksheet xmlns='{MAIN}'><sheetViews><sheetView showGridLines='0'/></sheetViews><sheetFormatPr defaultRowHeight='15'/>\
        <cols><col min='1' max='2' width='7.142857' customWidth='1'/><col min='3' max='3' width='14.285714' customWidth='1'/><col min='4' max='9' width='7.142857' customWidth='1'/></cols><sheetData>\
        <row r='1'><c r='B1'><v>111</v></c></row>\
        <row r='2'><c r='B2' s='1' t='s'><v>1</v></c><c r='C2' s='1'/><c r='D2' s='1'/></row>\
        <row r='3'><c r='B3'><v>7</v></c><c r='C3' s='2'><v>2.5</v></c><c r='D3'><v>12345678901</v></c></row>\
        <row r='4'><c r='B4' t='s'><v>2</v></c><c r='D4'><v>4</v></c></row>\
        <row r='5' ht='30' customHeight='1'><c r='C5' s='3' t='s'><v>0</v></c></row>\
        </sheetData><mergeCells><mergeCell ref='B2:D2'/></mergeCells></worksheet>");
    let strings = format!("<sst xmlns='{MAIN}'><si><t>two lines of text here</t></si><si><t>TITLE</t></si><si><t>goes on until the next number</t></si></sst>");
    uniview_opc::testing::zip(&[
        ("[Content_Types].xml", "<Types/>"),
        ("_rels/.rels", &rels(&[("officeDocument", "xl/workbook.xml")])),
        ("xl/workbook.xml", &book),
        ("xl/_rels/workbook.xml.rels", &rels(&[("worksheet", "a.xml"), ("worksheet", "b.xml"), ("styles", "styles.xml"), ("sharedStrings", "strings.xml")])),
        ("xl/a.xml", "<worksheet/>"),
        ("xl/b.xml", &sheet),
        ("xl/styles.xml", &styles),
        ("xl/strings.xml", &strings),
    ])
}

#[test]
fn lays_out_the_table_of_a_workbook() {
    let file = workbook("B2:D5");
    let table = tables::read(&file).unwrap();
    assert_eq!((table.width, table.height, table.has_drawings), (200.0, 100.0, false));
    assert_eq!(table.fills, [([50.0, 20.0, 150.0, 40.0], [0xff, 0xcc, 0])]);
    // The border is around the merged cells, not in them.
    let ends: Vec<_> = table.lines.iter().map(|line| (line.from, line.to, line.width)).collect();
    assert!(ends.contains(&([0.0, 0.0], [0.0, 20.0], 1.0)) && ends.contains(&([200.0, 0.0], [200.0, 20.0], 1.0)), "{ends:?}");
    assert!(ends.contains(&([50.0, 20.0], [150.0, 20.0], 2.0)) && !ends.iter().any(|(from, to, _)| from[0] == to[0] && from[0] == 50.0));

    let texts: Vec<_> = table.texts.iter().map(|text| (&*text.text, text.side, text.at[0])).collect();
    assert_eq!(texts[0], ("TITLE", tables::Side::Middle, 100.0));
    assert!(table.texts[0].bold && table.texts[0].size == 20.0 && !table.texts[1].bold);
    // A number at the right, with two decimals, and one that is too long for its cell.
    assert_eq!(texts[1..3], [("7", tables::Side::Right, 47.0), ("2.50", tables::Side::Right, 147.0)]);
    assert!(texts[3].0.starts_with("###") && texts[3].0.trim_matches('#').is_empty(), "{texts:?}");
    // A text goes on over the empty cell, but not over the number.
    assert!(texts[4].0.starts_with("goes on until the") && !texts[4].0.ends_with("number"), "{texts:?}");
    let lines: Vec<_> = table.texts[6..].iter().map(|text| &*text.text).collect();
    assert!(lines.len() == 2 && lines.concat().replace(' ', "") == "twolinesoftexthere", "{lines:?}");
    assert!(table.texts[6].at[1] > 60.0 && table.texts[7].at[1] < 100.0);

    // Without a range that is known, all cells are shown.
    assert_eq!(tables::read(&workbook("?")).unwrap().width, 250.0);
    assert!(tables::read(&workbook("A1:XFD1048576")).is_none());
    for at in (0..file.len()).step_by(7) {
        let mut broken = file.clone();
        broken[at] ^= 0x55;
        tables::read(&broken);
        tables::read(&file[..at]);
    }
}

/// The list of objects with one at this place in millimetres, which holds a file.
fn object([left, bottom, right, top]: [f64; 4], package: &[u8]) -> Vec<u8> {
    let file = compound(&[("Package", "", package)]);
    let list = Bytes::default().u32s(&[1, file.len() as u32]).raw(&file).u16(0x5500);
    list.f64s(&[left, top, 0.0, right, bottom, 0.0].map(|v| v / 1000.0)).zeros(40).0
}

#[test]
fn draws_a_table_on_the_sheet_it_is_on() {
    const SCALE: f64 = 2.0;
    let make = |streams: &[(&str, &[u8])]| {
        let mut file = drawing_with(VERSION, streams);
        // The isometric view with the box around it, which the sample leaves out.
        let view = Bytes::default().f64s(&[0.313, 0.19]).0;
        let start = file.windows(16).position(|bytes| bytes == view).unwrap();
        let mark = Bytes::default().u32s(&[1]).zeros(64).0;
        let place = start + 4 + file[start..].windows(68).position(|bytes| bytes == mark).unwrap();
        file[place..place + 32].copy_from_slice(&Bytes::default().f64s(&[0.24, 0.13, 0.39, 0.25]).0);
        file
    };
    let sheets = |streams: &[(&str, &[u8])]| {
        let file = open(&make(streams));
        ["Plate", "Section"].map(|sheet| {
            let scene = file.compile(sheet);
            (scene.labels.contains("TITLE"), scene.notes() != "[]")
        })
    };
    let (yes, no) = ((true, false), (false, false));
    // Only the first sheet has a view here.
    let table = object([250.0, 150.0, 400.0, 250.0], &workbook("B2:D5"));
    assert_eq!(sheets(&[("Contents/OleItems", &table)]), [no, yes]);
    let labels = open(&make(&[("Contents/OleItems", &table)])).compile("Section").labels;
    let title = &labels[labels.find("TITLE").unwrap()..];
    assert!(title.contains(r#""x":115,"#) && title.contains(r#""w":0.75,"ha":1,"b":true"#), "{title}");

    // Here both are empty, and the picture of the second one shows the table.
    let place = [60.0, 40.0, 360.0, 100.0];
    let table = object(place, &workbook("B2:D5"));
    let [width, height] = SHEET.map(|side| (side * SCALE) as usize);
    let blank = vec![vec![255; 4 * width]; height];
    let mut lined = blank.clone();
    for line in tables::read(&workbook("B2:D5")).unwrap().lines {
        let ends = [line.from, line.to].map(|[x, y]| [(place[0] + x * 1.5) * SCALE, (SHEET[1] - place[3] + y * 0.6) * SCALE].map(|v| v as usize));
        for y in ends[0][1]..=ends[1][1] {
            lined[y][4 * ends[0][0]..4 * ends[1][0] + 4].fill(0);
        }
    }
    let [blank, lined] = [blank, lined].map(|rows| png::file(width as u32, height as u32, rows.iter().map(|row| &row[..])));
    assert_eq!(sheets(&[("Contents/OleItems", &table), ("Images/Sheet_0", &blank), ("Images/Sheet_1", &lined)]), [no, yes]);
    assert_eq!(sheets(&[("Contents/OleItems", &table), ("Images/Sheet_0", &lined), ("Images/Sheet_1", &blank)]), [yes, no]);

    // What is on every sheet is no reason against it. What is not a workbook is only counted.
    assert_eq!(sheets(&[("Contents/OleItems", &object([5.0, 5.0, 415.0, 290.0], &workbook("B2:D5")))]), [no, yes]);
    assert_eq!(sheets(&[("Contents/OleItems", &object(place, b"PK"))]), [(false, true), no]);
}

#[test]
fn reads_the_pictures_of_sheets() {
    // Two rows of two pixels in 24 bits: with the left one, and with all three neighbours.
    let rows = [1, 10, 20, 30, 1, 1, 1, 4, 1, 2, 3, 0, 0, 0];
    let chunk = |bytes: Bytes, name: &[u8], data: &[u8]| bytes.raw(&(data.len() as u32).to_be_bytes()).raw(name).raw(data).zeros(4);
    let head = Bytes::default().raw(b"\x89PNG\r\n\x1a\n");
    let head = chunk(head, b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
    let data = Bytes::default().raw(&[0x78, 1]).raw(&crate::testing::stored(&rows)).zeros(4).0;
    // The data can come in several pieces.
    let file = chunk(chunk(chunk(head, b"IDAT", &data[..9]), b"IDAT", &data[9..]), b"IEND", &[]).0;
    let picture = grey::read(&file).unwrap();
    assert_eq!((picture.width, picture.height, picture.pixels), (2, 2, vec![20, 21, 22, 22]));
    for at in 0..file.len() {
        let mut broken = file.clone();
        broken[at] = 0xff;
        grey::read(&broken);
        grey::read(&file[..at]);
    }
}

#[test]
fn keeps_pens_dashes_and_curves() {
    let plate = open(&drawing(VERSION)).compile("Plate");
    // Edges have the pen of their kind and no layer, what is written has its own.
    let edges: Vec<&Segment> = plate.segments.iter().filter(|segment| segment.layer == LAYERS.len() as u16).collect();
    let hidden: Vec<_> = edges.iter().filter(|segment| segment.pattern > 0).collect();
    assert!(edges.iter().any(|segment| segment.weight == 35 && segment.pattern == 0));
    assert_eq!((hidden.len(), hidden[0].weight), (9, 18));
    // Both columns have the place and the length of each pattern.
    assert_eq!(plate.pattern_offsets.len(), 4);
    assert!(plate.pattern_elements.contains(&-0.25));
    // Dashes go on over the points of a line, and every chord of a circle bends the same way.
    assert!(hidden[0].dash[1] > 0.0);
    let round: Vec<i16> = edges.iter().map(|segment| segment.bend).filter(|bend| *bend != 0).collect();
    assert!(round.len() > 48 * 6);
    let construction = plate.segments.iter().filter(|segment| segment.layer == 3).count();
    assert_eq!(construction, 4);
    // Black follows the background, colours do not.
    assert!(plate.segments.iter().all(|segment| (segment.rgba == [0, 0, 0, 255]) == (segment.flags == 1)));
    // Nine lengths and a diameter with their arrows.
    assert_eq!(plate.fills.len() % 3, 0);
    assert_eq!(plate.fills.len() / 3, 2 * 6 + 1);
}

#[test]
fn edges_of_shaded_views_stay_straight() {
    let (line_styles, line_fonts) = Default::default();
    let document = document::Document { line_styles, line_fonts, layers: Vec::new(), sheets: Vec::new(), views: Vec::new(), end: 0 };
    let mut plot = plot::Plot::new(&document, &[], 0.0, 0.0);
    // The top of a box as it is in an isometric view: two of its corners turn by 60 degrees.
    let top = vec![[0.0, 0.0], [8.66, 5.0], [0.0, 10.0], [-8.66, 5.0], [0.0, 0.0]];
    plot.shade(shading::Shaded { lines: vec![top], ..Default::default() });
    assert_eq!(plot.segments.iter().map(|segment| segment.bend).collect::<Vec<_>>(), [0; 4]);
}

#[test]
fn writes_texts_at_their_base_line() {
    let plate = open(&drawing(VERSION)).compile("Plate");
    let label = plate.labels.split('{').find(|label| label.contains("PLATE WITH RECESS")).unwrap();
    // 18 from the left of the title block and 7 high; the box starts below the base line.
    assert!(label.contains(r#""f":"Arial","em":9.333"#), "{label}");
    assert!(label.contains(r#""x":38,"#), "{label}");
    let up = plate.labels.split('{').find(|label| label.contains(r#""t":"90""#)).unwrap();
    assert!(up.contains(r#""ay":[-1,"#), "{up}");
}

#[test]
fn symbols_come_from_the_file_or_from_here() {
    let [old, new] = [VERSION, NEWER].map(|version| open(&drawing(version)).compile("Plate"));
    assert_eq!((old.skipped, new.skipped), (0, 0));
    // The sign for a diameter: its stroke starts here.
    let stroke = [158.0 + 0.34 * 3.5, 229.3 + 0.1 * 3.5];
    assert!(passes(&old, stroke) && passes(&new, stroke));
}

#[test]
fn takes_out_pictures() {
    let mut plate = open(&drawing(VERSION)).compile("Plate");
    let boxes = plate.picture_boxes();
    let wanted = [232.0 - 210.0, 37.5 - 148.5, 243.0 - 210.0, 48.5 - 148.5];
    assert!(boxes.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-3), "{boxes:?}");
    let picture = plate.picture(0);
    assert_eq!((pictures::size(&picture), picture.len()), (Some([48, 48]), 54 + 48 * 48 * 3));
    assert!(plate.picture(0).is_empty() && plate.picture(7).is_empty());
}

fn edges(file: &[u8]) -> Vec<u8> {
    Container::open(file).unwrap().stream("Contents", "VBLists").unwrap().into_owned()
}

#[test]
fn sorts_the_edges_of_a_view() {
    let data = edges(&drawing(NEWER));
    let outlines = outlines::read(&data, NEWER, 4);
    assert!(outlines.is_whole && outlines.views.len() == 4);
    let mut hatches = 0;
    each_edge(&data, outlines.views[3][0], NEWER, |kind, line| {
        hatches += usize::from(kind == Edge::SectionHatch);
        assert!(line.is_straight && line.points().count() == 2);
    });
    assert!(hatches > 20, "{hatches}");
    // Data that stops early has the views before that.
    let part = outlines::read(&data[..data.len() / 2], NEWER, 4);
    assert!(!part.is_whole && part.views.len() == 3);
}

/// The data of views, each with the direction it is seen from and the number of
/// the list its only edge is in, and what comes after it.
fn views(all: &[([f64; 3], usize, &[u32])]) -> Vec<u8> {
    let start = Bytes::default().u32s(&[all.len() as u32]).class("uiViewBucket_c");
    let add = |bytes: Bytes, (i, (direction, list, after)): (usize, &([f64; 3], usize, &[u32]))| {
        let bytes = if i > 0 { bytes.u16(0x8001) } else { bytes };
        let bytes = bytes.f64s(direction).u32s(&[0, 0]).f64s(&[1.0]).u32s(&[25]);
        let bytes = (0..15).fold(bytes, |bytes, i| match i == *list {
            true => bytes.u32s(&[1, 0, 0, 0, 2]).zeros(24).raw(&[0]).u32s(&[0, 0]).zeros(40),
            false => bytes.u32s(&[0]),
        });
        bytes.zeros(20).u32s(after)
    };
    all.iter().enumerate().fold(start, add).zeros(20).0
}

#[test]
fn knows_views_in_pieces_and_parts_of_views() {
    const FRONT: [f64; 3] = [0.0, 0.0, 1.0];
    const TOP: [f64; 3] = [0.0, 1.0, 0.0];
    // A broken view with two pieces and the edges it had before, a detail and a usual one.
    let broken = [0, 0x11, 3];
    let data = views(&[(FRONT, 99, &broken), (FRONT, 3, &[]), (FRONT, 3, &[]), (TOP, 3, &[]), (FRONT, 6, &[]), (FRONT, 3, &[])]);
    // The number of pieces is right before the mark of the first.
    let mark = data.windows(4).position(|bytes| bytes == [3, 0, 0, 0]).unwrap() + 4;
    assert_eq!(data[mark..mark + 2], [1, 0x80]);
    let outlines = outlines::read(&data, VERSION, 3);
    assert!(outlines.is_whole);
    let data = views(&[(FRONT, 9, &[]), (FRONT, 11, &[])]);
    let mut kinds = Vec::new();
    for view in outlines::read(&data, VERSION, 2).views {
        each_edge(&data, view[0], VERSION, |kind, _| kinds.push(kind));
    }
    assert_eq!(kinds, [Edge::Explode]);
    let flat: Vec<Vec<bool>> = outlines.views.iter().map(|pieces| pieces.iter().map(|head| head.is_flat).collect()).collect();
    assert_eq!(flat, [vec![true; 3], vec![true], vec![false]]);
}

#[test]
fn shows_previews_of_files_without_drawing_data() {
    // The size of a PNG is in its first chunk.
    let png = |width: u32| [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &width.to_be_bytes(), &100u32.to_be_bytes()].concat();
    let (first, second) = (png(200), png(300));
    let mark: (&str, &[u8]) = ("_MO_VERSION_5000/Stamp", &[0]);
    let file = open(&block_file(&[mark, ("DrawingViews/1", &[0]), ("Images/Sheet_0", &first), ("Images/Sheet_1", &second)]));
    assert!(file.info().contains(r#""layouts":["Preview","Preview 2"]"#));
    let mut scene = file.compile("Preview 2");
    assert_eq!(scene.picture(0), second);
    assert!((scene.half[0] - 300.0 * 25.4 / 96.0 / 2.0).abs() < 1e-9);

    // Older files are compound files with one bitmap, which has no file header.
    let bitmap = Bytes::default().u32s(&[0, 40, 8, 4]).u16(1).u16(24).zeros(24).zeros(8 * 4 * 3);
    let file = open(&compound(&[("ModelStamps", "Contents", &[0]), ("Preview", "", &bitmap.0)]));
    assert!(file.info().contains(r#"{"version":"SolidWorks","#));
    let mut scene = file.compile("");
    assert!(scene.picture(0).starts_with(b"BM") && scene.notes().contains("Only the preview"));
    // Some have a better one as well.
    let file = open(&compound(&[("ModelStamps", "Contents", &[0]), ("Preview", "", &bitmap.0), ("PreviewPNG", "", &first)]));
    assert!(file.compile("").picture(0).starts_with(b"\x89PNG"));
}

#[test]
fn prefers_the_preview_to_a_drawing_without_some_views() {
    let (sheet, file) = ([b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &[0, 0, 0, 9, 0, 0, 0, 9]].concat(), drawing(VERSION));
    let container = Container::open(&file).unwrap();
    let streams = ["DisplayLists", "VBLists"].map(|name| container.stream("Contents", name).unwrap());
    let with = |edges: &[u8], picture: &[u8], views: usize| {
        let mark = format!("_DL_VERSION_{VERSION}/Stamp");
        let keywords = format!(r#"<Sheet Name="Plate">{}</Sheet><Sheet Name="Other"><View /></Sheet>"#, "<View />".repeat(views));
        let parts: [(&str, &[u8]); 6] = [
            ("ModelStamps", &[0]),
            (&mark, &[0]),
            ("Contents/DisplayLists", &streams[0]),
            ("Contents/VBLists", edges),
            ("Images/Sheet_0", picture),
            ("swXmlContents/KeyWords", keywords.as_bytes()),
        ];
        open(&block_file(&parts)).info()
    };
    let half = &streams[1][..streams[1].len() / 2];
    assert!(with(&streams[1], &sheet, 3).contains("Plate"));
    assert!(with(half, &sheet, 3).contains(PREVIEW));
    // The sheet had one more view.
    assert!(with(&streams[1], &sheet, 4).contains(PREVIEW));
    // Without a picture there is nothing better.
    assert!(with(half, b"", 4).contains("Plate"));
}

#[test]
fn shows_the_picture_of_a_sheet_whose_views_have_no_lines() {
    const FRONT: [f64; 3] = [0.0, 0.0, 1.0];
    let file = drawing(VERSION);
    let container = Container::open(&file).unwrap();
    let display = container.stream("Contents", "DisplayLists").unwrap();
    let mark = format!("_DL_VERSION_{VERSION}/Stamp");
    let picture = |side: u8| [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &[0, 0, 0, side, 0, 0, 0, side]].concat();
    let names = Bytes::default().u16(2).text("Section").text("Plate").u32s(&[1]).0;
    let pictures = [picture(8), picture(9)];
    let with = |lists: [usize; 4], pictures: &[Vec<u8>]| {
        // An edge in a list, or none at all.
        let edges = views(&lists.map(|list| (FRONT, list, &[][..])));
        let mut parts: Vec<(&str, &[u8])> = vec![
            ("ModelStamps", &[0]),
            (&mark, &[0]),
            ("Contents/DisplayLists", &display),
            ("Contents/VBLists", &edges),
            ("SheetPreviews/SheetNames", &names),
        ];
        parts.extend(["Images/Sheet_0", "Images/Sheet_1"].into_iter().zip(pictures).map(|(name, file)| (name, &**file)));
        open(&block_file(&parts))
    };
    const NONE: usize = 99;
    // The first three views are on the plate's sheet, and the last one on the other.
    let file = with([NONE, NONE, 3, 3], &pictures);
    let mut plate = file.compile("Plate");
    assert_eq!((plate.picture(0), &*plate.notes[0]), (pictures[1].clone(), ONLY_PICTURE));
    assert!(plate.segments.is_empty() && file.compile("Section").notes.is_empty());
    // With only a few, or without a picture, the drawing says it.
    for (file, note) in [(with([NONE, 3, 3, 3], &pictures), "1 view was saved without its lines."), (with([NONE, NONE, 3, 3], &[]), "2 views were saved without their lines.")] {
        let plate = file.compile("Plate");
        assert!(!plate.segments.is_empty());
        assert_eq!(plate.notes, [note]);
    }
}

#[test]
fn says_that_most_notes_are_missing() {
    let file = drawing(VERSION);
    let container = Container::open(&file).unwrap();
    let streams = ["DisplayLists", "VBLists"].map(|name| container.stream("Contents", name).unwrap());
    let mark = format!("_DL_VERSION_{VERSION}/Stamp");
    let picture = [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &[0, 0, 0, 9, 0, 0, 0, 9]].concat();
    let with = |notes: &str, pictures: usize| {
        let mut parts: Vec<(&str, &[u8])> = vec![
            ("ModelStamps", &[0]),
            (&mark, &[0]),
            ("Contents/DisplayLists", &streams[0]),
            ("Contents/VBLists", &streams[1]),
            ("swXmlContents/KeyWords", notes.as_bytes()),
        ];
        parts.extend(["Images/Sheet_0", "Images/Sheet_1"].iter().take(pictures).map(|name| (*name, &*picture)));
        open(&block_file(&parts))
    };
    let (known, lost) = ("<Note>PLATE WITH RECESS</Note>", "<Note>Paint it green</Note>".repeat(3));
    // Some that are not there are only hidden.
    let few = format!("{}{lost}", known.repeat(3));
    assert!(with(&few, 2).info().contains("Plate") && with(&few, 2).compile("Plate").notes.is_empty());
    // The pictures show all of them, if there is one of every sheet.
    let most = format!("{known}{lost}");
    assert!(with(&most, 2).info().contains(PREVIEW));
    for pictures in [0, 1] {
        assert!(with(&most, pictures).compile("Plate").notes[0].starts_with("3 notes of this drawing"));
    }
}

#[test]
fn says_why_a_file_is_not_shown() {
    assert_eq!(SolidWorksDrawing::read(b"not a file").err(), Some(NOT_A_DRAWING));
    assert_eq!(error(&[("Other", b"x")]), NOT_A_DRAWING);
    assert_eq!(error(&[("ModelStamps", b"x"), ("Config-0-Partition", b"x")]), A_MODEL);
    assert_eq!(error(&[("ModelStamps", b"x"), ("DrawingViews/1", b"x")]), NOTHING_SAVED);
    assert_eq!(error(&[("ModelStamps", b"x"), ("DrawingViews/1", b"x"), ("Contents/DisplayLists", &[0; 99])]), NOTHING_SAVED);
}

#[test]
fn survives_damaged_files() {
    let draw = |file: &[u8]| {
        if let Ok(drawing) = SolidWorksDrawing::read(file) {
            drawing.info();
            for sheet in ["Plate", "Section"] {
                drawing.compile(sheet).picture_boxes();
            }
        }
    };
    for version in [3800, VERSION, NEWER, 17000] {
        let file = drawing(version);
        (0..file.len()).step_by(997).for_each(|end| draw(&file[..end]));
        // Numbers that are far too large, and places that are wrong.
        for value in [0x00, 0x7f, 0xff] {
            for at in (0..file.len()).step_by(1499) {
                let mut broken = file.clone();
                let end = (at + 4).min(file.len());
                broken[at..end].fill(value);
                draw(&broken);
            }
        }
    }
}

/// The sample of the demo. To write it again, run this with `WRITE_SAMPLE=1`.
#[test]
fn the_demo_has_this_drawing() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../../demo/public/samples/plate.slddrw");
    let file = drawing(VERSION);
    if std::env::var_os("WRITE_SAMPLE").is_some() {
        std::fs::write(path, &file).unwrap();
    }
    assert!(std::fs::read(path).unwrap() == file, "demo/public/samples/plate.slddrw is not the one written here");
}
