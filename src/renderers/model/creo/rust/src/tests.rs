//! Files made here, from the layout that the modules describe.

use std::f64::consts::PI;

use uniview_model::{Mesh, Scene};

use crate::values::Values;
use crate::{read, ReadError, NOT_CREO, NO_SHAPE, SCRAMBLED};

type Point = [f64; 3];

fn int(value: usize) -> Vec<u8> {
    match value {
        0..=0x7f => vec![value as u8],
        _ => vec![0x80 | (value >> 8) as u8, value as u8],
    }
}

fn number(value: f64) -> Vec<u8> {
    [&[0xed][..], &value.to_be_bytes()].concat()
}

fn numbers(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|value| number(*value)).collect()
}

fn field(kind: u8, name: &str) -> Vec<u8> {
    [&[0xe0, kind][..], name.as_bytes(), &[0]].concat()
}

/// A file with these sections.
fn file(kind: &str, sections: &[(&str, Vec<u8>)]) -> Vec<u8> {
    const WIDTH: usize = 81;
    let head = format!("#UGC:2 {kind} 1\n#-END_OF_UGC_HEADER\n#Creo  TM  10.0  (c) 2023\n");
    let line = |text: String| format!("{text:#<width$}\n", width = WIDTH - 1);
    let mut table = line(format!("#UGC_TOC 2 {} {WIDTH} 17", sections.len()));
    let mut at = head.len() + (sections.len() + 1) * WIDTH;
    let mut bodies = Vec::new();
    for (name, data) in sections {
        let body = [format!("#{name}\n").as_bytes(), data].concat();
        table += &line(format!("{name} {at:x} {:x} {:x} 1", body.len(), data.len()));
        at += body.len();
        bodies.extend(body);
    }
    [head.as_bytes(), table.as_bytes(), &bodies].concat()
}

fn inches() -> (&'static str, Vec<u8>) {
    let unit = [field(0, "unit_arr"), vec![0xf8, 3, 0xfb, 0xe2], field(1, "type"), vec![1], field(2, "factor"), vec![0x0f]].concat();
    ("BasicText", unit)
}

/// A face on a plane or a half of a cylinder, with the corners of its loop.
struct Side {
    surface: Surface,
    corners: Vec<usize>,
}

enum Surface {
    /// With its axes and origin.
    Plane([Point; 4]),
    /// Of radius 1 about the z axis.
    Cylinder,
}

impl Surface {
    fn place(&self, p: Point, middle: Point) -> [f64; 2] {
        match self {
            Self::Plane([x, y, _, o]) => [x, y].map(|axis| (0..3).map(|k| axis[k] * (p[k] - o[k])).sum()),
            Self::Cylinder => {
                let around = middle[1].atan2(middle[0]);
                let turn = (p[1].atan2(p[0]) - around + PI).rem_euclid(2.0 * PI) - PI;
                [around + turn, p[2]]
            }
        }
    }
}

/// The tables of a solid. Faces have the numbers 1, 2, 3, … and edges follow.
/// `between` gives the points from one corner to another on two faces.
fn tables(corners: &[Point], sides: &[Side], between: impl Fn(usize, usize) -> Vec<Point>) -> Vec<u8> {
    let mut edges: Vec<[usize; 4]> = Vec::new(); // corners and faces
    for (face, side) in sides.iter().enumerate() {
        for (i, a) in side.corners.iter().enumerate() {
            let b = side.corners[(i + 1) % side.corners.len()];
            match edges.iter_mut().find(|edge| edge[..2] == [b, *a] && edge[3] == usize::MAX) {
                Some(edge) => edge[3] = face,
                None => edges.push([*a, b, face, usize::MAX]),
            }
        }
    }
    let id = |edge: usize| 101 + edge;
    let next = |edge: &[usize; 4], side: usize| {
        let (face, end) = (edge[2 + side], edge[1 - side]);
        let follows = |other: &[usize; 4]| (0..2).any(|k| other[2 + k] == face && other[k] == end);
        id(edges.iter().position(follows).unwrap())
    };
    let mut data = [field(0, "Sld_VisGeom"), field(0, "srf_array"), vec![0xf8], int(sides.len()), vec![0xfb]].concat();
    for (face, side) in sides.iter().enumerate() {
        let points: Vec<Point> = side.corners.iter().map(|i| corners[*i]).collect();
        let bound = |pick: fn(f64, f64) -> f64, from: f64| [0, 1, 2].map(|k| points.iter().map(|p| p[k]).fold(from, pick));
        let first = edges.iter().position(|edge| edge[2..].contains(&face)).unwrap();
        let kind = if matches!(side.surface, Surface::Cylinder) { 0x24 } else { 0x22 };
        data.extend([&[0xe3][..], &int(face + 1), &[kind, 1, 1, 0, 0]].concat());
        data.extend(numbers(&[0.0; 4]));
        let (low, high) = (bound(f64::min, f64::INFINITY), bound(f64::max, f64::NEG_INFINITY));
        // A half of a cylinder reaches out further than its corners.
        let room = if kind == 0x24 { 1.0 } else { 0.0 };
        data.extend(numbers(&[low.map(|c| c - room), high.map(|c| c + room)].concat()));
        data.push(0xe3);
        let frame = match side.surface {
            Surface::Plane(axes) => axes,
            Surface::Cylinder => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]],
        };
        data.extend(numbers(&[0, 1, 2].map(|k| [frame[0][k], frame[1][k], frame[2][k]]).concat()));
        data.extend(numbers(&frame[3]));
        if kind == 0x24 {
            data.extend(number(1.0));
        }
        data.extend([&[0xe3][..], &int(id(first)), &[1], &numbers(&[0.0; 4]), &[0xe1]].concat());
        data.extend([0xe3, 1, 0xe1, 0xf5, 1, 0x62]);
    }
    data.extend([field(0, "crv_array"), vec![0xf8], int(edges.len()), vec![0xfb]].concat());
    for (i, edge) in edges.iter().enumerate() {
        let points = between(edge[0], edge[1]);
        let middle = |face: usize| {
            let list: Vec<Point> = sides[face].corners.iter().flat_map(|a| sides[face].corners.iter().map(|b| (*a, *b))).filter(|(a, b)| a != b).flat_map(|(a, b)| between(a, b)).collect();
            [0, 1, 2].map(|k| list.iter().map(|p| p[k]).sum::<f64>() / list.len() as f64)
        };
        data.extend([&[0xe3][..], &int(id(i)), &[0, 1, 1, 0xf6, 0xf8], &int(points.len())].concat());
        for p in &points {
            data.extend(numbers(&[2, 3].map(|k| sides[edge[k]].surface.place(*p, middle(edge[k]))).concat()));
        }
        data.extend([edge[2] + 1, edge[3] + 1, next(edge, 0), next(edge, 1), 0, 0].into_iter().flat_map(int));
        data.extend([0xe3, 1, 0xe1]);
    }
    data
}

fn straight(corners: &[Point]) -> impl Fn(usize, usize) -> Vec<Point> + '_ {
    |a, b| vec![corners[a], corners[b]]
}

/// A box of 2 by 3 by 4.
fn cuboid() -> Vec<u8> {
    let corners: Vec<Point> = (0..8).map(|i| [2.0 * f64::from(i & 1), 3.0 * f64::from(i >> 1 & 1), 4.0 * f64::from(i >> 2)]).collect();
    let sides = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]].map(|loops: [usize; 4]| {
        let [a, b, .., d] = loops.map(|i| corners[i]);
        let axis = |to: Point| {
            let length = (0..3).map(|k| (to[k] - a[k]).abs()).sum::<f64>();
            [0, 1, 2].map(|k| (to[k] - a[k]) / length)
        };
        let (x, y) = (axis(b), axis(d));
        Side { surface: Surface::Plane([x, y, crate::vector::cross(x, y), a]), corners: loops.to_vec() }
    });
    tables(&corners, &sides, straight(&corners))
}

/// A cylinder of radius 1 and height 5, with each end cut in two arcs.
fn cylinder() -> Vec<u8> {
    let corners = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 5.0], [-1.0, 0.0, 5.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 1.0, 5.0], [0.0, -1.0, 5.0]];
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let sides = [
        Side { surface: Surface::Plane([y, x, [0.0, 0.0, -1.0], [0.0; 3]]), corners: vec![0, 5, 1, 4] },
        Side { surface: Surface::Plane([x, y, z, [0.0, 0.0, 5.0]]), corners: vec![2, 6, 3, 7] },
        Side { surface: Surface::Cylinder, corners: vec![0, 4, 1, 3, 6, 2] },
        Side { surface: Surface::Cylinder, corners: vec![1, 5, 0, 2, 7, 3] },
    ];
    let between = |a: usize, b: usize| {
        let (from, to): (Point, Point) = (corners[a], corners[b]);
        if from[2] != to[2] {
            return vec![from, to];
        }
        let start = from[1].atan2(from[0]);
        let turn = (to[1].atan2(to[0]) - start + PI).rem_euclid(2.0 * PI) - PI;
        (0..=16).map(|i| start + turn * f64::from(i) / 16.0).map(|angle| [angle.cos(), angle.sin(), from[2]]).collect()
    };
    tables(&corners, &sides, between)
}

fn colors() -> Vec<u8> {
    let color = |rgb: [f64; 3], clearness: f64| {
        let light = [0.4, 0.7, 0.3, 0.3, clearness];
        [&[0xe2, 0xf8, 3][..], &numbers(&rgb), &numbers(&light), &[0xf8, 3], &numbers(&[1.0; 3]), &number(0.1), &[0xf1]].concat()
    };
    let table = [field(0, "color_tab"), vec![0xf8, 2, 0xf7, 10, 0xfb], color([1.0, 0.0, 0.0], 0.0), color([0.0, 0.0, 1.0], 0.5)].concat();
    let uses = [field(0, "element_colors"), vec![0xf2, 0xf8, 2, 0xf7, 22, 0xfb, 0xe2]].concat();
    // The whole part in the first colour, and face 2 in the second.
    [table, uses, vec![0xf6, 0xf8, 2, 0, 0xf6, 0xe1, 0xf3, 0xf7, 22, 0xe2, 2, 1, 0xf6, 0xe1]].concat()
}

fn area_and_volume(mesh: &Mesh) -> (f64, f64) {
    mesh.triangles.iter().fold((0.0, 0.0), |(area, volume), triangle| {
        let [a, b, c] = triangle.map(|i| mesh.positions[i as usize]);
        let [p, q] = [b, c].map(|to| [0, 1, 2].map(|k| to[k] - a[k]));
        let out = crate::vector::cross(p, q);
        (area + crate::vector::length(out) / 2.0, volume + crate::vector::dot(a, out) / 6.0)
    })
}

fn near(a: f64, b: f64, share: f64) -> bool {
    (a - b).abs() <= share * b.abs()
}

fn scene(sections: &[(&str, Vec<u8>)]) -> Scene {
    read(&file("PART", sections)).unwrap()
}

#[test]
fn reads_a_box_with_colors_and_unit() {
    let scene = scene(&[("VisibGeom", cuboid()), ("NeuPrtSld", colors()), inches()]);
    assert_eq!(scene.version, "Creo 10.0");
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let mesh = &scene.meshes[0];
    let (area, volume) = area_and_volume(mesh);
    assert!(near(area, 52.0 * 25.4 * 25.4, 1e-9) && near(volume, 24.0 * 25.4f64.powi(3), 1e-9), "{area} {volume}");
    assert_eq!(mesh.edges.as_ref().unwrap().len(), 12);
    assert!(mesh.colors.contains(&[255, 0, 0, 255]) && mesh.colors.contains(&[0, 0, 255, 128]));
}

#[test]
fn rounds_a_cylinder() {
    let scene = scene(&[("VisibGeom", cylinder()), inches()]);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let mesh = &scene.meshes[0];
    let (area, volume) = area_and_volume(mesh);
    let inch = 25.4f64;
    assert!(near(area, 12.0 * PI * inch.powi(2), 0.01) && near(volume, 5.0 * PI * inch.powi(3), 0.01), "{area} {volume}");
}

#[test]
fn tells_that_the_unit_is_missing_and_a_face_is_not_shown() {
    let mut data = cuboid();
    // The last face becomes one of an unknown kind.
    let last = data.windows(4).rposition(|bytes| bytes == [0xe3, 6, 0x22, 1]).unwrap();
    data[last + 2] = 0x2f;
    let notes = scene(&[("VisibGeom", data)]).notes;
    assert!(notes[0].contains("unit"), "{notes:?}");
    assert!(notes[1].contains("could not be read"), "{notes:?}");
}

#[test]
fn shows_open_faces_as_surfaces() {
    let plain = cuboid();
    let of_quilts: Vec<u8> = {
        let mut data = plain.clone();
        for at in 0..data.len() - 6 {
            if data[at..at + 6] == [0xe3, 1, 0xe1, 0xf5, 1, 0x62] {
                data[at + 5] = 0x39;
            }
        }
        data
    };
    let scene = scene(&[("VisibGeom", of_quilts), inches()]);
    assert_eq!(scene.meshes[0].triangles.len(), 12);
    assert!(scene.notes.is_empty());
}

#[test]
fn lists_the_parts_of_an_assembly() {
    let member = |id: u8, kind: u8, name: &str, family: &str, axes: [Point; 3], origin: Point| {
        [&[0xe3, id, kind][..], name.as_bytes(), &[0], family.as_bytes(), &[0, 0xe1], &numbers(&axes.concat()), &numbers(&origin), &[0xf1]].concat()
    };
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let members = [
        field(0, "members"),
        vec![0xf1, 0xf8, 3, 0xf7, 38, 0xfb],
        member(1, 2, "BOLT_M8", "BOLT", [y, [-1.0, 0.0, 0.0], z], [1.0, 2.0, 3.0]),
        member(2, 1, "FRAME", "FRAME", [x, y, z], [0.0; 3]),
        member(3, 2, "LEFT", "LEFT", [x, y, [0.0, 0.0, -1.0]], [0.0; 3]),
    ];
    let scene = read(&file("ASSEMBLY", &[("NeuAsmSld", members.concat()), inches()])).unwrap();
    let missing: Vec<_> = scene.nodes[1..].iter().map(|node| node.missing.as_deref().unwrap()).collect();
    assert_eq!(missing, ["bolt.prt", "frame.asm", "left.prt"]);
    let placement = scene.nodes[1].placement.map(|row| row.map(|c| (c * 10.0).round() / 10.0));
    assert_eq!(placement, [[0.0, -1.0, 0.0, 25.4], [1.0, 0.0, 0.0, 50.8], [0.0, 0.0, 1.0, 76.2]]);
    assert_eq!(scene.nodes[3].placement[2][2], -1.0);
    assert!(scene.notes[0].contains("family table"));
}

#[test]
fn says_what_is_wrong() {
    let error = |bytes: &[u8]| -> ReadError { read(bytes).map(drop).unwrap_err() };
    assert_eq!(error(b""), NOT_CREO);
    assert_eq!(error(b"#UGC:2 PART 1\n"), NOT_CREO);
    assert_eq!(error(&file("PART", &[inches()])), NO_SHAPE);
    assert_eq!(error(&file("PART", &[scrambled(1000), inches()])), SCRAMBLED);
    assert_eq!(error(&file("PART", &[scrambled(500), inches()])), NO_SHAPE);
}

fn scrambled(length: usize) -> (&'static str, Vec<u8>) {
    ("VisibGeom", [&b"\xe0\0Sl"[..], &[0x5f, 7, 0x49].repeat(length / 3)].concat())
}

/// A square of 2 x 2 as a strip of triangles, seen from above, and another one
/// with a strip more that stands on its edge.
fn strips() -> Vec<u8> {
    let single = |value: f32| match value.to_be_bytes() {
        [0, ..] => vec![0],
        [head, rest @ ..] => [&[if head < 0x80 { head - 0x07 } else { head - 0x77 }][..], &rest].concat(),
    };
    let point = |normal: [u8; 3], place: [f32; 3]| [&normal[..], &place.into_iter().flat_map(single).collect::<Vec<u8>>()].concat();
    let flat = |z: f32| [[0.0, 0.0], [2.0, 0.0], [0.0, 2.0], [2.0, 2.0]].map(|[x, y]| point([0, 0, 0x0b], [x, y, z])).concat();
    let after = [&[3, 0][..], &[0xeb, 0xff, 0xff, 0xff, 0xff, 0xf6, 0xf6, 0xc1, 0, 12, 0x81, 0x1a, 0xc1, 0, 12, 0x81, 0x1a]].concat();
    let first = [
        field(0, "value(prim_tristripsetwithatt)"),
        [&[0xe3][..], &field(1, "obj_type"), b"T", &field(9, "size"), &[40], &field(1, "num_offsets"), &[4], &[0xf8, 1, 4]].concat(),
        after.clone(),
        field(6, "mv_p_NxNyNzxyz"),
        [vec![0xf8, 24], flat(0.0)].concat(),
    ];
    // 0x28 is -1 in short.
    let upright = [[0.0, 0.0], [0.0, 2.0], [2.0, 0.0]].map(|[y, z]| point([0x28, 0, 0], [-1.0, y, z])).concat();
    let second = [b"\xe3\xe3T\x50\x04\xf8\x02\x04\x07".to_vec(), after, vec![0xf8, 42], flat(1.0), upright];
    [first.concat(), second.concat()].concat()
}

#[test]
fn shows_the_triangles_of_the_screen_when_the_shape_is_scrambled() {
    let sections = [scrambled(1000), ("SolidPrimdata", strips()), ("NeuPrtSld", colors()), inches()];
    let scene = scene(&sections);
    assert_eq!((scene.nodes.len(), &scene.notes[..]), (1, &[][..]));
    let mesh = &scene.meshes[0];
    assert_eq!((mesh.positions.len(), mesh.triangles.len()), (11, 5));
    assert_eq!(mesh.positions[7], [50.8, 50.8, 25.4]);
    for triangle in &mesh.triangles {
        let [a, b, c] = triangle.map(|i| mesh.positions[i as usize]);
        let side = |p: Point| [0, 1, 2].map(|k| p[k] - a[k]);
        let front = crate::vector::cross(side(b), side(c));
        let normal = mesh.normals[triangle[0] as usize].map(f64::from);
        assert!(crate::vector::dot(front, normal) > 0.0);
    }
}

#[test]
fn reads_short_forms_of_half_numbers() {
    let data = [0x38, 0x40, 0, 0, 0xe4, 0x48, 0x40, 0, 0, 0x91, 0, 0, 0xcd, 0x80, 0, 0xea, 0x3a, 0, 0, 0xeb, 0x3a, 0, 0, 1, 0x20];
    let list = Values::new(&data, 0).singles(8).unwrap();
    assert_eq!(list[..6], [0.75, 0.75, -0.75, 2.0, -1.003_906_3, f32::from_bits(0x3a00_0000)]);
    assert_eq!(list[6..], [f32::from_bits(0x3a00_0001), -0.25]);
    assert!(Values::new(&[0x2f], 0).singles(1).is_none());
}

/// Files that are cut off or damaged give an error or a part of the shape, and
/// must neither stop the program nor take long.
#[test]
fn survives_damage() {
    let whole = file("PART", &[("VisibGeom", cylinder()), ("NeuPrtSld", colors()), inches()]);
    for end in (0..whole.len()).step_by(7) {
        drop(read(&whole[..end]));
    }
    let mut state = 1u32;
    let mut random = move |below: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as usize % below
    };
    for _ in 0..3000 {
        let mut bytes = whole.clone();
        for _ in 0..1 + random(4) {
            let at = random(bytes.len());
            bytes[at] = random(256) as u8;
        }
        drop(read(&bytes));
    }
    let whole = file("PART", &[scrambled(1000), ("SolidPrimdata", strips()), inches()]);
    for at in 0..whole.len() {
        for value in [0, 0x54, 0xe7, 0xf8, 0xff] {
            let mut bytes = whole.clone();
            bytes[at] = value;
            drop(read(&bytes));
        }
    }
}

#[test]
fn reads_short_forms_of_numbers() {
    let data = [0xf8, 7, 0x0f, 0xe4, 0x18, 0xe5, 0x2e, 0x20, 0x00, 0x00, 0x07, 0x45];
    let mut values = Values::new(&data, 0);
    let count = values.count(0).unwrap();
    let list = values.numbers(count).unwrap();
    assert_eq!(list[..6], [1.0, 1.0, 0.0, 0.0, 0.0, 8.0]);
    assert!(near(list[6], 0.001, 1e-12));
}

/// Packs like `compress`, the counterpart of `expand`.
fn pack(data: &[u8]) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let mut known: Vec<(usize, u8)> = Vec::new();
    let (mut width, mut in_group, mut code) = (9, 0, usize::from(data[0]));
    let mut put = |bits: &mut Vec<bool>, code: usize, width: usize| {
        bits.extend((0..width).map(|bit| code >> bit & 1 == 1));
        in_group = (in_group + 1) % 8;
        in_group != 0
    };
    for byte in &data[1..] {
        if let Some(i) = known.iter().position(|entry| *entry == (code, *byte)) {
            code = 257 + i;
            continue;
        }
        let mut is_open = put(&mut bits, code, width);
        known.push((code, *byte));
        if 256 + known.len() == 1 << width {
            while is_open {
                is_open = put(&mut bits, 0, width);
            }
            width += 1;
        }
        code = usize::from(*byte);
    }
    put(&mut bits, code, width);
    let bytes = bits.chunks(8).map(|bits| bits.iter().enumerate().map(|(i, bit)| u8::from(*bit) << i).sum());
    [0x1f, 0x9d, 0x90].into_iter().chain(bytes).collect()
}

#[test]
fn expands_packed_sections() {
    let data = cylinder();
    let packed = pack(&data);
    let body = [b"#VisibGeom\n", &packed[..]].concat();
    let head = "#UGC:2 PART 1\n";
    let row = |text: String| format!("{text:#<60}\n");
    let table = row("#UGC_TOC 2 1 61 17".into()) + &row(format!("VisibGeom {:x} {:x} {:x} ", head.len() + 122, body.len(), data.len()));
    let scene = read(&[head.as_bytes(), table.as_bytes(), &body].concat()).unwrap();
    assert_eq!(scene.meshes[0].triangles.len(), read(&file("PART", &[("VisibGeom", data)])).unwrap().meshes[0].triangles.len());
}

#[test]
fn opens_the_warm_up_file() {
    let scene = read(include_bytes!("../assets/warm-up.prt")).unwrap();
    assert!(scene.notes.is_empty() && scene.meshes[0].triangles.len() > 1000);
}
