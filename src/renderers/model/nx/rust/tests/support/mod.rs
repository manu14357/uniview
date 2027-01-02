//! Writes small NX files: the containers, and the streams in them.

#![allow(dead_code)]

#[path = "../../../../jt/rust/tests/support/mod.rs"]
pub mod jt;

use uniview_model::{Mesh, Scene};

pub type Streams = Vec<(&'static str, Vec<u8>)>;

/// Two corners of the tetrahedron of the JT files, in metres.
pub const EXTENT: [f64; 6] = [0.0, 0.0, 0.0, 3.0, 2.0, 4.0];
/// The places of the corners of its faces.
pub const FACES: [[usize; 3]; 4] = [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];

pub fn u32s(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn f64s(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

const NONE: u32 = u32::MAX;
const END: u32 = 0xffff_fffe;

struct Sectors {
    size: usize,
    scattered: bool,
    data: Vec<u8>,
    next: Vec<u32>,
}

impl Sectors {
    /// Adds a chain of sectors and gives back the first.
    fn add(&mut self, data: &[u8]) -> u32 {
        let first = self.next.len() as u32;
        let count = data.len().div_ceil(self.size) as u32;
        if count == 0 {
            return END;
        }
        // The last one first, or in order.
        let place = |i: u32| first + if self.scattered { count - 1 - i } else { i };
        let mut sectors: Vec<(u32, &[u8])> = (0..count).map(place).zip(data.chunks(self.size)).collect();
        sectors.sort();
        for (_, sector) in &sectors {
            self.data.extend_from_slice(sector);
            self.data.resize(self.data.len().next_multiple_of(self.size), 0);
        }
        let mut next = vec![END; count as usize];
        (1..count).for_each(|i| next[(place(i - 1) - first) as usize] = place(i));
        self.next.extend(next);
        place(0)
    }
}

/// A compound file with sectors of 512 or 4096 bytes.
pub fn compound(streams: &Streams, size: usize, scattered: bool) -> Vec<u8> {
    let mut sectors = Sectors { size, scattered, data: Vec::new(), next: Vec::new() };
    let mut small = Sectors { size: 64, scattered, data: Vec::new(), next: Vec::new() };
    let mut folders: Vec<&str> = streams.iter().map(|(path, _)| path.split_once('/').unwrap().0).collect();
    folders.sort_unstable();
    folders.dedup();

    let entry = |name: &str, kind: u8, [right, child, start, size]: [u32; 4]| {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut entry = name.clone();
        entry.resize(64, 0);
        entry.extend((name.len() as u16 + 2).to_le_bytes());
        entry.extend([kind, 1]);
        entry.extend(u32s(&[NONE, right, child]));
        entry.resize(116, 0);
        entry.extend(u32s(&[start, size, 0]));
        entry
    };
    // The folders come first, and each entry names the next one beside it.
    let mut entries = Vec::new();
    let mut at = folders.len() as u32 + 1;
    let mut files = Vec::new();
    for (i, folder) in folders.iter().enumerate() {
        let own: Vec<_> = streams.iter().filter(|(path, _)| path.split_once('/').unwrap().0 == *folder).collect();
        let right = if i + 1 < folders.len() { i as u32 + 2 } else { NONE };
        entries.extend(entry(folder, 1, [right, at, 0, 0]));
        for (k, (path, data)) in own.iter().enumerate() {
            at += 1;
            let right = if k + 1 < own.len() { at } else { NONE };
            let start = if data.len() < 4096 { small.add(data) } else { sectors.add(data) };
            files.extend(entry(path.split_once('/').unwrap().1, 2, [right, NONE, start, data.len() as u32]));
        }
    }
    let small_start = sectors.add(&small.data);
    let root = entry("Root Entry", 5, [NONE, 1, small_start, small.data.len() as u32]);
    let directory = sectors.add(&[root, entries, files].concat());
    let small_table = sectors.add(&u32s(&small.next));

    let count = sectors.next.len();
    let tables = (1..).find(|tables| (count + tables) * 4 <= tables * size).unwrap();
    let mut table = sectors.next.clone();
    table.extend(vec![0xffff_fffd; tables]);
    table.resize(tables * size / 4, NONE);

    let mut file = vec![0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
    file.resize(30, 0);
    file.extend([if size == 512 { 9 } else { 12 }, 0, 6, 0]);
    file.resize(44, 0);
    file.extend(u32s(&[tables as u32, directory, 0, 4096, small_table, 1, END, 0]));
    file.extend((0..109).flat_map(|i| if i < tables { (count + i) as u32 } else { NONE }.to_le_bytes()));
    file.resize(size, 0);
    [file, sectors.data, u32s(&table)].concat()
}

/// The container of newer versions. The last stream is in the second list.
pub fn newer(streams: &Streams) -> Vec<u8> {
    let list = |title: &[u8], rows: &[(String, u64, u64)]| {
        let mut list = [title, &(rows.len() as u32).to_le_bytes()].concat();
        for (path, start, length) in rows {
            list.extend((path.len() as u32).to_le_bytes());
            list.extend(path.bytes());
            list.extend(start.to_le_bytes());
            list.extend(length.to_le_bytes());
        }
        list
    };
    let (last, first) = streams.split_last().unwrap();
    let mut rows: Vec<_> = first.iter().map(|(path, data)| (format!("/Root/{path}"), 0, data.len() as u64)).collect();
    // The numbers of a folder are not a place in the file.
    rows.insert(0, ("/Root".into(), u64::MAX, 2));
    let mut at = 25 + list(b"HEADER", &rows).len() as u64;
    for row in &mut rows[1..] {
        row.1 = at;
        at += row.2;
    }
    let footer = at + last.1.len() as u64;
    let data = first.iter().flat_map(|(_, data)| data.clone()).collect();
    [
        b"SPLMSSTR\0\0\0\0\0\0\0\0\0".to_vec(),
        footer.to_le_bytes().to_vec(),
        list(b"HEADER", &rows),
        data,
        last.1.clone(),
        list(b"FOOTER", &[(format!("/Root/{}", last.0), at, last.1.len() as u64)]),
    ]
    .concat()
}

/// A tetrahedron as a JT file, moved along x.
pub fn tetrahedron(shift: f64) -> Vec<u8> {
    let mut file = jt::File::new("9.5");
    let mesh = file.tetrahedron();
    file.partition(1, &[2], "").part(2, &[], &[4]).instance(4, &[10], 3).shape(3, &[], &mesh).shift(10, [shift, 0.0, 0.0]);
    file.bytes()
}

/// A stream with the meshes of bodies, in one of the versions of its index.
pub fn meshes(version: u32, documents: &[Vec<u8>]) -> Vec<u8> {
    let (first, row) = match version {
        0..=7 => (8, 8),
        8 => (12, 8),
        _ => (12, 16),
    };
    let mut stream = u32s(&[version, documents.len() as u32]);
    stream.resize(first, 0);
    let mut at = first + row * documents.len();
    for (i, document) in documents.iter().enumerate() {
        if row == 8 {
            stream.extend(u32s(&[i as u32 + 1, at as u32]));
        } else {
            stream.extend([i as u64 + 1, at as u64].iter().flat_map(|v| v.to_le_bytes()));
        }
        at += document.len();
    }
    [stream, documents.concat()].concat()
}

/// How the numbers of objects are written.
#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    Packed,
    /// NX 8.
    Plain,
    /// The two before that.
    Older,
    Oldest,
}

pub const STYLES: [Style; 4] = [Style::Packed, Style::Plain, Style::Older, Style::Oldest];

/// Colour 0 is the background. The others follow from their number.
pub fn color(number: u32) -> [u8; 4] {
    [number as u8, 255 - number as u8, 51, 255]
}

pub fn palette(style: Style) -> Vec<u8> {
    let parts = |number: u32| color(number).map(|part| f64::from(part) / 255.0);
    let mut data = Vec::new();
    if style == Style::Packed {
        data.extend([0xc0, 0x13, 0x0a, 0xc6, 1, 0x80, 217]);
    } else {
        data.extend([0xc6, 0x0a, 0x13, 0, 1, 217, 0, 0, 0]);
    }
    for number in 0..217 {
        let [r, g, b, _] = parts(number);
        if style == Style::Packed {
            if number > 0 {
                data.extend([3, 4, b'R', b'e', b'd']);
                data.extend(packed(Some(number)));
            }
            data.extend(packed(Some(number)));
            data.extend([r, g, b].into_iter().flat_map(packed_float));
        } else {
            if number > 0 {
                data.extend([3, 3, 0, 0, 0, b'R', b'e', b'd', 0, 0, 0, 0]);
            }
            data.extend([0, 0]);
            data.extend(f64s(&[r, g, b]));
        }
    }
    data
}

fn packed(value: Option<u32>) -> Vec<u8> {
    match value {
        None => vec![0],
        Some(value @ 0..=0x7e) => vec![value as u8 + 1],
        Some(value @ 0..=0xfff) => vec![0x80 | (value >> 8) as u8, value as u8],
        Some(value) => vec![0x90, (value >> 8) as u8, value as u8],
    }
}

fn packed_float(value: f64) -> Vec<u8> {
    match value {
        0.0 => vec![0],
        1.0 => vec![1],
        _ => [&[0x60], &(value * 4.0).to_be_bytes()[..]].concat(),
    }
}

/// One body: its number, colour, size, and whether it is hidden.
pub fn body(style: Style, number: u32, color: Option<u32>, extent: [f64; 6], is_hidden: bool) -> Vec<u8> {
    let size = if style == Style::Packed { extent.into_iter().flat_map(packed_float).collect() } else { f64s(&extent) };
    [size, row(style, 0, [number, 1], color, is_hidden, 0)].concat()
}

/// One flat face: the number of its body and its own.
pub fn face(style: Style, body: u32, number: u32, color: Option<u32>) -> Vec<u8> {
    row(style, 2, [body, number], color, false, if style == Style::Packed { 22 } else { 21 })
}

/// A row as some parts of NX 4 and 5 have it: one of a body, or of a flat face.
pub fn early_row(is_body: bool, [body, number]: [u32; 2], color: Option<u32>, is_hidden: bool) -> Vec<u8> {
    let (kind, end, surface) = if is_body { (1, 0x8e, 2) } else { (3, 0x8c, 22) };
    let color = color.map_or(vec![0xc0, 0x7f, 0xff], |color| packed(Some(color)));
    let flags = [0x84, if is_hidden { 4 } else { 0 }];
    [&[kind, 4, 1, 0x47][..], &color, &[2], &flags, &packed(Some(body)), &packed(Some(number)), &[0x93, end, surface]].concat()
}

fn row(style: Style, kind: u8, numbers: [u32; 2], color: Option<u32>, is_hidden: bool, surface: u8) -> Vec<u8> {
    let end = if kind == 0 { 0x8e } else { 0x8c };
    let flag = if is_hidden { 4 } else { 0 };
    if style == Style::Packed {
        let numbers = numbers.map(|number| packed(Some(number))).concat();
        return [&[0x47, kind + 1, 4, 1, 0xc0, 0, 0, flag][..], &packed(color), &packed(Some(1)), &numbers, &[0x93, end, surface, 0]].concat();
    }
    let start: &[u8] = if style == Style::Oldest { &[kind, 0, 3, 0, 0, 0, 0x46, 0] } else { &[0x46, 0, kind, 0, 3, 0, 0, 0] };
    let color = color.map_or(0x7fff, |color| color as u16).to_le_bytes();
    let layer = [1, 0];
    let fields = if style == Style::Plain { [&[flag, 4, 0x41, 0][..], &color, &layer].concat() } else { [&color[..], &layer, &[flag, 0]].concat() };
    [start, &fields, &u32s(&numbers), &[end, 0x13, surface, 0]].concat()
}

/// The tetrahedron as a Parasolid file whose faces have these numbers.
pub fn parasolid(numbers: [u32; 4]) -> Vec<u8> {
    const NO_TOLERANCE: f64 = -3.14158e13;
    /// High numbers are in two parts.
    fn index(value: usize) -> Vec<u8> {
        match value {
            0..=0x7ffe => (value as i16).to_be_bytes().to_vec(),
            _ => [(-((value % 0x7fff) as i16)).to_be_bytes(), ((value / 0x7fff) as u16).to_be_bytes()].concat(),
        }
    }
    let record = |kind: u8, parts: &[&[u8]]| [&[0, kind][..], &parts.concat()].concat();
    let indices = |values: &[usize]| values.iter().flat_map(|v| index(*v)).collect::<Vec<u8>>();
    let id = [0, 0, 0, 9];
    let mut data = b"PS\0\0\0?: TRANSMIT FILE (partition) created by a test".to_vec();
    for (i, corners) in FACES.iter().enumerate() {
        let (face, around) = (2 + i, 40_000 + i);
        let number = numbers[i].to_be_bytes();
        data.extend(record(14, &[&index(face), &number, &index(1), &NO_TOLERANCE.to_be_bytes(), &indices(&[1, 1, around, 1])]));
        let fins = [0, 1, 2].map(|k| 100 + 10 * i + k);
        data.extend(record(15, &[&index(around), &id, &indices(&[1, fins[0], face, 1])]));
        for k in 0..3 {
            let values = [1, around, fins[(k + 1) % 3], fins[(k + 2) % 3], 200 + corners[k], 1, 1, 1, 1];
            data.extend(record(17, &[&index(fins[k]), &indices(&values), b"+"]));
        }
    }
    for (i, corner) in jt::CORNERS.iter().enumerate() {
        data.extend(record(18, &[&index(200 + i), &id, &indices(&[1, 100, 1, 1, 300 + i]), &NO_TOLERANCE.to_be_bytes()]));
        let place = corner.map(|v| f64::from(v).to_be_bytes()).concat();
        data.extend(record(29, &[&index(300 + i), &id, &indices(&[1, 200 + i, 1, 1]), &place]));
    }
    data
}

/// The tetrahedron as a whole Parasolid file, for the body with this number.
pub fn exact(body: u32, numbers: [u32; 4]) -> Vec<u8> {
    enum V {
        Link(u16),
        Int(u32),
        Letter(u8),
        Vector([f64; 3]),
    }
    use V::{Int, Letter, Link, Vector};
    // Where the numbers of each kind of node start.
    let [body_node, shell, region] = [1, 2, 3];
    let [face_node, plane, ring, fins, edges, vertex, point] = [10, 20, 30, 40, 60, 80, 90];
    const EDGES: [[usize; 2]; 6] = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
    let title = |text: &str| [&(text.len() as u32).to_be_bytes()[..], text.as_bytes()].concat();
    let mut data = [b"PS".to_vec(), title(": TRANSMIT FILE created by a test"), title("SCH_1300000_13006"), vec![0; 4]].concat();
    // The letters are the kinds of the fields; those without a value are 0.
    let mut record = |kind: u16, count: Option<u32>, index: u16, fields: &str, set: &[(usize, V)]| {
        data.extend(kind.to_be_bytes());
        data.extend(count.into_iter().flat_map(u32::to_be_bytes));
        data.extend((index + 1).to_be_bytes());
        for (i, field) in fields.bytes().enumerate() {
            match (set.iter().find(|(at, _)| *at == i).map(|(_, value)| value), field) {
                (Some(Link(to)), _) => data.extend((to + 1).to_be_bytes()),
                (Some(Int(value)), _) => data.extend(value.to_be_bytes()),
                (Some(Letter(letter)), _) => data.push(*letter),
                (Some(Vector(v)), _) => data.extend(v.iter().flat_map(|v| v.to_be_bytes())),
                (None, b'p') => data.extend([0, 1]),
                (None, b'd') => data.extend([0; 4]),
                (None, b'f') => data.extend([0; 8]),
                (None, _) => data.push(0),
            }
        }
    };
    let corners = jt::CORNERS.map(|corner| corner.map(f64::from));
    let sub = |a: [f64; 3], b: [f64; 3]| [0, 1, 2].map(|k| a[k] - b[k]);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: [f64; 3]| a.map(|v| v / dot(a, a).sqrt());
    record(12, None, body_node, "dppppppffpppupuuppppppp", &[(14, Letter(1)), (16, Link(shell)), (20, Link(region))]);
    record(13, None, shell, "dpppppppp", &[(2, Link(body_node)), (4, Link(face_node)), (7, Link(region))]);
    record(19, None, region, "dpppppc", &[(2, Link(body_node)), (5, Link(shell)), (6, Letter(b'S'))]);
    // The corners of each face, so that it is seen from outside.
    let mut normals = [[0.0; 3]; 4];
    let faces: [[usize; 3]; 4] = std::array::from_fn(|i| {
        let [a, b, c] = FACES[i];
        let [u, v] = [b, c].map(|k| sub(corners[k], corners[a]));
        normals[i] = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        if dot(normals[i], sub(corners[6 - a - b - c], corners[a])) > 0.0 {
            normals[i] = normals[i].map(|v| -v);
            [a, c, b]
        } else {
            [a, b, c]
        }
    });
    let ends = |face: usize, k: usize| [faces[face][k], faces[face][(k + 1) % 3]];
    let fin = |face: usize, k: usize| fins + (3 * face + k % 3) as u16;
    for face in 0..4 {
        let n = face as u16;
        let links = [(0, Int(numbers[face])), (5, Link(ring + n)), (6, Link(shell)), (7, Link(plane + n)), (8, Letter(b'+'))];
        record(14, None, face_node + n, "dpfpppppcppppp", &links);
        let (start, side) = (corners[faces[face][0]], sub(corners[faces[face][1]], corners[faces[face][0]]));
        let on = [(6, Letter(b'+')), (7, Vector(start)), (8, Vector(unit(normals[face]))), (9, Vector(unit(side)))];
        record(50, None, plane + n, "dpppppcvvv", &on);
        record(15, None, ring + n, "dpppp", &[(2, Link(fin(face, 0))), (3, Link(face_node + n))]);
        for k in 0..3 {
            let [from, to] = ends(face, k);
            let edge = EDGES.iter().position(|edge| *edge == [from.min(to), from.max(to)]).unwrap() as u16;
            let other = (0..12).find(|at| ends(at / 3, at % 3) == [to, from]).unwrap();
            let links = [
                (1, Link(ring + n)),
                (2, Link(fin(face, k + 1))),
                (3, Link(fin(face, k + 2))),
                (4, Link(vertex + to as u16)),
                (5, Link(fins + other as u16)),
                (6, Link(edges + edge)),
                (9, Letter(if from < to { b'+' } else { b'-' })),
            ];
            record(17, None, fin(face, k), "pppppppppc", &links);
        }
    }
    for (i, edge) in EDGES.iter().enumerate() {
        let side = (0..12).find(|at| ends(at / 3, at % 3) == *edge).unwrap();
        record(16, None, edges + i as u16, "dpfppppppp", &[(3, Link(fins + side as u16))]);
    }
    for (i, corner) in corners.iter().enumerate() {
        record(18, None, vertex + i as u16, "dpppppfp", &[(5, Link(point + i as u16))]);
        record(29, None, point + i as u16, "dppppv", &[(5, Vector(*corner))]);
    }
    let name = b"body_id".iter().enumerate().map(|(i, letter)| (i, Letter(*letter))).collect::<Vec<_>>();
    record(79, Some(7), 101, "ccccccc", &name);
    record(80, Some(1), 100, "ppduuuuuuuupllllllllllllllu", &[(1, Link(101))]);
    record(81, Some(1), 102, "dppppppp", &[(1, Link(100)), (2, Link(body_node)), (7, Link(103))]);
    record(82, Some(1), 103, "d", &[(0, Int(body))]);
    data.extend([0, 1, 0, 1]);
    data
}

/// The exact shapes as they follow the objects, packed or not.
pub fn shapes(files: &[Vec<u8>], is_packed: bool) -> Vec<u8> {
    let mut data = b"**END_OF_HEADER*********\n+".to_vec();
    for (i, file) in files.iter().enumerate() {
        if i > 0 {
            data.extend([0xc0, 0xd1, 0xf1, 0xed, 0, 0, 0, 0x80, 0, 0, 0, 0]);
        }
        data.extend(if is_packed { miniz_oxide::deflate::compress_to_vec_zlib(file, 1) } else { file.clone() });
    }
    data
}

/// Which files a part uses, by name, after the name of the part.
pub fn references(own_name: &str, files: &[&str]) -> Vec<u8> {
    let names = [&[own_name], files].concat();
    let (folder, uses) = (names.len() as u32, names.len() as u32 + 1);
    let record: Vec<u8> = (1..=files.len() as u32).flat_map(|i| [vec![1], u32s(&[i, uses, folder, folder]), vec![0; 5]].concat()).collect();
    let start = 25 + 8;
    let mut data = b"EXTREFSTREAM\0\0\0\0".to_vec();
    data.extend(u32s(&[start + record.len() as u32]));
    data.push(0);
    data.extend(u32s(&[1, 6, start]));
    data.extend(record);
    data.extend(u32s(&[names.len() as u32 + 2]));
    for text in [&names[..], &["C:\\parts", "O"]].concat() {
        data.extend((text.len() as u16).to_le_bytes());
        data.extend(text.bytes());
    }
    data
}

/// Where an assembly puts a part. Lengths are in the unit of the file.
pub fn placed(style: Style, part: u8, matrix: [f64; 16]) -> Vec<u8> {
    if style == Style::Packed {
        [vec![0x45, 1, 4, 1], matrix.into_iter().flat_map(packed_float).collect(), vec![1, 0xf0, part]].concat()
    } else {
        [u32s(&[0x44, 3]), f64s(&matrix), u32s(&[7, part.into()])].concat()
    }
}

/// The same in files without the stream of references: what is known of the
/// part are its number, if that is there, and where it was made.
pub fn early_placed(is_packed: bool, part: Option<u32>, origin: &str, matrix: [f64; 16]) -> Vec<u8> {
    if is_packed {
        let text = |text: &str| [&[3, text.len() as u8 + 2], text.as_bytes(), &[0]].concat();
        let numbers = part.map_or(vec![0xff, 7, 0xff, 2], |part| [&[2], &packed(Some(part))[..], &[0xff, 0xff]].concat());
        let places = matrix.into_iter().flat_map(packed_float).collect::<Vec<_>>();
        return [vec![1, 4, 1, 0x45], places, numbers, text(" inherited"), text(origin)].concat();
    }
    let text = |text: &str| [&[3][..], &u32s(&[text.len() as u32 + 1]), text.as_bytes(), &[0]].concat();
    // Without a number of the part, that of the next use is in its place.
    let numbers = u32s(&part.map_or([NONE, 3, NONE, 1], |part| [1, part, NONE, NONE]));
    [vec![3, 0, 0, 0, 0x44, 0], f64s(&matrix), numbers, text(" inherited"), text(origin)].concat()
}

/// The names of the files as these have them among their objects.
pub fn early_names(is_packed: bool, names: &[&str]) -> Vec<u8> {
    let entry = |name: &&str| {
        let text = format!("2RM{name} O");
        let length = if is_packed { vec![text.len() as u8 + 1] } else { u32s(&[text.len() as u32]) };
        [&length[..], text.as_bytes(), &[9, 0, 0, 0], b"D:\\parts"].concat()
    };
    names.iter().flat_map(entry).collect()
}

pub fn read(file: &[u8]) -> Scene {
    uniview_nx::read(file).unwrap()
}

/// What the viewer shows of a file without meshes.
pub fn read_exact(file: &[u8]) -> Scene {
    assert!(error(file).starts_with("NEEDS_EXACT:The shape in this NX part"));
    uniview_parasolid::read(&uniview_nx::exact_part(file)).unwrap()
}

pub fn error(file: &[u8]) -> String {
    uniview_nx::read(file).unwrap_err().to_string()
}

/// The colour of every triangle, with its corners as places in the list of the
/// corners, in order.
pub fn colors(mesh: &Mesh) -> Vec<([usize; 3], [u8; 4])> {
    let place = |p: [f64; 3]| jt::CORNERS.iter().position(|c| (0..3).all(|k| (f64::from(c[k]) * 1000.0 - p[k]).abs() < 1e-3)).unwrap();
    let mut triangles: Vec<_> = mesh
        .triangles
        .iter()
        .map(|triangle| {
            let mut corners = triangle.map(|vertex| place(mesh.positions[vertex as usize]));
            corners.sort_unstable();
            let [a, b, c] = triangle.map(|vertex| mesh.colors[vertex as usize]);
            assert!(a == b && b == c, "a triangle has one colour");
            (corners, a)
        })
        .collect();
    triangles.sort_unstable();
    triangles
}
