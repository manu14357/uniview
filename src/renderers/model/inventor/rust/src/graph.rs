//! The graphics segment: what Inventor draws, as a graph of nodes. A body has
//! a group of faces and one of edges; each of these has one mesh or line, or
//! several, from the finest to the coarsest.

use uniview_model::{Mesh, Placement};

use crate::bytes::{u16_at, u32_at, vector, Reader};
use crate::segment::{Kind, Segment};

const GROUP: Kind = 0xcfac9ea7d11181c2;
/// A face or an edge.
const SHAPE: Kind = 0xa3e99451d2119b28;
const MESHES: [Kind; 2] = [0xf3d39ad77547afda, 0xd2ac9ea7d11181c2];
const LINES: [Kind; 2] = [0xcdd866623d4ab387, 0xcbac9ea7d11181c2];
const PLACEMENTS: [Kind; 2] = [0xa26371cad011b2d3, 0x07d0d0b9d4112d5f];
/// A body that was imported as a mesh. Its numbers are in records of their own.
const IMPORTED: Kind = 0x5c68ebe1d4110894;
const LIST: Kind = 0x0786eb48d2110c07;
/// The colours of a body and of a face.
const MATERIALS: [Kind; 2] = [0x0886eb48d2110c07, 0x0f5648afd411c78d];

/// What a group in a body holds is in the highest bits of its flags.
const FACES: u32 = 0x1000_0000;
const EDGES: u32 = 0x2000_0000;

/// Up to this version Inventor wrote the places of some values before them,
/// and a fourth number after every vector.
const WIDE: u8 = 14;
/// Version 10 and older wrote less about the parts of an assembly.
const SHORT_PLACEMENTS: u8 = 10;
/// Inventor stores centimetres.
pub const MILLIMETRES: f64 = 10.0;

pub struct Body {
    pub mesh: Mesh,
    pub color: Option<[u8; 4]>,
    pub kind: BodyKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BodyKind {
    Solid,
    /// Faces without a volume, such as those that only help in modelling.
    Surface,
    Imported,
}

pub struct Display {
    pub bodies: Vec<Body>,
    /// How many faces there are without a mesh that can be read.
    pub missing_faces: usize,
}

/// Where an assembly has one of its parts.
pub struct Placed {
    /// The number of the part in the assembly.
    pub id: u32,
    pub placement: Placement,
    /// The size of the part, in its own place.
    pub bounds: Option<Bounds>,
}

/// The lowest and the highest place in each direction.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bounds(pub [f64; 3], pub [f64; 3]);

impl Bounds {
    pub fn of(points: impl Iterator<Item = [f64; 3]>) -> Self {
        points.fold(Self([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |Self(low, high), point| {
            Self([0, 1, 2].map(|k| low[k].min(point[k])), [0, 1, 2].map(|k| high[k].max(point[k])))
        })
    }

    pub fn size(&self) -> [f64; 3] {
        [0, 1, 2].map(|k| self.1[k] - self.0[k])
    }

    /// Whether the other one is inside, give or take a distance.
    pub fn contains(&self, other: &Self, distance: f64) -> bool {
        (0..3).all(|k| other.0[k] >= self.0[k] - distance && other.1[k] <= self.1[k] + distance)
    }
}

struct Node<'a> {
    flags: u32,
    style: u32,
    parent: u32,
    /// What follows these, which depends on the kind of node.
    rest: &'a [u8],
}

pub struct Graph<'a> {
    segment: &'a Segment,
    /// Bytes from one vector to the next.
    stride: usize,
}

impl<'a> Graph<'a> {
    pub fn new(segment: &'a Segment) -> Self {
        Self { segment, stride: if segment.version > WIDE { 12 } else { 16 } }
    }

    fn is_wide(&self) -> bool {
        self.segment.version <= WIDE
    }

    fn node(&self, record: &'a [u8]) -> Option<Node<'a>> {
        let extra = if self.is_wide() { 4 } else { 0 };
        let number = |at| u32_at(record, 6 + extra + at);
        Some(Node { flags: number(0)?, style: number(4)?, parent: number(12)?, rest: record.get(26 + 2 * extra..)? })
    }

    fn group(&self, reference: u32) -> Option<Node<'a>> {
        self.segment.record(reference).filter(|(kind, _)| *kind == GROUP).and_then(|(_, record)| self.node(record))
    }

    pub fn display(&self) -> Display {
        let mut display = Display { bodies: Vec::new(), missing_faces: 0 };
        for (kind, record) in self.segment.records() {
            let body = match kind {
                GROUP => self.node(record).filter(|node| node.flags == FACES).and_then(|faces| self.body(&faces, &mut display)),
                IMPORTED => self.node(record).and_then(|node| self.imported(&node)),
                _ => None,
            };
            display.bodies.extend(body);
        }
        display
    }

    fn body(&self, group: &Node, display: &mut Display) -> Option<Body> {
        let shapes = |group: &Node| -> Vec<Node<'a>> {
            let records = references(group.rest).into_iter().filter_map(|child| self.segment.record(child));
            records.filter(|(kind, _)| *kind == SHAPE).filter_map(|(_, record)| self.node(record)).collect()
        };
        let faces = shapes(group);
        let meshes: Vec<Option<Face>> = faces.iter().map(|face| self.finest(face, MESHES).and_then(|rest| self.face(rest))).collect();
        // Marks of chosen faces, such as those of a dimension, have no meshes.
        let found = meshes.iter().flatten().count();
        if found == 0 {
            return None;
        }
        display.missing_faces += faces.len() - found;

        let style = self.style(group.style);
        let vertices = meshes.iter().flatten().map(|face| face.positions.len() / self.stride).sum();
        let mut mesh = Mesh::default();
        mesh.positions.reserve_exact(vertices);
        mesh.normals.reserve_exact(vertices);
        mesh.triangles.reserve_exact(meshes.iter().flatten().map(|face| face.corners.len() / 12).sum());
        let own: Vec<Option<[u8; 4]>> = faces.iter().map(|face| self.style(face.style).color).collect();
        let has_colors = own.iter().any(Option::is_some);
        for (face, color) in meshes.iter().zip(own) {
            let Some(face) = face else { continue };
            face.add_to(&mut mesh, self.stride);
            if has_colors {
                mesh.colors.resize(mesh.positions.len(), color.or(style.color).unwrap_or_default());
            }
        }

        let groups = self.group(group.parent).map(|body| references(body.rest)).unwrap_or_default();
        let edges = groups.into_iter().filter_map(|child| self.group(child)).filter(|child| child.flags == EDGES);
        let edges: Vec<Vec<[f64; 3]>> = edges
            .flat_map(|group| shapes(&group))
            .filter_map(|edge| list(self.finest(&edge, LINES)?, self.stride))
            .map(|(points, _)| points.chunks_exact(self.stride).filter_map(position).collect())
            .collect();
        mesh.edges = Some(edges).filter(|edges| !edges.is_empty());
        let kind = if style.is_solid { BodyKind::Solid } else { BodyKind::Surface };
        Some(Body { mesh, color: style.color.filter(|_| !has_colors), kind })
    }

    /// What follows the node in the first mesh or line of a face or an edge.
    fn finest(&self, shape: &Node, kinds: [Kind; 2]) -> Option<&'a [u8]> {
        let children = references(shape.rest);
        let (_, record) = children.into_iter().filter_map(|child| self.segment.record(child)).find(|(kind, _)| kinds.contains(kind))?;
        self.node(record).map(|node| node.rest)
    }

    fn face(&self, data: &'a [u8]) -> Option<Face<'a>> {
        let (positions, end) = list(data, self.stride)?;
        let (corners, end) = list(&data[end..], 4).map(|(corners, length)| (corners, end + length))?;
        let count = positions.len() / self.stride;
        let corner = |b: &[u8]| u32_at(b, 0).map_or(usize::MAX, |i| i as usize);
        if corners.is_empty() || corners.len() % 12 != 0 || corners.chunks_exact(4).any(|b| corner(b) >= count) {
            return None;
        }
        let normals = list(&data[end..], self.stride).map(|(normals, _)| normals);
        Some(Face { positions, corners, normals: normals.filter(|normals| normals.len() == positions.len()) })
    }

    /// Points, corners, directions, and the direction of every corner.
    fn imported(&self, node: &Node) -> Option<Body> {
        let part = |i: usize, size: usize| {
            let (_, record) = self.segment.record(u32_at(node.rest, 4 * i)?)?;
            list(record.get(if self.is_wide() { 10 } else { 6 }..)?, size).map(|(items, _)| items)
        };
        let points: Vec<[f64; 3]> = part(0, self.stride)?.chunks_exact(self.stride).filter_map(position).collect();
        let numbers = |data: &[u8]| -> Vec<u32> { data.chunks_exact(4).filter_map(|b| u32_at(b, 0)).collect() };
        let corners = numbers(part(1, 4)?);
        let normals: Vec<[f32; 3]> =
            part(2, self.stride).unwrap_or_default().chunks_exact(self.stride).filter_map(vector).collect();
        let directions = part(3, 4).map(numbers).unwrap_or_default();
        let mut mesh = Mesh::default();
        // A point that has one direction in all its corners stays one vertex.
        let mut first: Vec<Option<(u32, u32)>> = vec![None; points.len()];
        let mut vertices = Vec::with_capacity(corners.len());
        for (i, point) in corners.iter().enumerate() {
            let direction = directions.get(i).copied().unwrap_or(0);
            let known = first.get_mut(*point as usize)?;
            let vertex = match *known {
                Some((same, vertex)) if same == direction => vertex,
                _ => {
                    mesh.positions.push(*points.get(*point as usize)?);
                    mesh.normals.push(normals.get(direction as usize).copied().unwrap_or_default());
                    (mesh.positions.len() - 1) as u32
                }
            };
            known.get_or_insert((direction, vertex));
            vertices.push(vertex);
        }
        if directions.len() != corners.len() {
            mesh.normals.clear();
        }
        mesh.triangles = vertices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
        let color = self.group(node.parent).and_then(|group| self.style(group.style).color);
        Some(Body { mesh, color, kind: BodyKind::Imported }).filter(|body| !is_flat(&body.mesh))
    }

    fn style(&self, reference: u32) -> Style {
        const SOLID: Kind = 0xa6f62bb3d211f409;
        let mut style = Style { color: None, is_solid: true };
        let Some((LIST, record)) = self.segment.record(reference) else { return style };
        let Some((items, _)) = record.get(if self.is_wide() { 4 } else { 0 }..).and_then(|data| list(data, 4)) else { return style };
        for (kind, record) in items.chunks_exact(4).filter_map(|b| self.segment.record(u32_at(b, 0)?)) {
            if MATERIALS.contains(&kind) && style.color.is_none() {
                // Ambient, diffuse, specular and emissive. Only the second one
                // is what the body looks like; the first can be anything.
                let start = if self.is_wide() { 52 } else { 36 };
                style.color = record.get(start..).and_then(color);
            } else if kind == SOLID {
                style.is_solid = record.get(4) != Some(&0);
            }
        }
        style
    }

    /// The parts of an assembly, and how many cannot be read.
    pub fn placed(&self) -> (Vec<Placed>, usize) {
        let records = self.segment.records().filter(|(kind, _)| PLACEMENTS.contains(kind));
        let parts: Vec<Option<Placed>> = records.map(|(_, record)| self.placed_part(record)).collect();
        let lost = parts.iter().filter(|part| part.is_none()).count();
        (parts.into_iter().flatten().collect(), lost)
    }

    fn placed_part(&self, record: &[u8]) -> Option<Placed> {
        let version = self.segment.version;
        let mut reader = Reader::new(record, if self.is_wide() { 10 } else { 6 });
        reader.take(4 + 4 + 1)?;
        if self.is_wide() {
            reader.u32()?;
        }
        let placement = placement(&mut reader)?;
        let bounds = bounds(record);
        if version <= SHORT_PLACEMENTS {
            reader.take(16)?;
            return Some(Placed { id: reader.u32()?, placement, bounds });
        }
        reader.take(2)?;
        Some(Placed { id: reader.u32()?, placement, bounds })
    }
}

struct Style {
    color: Option<[u8; 4]>,
    is_solid: bool,
}

struct Face<'a> {
    positions: &'a [u8],
    corners: &'a [u8],
    normals: Option<&'a [u8]>,
}

impl Face<'_> {
    fn add_to(&self, mesh: &mut Mesh, stride: usize) {
        let base = mesh.positions.len();
        let corner = |b: &[u8], i: usize| base as u32 + u32_at(b, 4 * i).unwrap_or_default();
        let first = mesh.triangles.len();
        mesh.positions.extend(self.positions.chunks_exact(stride).filter_map(position));
        mesh.triangles.extend(self.corners.chunks_exact(12).map(|t| [corner(t, 0), corner(t, 1), corner(t, 2)]));
        match self.normals {
            Some(normals) => mesh.normals.extend(normals.chunks_exact(stride).filter_map(vector)),
            None => {
                mesh.normals.resize(mesh.positions.len(), [0.0; 3]);
                for triangle in first..mesh.triangles.len() {
                    let corners = mesh.triangles[triangle].map(|i| i as usize);
                    let direction = cross(corners.map(|i| mesh.positions[i]));
                    for i in corners {
                        (0..3).for_each(|k| mesh.normals[i][k] += direction[k] as f32);
                    }
                }
                for normal in &mut mesh.normals[base..] {
                    let length = normal.iter().map(|v| v * v).sum::<f32>().sqrt();
                    if length > 0.0 {
                        *normal = normal.map(|v| v / length);
                    }
                }
            }
        }
    }
}

fn position(data: &[u8]) -> Option<[f64; 3]> {
    vector(data).map(|point| point.map(|v| if v.is_finite() { f64::from(v) * MILLIMETRES } else { 0.0 }))
}

fn color(data: &[u8]) -> Option<[u8; 4]> {
    let [red, green, blue] = vector(data)?;
    let alpha = vector(data.get(4..)?)?[2];
    Some([red, green, blue, alpha].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).filter(|color| color[3] > 0)
}

/// Whether all triangles are in parallel planes. The letters and arrows of
/// notes are stored in the same way as imported bodies, and they are like that.
fn is_flat(mesh: &Mesh) -> bool {
    let crosses = || mesh.triangles.iter().map(|triangle| cross(triangle.map(|i| mesh.positions[i as usize])));
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let Some(largest) = crosses().max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b))) else { return true };
    let length = |v: [f64; 3]| dot(v, v).sqrt();
    let (whole, along) = crosses().fold((0.0, 0.0), |sum, c| (sum.0 + length(c), sum.1 + dot(c, largest).abs()));
    along >= whole * length(largest) * 0.999
}

/// The direction of a triangle, as long as twice its area.
fn cross([a, b, c]: [[f64; 3]; 3]) -> [f64; 3] {
    let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

/// The items of a list and where it ends. After the mark come the count and,
/// when there are items, the count again and what they are.
fn list(data: &[u8], size: usize) -> Option<(&[u8], usize)> {
    const MARK: [u16; 2] = [2, 0x3000];
    ([u16_at(data, 0)?, u16_at(data, 2)?] == MARK).then_some(())?;
    let count = u32_at(data, 4)? as usize;
    if count == 0 {
        return Some((&[], 8));
    }
    let end = count.checked_mul(size)?.checked_add(16)?;
    Some((data.get(16..end)?, end))
}

fn references(data: &[u8]) -> Vec<u32> {
    let items = list(data, 4).map(|(items, _)| items).unwrap_or_default();
    items.chunks_exact(4).filter_map(|b| u32_at(b, 0)).collect()
}

/// The size of a part at the end of its placement, if it is known there.
fn bounds(placement: &[u8]) -> Option<Bounds> {
    let mut reader = Reader::new(placement, placement.len().checked_sub(48)?);
    let mut point = || Some([reader.f64()?, reader.f64()?, reader.f64()?].map(|v| v * MILLIMETRES));
    let bounds = Bounds(point()?, point()?);
    bounds.size().iter().all(|size| (0.0..1e9).contains(size)).then_some(bounds)
}

/// A matrix of 4 by 4 numbers, of which only those are stored that are not 0,
/// 1 or -1. Two bits for each tell.
pub fn placement(reader: &mut Reader) -> Option<Placement> {
    const START: u32 = 0x0203;
    if reader.clone().u32()? == START {
        reader.u32()?;
    }
    let (ones, known) = (reader.u16()?, reader.u16()?);
    let mut matrix = [0.0; 16];
    for (i, value) in matrix.iter_mut().enumerate() {
        *value = match (known >> i & 1, ones >> i & 1) {
            (0, 0) => reader.f64()?,
            (0, _) => 1.0,
            (_, 0) => 0.0,
            _ => -1.0,
        };
    }
    let row = |i: usize| [matrix[4 * i], matrix[4 * i + 1], matrix[4 * i + 2], matrix[4 * i + 3] * MILLIMETRES];
    let rows = [row(0), row(1), row(2)];
    // A part is turned and moved, and at most mirrored.
    let is_unit = |row: &[f64; 4]| (row[..3].iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 1e-3;
    (rows.iter().all(is_unit) && rows.iter().all(|row| row[3].is_finite())).then_some(rows)
}
