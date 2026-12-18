//! Reads files that are put together here, byte by byte.

use uniview_model::Node;

use crate::{read, NOTHING, NOT_CATIA, NO_BODY, NO_MESH};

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
    let whole = part(group(2, &[group(3, &[square_and_strip()])]));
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
