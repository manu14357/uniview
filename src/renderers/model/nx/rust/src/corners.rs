//! Which face of a mesh is which face of the list. The meshes do not have the
//! faces in the order of the list, so faces are told by their corners: these
//! are in the exact shapes, which are Parasolid data inside the part, and the
//! meshes have them in the same places.

use std::borrow::Cow;
use std::cmp::Reverse;

use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

use crate::bytes::find_all;

const METRE: f64 = 1000.0;
/// How far a corner can be off in a mesh, in millimetres.
const NEAR: f64 = 1e-3;
/// Exact shapes of one part can take some ten megabytes.
const MAX_SIZE: usize = 1 << 28;
/// More edges than any face has.
const MAX_EDGES: usize = 1 << 16;

// The kinds of Parasolid records that lead from a face to its corners.
const FACE: usize = 14;
const LOOP: usize = 15;
const EDGE: usize = 16;
const FIN: usize = 17;
const VERTEX: usize = 18;
const POINT: usize = 29;
const CIRCLE: usize = 31;
const KINDS: usize = 32;

type Point = [f64; 3];

/// A face of the list: its number, and whether it is flat.
#[derive(Clone, Copy)]
pub struct Listed {
    pub number: u32,
    pub is_flat: bool,
}

/// A mesh as it is compared: every vertex with its place along one direction
/// and a face it is part of, and which faces are flat.
pub struct Mesh {
    vertices: Vec<(f64, Point, u32)>,
    flat: Vec<bool>,
}

/// The exact shapes of a part. They are read when they are needed, as it takes
/// long to unpack them.
pub struct Solids<'a> {
    objects: &'a [u8],
    /// What comes before the others.
    marks: std::vec::IntoIter<usize>,
    /// How much may still be unpacked.
    left: usize,
    read: Vec<Solid<'a>>,
}

/// The shapes one after another, as Parasolid data.
impl<'a> Iterator for Solids<'a> {
    type Item = Cow<'a, [u8]>;

    fn next(&mut self) -> Option<Cow<'a, [u8]>> {
        loop {
            let start = self.marks.next()?;
            let end = self.marks.as_slice().first().copied().filter(|end| *end > start).unwrap_or(self.objects.len());
            if let Some(data) = unpack(&self.objects[start..end], self.left) {
                self.left -= data.len();
                return Some(data);
            }
        }
    }
}

struct Solid<'a> {
    data: Cow<'a, [u8]>,
    /// Per kind the index of a record and where it goes on after that. Some are
    /// other bytes that look like a record.
    records: [Vec<(u32, u32)>; KINDS],
}

impl<'a> Solids<'a> {
    pub fn new(objects: &'a [u8]) -> Self {
        const FIRST: &[u8] = b"END_OF_HEADER";
        const OTHER: &[u8] = &[0xc0, 0xd1, 0xf1, 0xed];
        let marks: Vec<usize> = find_all(objects, FIRST).take(1).chain(find_all(objects, OTHER)).collect();
        Self { objects, marks: marks.into_iter(), left: MAX_SIZE, read: Vec::new() }
    }

    fn get(&mut self, place: usize) -> Option<&Solid<'a>> {
        while self.read.len() <= place {
            let data = self.next()?;
            self.read.push(Solid::new(data));
        }
        self.read.get(place)
    }

    /// For every face of the mesh its place in `list`, if that can be told. A
    /// face of the list can be in several pieces in the mesh.
    pub fn places(&mut self, list: &[Listed], mut mesh: Mesh) -> Vec<Option<usize>> {
        mesh.vertices.sort_unstable_by(|(a, ..), (b, ..)| a.total_cmp(b));
        let mut by_number: Vec<usize> = (0..list.len()).collect();
        by_number.sort_unstable_by_key(|place| list[*place].number);
        let mut faces = Vec::new();
        let mut is_found = vec![false; list.len()];
        let mut missing = list.len();
        let mut next = 0;
        // The same shape can be there again in an earlier state. Some faces are
        // never found, and these are no reason to look at all the others.
        while missing * 20 > list.len() {
            let Some(solid) = self.get(next) else { break };
            next += 1;
            for (index, _) in &solid.records[FACE] {
                let Some((number, first_loop)) = solid.face(*index) else { continue };
                let Ok(place) = by_number.binary_search_by_key(&number, |place| list[*place].number) else { continue };
                let place = by_number[place];
                let corners = solid.corners(*index, first_loop);
                let here = mesh.faces_with(&corners);
                if here.iter().any(|(_, found)| *found == corners.len()) && !std::mem::replace(&mut is_found[place], true) {
                    missing -= 1;
                }
                if !here.is_empty() {
                    faces.push((place, corners.len(), here));
                }
            }
        }
        // Those with many corners leave the least doubt, and go first.
        faces.sort_by_key(|(_, corners, _)| Reverse(*corners));
        let mut places = vec![None; mesh.flat.len()];
        let mut is_used = vec![false; list.len()];
        let is_alike = |face: u32, place: usize| mesh.flat[face as usize] == list[place].is_flat;
        for (place, corners, here) in &faces {
            let whole = here.iter().filter(|(_, found)| found == corners).map(|(face, _)| *face);
            let free = whole.filter(|face| places[*face as usize].is_none());
            if let Some(face) = free.max_by_key(|face| is_alike(*face, *place)).filter(|_| !is_used[*place]) {
                places[face as usize] = Some(*place);
                is_used[*place] = true;
            }
        }
        // What is left are pieces, which have only some of the corners.
        let is_whole: Vec<bool> = places.iter().map(Option::is_some).collect();
        let mut most = vec![1; mesh.flat.len()];
        for (place, _, here) in &faces {
            for (face, found) in here {
                let most = &mut most[*face as usize];
                if !is_whole[*face as usize] && *found > *most && is_alike(*face, *place) {
                    *most = *found;
                    places[*face as usize] = Some(*place);
                }
            }
        }
        places
    }
}

impl Mesh {
    /// Whether the faces are in the order of the list. Many meshes have it, and
    /// flat and other faces in the same places are enough to know.
    pub fn is_in_order(&self, list: &[Listed]) -> bool {
        const ENOUGH: usize = 3;
        let flat = self.flat.iter().filter(|flat| **flat).count();
        let is_clear = flat.min(self.flat.len() - flat) >= ENOUGH;
        is_clear && self.flat.iter().eq(list.iter().map(|face| &face.is_flat))
    }

    pub fn new(vertices: impl Iterator<Item = (Point, u32)>, flat: Vec<bool>) -> Self {
        Self { vertices: vertices.map(|(point, face)| (along(&point), point, face)).collect(), flat }
    }

    /// The faces with some of these corners, and how many.
    fn faces_with(&self, corners: &[Point]) -> Vec<(u32, usize)> {
        let mut faces = Vec::new();
        for corner in corners {
            let place = along(corner);
            let first = self.vertices.partition_point(|(other, ..)| *other < place - 2.0 * NEAR);
            let near = self.vertices[first..].iter().take_while(|(other, ..)| *other <= place + 2.0 * NEAR);
            // A face can have the same place more than once.
            let mut here: Vec<u32> = near.filter(|(_, point, _)| is_near(point, corner)).map(|(.., face)| *face).collect();
            here.sort_unstable();
            here.dedup();
            faces.append(&mut here);
        }
        faces.sort_unstable();
        faces.chunk_by(u32::eq).map(|same| (same[0], same.len())).collect()
    }
}

/// The place of a point along a direction that hardly any face is square to,
/// so that few points share one.
fn along(point: &Point) -> f64 {
    const DIRECTION: Point = [0.531, 0.647, 0.547];
    point.iter().zip(DIRECTION).map(|(a, b)| a * b).sum()
}

fn is_near(a: &Point, b: &Point) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= NEAR)
}

/// A shape somewhere after a mark: packed, or as it is in older files. Deltas,
/// which are earlier states of a shape, are left out.
fn unpack(data: &[u8], max_size: usize) -> Option<Cow<'_, [u8]>> {
    const START: &[u8] = b"PS\0\0";
    const MAX_HEADER: usize = 160;
    const HEAD: usize = 100;
    let is_delta = |head: &[u8]| find_all(head, b"(deltas)").next().is_some();
    (0..data.len().min(MAX_HEADER)).find_map(|start| {
        let data = &data[start..];
        match data {
            [b'P', ..] if data.starts_with(START) => Some((!is_delta(&data[..data.len().min(HEAD)])).then_some(Cow::Borrowed(data))),
            [0x78, 1 | 0x5e | 0x9c | 0xda, ..] => {
                // The first bytes show whether it is worth unpacking.
                let head = match decompress_to_vec_zlib_with_limit(&data[..data.len().min(1 << 12)], HEAD) {
                    Ok(head) => head,
                    Err(error) => error.output,
                };
                let all = || decompress_to_vec_zlib_with_limit(data, max_size).ok().map(Cow::Owned);
                head.starts_with(START).then(|| if is_delta(&head) { None } else { all() })
            }
            _ => None,
        }
    })?
}

impl<'a> Solid<'a> {
    fn new(data: Cow<'a, [u8]>) -> Self {
        let mut records: [Vec<(u32, u32)>; KINDS] = std::array::from_fn(|_| Vec::new());
        for (at, pair) in data.windows(2).enumerate() {
            if let ([0, kind @ (14..=18 | 29 | 31)], Ok(at)) = (pair, u32::try_from(at)) {
                let mut rest = Fields { data: &data, at: at as usize + 2 };
                // Only the first of a kind has this, which stands for its layout.
                if rest.data.get(rest.at) == Some(&0xff) {
                    rest.at += 1;
                }
                if let Some(index) = rest.index() {
                    records[usize::from(*kind)].push((index, rest.at as u32));
                }
            }
        }
        for records in &mut records {
            records.sort_unstable();
        }
        Self { data, records }
    }

    /// The record with an index, when `read` takes it for one.
    fn record<T>(&self, kind: usize, index: u32, read: impl Fn(Fields) -> Option<T>) -> Option<T> {
        let records = &self.records[kind];
        let first = records.partition_point(|(other, _)| *other < index);
        let same = records[first..].iter().take_while(|(other, _)| *other == index);
        same.map(|(_, at)| Fields { data: &self.data, at: *at as usize }).find_map(read)
    }

    /// The number of a face and its first loop.
    fn face(&self, index: u32) -> Option<(u32, u32)> {
        self.record(FACE, index, |mut face| {
            let number = face.whole()?;
            face.skip(1)?;
            face.is_tolerance()?;
            face.skip(2)?;
            Some((number, face.index()?))
        })
    }

    fn corners(&self, face: u32, first_loop: u32) -> Vec<Point> {
        let mut corners = Vec::new();
        let mut next = first_loop;
        let mut edges = 0;
        while next > 1 && edges < MAX_EDGES {
            let own = next;
            let read = |mut record: Fields| {
                record.whole()?;
                record.skip(1)?;
                let fin = record.index()?;
                (record.index()? == face).then_some((fin, record.index()?))
            };
            let Some((first_fin, next_loop)) = self.record(LOOP, own, read) else { break };
            let mut fin = first_fin;
            while edges < MAX_EDGES {
                edges += 1;
                let read = |mut record: Fields| {
                    record.skip(1)?;
                    (record.index()? == own).then_some(())?;
                    let next_fin = record.index()?;
                    record.skip(1)?;
                    let vertex = record.index()?;
                    record.skip(1)?;
                    Some((next_fin, vertex, record.index()?))
                };
                let Some((next_fin, vertex, edge)) = self.record(FIN, fin, read) else { break };
                let corner = if vertex > 1 { self.vertex(vertex) } else { self.start(edge) };
                corners.extend(corner);
                fin = next_fin;
                if fin == first_fin {
                    break;
                }
            }
            next = next_loop;
        }
        corners.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        corners.dedup();
        corners
    }

    fn vertex(&self, index: u32) -> Option<Point> {
        let point = self.record(VERTEX, index, |mut vertex| {
            vertex.whole()?;
            vertex.skip(4)?;
            let point = vertex.index()?;
            vertex.is_tolerance()?;
            Some(point)
        })?;
        self.record(POINT, point, |mut point| {
            point.whole()?;
            point.skip(1)?;
            (point.index()? == index).then_some(())?;
            point.skip(2)?;
            Some(point.point()?.map(|value| value * METRE))
        })
    }

    /// Where a full circle starts, which has no vertex. Meshes have a vertex
    /// there as well.
    fn start(&self, edge: u32) -> Option<Point> {
        let curve = self.record(EDGE, edge, |mut edge| {
            edge.whole()?;
            edge.skip(1)?;
            edge.is_tolerance()?;
            edge.skip(3)?;
            edge.index()
        })?;
        self.record(CIRCLE, curve, |mut circle| {
            circle.whole()?;
            circle.skip(5)?;
            circle.at += 1;
            let (center, _normal, axis, radius) = (circle.point()?, circle.point()?, circle.point()?, circle.real()?);
            let length: f64 = axis.iter().map(|part| part * part).sum();
            ((length - 1.0).abs() < 1e-6).then(|| [0, 1, 2].map(|i| (center[i] + axis[i] * radius) * METRE))
        })
    }
}

/// The fields of a Parasolid record, one after the other.
struct Fields<'a> {
    data: &'a [u8],
    at: usize,
}

impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = *self.data.get(self.at..)?.first_chunk()?;
        self.at += N;
        Some(bytes)
    }

    fn whole(&mut self) -> Option<u32> {
        self.take().map(u32::from_be_bytes)
    }

    fn real(&mut self) -> Option<f64> {
        self.take().map(f64::from_be_bytes)
    }

    fn point(&mut self) -> Option<Point> {
        Some([self.real()?, self.real()?, self.real()?])
    }

    /// The index of another record; 1 is none. High ones have a second part and
    /// are negative.
    fn index(&mut self) -> Option<u32> {
        let low = self.take().map(i16::from_be_bytes)?;
        let high = if low < 0 { self.take().map(u16::from_be_bytes)? } else { 0 };
        Some(u32::from(high) * 0x7fff + u32::from(low.unsigned_abs()))
    }

    fn skip(&mut self, indices: usize) -> Option<()> {
        (0..indices).try_for_each(|_| self.index().map(|_| ()))
    }

    /// A tolerance is a small length, or this number when there is none.
    fn is_tolerance(&mut self) -> Option<()> {
        const NONE: f64 = -3.14158e13;
        let value = self.real()?;
        (value == NONE || (value > 0.0 && value < 1.0)).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_where_a_circle_starts() {
        let mut data = vec![0, EDGE as u8, 0, 5, 0, 0, 0, 9, 0, 1];
        data.extend((-3.14158e13_f64).to_be_bytes());
        data.extend([0, 1, 0, 1, 0, 1, 0, 7]);
        // This is the first circle, which has a mark for its layout.
        data.extend([0, CIRCLE as u8, 0xff, 0, 7, 0, 0, 0, 9, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, b'+']);
        let numbers = [1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.5];
        data.extend(numbers.iter().flat_map(|v: &f64| v.to_be_bytes()));
        assert_eq!(Solid::new(data.into()).start(5), Some([1000.0, 2500.0, 3000.0]));
    }

    #[test]
    fn knows_when_faces_are_in_order() {
        let list: Vec<Listed> = (0..8).map(|i| Listed { number: i, is_flat: i % 3 == 0 }).collect();
        let mesh = |flat: Vec<bool>| Mesh::new(std::iter::empty(), flat);
        let flat: Vec<bool> = list.iter().map(|face| face.is_flat).collect();
        assert!(mesh(flat.clone()).is_in_order(&list));
        assert!(!mesh(flat[1..].to_vec()).is_in_order(&list[1..]), "two flat faces are too few");
        assert!(!mesh(flat[..7].to_vec()).is_in_order(&list));
        assert!(!mesh(flat.into_iter().rev().collect()).is_in_order(&list));
    }
}
