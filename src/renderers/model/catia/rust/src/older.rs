//! The display mesh of one body, the way CATIA wrote it up to V5 R18. Display
//! files of other programs are still written like this.

use uniview_model::Mesh;

use crate::bytes::Reader;
use crate::display::{number, packed_normals, packed_points, plain_points, Builder, Face, Table, STYLE};
use crate::wire;

const FACE: u8 = 0x50;
const FLAT_FACE: u8 = 0x51;

/// Reads what follows the bounding sphere of a body.
pub fn read(data: &[u8], at: usize) -> Option<Mesh> {
    let mut reader = Reader::new(data, at);
    let [0xff, 0xff, version, 0] = reader.bytes()? else { return None };
    let length = reader.count()?;
    let faces = if version >= 2 {
        let faces = reader.count()?;
        let _deviations = reader.take(13)?;
        faces
    } else {
        let faces = reader.u32()? as usize;
        reader.take(10)?;
        faces
    };
    let table = read_table(&mut reader, length)?;

    let size = table.index_size();
    let mut builder = Builder::new(&table);
    for _ in 0..faces {
        let face = read_face(&mut reader, size)?;
        reader.byte()?;
        builder.add_faces(&[face], reader.take(STYLE)?)?;
    }
    let mut mesh = builder.finish();
    mesh.edges = read_edges(&mut reader, size);
    Some(mesh)
}

/// Both lists are given by how many numbers they have.
fn read_table(reader: &mut Reader, length: usize) -> Option<Table> {
    let count = length / 3;
    let points = match reader.byte()? {
        0 => packed_points(reader, count, true)?,
        1 => plain_points(reader, count)?,
        _ => return None,
    };
    let 0 = reader.byte()? else { return None };
    let count = reader.count()? / 3;
    let normals = if count == 0 { Vec::new() } else { read_normals(reader, count)? };
    points.iter().flatten().all(|number| number.is_finite()).then_some(Table { points, normals })
}

fn read_normals(reader: &mut Reader, count: usize) -> Option<Vec<[f32; 3]>> {
    type Read = dyn Fn(&mut Reader, usize) -> Option<Vec<[f32; 3]>>;
    let mut read = |read: &Read| {
        let mut after = *reader;
        let normals = read(&mut after, count)?;
        // The two ways are told apart by what has to follow.
        matches!(after.peek(), Some(FACE | FLAT_FACE)).then(|| {
            *reader = after;
            normals
        })
    };
    read(&packed_normals).or_else(|| read(&halved_normals))
}

/// The first releases store two parts of every normal, and then a bit for the
/// direction of each third one.
fn halved_normals(reader: &mut Reader, count: usize) -> Option<Vec<[f32; 3]>> {
    let values = reader.list(count, 4)?;
    let signs = reader.take(count.div_ceil(8))?;
    let normal = |(i, value): (usize, &[u8])| {
        let [a, b] = [0, 2].map(|k| short(&value[k..]));
        let third = (1.0 - a * a - b * b).max(0.0).sqrt();
        [a, b, if signs[i / 8] >> (i % 8) & 1 == 1 { -third } else { third }]
    };
    Some(values.chunks_exact(4).enumerate().map(normal).collect())
}

/// A part of a normal.
fn short(bytes: &[u8]) -> f32 {
    f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32767.0
}

fn read_face<'a>(reader: &mut Reader<'a>, size: usize) -> Option<Face<'a>> {
    let (FACE | FLAT_FACE) = reader.byte()? else { return None };
    wire::skip_form(reader)?;
    let _box_and_sphere = reader.take(40)?;
    let [0, normal] = reader.bytes()? else { return None };
    let (triangles, strips, fans) = (reader.count()?, reader.count()?, reader.count()?);
    let _direction_and_form = reader.take(2)?;
    let normal = match normal {
        0 => None,
        _ => Some(reader.take(6)?).map(|bytes| [0, 2, 4].map(|k| short(&bytes[k..]))),
    };
    // Each kind has its points behind its lengths.
    let mut points = reader.list(triangles, size * 3)?.to_vec();
    let mut lengths = Vec::new();
    for count in [strips, fans] {
        let first = lengths.len();
        lengths.extend(reader.list(count, size)?.chunks_exact(size).map(number));
        let sum = lengths[first..].iter().try_fold(0usize, |sum, length| sum.checked_add(*length))?;
        points.extend(reader.list(sum, size)?);
    }
    Some(Face { normal, triangles, strips, lengths, points: points.into(), size })
}

/// The edges stand behind coarser meshes for the same body. Files of other
/// programs have none.
fn read_edges(reader: &mut Reader, size: usize) -> Option<Vec<wire::Line>> {
    const HAS_EDGES: u8 = 1;
    let _style = reader.take(STYLE)?;
    let [_, coarser] = reader.bytes()?;
    for _ in 0..coarser {
        let _deviation = reader.take(4)?;
        let _style = reader.take(STYLE)?;
        read_face(reader, size)?;
        reader.byte()?;
    }
    let [_, parts] = reader.bytes()?;
    if parts & HAS_EDGES == 0 {
        return None;
    }
    reader.byte()?;
    let count = reader.count()?;
    // Lines where two faces go over into each other smoothly follow; other
    // formats do not show such lines either.
    wire::read_lines(reader, count, true)
}
