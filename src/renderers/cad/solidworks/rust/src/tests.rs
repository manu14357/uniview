//! Files made here from the parts of the format that are read.

use super::*;
use crate::outlines::{each_edge, Edge};
use crate::sample::{drawing, LAYERS, SHEET, VERSION};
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
    plot.shade(shading::Shaded { triangles: Vec::new(), lines: vec![top] });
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
    assert!(file.compile("").picture(0).starts_with(b"BM"));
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
