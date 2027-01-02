//! Files made here from the parts of the format that are read.

use super::*;
use crate::container::PACKED;
use crate::testing::{block_file, compound, stored, Bytes};

const RED: Color = [255, 0, 0, 255];
const BLUE: Color = [0, 0, 255, 255];

impl Bytes {
    fn table(self, size: u32, kind: u32, values: &[u8]) -> Self {
        self.u32s(&[size, kind, 2, values.len() as u32 / size]).raw(values)
    }

    /// A square of two triangles, with model edges around it.
    fn square(self, x: f32) -> Self {
        let floats = |values: &[[f32; 3]]| values.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        let points = floats(&[[x, 0.0, 0.0], [x + 0.01, 0.0, 0.0], [x, 0.02, 0.0], [x + 0.01, 0.02, 0.0]]);
        let sides: Vec<u8> = [1u32, 5, 6, 0, 7, 8].iter().flat_map(|v| v.to_le_bytes()).collect();
        self.u32s(&[2, 1])
            .table(4, 8, &4u32.to_le_bytes())
            .table(12, 100, &points)
            .table(12, 100, &floats(&[[0.0, 0.0, 1.0]; 4]))
            .table(4, 8, &sides)
            .table(4, 8, &[])
            .table(1, 8, &[])
    }

    fn appearance(self, color: Color) -> Self {
        self.named_appearance("", color)
    }

    fn named_appearance(self, name: &str, [r, g, b, a]: Color) -> Self {
        let transparency = 1.0 - f64::from(a) / 255.0;
        self.raw(&[r, g, b, 0]).zeros(8).text(name).text("Steel").f64s(&[1.0, 1.0, 0.5, 0.3, transparency, 0.0])
    }

    /// What follows the triangles of a face, with its appearance.
    fn after_face(self, slot: impl Fn(Self) -> Self) -> Self {
        slot(self.zeros(5 * 4 + 28 + 3 * 4 + 5 * 4).u32s(&[1, u32::MAX]))
    }

    /// The same with the surface it is on, and what comes after its edges.
    fn after_face_on(self, kind: u32, ends: impl Fn(Self) -> Self, slot: impl Fn(Self) -> Self) -> Self {
        let surface = self.zeros(5 * 4 + 28 + 3 * 4 + 8).u32s(&[17]).f64s(&[0.0, 0.0, -1.0]).u32s(&[kind]).zeros(64).u32s(&[0]).zeros(20).text("moEndFaceSurfIdRep_c,1");
        slot(ends(surface).u32s(&[1, u32::MAX]))
    }

    /// The name and colour of a body, and the colour of its part.
    fn after_body(self, name: &str, slot: impl Fn(Self) -> Self) -> Self {
        slot(self.u32s(&[1, u32::MAX]).class("uoBodyPropInfo_c")).u32s(&[1, 6, 0, 0, 0]).text(name).u32s(&[1, u32::MAX]).u16(0)
    }

    fn first_body(self, bodies: u16, faces: u16) -> Self {
        self.u16(bodies).class("uoTempBodyTessData_c").u16(faces).class("uoTempFaceTessData_c")
    }

    fn use_of(self, path: &str, place: [f64; 3], file: &str) -> Self {
        self.text(path).raw(&[0]).f64s(&place).f64s(&[1.0]).zeros(81).u16(0).text("Default").zeros(12).text("").text(file).zeros(16)
    }
}

fn two_bodies() -> Vec<u8> {
    // Objects: part 3, class of bodies 4, body 5, class of faces 6, face 7,
    // class of appearances 8 and the first one 9.
    let red = |b: Bytes| b.class("moVisualProperties_c").appearance(RED);
    Bytes::default()
        .zeros(64)
        .first_body(2, 2)
        .square(0.0)
        .after_face(red)
        .zeros(40)
        .u16(0x8006)
        .square(1.0)
        .after_face(|b| b.u16(9))
        .after_body("Base", |b| b.u16(0x8008).appearance(BLUE))
        .u16(0x8004)
        .u16(1)
        .u16(0x8006)
        .square(2.0)
        .after_face(|b| b.u16(0))
        .0
}

#[test]
fn reads_faces_colors_and_edges_of_a_part() {
    let file = block_file(&[("_MO_VERSION_9000/History", &[1]), ("_DL_VERSION_9000/Stamp", &[0]), ("Contents/DisplayLists", &two_bodies())]);
    let scene = read(&file).unwrap();
    assert_eq!((&*scene.version, scene.y_up, scene.notes.len()), ("SolidWorks 2016", true, 0));
    assert_eq!(scene.nodes.iter().map(|node| &*node.name).collect::<Vec<_>>(), ["Part", "Base", "Body 2"]);
    let mesh = &scene.meshes[0];
    assert_eq!((mesh.positions.len(), mesh.normals.len(), mesh.positions[7][0]), (8, 8, f64::from(1.01f32) * 1000.0));
    assert_eq!(mesh.triangles, [[0, 1, 2], [2, 1, 3], [4, 5, 6], [6, 5, 7]]);
    // Both faces have the same edges, which are drawn once.
    assert_eq!(mesh.edges.as_ref().unwrap().len(), 4);
    assert_eq!((&*mesh.colors, scene.nodes[1].color), (&[RED; 8][..], None));
    assert_eq!((scene.meshes[1].positions.len(), scene.nodes[2].color), (4, None));
}

#[test]
fn takes_the_color_of_a_body_for_faces_without_one() {
    let data = Bytes::default().zeros(8).first_body(1, 1).square(0.0).after_face(|b| b.u16(0));
    let data = data.after_body("", |b| b.class("moVisualProperties_c").appearance(BLUE));
    let scene = read(&block_file(&[("ModelStamps", &[]), ("_DL_VERSION_9000/Stamp", &[0]), ("Contents/DisplayLists", &data.0)])).unwrap();
    assert_eq!((scene.nodes.len(), scene.nodes[0].color, scene.meshes[0].colors.len()), (1, Some(BLUE), 0));
}

#[test]
fn finds_the_color_of_a_face_after_its_surface() {
    let ends: [fn(Bytes) -> Bytes; 6] = [
        // The places on a thread.
        |b| b.raw(&[1]).table(8, 100, &[0; 80]).raw(&[1]).u32s(&[2]).zeros(4 + 2 * 28),
        |b| b,
        |b| b.u32s(&[1]).zeros(4 + 28),
        |b| b.u16(0).u32s(&[1]).zeros(4 + 28 + 16),
        |b| b.u16(0).u32s(&[0, 0, 169]).zeros(4),
        // A time, which looks like something else.
        |b| b.u16(0).u32s(&[0, 0x01da_47f2, 0x3bf6_07a4, 1]),
    ];
    for (i, ends) in ends.into_iter().enumerate() {
        let data = Bytes::default().zeros(8).first_body(1, 1).square(0.0);
        let data = data.after_face_on(if i == 0 { u32::MAX } else { 4001 }, ends, |b| b.class("moVisualProperties_c").appearance(RED)).after_body("", |b| b.u16(0));
        let scene = read(&block_file(&[("ModelStamps", &[]), ("_DL_VERSION_9000/Stamp", &[0]), ("Contents/DisplayLists", &data.0)])).unwrap();
        assert_eq!(scene.meshes[0].colors, [RED; 4], "case {i}");
    }
}

#[test]
fn counts_what_comes_with_threads() {
    // A second mesh with the picture of the thread, and one of its tables less.
    let thread = |b: Bytes, is_less: bool| {
        let b = b.zeros(8).u32s(&[0]).f64s(&[0.5; 10]).u32s(&[0, 0]).zeros(28);
        let b = b.u32s(&[1]).table(8, 100, &[]).u32s(&[1]).table(12, 100, &[]).table(12, 100, &[]).u32s(&[0]);
        let b = b.u32s(&[1, 20, 2]).table(4, 100, &[0; 8]);
        let b = if is_less { b.u32s(&[0]) } else { b.u32s(&[4, 100, 1, 2]).zeros(8) };
        let b = b.u32s(&[1]).table(4, 8, &4u32.to_le_bytes()).table(12, 100, &[0; 48]).table(12, 100, &[0; 48]);
        b.u32s(&[1]).zeros(72).zeros(8 + 28).u32s(&[4001]).zeros(64).u32s(&[0]).zeros(20).text("").u32s(&[1, u32::MAX])
    };
    for is_less in [false, true] {
        // The classes are 4, 6, 8 and 12, the appearances 9, 11 and 14.
        let data = Bytes::default().zeros(64).first_body(2, 2).square(0.0).after_face(|b| b.class("moVisualProperties_c").appearance(RED));
        let data = thread(data.zeros(40).u16(0x8006).square(1.0), is_less).u16(0x8008).named_appearance("Thread", RED);
        let data = data.after_body("", |b| b.u16(0x8008).appearance(BLUE)).u16(0x8004).u16(1).u16(0x8006);
        let data = data.square(2.0).after_face(|b| b.u16(14));
        let file = block_file(&[("ModelStamps", &[]), ("_DL_VERSION_9000/Stamp", &[0]), ("Contents/DisplayLists", &data.0)]);
        let scene = read(&file).unwrap();
        // The thread has the colour of the body.
        assert_eq!((scene.meshes[0].colors[0], scene.meshes[0].colors[4]), (RED, BLUE));
        assert_eq!(scene.meshes[1].colors, [BLUE; 4]);
    }
}

#[test]
fn counts_parts_that_have_nothing() {
    let bolt = |b: Bytes, slot: &dyn Fn(Bytes) -> Bytes| {
        let b = slot(b.u16(0x8001).text("Bolt-1@Top").raw(&[0]).zeros(24).f64s(&[1.0]).zeros(81));
        b.text("Default").zeros(12).text("").text("Bolt.SLDPRT").zeros(16)
    };
    // The class of parts is 2, those of bodies and faces are 4 and 6. The body
    // has the numbers up to 10, and the appearance of the first use is 13.
    let data = Bytes::default().zeros(6).class("uoTempPartTessData_c").first_body(1, 2).square(0.0).after_face(|b| b.u16(0));
    let data = data.zeros(40).u16(0x8006).square(1.0).after_face(|b| b.u16(0)).after_body("Body", |b| b.u16(0)).zeros(16);
    let data = bolt(data, &|b| b.class("moVisualProperties_c").appearance(RED));
    // This part has nothing. It comes right after a text, which can be a path.
    let data = data.text("Bolt-1@Top").u16(0x8002).zeros(6).u32s(&[7, 7]);
    let data = bolt(bolt(data, &|b| b.u16(0x800c).appearance(BLUE)), &|b| b.u16(16));
    let mut scene = Scene::default();
    let display = display::Display::read(None, Window::whole(data.0.into()), 12000, &mut scene, None);
    assert_eq!(display.uses.iter().map(|one| one.color).collect::<Vec<_>>(), [Some(RED), Some(BLUE), Some(BLUE)]);
}

#[test]
fn reads_the_models_of_a_drawing() {
    let model = |b: Bytes, path: &str| b.u32s(&[1]).text(path).u16(0).u32s(&[1]).u16(1);
    let light = |b: Bytes| b.class("moAmbientLight_c").zeros(90);
    let data = light(model(Bytes::default().zeros(40).text("Bolt.sldprt"), "C:\\w\\Top.SLDASM"));
    let data = data
        .use_of("Bolt-1@Top", [0.001, 0.0, 0.0], "C:\\w\\Bolt.SLDPRT")
        .first_body(1, 1)
        .square(0.0)
        .after_face(|b| b.class("moVisualProperties_c").appearance(RED))
        .after_body("Body", |b| b.u16(0))
        .use_of("Bolt-2@Top", [0.005, 0.0, 0.0], "C:\\w\\Bolt.SLDPRT")
        .zeros(40);
    // The classes were 25 and 27 there, and the appearance had the number 30.
    let data = model(data, "C:\\w\\Nut.SLDPRT").u16(0x8016).zeros(90).u16(1).u16(0x8000 | 25).u16(1).u16(0x8000 | 27);
    let data = data.square(1.0).after_face(|b| b.u16(30)).zeros(60);
    // This one has the light of the first model.
    let data = model(data, "C:\\w\\Pin.SLDPRT").u16(23).zeros(90).u16(1).u16(0x8000 | 25).u16(1).u16(0x8000 | 27);
    let data = data.square(2.0).after_face(|b| b.u16(30)).zeros(60);
    // An imported one has no path. Empty texts are also elsewhere.
    let data = model(data.text("").u16(0).u32s(&[1]).u16(3).zeros(9), "").u16(0x8016).zeros(90).u16(1).u16(0x8000 | 25).u16(1).u16(0x8000 | 27);
    let data = data.square(3.0).after_face(|b| b.u16(30)).zeros(60);
    // Triangles are in the same data, also in versions where parts have them elsewhere.
    for version in [12000, 17000] {
        let [assembly, part, other, imported] = &shaded::models(&data.0, 0, version)[..] else { panic!("not four models") };
        assert_eq!((imported.nodes.len(), imported.meshes[0].positions[0][0]), (1, 3000.0));
        assert_eq!((other.nodes.len(), other.meshes[0].positions[0][0]), (1, 2000.0));
        assert_eq!((assembly.meshes.len(), &*assembly.meshes[0].colors), (1, &[RED; 4][..]));
        let places: Vec<_> = assembly.nodes.iter().map(|node| (node.placement[0][3], &*node.meshes)).collect();
        assert_eq!(places, [(1.0, &[0][..]), (5.0, &[0])]);
        assert_eq!((part.nodes.len(), part.meshes[0].positions[0][0]), (1, 1000.0));
        assert_eq!(part.meshes[0].colors, [RED; 4]);
    }
    assert!(shaded::models(&data.0, data.0.len() + 9, 12000).is_empty());
}

#[test]
fn says_why_a_file_is_not_shown() {
    let error = |streams: &[(&str, &[u8])]| read(&block_file(streams)).unwrap_err();
    assert_eq!(read(b"not a file").unwrap_err(), NOT_SOLIDWORKS);
    assert_eq!(error(&[("Other", b"x")]), NOT_SOLIDWORKS);
    assert_eq!(error(&[("ModelStamps", b"x")]), NO_BODY);
    assert_eq!(error(&[("ModelStamps", b"x"), ("DrawingViews/1", b"x")]), DRAWING);
    assert_eq!(error(&[("ModelStamps", b"x"), ("Contents/DisplayLists", &[0; 99])]), NO_BODY);
    // Only one of two faces is there, and there is no exact shape either.
    let data = Bytes::default().first_body(1, 2).square(0.0);
    assert_eq!(error(&[("ModelStamps", b"x"), ("Contents/DisplayLists", &data.0)]), NO_BODY);
    assert_eq!(error(&[("ModelStamps", b"x"), ("Contents/Config-0-Partition", b"not packed")]), exact::OLD);
    let broken = partition(&[b"PS\0\0 TRANSMIT FILE (partition) **PART1;"]);
    assert_eq!(error(&[("ModelStamps", b"x"), ("Contents/Config-0-Partition", &broken)]), exact::DAMAGED);
}

/// The box with a hole of the Parasolid reader, as text.
const BOX: &[u8] = include_bytes!("../../../parasolid/rust/assets/warm-up.x_t");

/// Parasolid streams as SolidWorks keeps them: each with its length, the mark
/// of packed data and frames of zlib data.
fn partition(streams: &[&[u8]]) -> Vec<u8> {
    streams.iter().fold(Bytes::default().u32s(&[7]), |all, stream| {
        let zlib = Bytes::default().raw(&[0x78, 0x01]).raw(&stored(stream)).zeros(4);
        let frames = Bytes::default().u32s(&[stream.len() as u32, zlib.0.len() as u32]).raw(&zlib.0).zeros(8);
        all.u32s(&[(PACKED.len() + frames.0.len()) as u32]).raw(&PACKED).raw(&frames.0)
    }).0
}

/// A part of SolidWorks 2016 without a display mesh: the box is in the
/// partition of configuration 1 or among its imported bodies.
fn exact_part(imported: bool) -> Vec<u8> {
    let deltas: &[u8] = b"PS\0\0 TRANSMIT FILE (deltas)";
    let features = r#"<swConfigurationList><swConfiguration swID="0" swName="A"/><swConfiguration swID="1" swMostRecentConfiguration="YES"/></swConfigurationList>"#;
    let (in_partition, local): (&[&[u8]], &[&[u8]]) = if imported { (&[], &[BOX, BOX]) } else { (&[BOX, deltas], &[]) };
    block_file(&[
        ("ModelStamps", &[]),
        ("_DL_VERSION_9000/Stamp", &[0]),
        ("swXmlContents/Features", features.as_bytes()),
        ("Contents/Config-0-Partition", &partition(&[BOX])),
        ("Contents/Config-1-Partition", &partition(in_partition)),
        ("Config-1-FeatureBodies/LocalBodies", &partition(local)),
    ])
}

#[test]
fn meshes_the_exact_shape_of_parts_without_a_display_mesh() {
    let scene = read(&exact_part(false)).unwrap();
    assert_eq!((&*scene.version, scene.y_up, scene.nodes.len(), scene.meshes.len()), ("SolidWorks 2016", true, 1, 1));
    assert_eq!((&*scene.nodes[0].name, &scene.nodes[0].meshes), ("Part", &vec![0]));
    // The box is 40 mm wide, with a hole.
    let mesh = &scene.meshes[0];
    let widest = mesh.positions.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - mesh.positions.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
    assert!((widest - 40.0).abs() < 1e-6 && mesh.triangles.len() > 20, "{widest}");
    // Bodies brought in from other files, each in a stream of its own.
    let scene = read(&exact_part(true)).unwrap();
    assert_eq!((scene.nodes.len(), scene.meshes.len()), (3, 2));
    assert_eq!(scene.nodes[1..].iter().map(|node| node.parent).collect::<Vec<_>>(), [Some(0), Some(0)]);
    // A compound file has the same streams in folders.
    let compound = compound(&[("Config-1-Partition", "Contents", &partition(&[])), ("LocalBodies", "Config-1-FeatureBodies", &partition(&[BOX]))]);
    assert_eq!(read(&compound).unwrap().meshes.len(), 1);
}

#[test]
fn reads_files_from_before_2007() {
    let old = |stream: &[u8]| {
        let packed = explode::literals(stream);
        Bytes::default().u32s(&[packed.len() as u32]).raw(&packed).0
    };
    let parts = [old(BOX), old(b"PS\0\0 TRANSMIT FILE (deltas)")].concat();
    let scene = read(&compound(&[("Config-0-Partition", "Contents", &parts)])).unwrap();
    assert_eq!((scene.nodes.len(), scene.meshes.len()), (1, 1));
    let display = compound(&[("DisplayLists__Zip", "Contents", &explode::literals(&two_bodies()))]);
    assert_eq!(read(&display).unwrap().meshes.len(), 2);
    let damaged = [old(BOX), old(&BOX[..BOX.len() / 2])].map(|data| compound(&[("Config-0-Partition", "Contents", &data[..data.len() / 2])]));
    assert!(damaged.iter().all(|file| read(file).is_err()));
}

/// The sketch of a part as drawing commands: a line, a dimension that is not
/// known, a circle and a curve.
fn sketch(version: u32) -> Vec<u8> {
    let style = |b: Bytes| b.u32s(&[78, 12, 0]).u16(1).zeros(4).u32s(&[u32::MAX, 0]).text("CONTINUOUS");
    let list = Bytes::default().zeros(40).u16(12).u32s(&[0x3c, 9, 5, 5]).zeros(if version < 7000 { 22 } else { 26 });
    let note = list.u32s(&[48, 29, 200, 1, 1, 0, 0, 0, 0, 1, 0]).text("").u32s(&[80, 4]).f64s(&[9.0; 6]).raw(&[0]).u32s(&[36, 30]).zeros(28);
    let line = style(note).u32s(&[80, 4]).f64s(&[0.0, 0.0, 0.0, 0.0, 0.01, 0.0]).raw(&[0]);
    let circle = style(line.u32s(&[99, 77]).zeros(50)).u32s(&[160, 2]).f64s(&[0.01, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]).zeros(4);
    let curve = style(circle).u32s(&[112, 5, 3]).f64s(&[0.0, 0.0, 0.0, 0.01, 0.0, 0.0, 0.02, 0.01, 0.005]);
    // Newer ones have one more number after a curve.
    style(curve.zeros(if version < 7000 { 0 } else { 4 })).u32s(&[56, 1]).f64s(&[0.0; 3]).zeros(8).zeros(99).0
}

#[test]
fn shows_the_sketches_of_a_part_without_bodies() {
    for version in [6000, 11000] {
        let name = format!("_DL_VERSION_{version}/Stamp");
        let file = |config: &[u8]| block_file(&[("ModelStamps", &[]), (&name, &[0]), ("Contents/Config-0", config), ("Contents/DisplayLists", &sketch(version))]);
        let scene = read(&file(&Bytes::default().class("moPart_c").0)).unwrap();
        assert_eq!((scene.nodes.len(), &*scene.nodes[0].name, scene.notes.len()), (1, "Sketches", 1));
        let [line, circle, curve] = &scene.meshes[0].edges.as_ref().unwrap()[..] else { panic!() };
        assert_eq!(line, &[[0.0; 3], [0.0, 10.0, 0.0]]);
        assert!(circle.len() > 50 && circle.iter().all(|p| (p[0].hypot(p[1]) - 10.0).abs() < 1e-9));
        assert_eq!(curve, &[[0.0; 3], [10.0, 0.0, 0.0], [20.0, 10.0, 5.0]]);
        assert_eq!(read(&file(&Bytes::default().class("moAssembly_c").0)).unwrap_err(), NO_PARTS);
    }
    // Wherever it is damaged, it ends without a panic.
    let whole = sketch(11000);
    for at in 0..whole.len() {
        sketches::lines(&whole[..at], 11000);
        let mut damaged = whole.clone();
        damaged[at] = 0xff;
        sketches::lines(&damaged, 11000);
    }
}

#[test]
fn shows_an_assembly_whose_only_part_is_suppressed() {
    let tree = r#"<swModel id="6"><swReference swName="Bolt" swReferenceNumber="1" swModelRef="4" swSuppressed="YES"/></swModel><swConfiguration swModelRef="6"/>"#;
    let data = Bytes::default().zeros(8).use_of("Bolt-1@Top", [0.0; 3], "C:\\w\\Bolt.SLDPRT").first_body(1, 1).square(0.0).after_face(|b| b.u16(0)).zeros(200);
    let file = block_file(&[("ModelStamps", &[]), ("_DL_VERSION_9000/Stamp", &[0]), ("swXmlContents/COMPINSTANCETREE", tree.as_bytes()), ("Contents/DisplayLists", &data.0)]);
    let scene = read(&file).unwrap();
    assert_eq!((scene.meshes.len(), &*scene.nodes[1].name, scene.nodes[1].missing.as_ref()), (1, "Bolt-1", None));
}

const TREE: &str = r#"<swFile id="1" swPath="a.sldasm"/><swFile id="2" swPath="C:\w\Bolt.SLDPRT"/><swFile id="3" swPath="C:\w\Nut.SLDPRT"/>
    <swModel id="4" swFileRef="2"/><swModel id="5" swFileRef="3"/><swModel id="6" swFileRef="1">
    <swReference id="7" swName="Bolt" swReferenceNumber="1" swModelRef="4" swConfigurationName="Default" swTransform="1 0 0 0 0 1 0 0 0 0 1 0 0.001 0 0 1"/>
    <swReference id="8" swName="Bolt" swReferenceNumber="2" swModelRef="4" swConfigurationName="Default" swHidden="YES" swTransform="1 0 0 0 0 1 0 0 0 0 1 0 0.002 0 0 1"/>
    <swReference id="9" swName="Nut" swReferenceNumber="1" swModelRef="5" swConfigurationName="Default" swTransform="1 0 0 0 0 1 0 0 0 0 1 0 0.003 0 0 1"/>
    </swModel><swConfiguration id="10" swMostRecentConfiguration="YES" swModelRef="6" swName="Default"/>"#;

#[test]
fn shows_the_parts_an_assembly_keeps_and_names_the_others() {
    let data = Bytes::default()
        .use_of("Bolt-1@Top", [0.001, 0.0, 0.0], "C:\\w\\Bolt.SLDPRT")
        .first_body(1, 1)
        .square(0.0)
        .after_face(|b| b.class("moVisualProperties_c").appearance(RED))
        .after_body("Body", |b| b.u16(0))
        .zeros(16)
        .use_of("Bolt-2@Top", [0.005, 0.0, 0.0], "C:\\w\\Bolt.SLDPRT")
        .use_of("Nut-1@Top", [0.003, 0.0, 0.0], "C:\\w\\Nut.SLDPRT");
    let streams: [(&str, &[u8]); 4] = [
        ("ModelStamps", &[]),
        ("_DL_VERSION_12000/Stamp", &[0]),
        ("Contents/DisplayLists", &data.0),
        ("swXmlContents/COMPINSTANCETREE", TREE.as_bytes()),
    ];
    let scene = read(&block_file(&streams)).unwrap();
    let [_, first, second, nut] = &scene.nodes[..] else { panic!("{:?}", scene.nodes.len()) };
    assert_eq!((&*first.name, &first.meshes, first.placement[0][3], first.visible), ("Bolt-1", &vec![0], 1.0, true));
    // The display is newer than the list.
    assert_eq!((&second.meshes, second.placement[0][3], second.visible), (&vec![0], 5.0, false));
    assert_eq!((nut.missing.as_deref(), nut.meshes.len()), (Some("Nut.SLDPRT"), 0));
    assert_eq!((scene.meshes.len(), &*scene.meshes[0].colors), (1, &[RED; 4][..]));
    // Without the list, the display has names and places as well.
    let data = data.raw(b"uoTempAssemblySHDData_c");
    let file = block_file(&[
        ("ModelStamps", &[]),
        ("_DL_VERSION_7000/Stamp", &[0]),
        ("Contents/DisplayLists", &[b"uoTempAssemblySHDData_c", &*data.0].concat()),
    ]);
    let names: Vec<_> = read(&file).unwrap().nodes.into_iter().map(|node| node.name).collect();
    assert_eq!(names, ["Assembly", "Bolt-1", "Bolt-2", "Nut-1"]);
}

#[test]
fn shows_a_part_that_is_missing_in_the_list_but_not_a_suppressed_one() {
    let part = |data: Bytes, path: &str, file: &str, x| data.use_of(path, [0.0; 3], file).first_body(1, 1).square(x).after_face(|b| b.u16(0)).after_body("Body", |b| b.u16(0)).zeros(16);
    let data = part(Bytes::default(), "Bolt-1@Top", "C:\\w\\Bolt.SLDPRT", 0.0);
    let data = part(part(data, "Pin-1@Top", "C:\\w\\Pin.SLDPRT", 1.0), "Nut-1@Top", "C:\\w\\Nut.SLDPRT", 2.0);
    let tree = TREE.replace(r#"swName="Nut""#, r#"swSuppressed="YES" swName="Nut""#).replace(r#"swReferenceNumber="2""#, r#"swReferenceNumber="2" swSuppressed="YES""#);
    let file = block_file(&[("ModelStamps", &[]), ("_DL_VERSION_12000/Stamp", &[0]), ("Contents/DisplayLists", &data.0), ("swXmlContents/COMPINSTANCETREE", tree.as_bytes())]);
    let names: Vec<_> = read(&file).unwrap().nodes.into_iter().map(|node| node.name).collect();
    assert_eq!(names, ["Assembly", "Bolt-1", "Pin-1"]);
}

/// An assembly of SolidWorks 2019 with this display data.
fn assembly(data: &Bytes) -> Scene {
    let streams: [(&str, &[u8]); 4] = [
        ("ModelStamps", &[]),
        ("_DL_VERSION_12000/Stamp", &[0]),
        ("Contents/DisplayLists", &data.0),
        ("swXmlContents/COMPINSTANCETREE", TREE.as_bytes()),
    ];
    read(&block_file(&streams)).unwrap()
}

#[test]
fn a_wrong_count_of_bodies_does_not_take_those_of_the_next_part() {
    let part = |data: Bytes, count, x| data.first_body(count, 1).square(x).after_face(|b| b.u16(0)).after_body("Body", |b| b.u16(0)).zeros(16);
    let data = part(Bytes::default().use_of("Bolt-1@Top", [0.0; 3], "C:\\w\\Bolt.SLDPRT"), 3, 0.0);
    let scene = assembly(&part(data.use_of("Nut-1@Top", [0.0; 3], "C:\\w\\Nut.SLDPRT"), 1, 1.0));
    assert_eq!((&scene.nodes[1].meshes, &scene.nodes[3].meshes), (&vec![0], &vec![1]));
    assert_eq!((scene.meshes[0].positions[0][0], scene.meshes[1].positions[0][0]), (0.0, 1000.0));
}

#[test]
fn keeps_a_body_when_some_of_its_faces_have_no_triangles() {
    let part = |data: Bytes, faces, x| data.first_body(1, faces).square(x).after_face(|b| b.u16(0)).after_body("Body", |b| b.u16(0)).zeros(16);
    let data = part(Bytes::default().use_of("Bolt-1@Top", [0.0; 3], "C:\\w\\Bolt.SLDPRT"), 3, 0.0);
    let scene = assembly(&part(data.use_of("Nut-1@Top", [0.0; 3], "C:\\w\\Nut.SLDPRT"), 1, 1.0));
    assert_eq!((&scene.nodes[1].meshes, &scene.nodes[3].meshes), (&vec![0], &vec![1]));
    assert_eq!((scene.meshes[0].triangles.len(), scene.meshes[1].triangles.len()), (2, 2));
}

#[test]
fn finds_a_part_whose_first_body_is_hidden() {
    let shape = |b: Bytes, x| b.square(x).after_face(|b| b.u16(0));
    // The classes of parts, bodies, faces and properties are 2, 4, 6 and 8.
    let data = Bytes::default().zeros(6).class("uoTempPartTessData_c").first_body(1, 2);
    let data = shape(shape(data, 0.0).zeros(40).u16(0x8006), 1.0).after_body("Body", |b| b.u16(0)).zeros(16);
    for zeros in [12, 16] {
        // Of two bodies, the first has six faces but no triangles.
        let data = data.clone().use_of("Bolt-1@Top", [0.0; 3], "C:\\w\\Bolt.SLDPRT").text("State 1").u16(0x8002).u16(2);
        let data = data.u16(0x8004).u16(6).zeros(zeros).u32s(&[0x74, 0, 1, u32::MAX]).u16(0x8008).u16(0).u32s(&[0, 6, 1, 0, 0]).text("Old").zeros(4);
        let data = shape(data.u16(0x8004).u16(1).u16(0x8006), 2.0).zeros(60);
        let mut scene = Scene::default();
        let display = display::Display::read(None, Window::whole(data.0.into()), 12000, &mut scene, None);
        let part = &display.parts[display.uses[0].part.unwrap()];
        let [(mesh, _)] = part.meshes.as_deref().unwrap() else { panic!("not one body") };
        assert_eq!(scene.meshes[*mesh as usize].positions[0][0], 2000.0);
    }
}

#[test]
fn reads_a_large_part_in_several_steps() {
    // The last table of a face is not used, so it can have any size.
    let filled = |data: Bytes, x| {
        let mut data = data.square(x);
        data.0.truncate(data.0.len() - 16);
        data.table(1, 8, &vec![0; 20 << 20])
    };
    for color in [Some(RED), None] {
        let first = |b: Bytes| color.map_or_else(|| b.clone().u16(0), |color| b.clone().class("moVisualProperties_c").appearance(color));
        let data = Bytes::default().use_of("Bolt-1@Top", [0.0; 3], "C:\\w\\Bolt.SLDPRT").first_body(4, 1);
        let mut data = filled(data, 0.0).after_face(|b| b.u16(0)).after_body("Body", first);
        for x in [1.0, 2.0, 3.0] {
            data = filled(data.u16(0x8004).u16(1).u16(0x8006), x).after_face(|b| b.u16(0)).after_body("Body", |b| b.u16(0));
        }
        // The colour of the part comes after the last body.
        data.0.truncate(data.0.len() - 2);
        let data = data.class("moVisualProperties_c").appearance(BLUE).zeros(16);
        let scene = assembly(&data.use_of("Bolt-2@Top", [0.0; 3], "C:\\w\\Bolt.SLDPRT").zeros(9000));
        assert_eq!((&scene.nodes[1].meshes, &scene.nodes[2].meshes), (&vec![0, 1, 2, 3], &vec![0, 1, 2, 3]));
        assert!(scene.meshes.iter().zip([0.0, 1000.0, 2000.0, 3000.0]).all(|(mesh, x)| mesh.positions[0][0] == x));
        let colors: Vec<_> = scene.meshes.iter().map(|mesh| mesh.colors.first().copied()).collect();
        match color {
            Some(color) => assert_eq!((colors, scene.nodes[1].color), (vec![Some(color), Some(BLUE), Some(BLUE), Some(BLUE)], None)),
            None => assert_eq!((colors, scene.nodes[1].color), (vec![None; 4], Some(BLUE))),
        }
    }
}

#[test]
fn reads_triangles_from_streams_of_their_own() {
    let key = [7, 7, 7, 7, 1, 0, 0, 0];
    let faces = Bytes::default().zeros(4).raw(&key).u32s(&[2]).square(0.0).zeros(20).square(1.0);
    let name = "000-000-001";
    let entry = |path: &str, shared: [u8; 8], stream: &str| {
        Bytes::default().u32s(&[0]).text(path).zeros(12).raw(&shared).raw(&key).text(stream).u32s(&[0, 0]).0
    };
    let directory = Bytes::default().u32s(&[2, 1, 2]).raw(&entry("Bolt-1@Top", [0; 8], name)).raw(&entry("Bolt-2@Top", key, ""));
    let listed = |b: Bytes| b.u32s(&[0, 1, 1, 0, 0, 0]).text("").u32s(&[0, 0]);
    let data = Bytes::default().use_of("Bolt-1@Top", [0.001, 0.0, 0.0], "C:\\w\\Bolt.SLDPRT").u16(0x8003).first_body(1, 2);
    let data = listed(listed(data).u16(0x8006)).after_body("Body", |b| b.class("moVisualProperties_c").appearance(BLUE)).zeros(16);
    let data = data.use_of("Bolt-2@Top", [0.002, 0.0, 0.0], "C:\\w\\Bolt.SLDPRT");
    let scene = read(&block_file(&[
        ("ModelStamps", &[]),
        ("_DL_VERSION_17000/Stamp", &[0]),
        ("Contents/DisplayLists", &data.0),
        ("FaceTessellations/Directory", &directory.0),
        (&format!("FaceTessellations/{name}"), &faces.0),
        ("swXmlContents/COMPINSTANCETREE", TREE.as_bytes()),
    ]))
    .unwrap();
    assert_eq!((scene.meshes.len(), scene.meshes[0].triangles.len()), (1, 4));
    assert_eq!((&scene.nodes[1].meshes, &scene.nodes[2].meshes), (&vec![0], &vec![0]));
    assert_eq!((scene.nodes[1].color, scene.nodes[2].color), (Some(BLUE), Some(BLUE)));
    assert_eq!(scene.version, "SolidWorks 2024");
}

#[test]
fn opens_the_warm_up_files() {
    let scene = read(include_bytes!("../assets/warm-up.sldasm")).unwrap();
    assert!(scene.meshes.len() > 1 && scene.meshes.iter().all(|mesh| mesh.triangles.len() > 50));
    // The second is a part without a display mesh.
    let file = exact_part(false);
    if std::env::var_os("WRITE_WARM_UP").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up-exact.sldprt"), &file).expect("written");
    }
    assert_eq!(&file[..], include_bytes!("../assets/warm-up-exact.sldprt"));
}

#[test]
fn survives_damaged_files() {
    let part = block_file(&[("ModelStamps", &[]), ("_DL_VERSION_9000/Stamp", &[0]), ("Contents/DisplayLists", &two_bodies())]);
    let mut damaged = part.clone();
    for at in 0..part.len() {
        let _ = read(&part[..at]);
        for value in [0, 1, 0x7f, 0x80, 0xff] {
            damaged[at] = value;
            let _ = read(&damaged);
        }
        damaged[at] = part[at];
    }
}

#[test]
fn asks_for_the_parts_of_an_assembly_without_a_mesh() {
    use crate::parts::tests::{assembly, FILES};
    let scene = read(&compound(&[("Config-0", "Contents", &assembly(FILES))])).unwrap();
    let nodes: Vec<_> = scene.nodes.iter().map(|node| (&*node.name, node.missing.as_deref())).collect();
    assert_eq!(nodes, [("clamp", None), ("pin-1", Some("pin.sldprt")), ("pin-1", Some("pin.sldprt")), ("plate-1", Some("plate.sldprt"))]);
    // Without that list there is nothing to show.
    assert_eq!(read(&compound(&[("Config-0", "Contents", &assembly([0; 3]))])).err(), Some(UNKNOWN_PARTS));
}
