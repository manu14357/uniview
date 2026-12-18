//! Files made here from the parts of the format that are read.

use super::*;
use crate::container::PACKED;

const CLASS: [u8; 2] = [0xff, 0xff];
const RED: Color = [255, 0, 0, 255];
const BLUE: Color = [0, 0, 255, 255];

/// Joins numbers, texts and bytes as they are in the streams.
#[derive(Default, Clone)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    fn u16(self, value: u16) -> Self {
        self.raw(&value.to_le_bytes())
    }

    fn u32s(self, values: &[u32]) -> Self {
        values.iter().fold(self, |all, value| all.raw(&value.to_le_bytes()))
    }

    fn f64s(self, values: &[f64]) -> Self {
        values.iter().fold(self, |all, value| all.raw(&value.to_le_bytes()))
    }

    fn zeros(self, count: usize) -> Self {
        self.raw(&vec![0; count])
    }

    fn text(self, text: &str) -> Self {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.raw(&[0xff, 0xfe, 0xff, (units.len() / 2) as u8]).raw(&units)
    }

    fn class(self, name: &str) -> Self {
        self.raw(&CLASS).u16(1).u16(name.len() as u16).raw(name.as_bytes())
    }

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

    fn appearance(self, [r, g, b, a]: Color) -> Self {
        let transparency = 1.0 - f64::from(a) / 255.0;
        self.raw(&[r, g, b, 0]).zeros(8).text("").text("Steel").f64s(&[1.0, 1.0, 0.5, 0.3, transparency, 0.0])
    }

    /// What follows the triangles of a face, with its appearance.
    fn after_face(self, slot: impl Fn(Self) -> Self) -> Self {
        slot(self.zeros(5 * 4 + 28 + 3 * 4 + 5 * 4).u32s(&[1, u32::MAX]))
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

/// Deflate data that is not made smaller.
fn stored(data: &[u8]) -> Vec<u8> {
    let blocks = data.chunks(60_000).enumerate().fold(Bytes::default(), |all, (i, part)| {
        let length = part.len() as u16;
        all.raw(&[u8::from((i + 1) * 60_000 >= data.len())]).u16(length).u16(!length).raw(part)
    });
    blocks.0
}

/// Streams in the newer container, packed without getting smaller.
fn block_file(streams: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut file, mut list) = (Bytes::default().zeros(8), Bytes::default());
    for (name, data) in streams {
        let name: Vec<u8> = name.bytes().map(|b| b.rotate_left(4)).collect();
        let packed = Bytes(stored(data));
        let sizes = [packed.0.len() as u32, data.len() as u32];
        let at = file.0.len() as u32 - 8;
        list = list.zeros(10).u16(8).zeros(8).u32s(&sizes).u16(name.len() as u16).zeros(12).u32s(&[at]).raw(&name);
        file = file.zeros(26).u16(name.len() as u16).u16(0).raw(&name).raw(&packed.0);
    }
    let (start, count) = (file.0.len() as u32 - 8, streams.len() as u16);
    file.raw(&list.0).zeros(8).u16(count).u16(count).u32s(&[list.0.len() as u32, start]).u16(0).0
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

/// A compound file with these streams, each in the folder named with it.
fn compound(streams: &[(&str, &str, &[u8])]) -> Vec<u8> {
    const SECTOR: usize = 512;
    const END: u32 = 0xffff_fffe;
    const FREE: u32 = 0xffff_ffff;
    let entry = |name: &str, kind: u8, links: [u32; 3], start: u32, size: usize| {
        let units: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        let raw = Bytes::default().raw(&units).zeros(64 - units.len()).u16(units.len() as u16).raw(&[kind, 1]).u32s(&links).zeros(36);
        raw.u32s(&[start, size as u32, 0]).0
    };
    // Sector 0 is the table, then come the directory and the streams, which
    // are all large enough for sectors of their own.
    let directory = (2 + 2 * streams.len()).div_ceil(4);
    let mut entries = vec![entry("Root Entry", 5, [FREE, FREE, 1], END, 0), entry("ModelStamps", 2, [FREE, 2, FREE], END, 0)];
    let mut table: Vec<u32> = vec![0xffff_fffd];
    table.extend((2..=directory as u32).chain([END]));
    let mut data = Vec::new();
    for (i, (name, folder, stream)) in streams.iter().enumerate() {
        let mut stream = stream.to_vec();
        stream.resize(stream.len().max(4096).next_multiple_of(SECTOR), 0);
        let first = table.len() as u32;
        table.extend((first + 1..first + (stream.len() / SECTOR) as u32).chain([END]));
        let at = entries.len() as u32;
        let next = if i + 1 < streams.len() { at + 2 } else { FREE };
        entries.push(entry(folder, 1, [FREE, next, at + 1], 0, 0));
        entries.push(entry(name, 2, [FREE, FREE, FREE], first, stream.len()));
        data.extend(stream);
    }
    entries.resize(directory * 4, vec![0; 128]);
    assert!(table.len() <= SECTOR / 4);
    table.resize(SECTOR / 4, FREE);
    let header = Bytes::default().raw(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]).zeros(16).u16(0x3e).u16(3).u16(0xfffe).u16(9).u16(6);
    let header = header.zeros(10).u32s(&[1, 1, 0, 4096, END, 0, END, 0, 0]).u32s(&[FREE; 108]);
    let table: Vec<u8> = table.iter().flat_map(|v| v.to_le_bytes()).collect();
    [header.0, table, entries.concat(), data].concat()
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
