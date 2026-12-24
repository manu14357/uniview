//! The triangles SolidWorks keeps of every face for its own display.
//!
//! A body has a count of faces. Each face has the lengths of its triangle
//! strips, positions in metres, normals, and for every side of every triangle
//! the number of the model edge it lies on, or 0.

use uniview_model::Mesh;

use crate::bytes::{u16_at, u32_at, vector, Reader};
use crate::display::find_use;
use crate::looks::is_list;

pub const BODY_CLASS: &[u8] = b"\xff\xff\x01\x00\x14\x00uoTempBodyTessData_c";
pub const FACE_CLASS: &[u8] = b"\xff\xff\x01\x00\x14\x00uoTempFaceTessData_c";
const METRE: f64 = 1000.0;
/// Size and kind of what the six tables of a face hold.
const TABLES: [(u32, u32); 6] = [(4, 8), (12, 100), (12, 100), (4, 8), (4, 8), (1, 8)];
const FIRST_TABLE: [u8; 12] = [4, 0, 0, 0, 8, 0, 0, 0, 2, 0, 0, 0];
/// Edge numbers above this are not looked up to leave out the second copy.
const MOST_EDGES: usize = 1 << 22;

/// Where the parts of a face are in the data.
pub struct Face<'a> {
    /// Its header, which the tag of its object comes before.
    pub start: usize,
    pub end: usize,
    strips: &'a [u8],
    positions: &'a [u8],
    normals: &'a [u8],
    sides: &'a [u8],
}

/// The first place where bodies can start: their count.
pub fn first_bodies(data: &[u8]) -> Option<usize> {
    crate::bytes::find(data, BODY_CLASS, 2, data.len()).map(|at| at - 2)
}

/// Where the count of the bodies is whose first face has its tables here.
pub fn count_before(data: &[u8], at: usize) -> Option<usize> {
    let face = data.get(at..)?.starts_with(&FIRST_TABLE).then(|| face_at(data, at)).flatten()?;
    let (tag, _) = body_tag(data, &face)?;
    tag.checked_sub(2).filter(|at| u16_at(data, *at) != Some(0))
}

/// Where the tag of a body is, before the count of its faces and the tag of the
/// first one, and that count.
fn body_tag(data: &[u8], face: &Face) -> Option<(usize, u16)> {
    let before = &data[..face.start];
    let count_at = before.strip_suffix(FACE_CLASS).unwrap_or(&before[..before.len().checked_sub(2)?]).len().checked_sub(2)?;
    let count = u16_at(data, count_at).filter(|count| *count != 0)?;
    if data[..count_at].ends_with(BODY_CLASS) {
        return Some((count_at - BODY_CLASS.len(), count));
    }
    let tag = count_at.checked_sub(2)?;
    let is_tag = |at| u16_at(data, at).is_some_and(|tag| tag & 0x8000 != 0);
    (is_tag(tag) && is_tag(face.start - 2) || before.ends_with(FACE_CLASS) && is_tag(tag)).then_some((tag, count))
}

/// The next part in a stream with the faces of parts one after the other: its
/// key and its faces. Before the first face are the key and how many there are.
pub fn record(data: &[u8], mut at: usize) -> Option<([u8; 8], Vec<Face<'_>>)> {
    loop {
        let first = next_face(data, at)?;
        at = first.end;
        let Some((key, count)) = first.start.checked_sub(12).and_then(|at| Some((*data[at..].first_chunk()?, u32_at(data, at + 8)?))) else {
            continue;
        };
        let mut faces = vec![first];
        for _ in 1..count {
            let face = next_face(data, at)?;
            at = face.end;
            faces.push(face);
        }
        return Some((key, faces));
    }
}

/// Bodies that follow each other, as far as they are there.
#[derive(Default)]
pub struct Bodies<'a> {
    /// The faces of each. A body without any has no display mesh.
    pub faces: Vec<Vec<Face<'a>>>,
    /// Which of them have faces, and where these bodies start.
    pub starts: Vec<(usize, usize)>,
    /// Whether these are all that were counted.
    pub is_all: bool,
}

/// The faces of every body, when all that are counted at `at` are there.
pub fn read(data: &[u8], at: usize) -> Option<Vec<Vec<Face<'_>>>> {
    let bodies = read_from(data, at + 2, u16_at(data, at)?.into());
    bodies.is_all.then_some(bodies.faces)
}

/// The next `count` bodies of a part, after their count or another body.
pub fn read_from(data: &[u8], at: usize, count: usize) -> Bodies<'_> {
    let mut bodies = Bodies::default();
    bodies.is_all = add(data, at, count, &mut bodies).is_some();
    bodies
}

fn add<'a>(data: &'a [u8], mut at: usize, count: usize, bodies: &mut Bodies<'a>) -> Option<()> {
    while bodies.faces.len() < count {
        let next = next_face(data, at);
        let next = next.and_then(|face| Some((body_tag(data, &face)?, face)));
        // Bodies that are not shown are only named. What comes after the next use
        // of a part is not of this one.
        let end = next.as_ref().map_or(data.len(), |((tag, _), _)| *tag);
        let next_use = find_use(data, at, end);
        let end = next_use.unwrap_or(end);
        let known = next.as_ref().and_then(|((tag, _), _)| u16_at(data, *tag));
        let left = count - bodies.faces.len();
        bodies.faces.extend((at..end).filter(|at| after_hidden(data, *at, known).is_some()).take(left).map(|_| Vec::new()));
        if bodies.faces.len() == count {
            break;
        }
        let ((start, faces), first) = next.filter(|_| next_use.is_none())?;
        let mut body = Vec::with_capacity(faces.into());
        at = first.end;
        body.push(first);
        for _ in 1..faces {
            let face = next_face(data, at)?;
            // Some faces have no triangles. Going on for them would take those
            // of the parts that follow.
            if body_tag(data, &face).is_some() && find_use(data, at, face.start).is_some() {
                bodies.starts.push((bodies.faces.len(), start));
                bodies.faces.push(body);
                return None;
            }
            at = face.end;
            body.push(face);
        }
        bodies.starts.push((bodies.faces.len(), start));
        bodies.faces.push(body);
    }
    Some(())
}

/// Whether a part starts with a body that is not shown: the count of the bodies
/// is at `at`, and `tag` is that of bodies.
pub fn starts_hidden(data: &[u8], at: usize, tag: Option<u16>) -> bool {
    u16_at(data, at) != Some(0) && after_hidden(data, at + 2, tag).is_some()
}

/// The place after the count of faces of the body here, if it has none of them.
pub fn after_hidden(data: &[u8], at: usize, tag: Option<u16>) -> Option<usize> {
    const ZEROS: [u8; 64] = [0; 64];
    let count = match data.get(at..)? {
        rest if rest.starts_with(BODY_CLASS) => at + BODY_CLASS.len(),
        _ if tag != Some(0xffff) && tag.is_some() && u16_at(data, at) == tag => at + 2,
        _ => return None,
    };
    let after = count + 2;
    let rest = data.get(after..).filter(|_| u16_at(data, count) != Some(0))?;
    if rest.starts_with(&ZEROS) {
        return Some(after);
    }
    // Newer ones have their name and appearance after a number.
    let number = 4 * (0..8).take_while(|i| u32_at(rest, 4 * i) == Some(0)).count();
    let is_new_object = u16_at(rest, number + 16).is_some_and(|tag| tag & 0x8000 != 0);
    (number >= 12 && u32_at(rest, number + 4) == Some(0) && is_list(rest, number + 8) && is_new_object).then_some(after)
}

fn next_face(data: &[u8], mut at: usize) -> Option<Face<'_>> {
    loop {
        at = crate::bytes::find(data, &FIRST_TABLE, at, usize::MAX)?;
        if let Some(face) = face_at(data, at) {
            return Some(face);
        }
        at += 1;
    }
}

fn face_at(data: &[u8], at: usize) -> Option<Face<'_>> {
    let mut reader = Reader::new(data, at);
    let mut tables = [&data[..0]; TABLES.len()];
    for (table, (size, kind)) in tables.iter_mut().zip(TABLES) {
        if (reader.u32()?, reader.u32()?, reader.u32()?) != (size, kind, 2) {
            return None;
        }
        let count = reader.u32()? as usize;
        *table = reader.take(count.checked_mul(size as usize)?)?;
    }
    let [strips, positions, normals, sides, ..] = tables;
    // Newer files have 32 more bytes between the counts and the tables.
    let count = (strips.len() / 4) as u32;
    let start = [8, 40].into_iter().filter_map(|before| at.checked_sub(before)).find(|start| u32_at(data, start + 4) == Some(count))?;
    Some(Face { start, end: reader.at, strips, positions, normals, sides })
}

fn numbers(data: &[u8]) -> impl Iterator<Item = u32> + '_ {
    data.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn vectors(data: &[u8]) -> impl Iterator<Item = [f32; 3]> + '_ {
    data.chunks_exact(12).filter_map(|b| b.first_chunk()).map(vector)
}

/// One mesh of the faces of a body, and how many vertices each face has.
pub fn mesh(faces: &[Face]) -> Option<(Mesh, Vec<usize>)> {
    let vertices: usize = faces.iter().map(|face| face.positions.len() / 12).sum();
    let mut mesh = Mesh { positions: Vec::with_capacity(vertices), ..Mesh::default() };
    if faces.iter().all(|face| face.normals.len() == face.positions.len()) {
        mesh.normals.reserve_exact(vertices);
        mesh.normals.extend(faces.iter().flat_map(|face| vectors(face.normals)));
    }
    mesh.triangles.reserve_exact(vertices);
    let last_edge = faces.iter().flat_map(|face| numbers(face.sides)).max().unwrap_or(0) as usize;
    let mut edges = Edges { owners: vec![0; if last_edge < MOST_EDGES { last_edge + 1 } else { 0 }], lines: Vec::new() };
    for (index, face) in faces.iter().enumerate() {
        let base = mesh.positions.len();
        mesh.positions.extend(vectors(face.positions).map(|p| p.map(|c| f64::from(c) * METRE)));
        let mut sides = numbers(face.sides);
        let mut at = base;
        for length in numbers(face.strips) {
            let end = at.checked_add(length as usize)?;
            let strip = mesh.positions.get(at..end)?;
            if length < 2 {
                return None;
            }
            for (i, corners) in strip.windows(3).enumerate() {
                if corners[0] == corners[1] || corners[1] == corners[2] || corners[0] == corners[2] {
                    continue;
                }
                let first = (at + i) as u32;
                mesh.triangles.push(if i % 2 == 0 { [first, first + 1, first + 2] } else { [first + 1, first, first + 2] });
            }
            edges.add(strip, &mut sides, index as u32 + 1)?;
            at = end;
        }
        if at != mesh.positions.len() {
            return None;
        }
    }
    mesh.edges = Some(edges.lines);
    let counts = faces.iter().map(|face| face.positions.len() / 12).collect();
    Some((mesh, counts))
}

/// Collects the sides of triangles that are on an edge of the model.
struct Edges {
    /// The first face with every edge; the other one has it again.
    owners: Vec<u32>,
    lines: Vec<Vec<[f64; 3]>>,
}

impl Edges {
    fn is_new(&mut self, edge: u32, face: u32) -> bool {
        match self.owners.get_mut(edge as usize) {
            _ if edge == 0 => false,
            Some(owner) if *owner == 0 || *owner == face => {
                *owner = face;
                true
            }
            owner => owner.is_none(),
        }
    }

    /// A strip has the number of its first side, and then for each more vertex
    /// those of the sides to the last but one vertex and to the last one.
    fn add(&mut self, strip: &[[f64; 3]], sides: &mut impl Iterator<Item = u32>, face: u32) -> Option<()> {
        sides.next()?; // always 1
        if self.is_new(sides.next()?, face) {
            self.lines.push(vec![strip[0], strip[1]]);
        }
        // Along both sides of the strip its edges are lines of many points.
        let mut open = [None::<usize>; 2];
        for i in 2..strip.len() {
            let along = &mut open[i % 2];
            if !self.is_new(sides.next()?, face) {
                *along = None;
            } else if let Some(line) = along {
                self.lines[*line].push(strip[i]);
            } else {
                *along = Some(self.lines.len());
                self.lines.push(vec![strip[i - 2], strip[i]]);
            }
            if self.is_new(sides.next()?, face) {
                self.lines.push(vec![strip[i - 1], strip[i]]);
            }
        }
        Some(())
    }
}
