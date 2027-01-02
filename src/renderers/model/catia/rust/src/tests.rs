//! Reads files that are put together here, byte by byte.

use uniview_model::Node;

use crate::{read, NOTHING, NOT_CATIA, NO_BODY, NO_COMPONENTS, NO_MESH};

const BLUE: [u8; 4] = [10, 20, 200, 255];

/// Every stream is cut into two pieces with a byte between them.
fn container(streams: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut data = [b"V5_CFV2\0".as_slice(), &[0; 8]].concat();
    let mut directory = b"CATIA_V5 CB0001\0\x01\x01".to_vec();
    let number = |value: usize| (value as u32).to_be_bytes();
    for (name, stream) in streams {
        directory.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        directory.extend([0; 3]);
        let mut entry = [0; 0x54];
        entry[0xc..0x10].copy_from_slice(&number(stream.len()));
        entry[0x50..].copy_from_slice(&number(2));
        directory.extend(entry);
        let mut start = 0;
        for piece in [&stream[..stream.len() / 2], &stream[stream.len() / 2..]] {
            for value in [data.len(), piece.len(), piece.len(), start, 0] {
                directory.extend(number(value));
            }
            data.extend(piece);
            data.push(b'.');
            start += piece.len();
        }
    }
    let start = data.len();
    data[8..12].copy_from_slice(&number(start));
    data[12..16].copy_from_slice(&number(directory.len()));
    data.extend(directory);
    data
}

fn long(value: usize) -> [u8; 4] {
    (value as u32).to_le_bytes()
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

/// What all elements start with, up to the number of their feature.
fn head(id: usize) -> Vec<u8> {
    [&[0, 0x30, 4, 4, 0xfd, 0xff, 0, 0, 0, 1, 0][..], &floats(&[1.0, 0.0, 0.0, 0.0, 0.0]), &long(id)].concat()
}

fn group(id: usize, elements: &[Vec<u8>]) -> Vec<u8> {
    let inside: Vec<u8> = elements.iter().flat_map(|element| [&[0], &element[..]].concat()).collect();
    [&[0x62][..], &head(id), &[0xff, 3, 1, 0, 0, 0xff], &long(elements.len()), &inside].concat()
}

fn body(content: &[u8]) -> Vec<u8> {
    let content = [&head(0)[..], &[0xff, 0xff, 2, 0], content].concat();
    [&[0x95, 0xff][..], &long(content.len() + 4), &content].concat()
}

/// A flat square, and a strip of two triangles next to it that is round.
fn square_and_strip() -> Vec<u8> {
    let style = [0x30, 4, 4, 0xff, BLUE[3], BLUE[2], BLUE[1], BLUE[0]];
    body(
        &[
            // Six points with normals.
            &[1, 6, 6, 0, 0, 0, 0][..],
            // The second point has a new z, the third a new y and z, the
            // fifth is like the fourth.
            &[0b00_11_10_00, 0b00_01, 12],
            &floats(&[0.0, 0.0, 0.0, 2.0, 5.0, 2.0, 0.0, 5.0, 0.0, 3.0, 5.0, 0.0]),
            // One normal has two numbers, and the others are along an axis.
            &[2, 0, 0, 0, 0, 0x64, 0xba, 0x66],
            &floats(&[0.1]),
            &[0, 2],
            // A fan around the first point, with its normal.
            &[2, 0x0a, 2, 1, 0x4c, 1, 4],
            &floats(&[-1.0, 0.0, 0.0]),
            &[4, 0, 1, 2, 3],
            &[1, 0x42, 1, 4, 4, 0, 3, 1, 5],
            &style,
            &style,
            // Two sharp edges with one style, one with points of its own.
            &[1, 1, 2, 2, 3, 0, 1, 2, 3, 2, 1],
            &floats(&[9.0, 0.0, 0.0, 9.0, 1.0, 0.0]),
            &style,
            &[0],
        ]
        .concat(),
    )
}

fn block(kind: u8, content: &[u8]) -> Vec<u8> {
    [&[0x7c, kind][..], &long(content.len() + 6), content].concat()
}

struct Object<'a> {
    id: usize,
    class: u8,
    name: u8,
    values: Vec<u8>,
    links: &'a [u8],
    relations: Vec<u8>,
}

/// Puts objects into a stream. Their texts are places in `texts`, plus 0x34.
/// `looks` says how each object looks.
fn graph(texts: &[&str], objects: &[Object], looks: &[u8]) -> Vec<u8> {
    let object = |object: &Object| {
        let class = [&[0, 0, object.class, object.name, 0xea][..], &long(object.id)].concat();
        block(5, &[&[0][..], &block(6, &class), &block(7, &object.values)].concat())
    };
    let links = |object: &Object| block(9, &[object.links, &block(10, &object.relations)].concat());
    let list: Vec<u8> = texts.iter().flat_map(|text| [&[text.len() as u8 + 1], text.as_bytes()].concat()).collect();
    let list = [&[0x80 + texts.len() as u8][..], &list].concat();
    [
        b"|\x05 is not always an object".to_vec(),
        objects.iter().flat_map(object).collect(),
        vec![0xde],
        block(8, &objects.iter().flat_map(links).collect::<Vec<_>>()),
        block(11, looks),
        vec![0xfe],
        block(2, &list),
    ]
    .concat()
}

fn part(display: Vec<u8>) -> Vec<u8> {
    let texts = ["MechanicalPart", "Bracket", "HybridBody", "", "MMAlias", "GSMTool", "Ribs"];
    let object = |id, class, name, values: &[u8]| Object { id, class, name, values: values.to_vec(), links: &[], relations: vec![0xfe] };
    let features = graph(
        &texts,
        &[object(2, 0x34, 0x35, &[0]), object(3, 0x36, 0x36, &[0]), object(4, 0x39, 0x39, &[1, 0x38, 0x81, 0x37, 0x3a, 0xfe])],
        &[0x81; 3],
    );
    let inner = container(&[("SurfacicReps", vec![1, 2]), ("MainDataStream", display)]);
    container(&[("CATPrtCont", features), ("Display", inner)])
}

fn names(nodes: &[Node]) -> Vec<(&str, Option<u32>)> {
    nodes.iter().map(|node| (node.name.as_str(), node.parent)).collect()
}

#[test]
fn opens_a_part() {
    let display = group(2, &[group(3, &[group(90, &[square_and_strip()])]), group(4, &[square_and_strip(), square_and_strip()])]);
    let scene = read(&part(display)).unwrap();
    let expected = [("Bracket", None), ("PartBody", Some(0)), ("Ribs", Some(0)), ("Shape 1", Some(2)), ("Shape 2", Some(2))];
    assert_eq!(names(&scene.nodes), expected);
    assert_eq!(scene.nodes.iter().map(|node| node.meshes.len()).collect::<Vec<_>>(), [0, 1, 0, 1, 1]);
    assert!(scene.notes.is_empty());

    let mesh = &scene.meshes[0];
    // The two faces share no points, as one of them is flat.
    assert_eq!(mesh.positions[..4], [[0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 5.0, 2.0], [0.0, 5.0, 0.0]]);
    assert_eq!(mesh.triangles, [[0, 1, 2], [0, 2, 3], [4, 5, 6], [6, 5, 7]]);
    assert_eq!(mesh.normals[..4], [[-1.0, 0.0, 0.0]; 4]);
    assert_eq!(mesh.colors, [BLUE; 8]);
    let edges = mesh.edges.as_ref().unwrap();
    assert_eq!(edges.len(), 2);
    assert_eq!(edges[1], [[9.0, 0.0, 0.0], [9.0, 1.0, 0.0]]);
}

#[test]
fn uses_the_normals_of_points() {
    let shape = |codes: [u8; 2]| {
        let points: Vec<f32> = (0..9u8).map(f32::from).collect();
        let content = [&[1, 3, 3, 0, 0, 0, 1][..], &floats(&points), &[2], &19661i16.to_le_bytes(), &(-26213i16).to_le_bytes(), &codes];
        let face = [&floats(&[0.1])[..], &[0, 1, 2, 0x0a, 1, 1, 0x41, 1, 3, 0, 1, 2, 0x30, 4, 4, 0xff, 255, 0, 0, 0, 0]].concat();
        read(&part(group(2, &[body(&[&content.concat()[..], &face].concat())])))
    };
    let mesh = shape([0x93, 0x0a]).unwrap().meshes.remove(0);
    let rounded: Vec<_> = mesh.normals.iter().map(|normal| normal.map(|number| (number * 10.0).round() as i32)).collect();
    assert_eq!(rounded, [[6, 0, -8], [0, -10, 0], [0, 0, 10]]);
    assert_eq!(shape([0x9f, 0x0a]).unwrap_err(), NO_MESH, "there is no kind 15");
}

#[test]
fn finds_bodies_behind_what_it_does_not_know() {
    let mut display = group(2, &[vec![7, 7, 7], square_and_strip()]);
    assert_eq!(read(&part(display.clone())).unwrap().meshes.len(), 1);
    // The group now says that it has no elements.
    let at = display.windows(6).position(|bytes| bytes == [0, 0, 0xff, 2, 0, 0]).unwrap();
    display[at + 3] = 0;
    assert_eq!(read(&part(display)).unwrap_err(), NO_BODY);
}

#[test]
fn opens_an_assembly() {
    const DOCUMENT: [u8; 16] = *b"0123456789abcdef";
    let texts = ["ASMPRODUCT", "Cart", "_PartNumber", "", "_Component", "_BagRepsList", "_InstanceName", "Wheel.1", "Frame", "_Position", "VPGlobal"];
    let in_file = [&[0x14, 0, 0xe5][..], &long(18), &[0x11, 3], &DOCUMENT].concat();
    let turned = [0xe8, 0xe7, 0xe8, 0xe9, 0xe8, 0xe8, 0xe8, 0xe8, 0xe7, 0xe6];
    let position = [&[0x3d, 0x81, 0x37][..], &turned, &12.5f64.to_le_bytes(), &[0xe8, 0xe9, 0xfe]].concat();
    let object = |id, name, values: &[u8], links, relations: &[u8]| Object { id, class: 0x34, name, values: values.to_vec(), links, relations: relations.to_vec() };
    let data = graph(
        &texts,
        &[
            // A product with two components: 30 in a file, and 50 in this one.
            object(2, 0x35, &[0x36, 0x37, 0x35, 0xfe], &[1, 0x82], &[0x38, 0x83, 0x81, 0x9f, 0x81, 0xb3, 0x81, 0xfe]),
            object(30, 0x34, &[0x3a, 0x37, 0x3b, 0xfe], &in_file, &[0x39, 0x82, 0x81, 0xa9, 0x81, 0xfe]),
            object(40, 0x34, &position, &[0x12], &[0xfe]),
            object(50, 0x34, &[0x3a, 0x37, 0x3c, 0xfe], &[0x14, 0, 0xbd], &[0xfe]),
            object(60, 0x3c, &[0x36, 0x37, 0x3c, 0xfe], &[0x14, 0, 0x83], &[0x38, 0x82, 0x81, 0x9f, 0x81, 0xfe]),
        ],
        // The component in this file is hidden.
        &[0x82, 0x35, 0x87, 0xe8, 0x81, 0x81, 0x82, 0x3e, 0x8e, 0xe9, 0x84, 9, 0, 0x81],
    );
    let path = br"C:\Work\Wheel.CATPart";
    let entry = [&[0x11, 3][..], &DOCUMENT, b"\x05CATIA\x04File\x07CATPart", &(path.len() as u16).to_le_bytes(), path].concat();
    let properties = entry.iter().flat_map(|byte| [0x3b, 1, *byte]).collect();

    let scene = read(&container(&[("Data", data), ("CATDocumentProperty", properties)])).unwrap();
    assert_eq!(names(&scene.nodes), [("Cart", None), ("Wheel.1", Some(0)), ("Frame", Some(0)), ("Wheel.1", Some(2))]);
    assert_eq!(scene.nodes.iter().map(|node| node.missing.as_deref()).collect::<Vec<_>>(), [None, Some("Wheel.CATPart"), None, Some("Wheel.CATPart")]);
    assert_eq!(scene.nodes.iter().map(|node| node.visible).collect::<Vec<_>>(), [true, true, false, true]);
    assert_eq!(scene.nodes[1].placement, [[0.0, -1.0, 0.0, 12.5], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, -1.0]]);
    assert!(scene.notes.is_empty());
}

#[test]
fn says_why_a_file_cannot_be_shown() {
    assert_eq!(read(b"").unwrap_err(), NOT_CATIA);
    assert_eq!(read(&part(group(2, &[]))).unwrap_err(), NO_BODY);
    assert_eq!(read(&part(vec![0; 99])).unwrap_err(), NO_MESH);
    assert_eq!(read(&container(&[("Data", vec![0; 99])])).unwrap_err(), NOTHING);
    assert!(NO_MESH.to_string().starts_with("NEEDS_EXACT:"));
}

/// A part with a body and a set of ribs: the engine's built-in file, which it
/// reads before the first real one.
fn warm_up() -> Vec<u8> {
    part(group(2, &[group(3, &[group(90, &[square_and_strip()])]), group(4, &[square_and_strip(), square_and_strip()])]))
}

#[test]
fn warm_up_file_is_current() {
    let file = warm_up();
    let scene = read(&file).unwrap();
    assert_eq!(scene.meshes.len(), 3);
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.CATPart");
    if std::fs::read(path).ok() != Some(file.clone()) {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).unwrap();
        std::fs::write(path, &file).unwrap();
    }
}

#[test]
fn survives_damage() {
    let old = [old_start(0, &[old_body(0, &halved_normals())]), named_file(), archive_file(), container(&[("SceneGraph", old_start(5, &[old_body(2, &packed_normals())]))])];
    let sketch = part(group(2, &[group(3, &[sketch_line(4.0), curve()])]));
    for whole in old.into_iter().chain([part(group(2, &[group(3, &[square_and_strip()])])), sketch, inline_assembly()]) {
        for end in 0..whole.len() {
            drop(read(&whole[..end]));
        }
        for at in 0..whole.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                drop(read(&damaged));
            }
        }
    }
}

const STYLE: [u8; 8] = [0x20, 4, 4, 0xff, BLUE[3], BLUE[2], BLUE[1], BLUE[0]];

/// Older files write the number in front of the looks in full.
fn old_head(id: usize) -> Vec<u8> {
    [&[0, 0, 0, 0, 0x20, 4, 4, 0xfd, 0xff, 0, 0, 0, 1, 0][..], &floats(&[1.0, 0.0, 0.0, 0.0, 0.0]), &long(id)].concat()
}

/// A display file of an old release, with a group of the kind that has no
/// numbers in front of its elements inside the usual one.
fn old_start(version: usize, bodies: &[Vec<u8>]) -> Vec<u8> {
    let inside = [&[0x66][..], &old_head(0), &[0xff, 0xff, 0, 0, 0xff], &long(bodies.len()), &bodies.concat()].concat();
    let start = if version == 0 { [&[1][..], &[0; 100]].concat() } else { vec![1, 0, 0, 0, 0] };
    [&start[..], &[0x62], &old_head(0), &[0xff, 0xff, 0, 0, 0, 0xff], &long(1), &[0], &inside].concat()
}

/// A flat triangle, and a strip with normals of its own. `normals` are those
/// of the four points.
fn old_body(version: u8, normals: &[u8]) -> Vec<u8> {
    let counts = if version >= 2 { [&[2][..], &[0; 13]].concat() } else { [&long(2)[..], &[0; 10]].concat() };
    let face = |kind: u8, form: &[u8]| [&[kind][..], &long(7), &(form.len() as u16).to_le_bytes(), form, &[0; 40], &[0]].concat();
    let edge = [&[0x52][..], &long(8), &[2, 0, b'3', b'6', 2, 1], &floats(&[0.0, 0.0, 0.0, 5.0, 0.0, 0.0])].concat();
    let edges = if version >= 2 { [&[0, 1, 0, 1][..], &edge, &[1], &edge].concat() } else { vec![0, 0] };
    let content = [
        &[0xff, 0xff, version, 0, 12][..],
        &counts,
        &[0],
        // The second point has a new x, y and z, the third a new y and z, and
        // the last only a new z.
        &[0b10_11_00_00],
        &long(9),
        &floats(&[0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 5.0, 0.0, 5.0]),
        &[0, 12],
        normals,
        &face(0x51, b""),
        &[3, 1, 0, 0, 1, 4, 0, 0, 0, 0, 1, 0x80, 0, 2, 1, 0],
        &STYLE,
        &face(0x50, b"33"),
        &[0, 0, 1, 0, 1, 0, 4, 0, 1, 2, 3, 0],
        &STYLE,
        &STYLE,
        // One coarser mesh.
        &[0, 1],
        &floats(&[1.5]),
        &STYLE,
        &face(0x50, b""),
        &[0, 1, 0, 0, 1, 0, 0, 1, 2, 0],
        &edges,
    ]
    .concat();
    let content = [old_head(0), content].concat();
    let length = -i32::try_from(content.len() + 6).unwrap();
    [&[0x67, 0xff][..], &length.to_le_bytes(), &content].concat()
}

/// All normals point along z.
fn packed_normals() -> Vec<u8> {
    vec![0, 0xaa, 0xaa]
}

/// The same, with the last one turned round.
fn halved_normals() -> Vec<u8> {
    [&[0; 16][..], &[0b1000]].concat()
}

fn check_old(file: &[u8], last_normal: f32) -> Vec<Vec<[f64; 3]>> {
    let scene = read(file).unwrap();
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let mesh = &scene.meshes[0];
    assert_eq!(mesh.positions[..3], [[0.0, 0.0, 0.0], [5.0, 5.0, 0.0], [5.0, 0.0, 0.0]]);
    assert_eq!(mesh.positions[6], [5.0, 5.0, 5.0]);
    assert_eq!(mesh.triangles, [[0, 1, 2], [3, 4, 5], [5, 4, 6]]);
    assert_eq!((mesh.normals[0][2], mesh.normals[6][2]), (-1.0, last_normal));
    assert_eq!(mesh.colors, [BLUE; 7]);
    mesh.edges.clone().unwrap_or_default()
}

#[test]
fn opens_display_files_of_old_releases() {
    // Without a container, and with normals in the first form.
    assert!(check_old(&old_start(0, &[old_body(0, &halved_normals())]), -1.0).is_empty());
    let named = container(&[("SceneGraph", old_start(5, &[old_body(0, &packed_normals())]))]);
    assert!(check_old(&named, 1.0).is_empty());
    // Later ones have edges, of which the smooth ones are not shown.
    let named = container(&[("SceneGraph", old_start(5, &[old_body(2, &packed_normals())]))]);
    assert_eq!(check_old(&named, 1.0), [[[0.0, 0.0, 0.0], [5.0, 0.0, 0.0]]]);
    // A part can have such a stream under any name.
    let part = container(&[("Cont_1", old_start(0, &[old_body(2, &packed_normals())]))]);
    assert_eq!(check_old(&part, 1.0).len(), 1);

    let empty = old_start(0, &[]);
    assert_eq!(read(&empty).unwrap_err(), NO_BODY);
}

/// One triangle, as the first releases write it.
fn named_file() -> Vec<u8> {
    let face = [&[0x50][..], &[0; 44], &[0; 8], &long(1), &[0; 9], &[0, 0, 0, 3, 0, 6, 0], &STYLE].concat();
    let shape = [&long(9)[..], &long(1), &[0; 8], &floats(&[0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 5.0, 5.0, 0.0]), &[0], &long(9), &[0, 0, 0, 0, 0xff, 0x7f].repeat(3), &face].concat();
    [&[1][..], &[0; 100], b"\x0b\0\0\0CAT3DBagRep", &[0; 9], b"\x0e\0\0\0CATSurfacicRep", &[0; 45], &shape].concat()
}

#[test]
fn opens_display_files_with_names_of_classes() {
    let scene = read(&named_file()).unwrap();
    let mesh = &scene.meshes[0];
    assert_eq!(mesh.positions, [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 5.0, 0.0]]);
    assert_eq!((mesh.triangles.as_slice(), mesh.colors[0], mesh.normals[2]), (&[[0, 1, 2]][..], BLUE, [0.0, 0.0, 1.0]));
}

/// The objects of the archive, each with its class and a number of its own.
fn archive_file() -> Vec<u8> {
    let class = |name: &str, kind: u8, number: u8| [&[0, 0x34, name.len() as u8][..], name.as_bytes(), &[kind, number, 0, 0, 0, 9]].concat();
    let number = |value: u32| [&[0x22][..], &value.to_be_bytes()].concat();
    let list = |kind: u8, values: &[u32]| [&[kind, values.len() as u8 * 4][..], &values.iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<_>>()].concat();
    let reals = |values: &[f32]| list(0x39, &values.iter().map(|value| value.to_bits()).collect::<Vec<_>>());
    let counts = |triangles, strips, fans| [number(0), number(0), number(triangles), number(strips), number(fans), vec![0x34, 1, 0]].concat();
    let style = [0x36, 8, 0xff, 1, 1, 0x30, BLUE[0], BLUE[1], BLUE[2], BLUE[3]];
    let mut identity = [0.0; 16];
    [0, 5, 10, 15].iter().for_each(|i| identity[*i] = 1.0);
    [
        b"U\0\0\0\x11DASSAULT-SYSTEMES\0\0\0\x05CATIA".to_vec(),
        class("CATDescribeCgr", 0x80, 1),
        number(1_000_200),
        vec![0x9f],
        class("CAT3DBagRep", 0x80, 2),
        // A name of eight letters is written without its length.
        b"\0 CAT3DRep\xc0\x03\0\0\0\x09\x25\0\0\0\0".to_vec(),
        class("__NULL_POINTER", 0xe0, 4),
        vec![0x9f],
        number(1),
        class("CATSurfacicRep", 0xe0, 5),
        // A flat triangle, whose common part is an object in it.
        class("CAT3DPlanarFaceGP", 0xe0, 6),
        class("CAT3DFaceGP", 0xc0, 7),
        counts(1, 0, 0),
        reals(&[0.0, 0.0, -1.0]),
        list(0x36, &[0, 6, 3]),
        vec![0x9f, 0x9f],
        style.to_vec(),
        // A strip and a fan; the list of one length is a number.
        vec![0xe0, 7, 0, 0, 0, 9],
        counts(0, 1, 1),
        number(4),
        list(0x36, &[0, 3, 6, 9]),
        number(3),
        list(0x36, &[0, 3, 9]),
        vec![0x9f],
        style.to_vec(),
        // An edge mentions the faces next to it.
        class("CAT3DEdgeGP", 0xe0, 8),
        vec![0xe0, 7, 0, 0, 0, 9, 0x9f, 0xe0, 4, 0, 0, 0, 0],
        number(2),
        list(0x36, &[3, 9]),
        vec![0x9f],
        reals(&[0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 5.0, 5.0, 0.0, 5.0, 5.0, 5.0]),
        reals(&[0.0, 0.0, 1.0].repeat(4)),
        vec![0x9f],
        class("CAT4x4Matrix", 0xe0, 9),
        reals(&identity),
        vec![0x9f, 0x9f],
    ]
    .concat()
}

#[test]
fn opens_display_files_in_the_archive() {
    let scene = read(&archive_file()).unwrap();
    let mesh = &scene.meshes[0];
    assert!(scene.notes.is_empty());
    assert_eq!(mesh.triangles, [[0, 1, 2], [3, 4, 5], [5, 4, 6], [3, 4, 6]]);
    assert_eq!((mesh.positions[1], mesh.normals[0], mesh.normals[3]), ([5.0, 5.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0]));
    assert_eq!(mesh.colors, [BLUE; 7]);
    assert_eq!(mesh.edges.as_ref().unwrap(), &[[[5.0, 0.0, 0.0], [5.0, 5.0, 5.0]]]);
}

fn element(kind: u8, content: &[u8]) -> Vec<u8> {
    let content = [&head(0)[..], content].concat();
    [&[kind, 0xff][..], &long(content.len() + 4), &content].concat()
}

fn line(to: f32) -> Vec<u8> {
    [&[0; 6][..], &[2, 1], &floats(&[0.0, 0.0, 0.0, to, 0.0, 0.0])].concat()
}

fn sketch_line(to: f32) -> Vec<u8> {
    element(0x64, &[&[0xff, 3, 1, 0, 1, 0x52][..], &line(to), &STYLE].concat())
}

fn curve() -> Vec<u8> {
    element(0x78, &[&[0xff, 0xff, 2, 0][..], &[0; 12], &[1], &line(9.0), &STYLE].concat())
}

#[test]
fn shows_sketches_if_there_is_no_body() {
    let plane = element(0x64, &[0xff, 0xff, 2, 0, 1, 0x56, 0, 0, 0, 0]);
    assert_eq!(read(&part(group(2, &[plane.clone()]))).unwrap_err(), NO_BODY);
    let scene = read(&part(group(2, &[group(4, &[plane, sketch_line(4.0), sketch_line(6.0)]), curve()]))).unwrap();
    // The lines of a sketch are one thing.
    assert_eq!(scene.meshes.iter().map(|mesh| mesh.edges.as_ref().unwrap().len()).collect::<Vec<_>>(), [2, 1]);
    assert_eq!(scene.meshes[0].edges.as_ref().unwrap()[1], [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0]]);

    let scene = read(&part(group(2, &[sketch_line(4.0), square_and_strip()]))).unwrap();
    assert_eq!((scene.meshes.len(), scene.meshes[0].triangles.len()), (1, 4));
}

/// The list of files that an assembly has, without what identifies them.
fn file_list(files: &[&str]) -> Vec<u8> {
    let entry = |path: &&str| {
        let ending = path.rsplit('.').next().unwrap();
        [&[1, 0x6f][..], b"\x04File", &[ending.len() as u8], ending.as_bytes(), &(path.len() as u16).to_le_bytes(), path.as_bytes()].concat()
    };
    let steps = |entry: Vec<u8>| entry.iter().flat_map(|byte| [0x3b, 1, *byte]).chain([0x9f]).collect::<Vec<_>>();
    files.iter().map(entry).flat_map(steps).collect()
}

/// An assembly of V5 R16: a product with a component that is turned, and one
/// whose file is not there.
fn inline_assembly() -> Vec<u8> {
    let text = |text: &str| [&[text.len() as u8 + 1][..], text.as_bytes()].concat();
    let object = |name: &[u8], id: usize, attributes: &[u8]| {
        [&[0][..], name, &[0xda, 0x89, 0x80, 1, 2, 3, 4, 0, 4, 0, 0x82, 0xea], &long(id), &[0x81, 0xfd, 0x84], attributes, &[0xfe]].concat()
    };
    let attribute = |name: &[u8], kind: [u8; 2], value: &[u8]| [name, &[0x81, 0xe8], &kind, &[1], value, &[0xfe]].concat();
    let turned = [&[0x8d, 0x81, 0xe8, 0xe7, 0xe8, 0xe9, 0xe8, 0xe8, 0xe8, 0xe8, 0xe7, 0xe6][..], &12.5f64.to_le_bytes(), &[0xe8, 0xe9]].concat();
    let data = [
        b"OSMB\x9a\x82".to_vec(),
        text("NOTHING"),
        text("V5R16"),
        vec![0xfe, 0xd1, 0xfd],
        object(&text("Cart"), 2, &[attribute(&text("_PartNumber"), [0, 0x12], &[0x36]), attribute(&text("_Component"), [0xe4, 0x1a], &[0xfe])].concat()),
        object(&text("Wheel"), 3, &attribute(&text("_InstanceName"), [0, 0x12], &text("Left.1"))),
        object(&text("3DIC"), 4, &attribute(&text("_Position"), [0x34, 7], &turned)),
        // The name of the attribute is the one from before.
        object(&text("Axle"), 5, &attribute(&[0x34 + 6], [0, 0x12], &text("Axle.1"))),
        vec![0x77],
    ]
    .concat();
    container(&[("Data", data), ("CATDocumentProperty", file_list(&[r"C:\Cart.CATProduct", r"C:\WHEEL.cgr"]))])
}

#[test]
fn opens_an_assembly_of_an_old_release() {
    let scene = read(&inline_assembly()).unwrap();
    assert_eq!(names(&scene.nodes), [("Cart", None), ("Left.1", Some(0)), ("Axle.1", Some(0))]);
    assert_eq!(scene.nodes[1].missing.as_deref(), Some("WHEEL.cgr"));
    assert_eq!(scene.nodes[1].placement, [[0.0, -1.0, 0.0, 12.5], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, -1.0]]);
    assert_eq!((scene.nodes[2].missing.as_deref(), scene.notes.len()), (None, 1));
}

#[test]
fn an_assembly_can_have_only_a_shape_of_its_own() {
    let product = Object { id: 2, class: 0x34, name: 0x35, values: vec![0], links: &[], relations: vec![0xfe] };
    let data = graph(&["ASMPRODUCT", "Stock"], &[product], &[0x81]);
    let assembly = |files: &[&str]| read(&container(&[("Data", data.clone()), ("CATDocumentProperty", file_list(files))]));
    assert_eq!(assembly(&["Stock.CATProduct"]).unwrap_err(), NO_COMPONENTS);
    let scene = assembly(&["Stock.CATProduct", r"D:\Work\Stock.cgr"]).unwrap();
    assert_eq!((scene.nodes[0].name.as_str(), scene.nodes[0].missing.as_deref()), ("Stock", Some("Stock.cgr")));
}
