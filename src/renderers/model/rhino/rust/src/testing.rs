//! Writes the parts of 3dm files that the tests read.

use crate::archive::{Uuid, CLASS, MAGIC};

const ANONYMOUS: u32 = 0x4000_8000;
/// Readers do not mind a wrong one, only a missing one.
const CHECKSUM: [u8; 4] = [0; 4];
pub const EXTRUSION: u32 = 0x36F5_3175;
const EXTRUSION_REST: [u8; 12] = [0xb8, 0x72, 0x47, 0x4d, 0xbf, 0x1f, 0xb4, 0xe6, 0xfc, 0x24, 0xf4, 0xb9];

pub fn chunk(code: u32, body: &[u8], wide: bool) -> Vec<u8> {
    let length = body.len() as u64;
    [&code.to_le_bytes()[..], &length.to_le_bytes()[..if wide { 8 } else { 4 }], body].concat()
}

fn short(code: u32, value: i64) -> Vec<u8> {
    [&code.to_le_bytes()[..], &value.to_le_bytes()].concat()
}

/// A chunk of version 1.`minor`, as in files from Rhino 5 on.
fn versioned(minor: i32, body: &[u8]) -> Vec<u8> {
    chunk(ANONYMOUS, &[&ints(&[1, minor])[..], body, &CHECKSUM].concat(), true)
}

pub fn ints(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn reals(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn list(values: &[f64]) -> Vec<u8> {
    [ints(&[values.len() as i32]), reals(values)].concat()
}

pub fn text(value: &str) -> Vec<u8> {
    let mut units: Vec<u16> = value.encode_utf16().collect();
    if !units.is_empty() {
        units.push(0);
    }
    [ints(&[units.len() as i32]), units.iter().flat_map(|u| u.to_le_bytes()).collect()].concat()
}

pub fn buffer(data: &[u8], wide: bool) -> Vec<u8> {
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
    [ints(&[data.len() as i32, 0]), vec![1], chunk(ANONYMOUS, &packed, wide)].concat()
}

pub fn object(class: u32, data: &[u8]) -> Vec<u8> {
    // The rest of the id is the same for all curves.
    let rest = if class == EXTRUSION { EXTRUSION_REST } else { [0x47, 0xe9, 0xd3, 0x11, 0xbf, 0xe5, 0, 0x10, 0x83, 1, 0x22, 0xf0] };
    let uuid = [&class.to_le_bytes()[..], &rest, &CHECKSUM].concat();
    let parts = [chunk(0x0002_fffb, &uuid, true), chunk(0x0002_fffc, &[data, &CHECKSUM].concat(), true), short(0x8002_7fff, 0)];
    chunk(CLASS, &parts.concat(), true)
}

pub fn line(a: [f64; 2], b: [f64; 2]) -> Vec<u8> {
    object(0x4ED7_D4DB, &[vec![0x10], reals(&[a[0], a[1], 0.0, b[0], b[1], 0.0, 0.0, 1.0]), ints(&[2])].concat())
}

/// The data of a curve joined from others.
pub fn joined(pieces: &[Vec<u8>]) -> Vec<u8> {
    let starts: Vec<_> = (0..=pieces.len()).map(|i| i as f64).collect();
    [vec![0x10], ints(&[pieces.len() as i32, 0, 0]), reals(&[0.0; 6]), list(&starts), pieces.concat()].concat()
}

/// A flat spline; its poles are x and y times the weight, and the weight.
pub fn spline(order: i32, knots: &[f64], poles: &[[f64; 3]]) -> Vec<u8> {
    let count = poles.len() as i32;
    let head = ints(&[2, 1, order, count, 0, 0]);
    [vec![0x10], head, reals(&[0.0; 6]), list(knots), ints(&[count]), reals(&poles.concat())].concat()
}

/// A profile swept from the origin to a height of 10.
pub fn extrusion(profile: &[u8], count: i32, cut: Option<[f64; 3]>) -> Vec<u8> {
    let parts = [
        object(0x4ED7_D4E0, profile),
        reals(&[0.0, 0.0, 0.0, 0.0, 0.0, 10.0, 0.0, 1.0, 0.0, 1.0, 0.0]),
        vec![0, u8::from(cut.is_some())],
        reals(&[0.0; 3]),
        reals(&cut.unwrap_or_default()),
        reals(&[0.0, 1.0]),
        vec![0],
        ints(&[count]),
        vec![1, 1],
    ];
    versioned(2, &parts.concat())
}

pub fn mesh(points: &[[f32; 3]], faces: &[[u8; 4]], packed: bool, wide: bool) -> Vec<u8> {
    let positions: Vec<u8> = points.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    let mut data = vec![if packed { 0x32 } else { 0x10 }];
    data.extend(ints(&[points.len() as i32, faces.len() as i32]));
    data.extend([0; 4 * 16 + 2 * 8 + 16 * 4 + 4 + 5]);
    data.extend(ints(&[1]));
    data.extend(faces.concat());
    data.extend(if packed { buffer(&positions, wide) } else { [ints(&[points.len() as i32]), positions].concat() });
    data.extend([0; 4 * 4]);
    data
}

/// A net of four-sided faces, all of one kind, as Rhino 7 writes it.
pub fn subd(corners: &[([f64; 3], u8)], faces: &[[u32; 4]], edge_kind: u8) -> Vec<u8> {
    let mut edges: Vec<[u32; 2]> = Vec::new();
    let vertex_count = corners.len() as u32;
    let mut rings = Vec::new();
    for face in faces {
        let ring = [0, 1, 2, 3].map(|i| {
            let (a, b) = (face[i], face[(i + 1) % 4]);
            let at = edges.iter().position(|e| *e == [a, b] || *e == [b, a]).unwrap_or_else(|| {
                edges.push([a, b]);
                edges.len() - 1
            });
            (at as u32, edges[at] != [a, b])
        });
        rings.push(ring);
    }
    let pointer = |id: u32, back: bool| [&id.to_le_bytes()[..], &[u8::from(back)]].concat();
    let base = |id: u32| [ints(&[id as i32, 0]), vec![0, 0, 0, 255]].concat();
    let mut data = [vec![0, 0, 4, 4, 4], reals(&[0.0; 6])].concat();
    let parts = [1, 1 + vertex_count, 1 + vertex_count + edges.len() as u32];
    data.extend(ints(&parts.map(|p| p as i32)));
    data.extend(ints(&[(parts[2] + faces.len() as u32) as i32]));
    for (i, (point, kind)) in corners.iter().enumerate() {
        data.extend([base(parts[0] + i as u32), vec![*kind], reals(point), vec![0; 4 + 1 + 4], vec![255]].concat());
    }
    for (i, ends) in edges.iter().enumerate() {
        let ends = ends.map(|v| pointer(parts[0] + v, false)).concat();
        data.extend([base(parts[1] + i as u32), vec![edge_kind, 0, 0], reals(&[0.0; 3]), vec![2, 0], ends, vec![0, 0, 255]].concat());
    }
    for (i, ring) in rings.iter().enumerate() {
        let sides = ring.map(|(edge, back)| pointer(parts[1] + edge, back)).concat();
        data.extend([base(parts[2] + i as u32), ints(&[0, 0]), vec![4, 0, 4, 0], sides, vec![255]].concat());
    }
    let head = [ints(&[1, 0, 0, 0]), reals(&[0.0; 6])].concat();
    [vec![1], versioned(0, &[head, versioned(1, &data)].concat())].concat()
}

/// The net of a cube from -1 to 1.
pub fn cube(vertex: u8, edge: u8) -> Vec<u8> {
    let corner = |i: u32| [0, 1, 2].map(|k| if i >> k & 1 == 0 { -1.0 } else { 1.0 });
    let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    subd(&(0..8).map(|i| (corner(i), vertex)).collect::<Vec<_>>(), &faces, edge)
}

/// A solid of which only the stored triangles are there, one mesh per face.
pub fn solid(faces: &[Option<Vec<u8>>]) -> Vec<u8> {
    let count = ints(&[faces.len() as i32]);
    let about = chunk(ANONYMOUS, &[vec![0x10], count, vec![0; faces.len() * 24]].concat(), true);
    let side = |shown: bool| {
        let mesh = |face: &Option<Vec<u8>>| match face.as_ref().filter(|_| shown) {
            Some(data) => [vec![1], object(0x4ED7_D4E4, data)].concat(),
            None => vec![0],
        };
        chunk(ANONYMOUS, &faces.iter().flat_map(mesh).collect::<Vec<_>>(), true)
    };
    [vec![0x33], chunk(ANONYMOUS, &[], true).repeat(7), about, vec![0; 48], side(true), side(false)].concat()
}

/// A list of a solid: its version and number of items, then the items.
fn items(count: usize, body: &[u8]) -> Vec<u8> {
    chunk(ANONYMOUS, &[&[0x10][..], &ints(&[count as i32]), body, &CHECKSUM].concat(), true)
}

fn indices(values: &[usize]) -> Vec<u8> {
    [ints(&[values.len() as i32]), values.iter().flat_map(|v| (*v as i32).to_le_bytes()).collect()].concat()
}

/// A cube of side `size` from the origin, as a solid without triangles: six
/// planes cut by twelve lines. The face at x = 0 is turned the other way in
/// the file, and the one at the top has a colour.
pub fn cube_solid(size: f64) -> Vec<u8> {
    let corner = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 0 { 0.0 } else { size });
    let mut edges: Vec<[usize; 2]> = Vec::new();
    let (mut surfaces, mut trims, mut loops, mut faces) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut edge_trims: Vec<Vec<usize>> = Vec::new();
    for face in 0..6 {
        let (axis, side) = (face / 2, face % 2);
        // Two more axes whose cross product points out of the cube.
        let (a, b) = if side == 1 { ((axis + 1) % 3, (axis + 2) % 3) } else { ((axis + 2) % 3, (axis + 1) % 3) };
        let base = side << axis;
        let mut corners = [base, base | 1 << a, base | 1 << a | 1 << b, base | 1 << b];
        let turned = face == 0;
        let (x, y) = if turned { (b, a) } else { (a, b) };
        let unit = |k: usize| [0, 1, 2].map(|j| if j == k { 1.0 } else { 0.0 });
        let z = { let (x, y) = (unit(x), unit(y)); [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]] };
        let plane = [corner(base).to_vec(), unit(x).to_vec(), unit(y).to_vec(), z.to_vec(), vec![0.0; 4], vec![0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0]].concat();
        surfaces.extend([ints(&[1]), object(0x4ED7_D4DF, &[vec![0x10], reals(&plane)].concat())].concat());
        // Rhino keeps the face on the left seen from the front of its surface.
        if turned {
            corners.reverse();
        }
        let mut row = Vec::new();
        for i in 0..4 {
            let (from, to) = (corners[i], corners[(i + 1) % 4]);
            let ends = [from.min(to), from.max(to)];
            let edge = edges.iter().position(|e| *e == ends).unwrap_or_else(|| {
                edges.push(ends);
                edge_trims.push(Vec::new());
                edges.len() - 1
            });
            edge_trims[edge].push(trims.len() / 132);
            row.push(trims.len() / 132);
            let mut trim = [ints(&[(trims.len() / 132) as i32, -1]), reals(&[0.0, 1.0]), ints(&[edge as i32, from as i32, to as i32, i32::from(from != ends[0]), 1, 0, face as i32])].concat();
            trim.resize(132, 0);
            trims.extend(trim);
        }
        loops.extend([ints(&[face as i32]), indices(&row), ints(&[1, face as i32])].concat());
        faces.extend([ints(&[face as i32]), indices(&[face]), ints(&[face as i32, i32::from(turned), 0])].concat());
    }
    let mut curves = Vec::new();
    let mut edge_list = Vec::new();
    for (i, [from, to]) in edges.iter().enumerate() {
        let points = [corner(*from), corner(*to)].concat();
        curves.extend([ints(&[1]), object(0x4ED7_D4DB, &[vec![0x10], reals(&points), reals(&[0.0, 1.0]), ints(&[3])].concat())].concat());
        edge_list.extend([ints(&[i as i32, i as i32, 0]), reals(&[0.0, 1.0]), ints(&[*from as i32, *to as i32]), indices(&edge_trims[i]), reals(&[0.0, 0.0, 1.0])].concat());
    }
    let mut vertices = Vec::new();
    for i in 0..8 {
        let at: Vec<usize> = (0..edges.len()).filter(|e| edges[*e].contains(&i)).collect();
        vertices.extend([ints(&[i as i32]), reals(&corner(i)), indices(&at), reals(&[0.0])].concat());
    }
    let mut colors = vec![255; 6 * 4];
    colors[5 * 4..].copy_from_slice(&[200, 30, 30, 0]);
    let faces = [vec![0x12], ints(&[6]), faces, vec![0; 6 * 16], vec![1], colors, CHECKSUM.to_vec()].concat();
    let no_triangles = chunk(ANONYMOUS, &[0; 6], true);
    [
        vec![0x32],
        items(0, &[]),
        items(edges.len(), &curves),
        items(6, &surfaces),
        items(8, &vertices),
        items(edges.len(), &edge_list),
        items(24, &trims),
        items(6, &loops),
        chunk(ANONYMOUS, &faces, true),
        vec![0; 48],
        no_triangles.clone(),
        no_triangles,
        ints(&[1]),
    ]
    .concat()
}

/// A mesh, a solid with triangles and one without, a net and, in two places
/// of a block, an extrusion.
pub fn one_of_each() -> Vec<u8> {
    let sheet = mesh(&[[0.0, 0.0, 0.0], [9.0, 0.0, 0.0], [9.0, 5.0, 0.0], [0.0, 5.0, 2.0]], &[[0, 1, 2, 3]], true, true);
    let corners = [[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0], [-2.0, -2.0]];
    let sides = joined(&corners.windows(2).map(|s| line(s[0], s[1])).collect::<Vec<_>>());
    let objects = vec![
        record(0x20, object(0x4ED7_D4E4, &sheet), 1, 0, &[]),
        record(0x10, object(0x60B5_DBC5, &solid(&[Some(sheet.clone()), Some(sheet)])), 2, 0, &[]),
        record(0x4_0000, object(0xF09B_A4D9, &cube(1, 1)), 3, 0, &[]),
        record(0x10, object(0x60B5_DBC5, &cube_solid(3.0)), 7, 0, &[]),
        record(0x4000_0000, object(EXTRUSION, &extrusion(&sides, 1, None)), 4, 0, &[12, 3]),
        record(0x1000, reference(20, [10.0, 0.0, 0.0]), 5, 0, &[]),
        record(0x1000, reference(20, [20.0, 0.0, 0.0]), 6, 0, &[]),
    ];
    let layers = vec![layer(0, [90, 120, 160, 0], true, 10, 0)];
    file(2, &[(0x1000_0011, layers), (0x1000_0021, vec![block(20, "Peg", &[4])]), (0x1000_0013, objects)])
}

/// A file of Rhino 7 with the given unit and tables.
pub fn file(unit: i32, tables: &[(u32, Vec<Vec<u8>>)]) -> Vec<u8> {
    let units = [ints(&[102, unit]), reals(&[0.01; 3]), ints(&[0, 3]), reals(&[0.0]), ints(&[0])].concat();
    let settings = chunk(0x1000_0015, &chunk(0x2000_8031, &units, true), true);
    let tables = tables.iter().flat_map(|(code, records)| chunk(*code, &records.concat(), true));
    [MAGIC, b"      70", &settings].into_iter().flatten().copied().chain(tables).collect()
}

pub fn id(number: u8) -> Uuid {
    [number; 16]
}

pub fn layer(index: i32, color: [u8; 4], visible: bool, own: u8, above: u8) -> Vec<u8> {
    let parts = [
        vec![0x16],
        ints(&[0, index, 0, 0, 0]),
        color.to_vec(),
        vec![0; 20],
        text("A layer"),
        vec![u8::from(visible)],
        vec![0; 17],
        id(own).to_vec(),
        id(above).to_vec(),
    ];
    chunk(0x2000_8050, &object(0x9580_9813, &parts.concat()), true)
}

/// An object record; `fields` are the numbered ones of its attributes.
pub fn record(kind: u32, shape: Vec<u8>, own: u8, layer: i32, fields: &[u8]) -> Vec<u8> {
    let attributes = [&[0x20][..], &id(own), &ints(&[layer]), fields, &[0]].concat();
    chunk(0x2000_8070, &[short(0x8200_0071, i64::from(kind)), shape, chunk(0x0200_8072, &attributes, true)].concat(), true)
}

pub fn block(own: u8, name: &str, members: &[u8]) -> Vec<u8> {
    let about = chunk(0x4000_8002, &[ints(&[1, 0]), vec![0, 1], id(own).to_vec(), vec![0, 0, 1], text(name)].concat(), true);
    let ids: Vec<u8> = members.iter().flat_map(|m| id(*m)).collect();
    let parts = [about, ints(&[1]), versioned(0, &[]), ints(&[0; 3]), reals(&[0.0; 6]), vec![1], ints(&[members.len() as i32]), ids, vec![0]];
    chunk(0x2000_8076, &object(0x26F8_BFF6, &versioned(0, &parts.concat())), true)
}

pub fn reference(block: u8, shift: [f64; 3]) -> Vec<u8> {
    let [x, y, z] = shift;
    let matrix = [1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, y, 0.0, 0.0, 1.0, z, 0.0, 0.0, 0.0, 1.0];
    object(0xF9CF_B638, &[&[0x10][..], &id(block), &reals(&matrix), &reals(&[0.0; 6])].concat())
}
