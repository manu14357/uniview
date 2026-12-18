//! Subdivision surfaces (Rhino's "SubD"): a coarse net of faces that is
//! refined until it looks smooth, after Catmull and Clark.

use uniview_model::Mesh;

use crate::archive::Reader;

/// How often the net is refined, and at most how many faces that may give.
const ROUNDS: usize = 3;
const MOST_FACES: usize = 400_000;
/// Weight of the fixed end of an edge where nothing else is said.
const EVEN: f64 = 0.5;

type Point = [f64; 3];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Smooth,
    /// On a crease that runs through.
    Crease,
    Corner,
}

#[derive(Clone, Copy)]
struct Vertex {
    point: Point,
    kind: Kind,
}

#[derive(Clone, Copy)]
struct Edge {
    ends: [u32; 2],
    crease: bool,
    /// How many rounds the edge stays sharp.
    sharp: f64,
    /// Weight of each end where that end is on a crease and the edge is not.
    weights: [f64; 2],
}

struct Net {
    vertices: Vec<Vertex>,
    edges: Vec<Edge>,
    /// The edges around each face, and whether it runs along them backwards.
    sides: Vec<(u32, bool)>,
    /// Where the sides of each face start, and where the last ones end.
    starts: Vec<u32>,
}

pub fn read_subd(mut data: Reader, archive: u32) -> Option<Mesh> {
    if data.u8()? == 0 {
        return None;
    }
    let (_, mut data) = data.versioned()?;
    data.skip(16 + 48)?;
    let (_, level) = data.versioned()?;
    let mut net = read_net(level, archive)?;
    for _ in 0..ROUNDS {
        if net.sides.len() * 4 > MOST_FACES {
            break;
        }
        net = net.refine();
    }
    Some(net.mesh())
}

/// The net as Rhino's user made it; finer ones may follow in the file.
fn read_net(mut data: Reader, archive: u32) -> Option<Net> {
    data.skip(2 + 3 + 48)?;
    let parts = [data.u32()?, data.u32()?, data.u32()?, data.u32()?];
    // Vertices, edges and faces are numbered through, starting from 1.
    let count = |k: usize| parts[k + 1].checked_sub(parts[k]).map(|n| n as usize).filter(|n| *n <= data.left() / 20);
    let (vertex_count, edge_count, face_count) = (count(0)?, count(1)?, count(2)?);
    let index = |pointer: u32, k: usize| pointer.checked_sub(parts[k]).filter(|_| pointer < parts[k + 1]);

    let mut vertices = Vec::with_capacity(vertex_count);
    for _ in 0..vertex_count {
        component(&mut data, archive)?;
        let kind = match data.u8()? {
            2 => Kind::Crease,
            3 => Kind::Corner,
            _ => Kind::Smooth,
        };
        vertices.push(Vertex { point: data.numbers()?, kind });
        data.skip(4)?;
        if data.u8()? != 0 {
            let limits = data.u32()? as usize;
            data.skip(limits.checked_mul(12 * 8 + 5)?)?;
        }
        for _ in 0..2 {
            let pointers = data.u16()?;
            data.skip(usize::from(pointers) * 5)?;
        }
        additions(&mut data, archive)?;
    }

    let mut edges = Vec::with_capacity(edge_count);
    for _ in 0..edge_count {
        component(&mut data, archive)?;
        let crease = data.u8()? == 2;
        data.skip(2)?;
        let weights: [f64; 2] = data.numbers()?;
        let mut sharp = data.f64()?;
        if data.u16()? != 2 {
            return None;
        }
        let mut ends = [0; 2];
        for end in &mut ends {
            *end = index(data.u32()?, 0)?;
            data.skip(1)?;
        }
        let faces = data.u16()?;
        data.skip(usize::from(faces) * 5)?;
        if archive >= 80 && data.u8()? == 8 {
            sharp = (sharp + data.f64()?) / 2.0;
        }
        additions(&mut data, archive)?;
        let weights = weights.map(|w| if w > 0.0 && w < 1.0 { w } else { EVEN });
        edges.push(Edge { ends, crease, sharp, weights });
    }

    let (mut sides, mut starts) = (Vec::new(), vec![0]);
    for _ in 0..face_count {
        component(&mut data, archive)?;
        data.skip(8 + 2)?;
        let start = sides.len();
        for _ in 0..data.u16()? {
            sides.push((index(data.u32()?, 1)?, data.u8()? & 1 != 0));
        }
        face_additions(&mut data, archive)?;
        // Each side has to start where the one before it ends.
        let end = |(edge, back): (u32, bool), last: bool| edges[edge as usize].ends[usize::from(back != last)];
        let face = &sides[start..];
        let sound = face.len() > 2 && (0..face.len()).all(|i| end(face[i], true) == end(face[(i + 1) % face.len()], false));
        if sound {
            starts.push(sides.len() as u32);
        } else {
            sides.truncate(start);
        }
    }
    Some(Net { vertices, edges, sides, starts })
}

/// What every vertex, edge and face starts with.
fn component(data: &mut Reader, archive: u32) -> Option<()> {
    data.skip(4 + 4 + 2)?;
    if archive >= 70 {
        return additions(data, archive);
    }
    for _ in 0..2 {
        if data.u8()? != 0 {
            data.skip(24)?;
        }
    }
    Some(())
}

/// Fields that later versions added, each behind its size.
fn additions(data: &mut Reader, archive: u32) -> Option<()> {
    if archive < 70 {
        return data.skip(1);
    }
    loop {
        match data.u8()? {
            255 => return Some(()),
            254 => drop(data.chunk()?),
            size => data.skip(usize::from(size))?,
        }
    }
}

fn face_additions(data: &mut Reader, archive: u32) -> Option<()> {
    if archive < 70 {
        return data.skip(1);
    }
    for size in [34, 4, 4, 4] {
        match data.u8()? {
            0 => {}
            255 => return Some(()),
            n if n == size => data.skip(usize::from(n))?,
            _ => return None,
        }
    }
    // Points on a picture: their number, then blocks of up to ten.
    match data.u8()? {
        255 => return Some(()),
        0 => {}
        _ => data.skip(4)?,
    }
    additions(data, archive)
}

fn sum(points: &[(Point, f64)]) -> Point {
    let mut to = [0.0; 3];
    for (point, weight) in points {
        for k in 0..3 {
            to[k] += point[k] * weight;
        }
    }
    to
}

fn blend(a: Point, b: Point, share: f64) -> Point {
    sum(&[(a, 1.0 - share), (b, share)])
}

impl Net {
    fn faces(&self) -> impl Iterator<Item = &[(u32, bool)]> {
        self.starts.windows(2).map(|s| &self.sides[s[0] as usize..s[1] as usize])
    }

    /// The vertex a side starts at.
    fn start(&self, (edge, back): (u32, bool)) -> u32 {
        self.edges[edge as usize].ends[usize::from(back)]
    }

    fn point(&self, vertex: u32) -> Point {
        self.vertices[vertex as usize].point
    }

    fn centers(&self) -> Vec<Point> {
        self.faces()
            .map(|face| {
                let share = 1.0 / face.len() as f64;
                sum(&face.iter().map(|side| (self.point(self.start(*side)), share)).collect::<Vec<_>>())
            })
            .collect()
    }

    /// One round: every face is cut into one of four sides per corner.
    /// The new vertices are the old ones, one per edge and one per face.
    fn refine(&self) -> Self {
        let centers = self.centers();
        let mut beside = vec![([0.0; 3], 0u32); self.edges.len()];
        for (face, center) in self.faces().zip(&centers) {
            for (edge, _) in face {
                let (sum_of, count) = &mut beside[*edge as usize];
                (0..3).for_each(|k| sum_of[k] += center[k]);
                *count += 1;
            }
        }
        let (old, edges) = (self.vertices.len() as u32, self.edges.len() as u32);
        let mut around = vec![Around::default(); self.vertices.len()];
        let mut vertices = Vec::with_capacity(self.vertices.len() + self.edges.len() + centers.len());
        vertices.extend_from_slice(&self.vertices);
        for (edge, (near, count)) in self.edges.iter().zip(&beside) {
            // An edge without a face on both sides is a border.
            let crease = edge.crease || *count != 2;
            let [a, b] = edge.ends.map(|v| self.point(v));
            let middle = blend(a, b, 0.5);
            let sharp = if crease { 1.0 } else { edge.sharp.clamp(0.0, 1.0) };
            let mut point = middle;
            if sharp < 1.0 {
                let fixed = edge.ends.map(|v| self.vertices[v as usize].kind != Kind::Smooth);
                let first = match fixed {
                    [true, false] => edge.weights[0],
                    [false, true] => 1.0 - edge.weights[1],
                    _ => EVEN,
                };
                // The centres hold a part of both ends already.
                let smooth = sum(&[(a, 0.75 * first - 0.125), (b, 0.625 - 0.75 * first), (*near, 0.25)]);
                point = blend(smooth, middle, sharp);
            }
            vertices.push(Vertex { point, kind: if crease { Kind::Crease } else { Kind::Smooth } });
            for (v, other) in [(edge.ends[0], b), (edge.ends[1], a)] {
                around[v as usize].add_edge(other, crease, edge.sharp);
            }
        }
        for (face, center) in self.faces().zip(&centers) {
            for side in face {
                around[self.start(*side) as usize].add_face(center);
            }
        }
        for (vertex, around) in vertices.iter_mut().zip(&around) {
            vertex.point = around.moved(vertex);
        }
        vertices.extend(centers.iter().map(|point| Vertex { point: *point, kind: Kind::Smooth }));

        // Both halves of each edge, then one edge from each side to the centre.
        let mut halves = Vec::with_capacity(self.edges.len() * 2 + self.sides.len());
        for (i, (edge, (_, count))) in self.edges.iter().zip(&beside).enumerate() {
            for end in 0..2 {
                halves.push(Edge {
                    ends: [edge.ends[end], old + i as u32],
                    crease: edge.crease || *count != 2,
                    sharp: (edge.sharp - 1.0).max(0.0),
                    weights: [edge.weights[end], EVEN],
                });
            }
        }
        let (mut sides, mut starts) = (Vec::with_capacity(self.sides.len() * 4), vec![0]);
        for (f, face) in self.faces().enumerate() {
            let first = halves.len() as u32;
            let center = old + edges + f as u32;
            let edge = |side: (u32, bool)| Edge { ends: [old + side.0, center], crease: false, sharp: 0.0, weights: [EVEN; 2] };
            halves.extend(face.iter().map(|side| edge(*side)));
            for (i, side) in face.iter().enumerate() {
                let before = (i + face.len() - 1) % face.len();
                let (into, out) = (face[before], *side);
                sides.extend([
                    (2 * out.0 + u32::from(out.1), false),
                    (first + i as u32, false),
                    (first + before as u32, true),
                    (2 * into.0 + u32::from(!into.1), true),
                ]);
                starts.push(sides.len() as u32);
            }
        }
        Self { vertices, edges: halves, sides, starts }
    }

    fn mesh(&self) -> Mesh {
        let mut mesh = Mesh { positions: self.vertices.iter().map(|v| v.point).collect(), ..Mesh::default() };
        for face in self.faces() {
            let first = self.start(face[0]);
            for pair in face[1..].windows(2) {
                mesh.triangles.push([first, self.start(pair[0]), self.start(pair[1])]);
            }
        }
        mesh
    }
}

/// What lies around a vertex.
#[derive(Clone, Default)]
struct Around {
    edges: Point,
    edge_count: u32,
    faces: Point,
    face_count: u32,
    /// The other ends of the first two creases.
    creases: [Point; 2],
    crease_count: u32,
    /// The same for edges that stay sharp for a while.
    sharp: [Point; 2],
    sharp_count: u32,
    sharpness: f64,
}

impl Around {
    fn add_edge(&mut self, other: Point, crease: bool, sharp: f64) {
        (0..3).for_each(|k| self.edges[k] += other[k]);
        self.edge_count += 1;
        if crease {
            if let Some(place) = self.creases.get_mut(self.crease_count as usize) {
                *place = other;
            }
            self.crease_count += 1;
        } else if sharp > 0.0 {
            if let Some(place) = self.sharp.get_mut(self.sharp_count as usize) {
                *place = other;
            }
            self.sharp_count += 1;
            self.sharpness += sharp;
        }
    }

    fn add_face(&mut self, center: &Point) {
        (0..3).for_each(|k| self.faces[k] += center[k]);
        self.face_count += 1;
    }

    /// Where the vertex goes in a round.
    fn moved(&self, vertex: &Vertex) -> Point {
        let point = vertex.point;
        let on_crease = |[a, b]: [Point; 2]| sum(&[(point, 0.75), (a, 0.125), (b, 0.125)]);
        if vertex.kind == Kind::Corner || self.edge_count < 2 || self.crease_count > 2 {
            return point;
        }
        if self.crease_count == 2 {
            return on_crease(self.creases);
        }
        if vertex.kind == Kind::Crease || self.face_count != self.edge_count {
            return point;
        }
        let n = f64::from(self.edge_count);
        let smooth = sum(&[(point, (n - 2.0) / n), (self.edges, 1.0 / (n * n)), (self.faces, 1.0 / (n * n))]);
        let sharp = (self.sharpness / f64::from(self.sharp_count.max(1))).min(1.0);
        match self.sharp_count {
            0 | 1 => smooth,
            2 => blend(smooth, on_crease(self.sharp), sharp),
            _ => blend(smooth, point, sharp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    /// A cube from -1 to 1 with the given kind of vertices and edges.
    fn size(mesh: &Mesh) -> f64 {
        mesh.positions.iter().map(|p| p.iter().map(|c| c * c).sum::<f64>().sqrt()).fold(0.0, f64::max)
    }

    #[test]
    fn a_smooth_cube_becomes_round() {
        let mesh = read_subd(Reader::new(&cube(1, 1), true), 70).expect("a shape");
        assert_eq!(mesh.triangles.len(), 6 * 64 * 2);
        assert!((0.8..0.95).contains(&size(&mesh)));
        // All faces look outwards.
        assert!(mesh.triangles.iter().all(|t| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            n[0] * a[0] + n[1] * a[1] + n[2] * a[2] > 0.0
        }));
    }

    #[test]
    fn creases_and_corners_stay_where_they_are() {
        let mesh = read_subd(Reader::new(&cube(3, 2), true), 70).expect("a shape");
        assert!((size(&mesh) - 3f64.sqrt()).abs() < 1e-12);
        assert!(mesh.positions.iter().all(|p| p.iter().any(|c| (c.abs() - 1.0).abs() < 1e-12)));
    }

    #[test]
    fn survives_every_cut() {
        let data = cube(1, 1);
        for length in 0..data.len() {
            let _ = read_subd(Reader::new(&data[..length], true), 70);
        }
    }
}
