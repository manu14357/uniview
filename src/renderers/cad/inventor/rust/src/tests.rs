//! Files made here from the parts of the format that are read.

use std::f64::consts::{PI, TAU};

use super::*;
use crate::sample::*;
use crate::support::{text, u32s, Segment};

const OLDER: u8 = 23;
/// From 2010 to 2017, each with something of its own.
const OLD: [u8; 4] = [14, 16, 18, 21];
const OBJECT: &str = "c7864e5ed0113ffe";

fn open(file: &[u8]) -> InventorDrawing {
    InventorDrawing::read(file).unwrap_or_else(|error| panic!("{error}"))
}

/// A sheet of 200 by 100 mm with one object.
fn draw(fill: impl FnOnce(&mut Page)) -> SheetScene {
    let mut page = Page::new(["DLSheet1SMSegment", "DLSheet1DLSegment"], VERSION, [20.0, 10.0]);
    fill(&mut page);
    let [objects, views] = page.segments();
    let sheets = document(VERSION, &[("DLSheet1", "Sheet")]);
    open(&file(&[settings(VERSION), fonts(VERSION), sheets, objects, views], &[])).compile("Sheet:1")
}

/// The object is a group with these nodes.
fn draw_nodes(add: impl FnOnce(&mut Nodes) -> Vec<u32>) -> SheetScene {
    draw(|page| {
        let nodes = add(&mut page.objects);
        let group = page.objects.group(0, &nodes, None);
        page.note(group);
    })
}

/// Whether a line of the scene goes through a place on a sheet of this size, in centimetres.
fn passes(scene: &SheetScene, [x, y]: [f64; 2]) -> bool {
    let [width, height] = scene.half;
    let near = |p: [f32; 2]| (f64::from(p[0]) + width - x * 10.0).hypot(f64::from(p[1]) + height - y * 10.0) < 0.01;
    scene.segments.iter().any(|segment| near(segment.start) || near(segment.end))
}

#[test]
fn reads_sheets_layers_and_version() {
    for (version, name) in [(VERSION, "Inventor 2024"), (OLDER, "Inventor 2019"), (16, "Inventor 2012"), (14, "Inventor 2010")] {
        let info = open(&drawing(version)).info();
        assert!(info.starts_with(&format!(r#"{{"version":"{name}","units":4,"entityCount":19,"#)), "{info}");
        assert!(info.contains(r#""layouts":["Sheet:1","Sheet:2"]"#), "{info}");
        for (layer, ..) in LAYERS {
            assert!(info.contains(&format!(r#"{{"name":"{layer}","color":"#)), "{info}");
        }
        assert!(info.contains(r##""name":"Dimension (ISO)","color":"#2563eb""##), "{info}");
    }
}

#[test]
fn draws_each_sheet_with_its_views() {
    for version in [VERSION, OLDER].into_iter().chain(OLD) {
        let file = open(&drawing(version));
        let first = file.compile("Sheet:1");
        assert_eq!((first.origin(), first.bounds()), (vec![210.0, 148.5], vec![-210.0, -148.5, 210.0, 148.5]));
        let pictures = if version > 14 { 2 } else { 0 };
        assert_eq!((first.skipped, first.notes.len(), first.pictures.len()), (0, 0, pictures), "{version}");
        // The frame, the title block, the front view and a corner of the one in space.
        let corner = [32.0 + (4.0 - 2.5) * 0.5f64.sqrt(), 19.0 + (-4.0 - 2.5 - 5.0) / 6f64.sqrt()];
        for place in [[1.0, 1.0], [25.0, 4.0], [7.0, 15.5], [15.0, 20.5], corner] {
            assert!(passes(&first, place), "nothing at {place:?}");
        }
        // Five dimensions with two arrows each.
        assert_eq!(first.fills.len(), 3 * 10);
        let second = file.compile("Sheet:2");
        assert!(passes(&second, [8.0, 7.5]) && !passes(&first, [8.0, 7.5]));
        assert!(second.labels().contains("VIEW A") && !first.labels().contains("VIEW A"));
        // A sheet that is not there is the first one.
        assert_eq!(file.compile("Other").segments.len(), first.segments.len());
    }
}

#[test]
fn keeps_pens_and_dashes() {
    let scene = open(&drawing(VERSION)).compile("Sheet:1");
    let on = |layer: u16| scene.segments.iter().filter(move |segment| segment.layer == layer).collect::<Vec<_>>();
    let (visible, hidden, dimensions) = (on(0), on(1), on(3));
    assert!(visible.iter().all(|s| (s.weight, s.pattern, s.rgba, s.flags) == (50, 0, [0, 0, 0, 255], 1)));
    assert!(dimensions.iter().filter(|s| s.weight == 25).count() == 17);
    assert!(dimensions.iter().all(|s| (s.rgba, s.flags) == ([37, 99, 235, 255], 0)));
    // 8 mm and a period of 5.25 mm: two that are made shorter, with half a dash at both ends.
    assert_eq!((scene.pattern_offsets[..2].to_vec(), scene.pattern_elements[..2].to_vec()), (vec![0, 2], vec![4.2, -1.05]));
    let first = hidden.iter().find(|s| s.pattern == 1).unwrap();
    assert!((first.dash[0] - 2.1).abs() < 1e-4 && (first.dash[1] - 2.1 - 2.0 * 5.25).abs() < 1e-4, "{first:?}");
}

/// Drawings in inches usually have dashes of one length for all lines.
#[test]
fn has_dashes_that_do_not_depend_on_the_weight() {
    let mut page = Page::new(["DLSheet1SMSegment", "DLSheet1DLSegment"], VERSION, [20.0, 10.0]);
    let hidden = page.objects.layer(2);
    let line = page.objects.polyline(hidden, &[[1.0, 1.0, 0.0], [10.0, 1.0, 0.0]]);
    page.note(line);
    let [objects, views] = page.segments();
    let sheets = document(VERSION, &[("DLSheet1", "Sheet")]);
    let scene = open(&file(&[settings_with(VERSION, false), fonts(VERSION), sheets, objects, views], &[])).compile("Sheet:1");
    assert_eq!((scene.segments[0].weight, scene.pattern_elements), (35, vec![4.56, -1.14]));
}

#[test]
fn draws_every_kind_of_curve() {
    let scene = draw_nodes(|nodes| {
        let square = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        vec![
            nodes.circle(0, [3.0, 3.0, 0.0], [0.0, 0.0, -1.0], 1.0),
            nodes.arc(0, [6.0, 3.0, 0.0], [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]], [1.0, 0.0, PI / 2.0]),
            nodes.ellipse(0, [9.0, 3.0, 0.0], [2.0, 1.0], [0.0, PI / 2.0]),
            nodes.flat_ellipse(0, [12.0, 3.0], [2.0, 1.0], [0.0, PI / 2.0]),
            // A quarter of a circle, with weights.
            nodes.spline(0, 2, &square, &[1.0, 0.5f64.sqrt(), 1.0], &[[15.0, 3.0, 0.0], [15.0, 4.0, 0.0], [14.0, 4.0, 0.0]]),
        ]
    });
    assert_eq!((scene.lines, scene.skipped), (5, 0));
    for place in [[7.0, 3.0], [6.0, 4.0], [11.0, 3.0], [9.0, 4.0], [14.0, 3.0], [12.0, 4.0], [15.0, 3.0], [14.0, 4.0]] {
        assert!(passes(&scene, place), "nothing at {place:?}");
    }
    let from = |[x, y]: [f64; 2]| scene.segments.iter().flat_map(|s| [s.start, s.end]).map(move |p| (f64::from(p[0]) + 100.0 - 10.0 * x).hypot(f64::from(p[1]) + 50.0 - 10.0 * y));
    assert_eq!(from([3.0, 3.0]).filter(|distance| (distance - 10.0).abs() < 1e-3).count() / 2, 32);
    assert!(from([14.0, 3.0]).filter(|distance| (distance - 10.0).abs() < 1e-3).count() > 10);
    // Seen from below, the circle goes to the right; each arc bends to the left.
    let bends: Vec<f64> = scene.segments.iter().map(|s| f64::from(s.bend) / f64::from(i16::MAX) * 0.5).collect();
    let around: f64 = bends[..32].iter().sum();
    assert!((around + TAU).abs() < 0.01, "{around}");
    assert!((bends[32..40].iter().sum::<f64>() - PI / 2.0).abs() < 0.02);
}

#[test]
fn passes_looks_on_to_what_is_in_a_group() {
    let scene = draw(|page| {
        let nodes = &mut page.objects;
        let line = |nodes: &mut Nodes, look: u32, y: f64| nodes.polyline(look, &[[1.0, y, 0.0], [5.0, y, 0.0]]);
        let red = nodes.looks(&[color([1.0, 0.0, 0.0]), line_look(0.018, 28100, &[], 0.0)]);
        let dashed = nodes.looks(&[line_look(-1.0, 28107, &[0.5, -0.1], 0.2)]);
        let fitted = nodes.looks(&[line_look(-1.0, 28107, &[0.5, -0.1], -10000.0)]);
        let hidden = nodes.looks(&[visibility(2, false)]);
        let left_out = nodes.looks(&[visibility(0x100, false)]);
        let shown = nodes.looks(&[visibility(2, true)]);
        let paper = nodes.looks(&[color(PAPER)]);
        let lines = [(0, 1.0), (dashed, 2.0), (fitted, 3.0), (hidden, 4.0), (paper, 5.0), (left_out, 5.5)].map(|(look, y)| line(nodes, look, y));
        let inner = line(nodes, shown, 6.0);
        let inner = nodes.group(hidden, &[inner], None);
        let group = nodes.group(red, &[&lines[..], &[inner]].concat(), None);
        page.note(group);
        // Whole objects can be turned off as well.
        let group = line(&mut page.objects, 0, 7.0);
        page.object(OBJECT, Ok(group), None, false, Vec::new());
        page.object(OBJECT, Ok(group), Some(IN_PLACE), false, vec![0; 4]);
        // Some have a byte more in front of the number.
        for (y, is_visible) in [(8.0, 0), (9.0, 1)] {
            let group = line(&mut page.objects, 0, y);
            page.object(OBJECT, Ok(group), None, true, vec![is_visible]);
        }
    });
    let on = |y: f64| scene.segments.iter().find(|s| (f64::from(s.start[1]) + 50.0 - 10.0 * y).abs() < 1e-3);
    assert!([4.0, 5.0, 5.5, 7.0, 8.0].iter().all(|y| on(*y).is_none()) && on(9.0).is_some());
    let [plain, dashed, fitted, inner] = [1.0, 2.0, 3.0, 6.0].map(|y| on(y).unwrap());
    assert!([plain, dashed, fitted, inner].iter().all(|s| (s.weight, s.rgba) == (18, [255, 0, 0, 255])));
    assert_eq!((plain.pattern, inner.pattern), (0, 0));
    assert_eq!((dashed.pattern, dashed.dash), (1, [2.0, 42.0]));
    // Seven periods of 6 mm on 40 mm.
    assert_eq!((fitted.pattern, fitted.dash), (1, [2.5, 44.5]));
    assert_eq!(scene.skipped, 0);
}

#[test]
fn writes_texts_with_their_fonts() {
    let scene = open(&drawing(VERSION)).compile("Sheet:1");
    let label = |words: &str| scene.labels.iter().find(|label| label.text == words).unwrap_or_else(|| panic!("no {words}"));
    let (title, length, height) = (label("BRACKET"), label("80"), label("9 THRU"));
    assert_eq!((title.font.as_str(), title.bold, title.at), ("Tahoma", true, [250.0 + 4.0 - 210.0, 10.0 + 18.0 - 148.5]));
    // The file has the height of a capital letter.
    assert!((title.em * 0.727 - 5.0).abs() < 1e-6 && (length.height - 3.5).abs() < 1e-6);
    let near = |a: [[f64; 2]; 2], b: [[f64; 2]; 2]| a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-9);
    assert!(near(height.axes, [[1.0, 0.0], [0.0, 1.0]]) && near(label("8").axes, [[0.0, 1.0], [-1.0, 0.0]]));
    // Symbols and the letters of CAD programs are lines.
    assert!(!scene.labels.iter().any(|label| label.text == "n" || label.text == "THIRD ANGLE"));
    let symbol = draw_nodes(|nodes| vec![nodes.text(0, "n", [1.0, 1.0], 0.0, 3)]);
    assert_eq!((symbol.lines, symbol.labels.len(), symbol.skipped), (2, 0, 0));
    let letters = draw_nodes(|nodes| vec![nodes.text(0, "TT", [1.0, 1.0], 0.0, 4)]);
    let right = letters.segments.iter().map(|s| s.start[0].max(s.end[0])).fold(f32::MIN, f32::max);
    // Two letters of 4 and 2 parts, 6 of which are as wide as a capital letter is high, less a fifth.
    assert!((right + 90.0 - 10.0 / 6.0 * 2.5 * 0.8).abs() < 1e-3, "{right}");
}

/// The place of a sketch in space, as a part of a view has it, is the last thing stored.
#[test]
fn moves_a_sketch_in_space_with_its_view() {
    let scene = draw(|page| {
        let line = page.objects.polyline(0, &[[0.0; 3], [6.0, 3.0, 9.0]]);
        let group = page.objects.group(0, &[line], None);
        let third = [[1.0 / 3.0, 0.0, 0.0, 5.0], [0.0, 1.0 / 3.0, 0.0, 2.0], [0.0, 0.0, 1.0 / 3.0, 0.0]];
        page.object("fe034ef07e4db50a", Ok(group), Some(third), true, Vec::new());
        let last = page.objects.0.len() - 1;
        page.objects.0.record(last).pop();
    });
    assert!(passes(&scene, [5.0, 2.0]) && passes(&scene, [7.0, 3.0]));
}

/// As on the face of a part that is seen from a corner.
#[test]
fn leans_letters_with_their_plane() {
    let scene = draw(|page| {
        let nodes = &mut page.objects;
        let texts = [nodes.text(0, "27", [1.0, 0.0], 0.0, 1), nodes.text(0, "n", [0.0, 0.0], 0.0, 3)];
        let turn = [[0.6, 0.0, 0.8, 5.0], [0.8, 0.5, 0.0, 2.0], [0.0, 0.0, 1.0, 0.0]];
        let group = nodes.group(0, &texts, Some(turn));
        page.note(group);
    });
    let label = &scene.labels[0];
    assert_eq!((label.axes, label.at), ([[0.6, 0.8], [0.0, 1.0]], [56.0 - 100.0, 28.0 - 50.0]));
    assert!((label.height - 1.75).abs() < 1e-6 && (label.width - 2.0).abs() < 1e-9, "{label:?}");
    // The line through the diameter goes from (0.18, -0.2) to (0.98, 1.2), in heights of a letter.
    assert!(passes(&scene, [5.0 + 0.35 * 0.98 * 0.6, 2.0 + 0.35 * (0.98 * 0.8 + 1.2 * 0.5)]));
}

#[test]
fn has_pictures_with_their_place() {
    let mut scene = open(&drawing(VERSION)).compile("Sheet:1");
    let [logo, shading] = [0, 1].map(|i| (scene.pictures[i].corners, scene.pictures[i].file[..4].to_vec()));
    // The view with the shading is drawn after the frame.
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
    assert!(near(logo.0, [174.0, -121.5, 198.0, -110.5]) && logo.1.starts_with(b"BM"), "{logo:?}");
    assert!(near(shading.0, [60.0, -8.5, 160.0, 91.5]) && shading.1 == *b"\x89PNG", "{shading:?}");
    let file = scene.picture(1);
    assert_eq!(pictures::size(&file), Some([140, 140]));
    assert_eq!(pictures::preview(&[&[5; 90][..], &file, &[1; 9]].concat()), Some(file));
    // Older drawings have a bitmap without the first part of its file.
    let head = u32s(&[40, 3, 2, 1 | 24 << 16, 0, 24, 0, 0, 0, 0]);
    let bitmap = pictures::preview(&[&u32s(&[40, 7])[..], &head, &[9; 24], &[1; 9]].concat()).unwrap();
    assert_eq!((bitmap.len(), pictures::size(&bitmap)), (14 + 40 + 24, Some([3, 2])));
    assert!(bitmap.starts_with(b"BM") && bitmap.ends_with(&[9; 24]));
}

#[test]
fn says_what_is_missing() {
    let scene = draw_nodes(|nodes| {
        let unknown = nodes.node("1234567812345678", 0, vec![0; 30]);
        // One with too few numbers.
        let short = nodes.node("c7ac9ea7d11181c2", 0, f64s(&[1.0; 5]));
        let line = nodes.polyline(0, &[[1.0, 1.0, 0.0], [2.0, 1.0, 0.0]]);
        vec![unknown, short, line]
    });
    assert_eq!((scene.lines, scene.skipped), (1, 2));
    assert_eq!(scene.notes(), r#"["2 objects of this sheet cannot be read and are not shown."]"#);
    let scene = draw(|page| {
        page.object(OBJECT, Err(9999), None, true, Vec::new());
    });
    assert!(scene.notes().contains("1 object of this sheet"));
}

#[test]
fn shows_the_preview_of_a_file_it_cannot_read() {
    let picture = open(&drawing(VERSION)).compile("Sheet:1").picture(1);
    let properties = (PROPERTIES, [&[0; 300][..], &picture].concat());
    let mut damaged = Page::new(["DLSheet1SMSegment", "Other"], VERSION, [20.0, 10.0]).segments();
    damaged[0].id = 9;
    let sheets = document(VERSION, &[("DLSheet1", "Sheet")]);
    let [objects, _] = damaged;
    let segments = [settings(VERSION), fonts(VERSION), sheets, objects];
    let info = ("RSeSegInfo", vec![0; 10]);
    let with_preview = file(&segments, &[info.clone(), properties.clone()]);
    let drawing = open(&with_preview);
    assert!(drawing.info().contains(r#""layouts":["Preview"]"#));
    let scene = drawing.compile("Preview");
    assert_eq!((scene.pictures.len(), scene.segments.len()), (1, 0));
    assert_eq!(scene.half.map(|side| side.round()), [19.0, 19.0]);
    assert!(scene.notes().contains("Only the small preview"));
    let error = |file: &[u8]| InventorDrawing::read(file).err().expect("an error");
    assert_eq!(error(&file(&segments, &[info])), NOTHING_SAVED);
    // The sheet can be found, but nothing that is on it.
    let mut page = Page::new(["DLSheet1SMSegment", "DLSheet1DLSegment"], VERSION, [20.0, 10.0]);
    let unknown = page.objects.node("1234567812345678", 0, vec![0; 30]);
    page.note(unknown);
    let [objects, views] = page.segments();
    let sheets = document(VERSION, &[("DLSheet1", "Sheet")]);
    let lost = file(&[settings(VERSION), fonts(VERSION), sheets, objects, views], &[properties]);
    assert_eq!(open(&lost).compile("Sheet:1").notes, [ONLY_PREVIEW]);
}

#[test]
fn says_why_another_file_cannot_be_shown() {
    let error = |file: &[u8]| InventorDrawing::read(file).err().expect("an error");
    assert_eq!(error(b"%PDF-1.7"), NOT_A_DRAWING);
    assert_eq!(error(&file(&[], &[("Contents", vec![1; 9])])), NOT_A_DRAWING);
    let mut part = Segment::new("PmGraphicsSegment", VERSION);
    part.add("5c5945f6d5113313", [u32s(&[0]), text("Part")].concat());
    assert_eq!(error(&file(&[part], &[])), A_MODEL);
}

#[test]
fn survives_damage() {
    let whole = drawing(VERSION);
    let draw = |file: &[u8]| {
        if let Ok(drawing) = InventorDrawing::read(file) {
            let _ = drawing.info();
            for name in ["Sheet:1", "Sheet:2"] {
                let _ = drawing.compile(name).labels();
            }
        }
    };
    for end in (0..whole.len()).step_by(whole.len() / 60) {
        draw(&whole[..end]);
    }
    for value in [0, 0x7f, 0xff] {
        for at in (0..whole.len()).step_by(1499) {
            let mut broken = whole.clone();
            let end = (at + 4).min(whole.len());
            broken[at..end].fill(value);
            draw(&broken);
        }
    }
    // A group that has itself in it.
    let scene = draw_nodes_in_itself();
    assert!(scene.skipped > 0);
}

fn draw_nodes_in_itself() -> SheetScene {
    draw(|page| {
        let next = page.objects.0.len() as u32 + 1;
        let group = page.objects.group(0, &[next, next], None);
        page.note(group);
    })
}

/// The sample of the demo. To write it again, run this with `WRITE_SAMPLE=1`.
#[test]
fn the_demo_has_this_drawing() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../../demo/public/samples/bracket.idw");
    let file = drawing(VERSION);
    if std::env::var_os("WRITE_SAMPLE").is_some() {
        std::fs::write(path, &file).unwrap();
    }
    assert!(std::fs::read(path).unwrap() == file, "demo/public/samples/bracket.idw is not the one written here");
}

#[test]
fn takes_the_logo_of_an_equal_title_block() {
    let names = [["DLSheet1SMSegment", "DLSheet1DLSegment"], ["DLSheet2SMSegment", "DLSheet2DLSegment"]];
    let [one, two] = [0, 1].map(|i| {
        let mut page = Page::new(names[i], VERSION, [20.0, 10.0]);
        let mut show = |x: f64, file: u32| {
            let picture = page.picture([1.0, 2.0], [x, 3.0], file);
            let group = page.objects.group(0, &[], None);
            page.object_with("28dcd8d2d1110fae", &[picture], Ok(group), None, true, Vec::new());
        };
        // Neither file is there for the second sheet, and only one picture has the place of another.
        if i == 0 { show(15.0, 1) } else { [15.0, 16.0].into_iter().for_each(|x| show(x, 9)) }
        page.segments()
    });
    let sheets = document(VERSION, &[("DLSheet1", "Sheet"), ("DLSheet2", "Sheet")]);
    let segments = [&[settings(VERSION), fonts(VERSION), sheets][..], &one, &two].concat();
    let drawing = open(&file(&segments, &[("RefdFiles/RefdFile_1", b"BM logo".to_vec())]));
    let [first, second] = ["Sheet:1", "Sheet:2"].map(|name| drawing.compile(name));
    assert_eq!((first.pictures.len(), first.skipped), (1, 0));
    assert_eq!((second.pictures.len(), second.skipped), (1, 1));
    assert!(second.pictures[0].corners == first.pictures[0].corners && second.pictures[0].file == b"BM logo");
}
