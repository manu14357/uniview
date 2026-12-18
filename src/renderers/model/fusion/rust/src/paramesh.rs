//! Mesh bodies, which come in files of their own (`.paramesh`): a list of what
//! the mesh has, and packed streams of numbers.

use std::collections::HashMap;

use uniview_model::{Mesh, Placement};

use crate::lzma;
use crate::segment::Fields;

const MAGIC: &[u8] = b"\x89UDPMESH\r\n\x1a\n";

/// One value for each corner of the triangles: the one of the vertex, unless
/// the corner has its own.
struct Channel<const N: usize> {
    values: Vec<[f32; N]>,
    /// The corners with values of their own, which follow those of the
    /// vertices.
    corners: Vec<u32>,
}

/// A list of numbered fields, each a number or bytes.
struct List<'a>(Vec<(u64, u64, &'a [u8])>);

impl<'a> List<'a> {
    fn read(data: &'a [u8]) -> Option<Self> {
        let mut c = Fields { data, at: 0 };
        let number = |c: &mut Fields| {
            let mut value = 0u64;
            for shift in (0..64).step_by(7) {
                let byte = c.u8()?;
                value |= u64::from(byte & 0x7f) << shift;
                if byte < 0x80 {
                    return Some(value);
                }
            }
            None
        };
        let mut fields = Vec::new();
        while c.at < data.len() {
            let tag = number(&mut c)?;
            let (value, bytes) = match tag & 7 {
                0 => (number(&mut c)?, &[][..]),
                1 => (c.u64()?, &[][..]),
                2 => {
                    let count = usize::try_from(number(&mut c)?).ok()?;
                    (0, c.bytes(count)?)
                }
                5 => (u64::from(c.u32()?), &[][..]),
                _ => return None,
            };
            fields.push((tag >> 3, value, bytes));
        }
        Some(Self(fields))
    }

    fn all(&self, field: u64) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.0.iter().filter(move |f| f.0 == field).map(|f| f.2)
    }

    fn bytes(&self, field: u64) -> Option<&'a [u8]> {
        self.all(field).next()
    }

    fn number(&self, field: u64) -> u64 {
        self.0.iter().find(|f| f.0 == field).map_or(0, |f| f.1)
    }
}

/// A value of the short notes before each stream.
enum Value<'a> {
    Number(u64),
    Text(&'a [u8]),
    List(Vec<u64>),
}

fn value<'a>(c: &mut Fields<'a>, deep: bool) -> Option<Value<'a>> {
    let big = |c: &mut Fields, bytes: usize| c.bytes(bytes).map(|b| b.iter().fold(0, |all, byte| all << 8 | u64::from(*byte)));
    let kind = c.u8()?;
    let list = |c: &mut Fields<'a>, count: u64| {
        let one = |_| match value(c, true)? {
            Value::Number(number) => Some(number),
            _ => None,
        };
        (!deep).then(|| (0..count).map(one).collect::<Option<Vec<_>>>())?.map(Value::List)
    };
    match kind {
        0..=0x7f => Some(Value::Number(u64::from(kind))),
        0x90..=0x9f => list(c, u64::from(kind & 15)),
        0xa0..=0xbf => c.bytes(usize::from(kind & 31)).map(Value::Text),
        0xc2 | 0xc3 => Some(Value::Number(u64::from(kind & 1))),
        0xcc..=0xcf => big(c, 1 << (kind - 0xcc)).map(Value::Number),
        0xd0..=0xd3 => big(c, 1 << (kind - 0xd0)).map(Value::Number),
        0xd9 => {
            let count = usize::from(c.u8()?);
            c.bytes(count).map(Value::Text)
        }
        0xdc => {
            let count = big(c, 2)?;
            list(c, count)
        }
        _ => None,
    }
}

fn map(data: &[u8]) -> Option<Vec<(&[u8], Value<'_>)>> {
    let mut c = Fields { data, at: 0 };
    let count = match c.u8()? {
        kind @ 0x80..=0x8f => usize::from(kind & 15),
        0xde => usize::from(u16::from_be_bytes(c.bytes(2)?.try_into().ok()?)),
        _ => return None,
    };
    let entry = |_| match value(&mut c, true)? {
        Value::Text(name) => Some((name, value(&mut c, false)?)),
        _ => None,
    };
    (0..count).map(entry).collect()
}

/// Reads a stream; parts that were packed one by one are put together again.
fn stream(data: &[u8], inside: bool) -> Option<Vec<u8>> {
    let mut c = Fields { data, at: 0 };
    let notes = usize::from(u16::from_le_bytes(c.bytes(2)?.try_into().ok()?));
    let notes = map(c.bytes(notes)?)?;
    if let Some((_, Value::List(sizes))) = notes.iter().find(|note| note.0 == b"S") {
        let parts = sizes.iter().map(|size| stream(c.bytes(usize::try_from(*size).ok()?)?, true));
        let parts = (!inside).then(|| parts.collect::<Option<Vec<_>>>())??;
        let count = parts.first()?.len() / 4;
        let mut whole = Vec::with_capacity(count * 4 * parts.len());
        for i in 0..count {
            for part in &parts {
                whole.extend_from_slice(part.get(i * 4..i * 4 + 4)?);
            }
        }
        return Some(whole);
    }
    let size = c.u32()? as usize;
    match c.bytes(2)? {
        [0x5d, 0x14 | 0x10] => lzma::unpack(&data[c.at..], size),
        [0x5d, 0xfe] => c.bytes(size).map(<[u8]>::to_vec),
        _ => None,
    }
}

fn numbers<const N: usize>(data: &[u8]) -> Vec<[f32; N]> {
    let number = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    data.chunks_exact(4 * N).map(|b| std::array::from_fn(|i| number(&b[4 * i..]))).collect()
}

/// Numbers that are stored as the step from each to the next, and the last one
/// as it is.
fn steps(data: &[u8]) -> Vec<u32> {
    let mut values: Vec<u32> = data.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    if let Some((last, rest)) = values.split_last_mut() {
        let mut next = *last;
        for value in rest.iter_mut().rev() {
            next = next.wrapping_sub(*value);
            *value = next;
        }
    }
    values
}

/// The corners of the triangles. They are stored as steps only, so the first
/// is the one that puts the lowest on vertex 0.
fn corners(data: &[u8], vertices: usize) -> Option<Vec<u32>> {
    let count = data.len() / 4;
    let mut at = 0i64;
    let mut corners = Vec::with_capacity(count);
    for b in data.chunks_exact(4) {
        corners.push(at);
        at += i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    }
    let lowest = *corners.iter().min()?;
    let corners = corners.into_iter().map(|corner| u32::try_from(corner - lowest).ok().filter(|corner| (*corner as usize) < vertices));
    corners.collect()
}

/// A direction stored as a place on an unfolded octahedron.
fn direction([x, y]: [f32; 2]) -> [f64; 3] {
    let (x, y) = (f64::from(x), f64::from(y));
    let z = 1.0 - x.abs() - y.abs();
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    if z < 0.0 { [(1.0 - y.abs()) * sign(x), (1.0 - x.abs()) * sign(y), z] } else { [x, y, z] }
}

pub struct ParaMesh {
    /// The name that the design knows the mesh by.
    pub id: String,
    points: Vec<[f32; 3]>,
    corners: Vec<u32>,
    normals: Option<Channel<2>>,
    colors: Option<Channel<4>>,
    edges: Vec<u32>,
}

/// Reads a mesh file; `None` if it is damaged or of a kind not known.
pub fn read(data: &[u8]) -> Option<ParaMesh> {
    let mut c = Fields { data: data.strip_prefix(MAGIC)?, at: 0 };
    (c.u32()? == 2).then_some(())?;
    c.bytes(32)?;
    let size = usize::try_from(c.u64()?).ok()?;
    c.u32()?;
    let list = List::read(c.bytes(size)?)?;
    let mut names = Vec::new();
    let mut packed = Vec::new();
    while let Some(size) = c.u64().and_then(|size| usize::try_from(size).ok()) {
        let kind = c.u32()?;
        let chunk = c.bytes(size)?;
        match kind {
            3 => {
                for (name, number) in map(chunk)? {
                    if let Value::Number(number) = number {
                        names.push((number, name));
                    }
                }
            }
            4 => packed.push(chunk),
            _ => {}
        }
    }
    names.sort_unstable();
    let packed: HashMap<&[u8], &[u8]> = names.into_iter().map(|name| name.1).zip(packed).collect();
    let open = |name: Option<&[u8]>| stream(packed.get(name?)?, false);

    let points = numbers::<3>(&open(list.bytes(21))?);
    let corners = corners(&open(list.bytes(22))?, points.len())?;
    let channels: Vec<List> = list.all(4).filter_map(List::read).collect();
    let channel = |role: u64, code: u64| {
        let found = channels.iter().filter(|channel| channel.number(2) == role);
        let mut found = found.filter_map(|channel| List::read(channel.bytes(5)?).filter(|entry| entry.number(1) == code));
        let entry = found.next()?;
        Some((open(entry.bytes(2))?, entry.bytes(3).map(|name| open(Some(name))).map_or(Some(Vec::new()), |data| data.map(|data| steps(&data)))?))
    };
    let normals = channel(0, 5).map(|(values, corners)| Channel { values: numbers(&values), corners });
    let colors = channel(4, 4).map(|(values, corners)| Channel { values: numbers(&values), corners });
    let edges = list.bytes(7).and_then(List::read).and_then(|list| open(list.bytes(4))).map(|data| steps(&data)).unwrap_or_default();
    let id = list.all(8).filter_map(List::read).find(|entry| entry.bytes(1) == Some(b"fusion_uuid"))?;
    let id = String::from_utf8_lossy(id.bytes(3)?).into_owned();
    Some(ParaMesh { id, points, corners, normals, colors, edges })
}

impl<const N: usize> Channel<N> {
    /// Which of the values each corner has.
    fn places(&self, corners: &[u32], vertices: usize) -> Option<Vec<u32>> {
        let mut places = corners.to_vec();
        for (i, corner) in self.corners.iter().enumerate() {
            *places.get_mut(*corner as usize)? = u32::try_from(vertices + i).ok()?;
        }
        (self.values.len() >= vertices + self.corners.len()).then_some(places)
    }
}

impl ParaMesh {
    /// The mesh in millimetres where `placement` puts it. `color` is for a
    /// mesh without colours.
    pub fn mesh(&self, placement: &Placement, color: [u8; 4]) -> Mesh {
        let count = self.points.len();
        let place = |p: [f32; 3]| {
            let p = p.map(|part| f64::from(part) * 10.0);
            placement.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3])
        };
        // Directions turn with the sides of the box that the axes become.
        let [a, b, c] = placement.map(|row| [row[0], row[1], row[2]]);
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let turn = [cross(b, c), cross(c, a), cross(a, b)];
        let mirrored = a[0] * turn[0][0] + a[1] * turn[0][1] + a[2] * turn[0][2] < 0.0;
        let turned = |uv: [f32; 2]| {
            let d = direction(uv);
            let n = turn.map(|row| row[0] * d[0] + row[1] * d[1] + row[2] * d[2]);
            let size = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-300);
            n.map(|part| (if mirrored { -part } else { part } / size) as f32)
        };
        let normals = self.normals.as_ref().and_then(|channel| Some((channel, channel.places(&self.corners, count)?)));
        let colors = self.colors.as_ref().and_then(|channel| Some((channel, channel.places(&self.corners, count)?)));
        let mut mesh = Mesh::default();
        let mut triangles = Vec::with_capacity(self.corners.len());
        // Corners with the same vertex, direction and colour become one; those
        // of a vertex form a chain.
        let mut first = vec![u32::MAX; count];
        let mut made: Vec<([u32; 2], u32)> = Vec::with_capacity(count);
        for (i, vertex) in self.corners.iter().enumerate() {
            let own = [normals.as_ref().map(|n| &n.1), colors.as_ref().map(|n| &n.1)].map(|places| places.map_or(0, |places| places[i]));
            let mut at = first[*vertex as usize];
            while at != u32::MAX && made[at as usize].0 != own {
                at = made[at as usize].1;
            }
            if at == u32::MAX {
                at = made.len() as u32;
                made.push((own, first[*vertex as usize]));
                first[*vertex as usize] = at;
                mesh.positions.push(place(self.points[*vertex as usize]));
                if let Some((channel, _)) = &normals {
                    mesh.normals.push(turned(channel.values[own[0] as usize]));
                }
                let own_color = colors.as_ref().map(|(channel, _)| channel.values[own[1] as usize].map(|part| (part * 255.0).round() as u8));
                mesh.colors.push(own_color.unwrap_or(color));
            }
            triangles.push(at);
        }
        mesh.triangles = triangles.chunks_exact(3).map(|t| if mirrored { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] }).collect();
        if !self.edges.is_empty() {
            let point = |i: u32| self.points.get(i as usize).map(|p| place(*p));
            mesh.edges = Some(self.edges.chunks_exact(2).filter_map(|e| Some(vec![point(e[0])?, point(e[1])?])).collect());
        }
        mesh
    }
}

#[cfg(test)]
mod tests {
    use uniview_model::IDENTITY;

    use super::{MAGIC, read};

    fn field(list: &mut Vec<u8>, number: u8, bytes: &[u8]) {
        list.extend_from_slice(&[number << 3 | 2, 0, bytes.len() as u8]);
        // Field numbers above 15 need two bytes.
        if number > 15 {
            list.splice(list.len() - 3..list.len() - 1, [(number << 3 | 2) | 0x80, number >> 4]);
        } else {
            list.remove(list.len() - 2);
        }
        list.extend_from_slice(bytes);
    }

    fn chunk(file: &mut Vec<u8>, kind: u32, bytes: &[u8]) {
        file.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        file.extend_from_slice(&kind.to_le_bytes());
        file.extend_from_slice(bytes);
    }

    /// A pyramid of four triangles on a square, stored as it is.
    fn pyramid() -> Vec<u8> {
        let points: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let corners: [i32; 12] = [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3];
        let mut steps: Vec<i32> = corners.windows(2).map(|pair| pair[1] - pair[0]).collect();
        steps.push(0);
        let mut list = Vec::new();
        field(&mut list, 21, b"p");
        field(&mut list, 22, b"c");
        let mut id = Vec::new();
        field(&mut id, 1, b"fusion_uuid");
        field(&mut id, 3, b"mesh-1");
        field(&mut list, 8, &id);
        let mut file = MAGIC.to_vec();
        file.extend_from_slice(&2u32.to_le_bytes());
        file.extend_from_slice(&[0; 32]);
        file.extend_from_slice(&(list.len() as u64).to_le_bytes());
        file.extend_from_slice(&1u32.to_le_bytes());
        file.extend_from_slice(&list);
        chunk(&mut file, 3, &[0x82, 0xa1, b'p', 0, 0xa1, b'c', 1]);
        for data in [points.as_flattened().iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>(), steps.iter().flat_map(|n| n.to_le_bytes()).collect()] {
            let mut stream = vec![1, 0, 0x80];
            stream.extend_from_slice(&(data.len() as u32).to_le_bytes());
            stream.extend_from_slice(&[0x5d, 0xfe]);
            stream.extend_from_slice(&data);
            chunk(&mut file, 4, &stream);
        }
        file
    }

    #[test]
    fn reads_a_mesh() {
        let data = pyramid();
        let found = read(&data).unwrap();
        assert_eq!(found.id, "mesh-1");
        let mesh = found.mesh(&IDENTITY, [1, 2, 3, 255]);
        assert_eq!(mesh.positions.len(), 4);
        assert_eq!(mesh.triangles, [[0, 1, 2], [0, 2, 3], [0, 3, 1], [2, 1, 3]]);
        assert_eq!(mesh.positions[3], [0.0, 0.0, 10.0]);
        let mirror = [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
        assert_eq!(found.mesh(&mirror, [0; 4]).triangles[0], [0, 2, 1]);
        for cut in 0..data.len() {
            drop(read(&data[..cut]).map(|found| found.mesh(&IDENTITY, [0; 4])));
        }
        for at in 0..data.len() {
            let mut broken = data.clone();
            broken[at] ^= 0xa5;
            drop(read(&broken).map(|found| found.mesh(&IDENTITY, [0; 4])));
        }
    }
}
