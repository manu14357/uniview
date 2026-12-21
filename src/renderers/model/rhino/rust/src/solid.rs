//! Solids that the file has no triangles of, meshed from their exact shape:
//! surfaces cut by loops of edges.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_brep::{largest_first, limits, Coedge, Curve, Edge, Mesher, Shape, Surface};
use uniview_model::{Mesh, DEFAULT_COLOR};

use crate::archive::{Object, Reader};
use crate::document::{opaque, Document};
use crate::loose::{Loose, LooseEdge, LooseFace};
use crate::shapes::{self, Converted};

/// Parts of one solid beyond this are refused.
const MOST_PARTS: usize = 1 << 20;
/// What Rhino calls a loop that is a single point of the surface.
const POINT_LOOP: i32 = 4;
/// The first version of the library whose edges carry a second run of
/// parameters.
const DOMAINS: i64 = 200_206_180;
/// The bytes of a trim.
const TRIM: usize = 132;

/// Meshes the solids of these records, in the units of the file, and gives each
/// to `found` as soon as it is made: `None` for one that cannot be read. Says
/// what is missing.
pub fn mesh(document: &Document, records: &[usize], mut found: impl FnMut(usize, Option<Mesh>)) -> Option<String> {
    let mut shape = Shape::default();
    let mut bodies = Vec::with_capacity(records.len());
    let mut placed = Vec::with_capacity(records.len());
    let (mut left_out, mut faces) = (0, 0);
    for record in records {
        let data = document.records[*record].object.data;
        let (body, missing, closed) = match read(data, document) {
            Some(Read::Listed(solid)) => {
                faces += solid.faces.len();
                let closed = solid.closed;
                let (body, missing) = solid.add_to(&mut shape);
                (body, missing, closed)
            }
            Some(Read::Loose(solid)) => {
                faces += solid.faces.len();
                solid.add_to(&mut shape)
            }
            None => {
                found(*record, None);
                continue;
            }
        };
        left_out += missing;
        bodies.push((body, closed));
        placed.push(*record);
    }
    let sizes: Vec<f64> = bodies.iter().map(|(body, _)| shape.extent(*body).size()).collect();
    let order = largest_first(&sizes);
    let bodies: Vec<_> = order.iter().map(|i| bodies[*i]).collect();
    left_out += mesh_bodies(&shape, &bodies, |i, mesh| found(placed[order[i]], mesh));
    (left_out > 0).then(|| format!("{left_out} of {faces} faces of solids could not be drawn."))
}

/// Meshes bodies of `shape`, each with whether it is closed. Gives a mesh for
/// each body that has triangles to `found`, and the number of faces refused.
pub fn mesh_bodies(shape: &Shape, bodies: &[(u32, bool)], mut found: impl FnMut(usize, Option<Mesh>)) -> usize {
    let sizes: Vec<f64> = bodies.iter().map(|(body, _)| shape.extent(*body).size()).collect();
    let model = sizes.iter().copied().fold(0.0, f64::max);
    let mut mesher = Mesher::new(shape);
    let mut refused = 0;
    for (i, ((body, closed), size)) in bodies.iter().zip(sizes).enumerate() {
        let mut made = mesher.body(*body, limits(model, size));
        refused += made.refused.len();
        if *closed {
            made.turn_shells(&[shape.faces_of(*body)]);
        }
        if made.triangles.is_empty() {
            found(i, None);
            continue;
        }
        let mut colors = made.colors;
        if colors.iter().all(|c| *c == [0; 4]) {
            colors.clear();
        }
        colors.iter_mut().filter(|c| **c == [0; 4]).for_each(|c| *c = DEFAULT_COLOR);
        found(i, Some(Mesh { positions: made.positions, normals: made.normals, colors, triangles: made.triangles, edges: Some(made.edges) }));
    }
    refused
}

enum Read {
    /// Rhino 3 on, with a list of vertices.
    Listed(Solid),
    /// Rhino 2.
    Loose(Loose),
}

/// A solid as the file has it, with numbers checked.
#[derive(Default)]
struct Solid {
    curves: Vec<Option<Converted>>,
    surfaces: Vec<Option<(Rc<Surface>, bool)>>,
    vertices: Vec<[f64; 3]>,
    edges: Vec<FileEdge>,
    /// Edge, or none at a pole, and whether the trim runs against the edge.
    trims: Vec<(Option<usize>, bool)>,
    /// Trims, and whether the loop is a single point.
    loops: Vec<(Vec<usize>, bool)>,
    faces: Vec<FileFace>,
    closed: bool,
}

struct FileEdge {
    curve: usize,
    ends: [usize; 2],
    /// The edge runs against its curve.
    reversed: bool,
    /// The part of the curve, in the curve's parameters.
    part: [f64; 2],
}

struct FileFace {
    surface: usize,
    loops: Vec<usize>,
    /// The solid is at the front of the surface.
    reversed: bool,
    color: [u8; 4],
}

/// `None` when the solid is of a kind or state that cannot be read.
fn read(mut data: Reader, document: &Document) -> Option<Read> {
    match data.u8()? {
        version if version >> 4 == 3 => read_listed(data, version, document).map(Read::Listed),
        version if version >> 4 == 2 => read_loose(data).map(Read::Loose),
        _ => None,
    }
}

fn read_listed(mut data: Reader, version: u8, document: &Document) -> Option<Solid> {
    let mut solid = Solid::default();
    data.chunk()?; // curves in the parameters of the surfaces: not needed
    solid.curves = objects(&mut data, shapes::curve)?;
    solid.surfaces = objects(&mut data, shapes::surface)?;
    let mut vertices = data.chunk()?.body;
    for _ in 0..count(&mut vertices, 40)? {
        vertices.i32()?;
        solid.vertices.push(vertices.numbers()?);
        indices(&mut vertices)?;
        vertices.f64()?;
    }
    // Files say which layout their edges have only by the version of the
    // program; the other layout is tried when that one does not fill the chunk.
    let edges = data.chunk()?.body;
    let newer = document.archive >= 3 && document.writer >= DOMAINS;
    solid.edges = read_edges(edges, newer).or_else(|| read_edges(edges, !newer))?;
    if solid.edges.iter().any(|e| e.ends.iter().any(|v| *v >= solid.vertices.len())) {
        return None;
    }
    solid.trims = read_trims(data.chunk()?.body, solid.edges.len())?;
    let mut loops = data.chunk()?.body;
    for _ in 0..count(&mut loops, 16)? {
        loops.i32()?;
        let trims = indices(&mut loops)?.into_iter().map(|t| index(t, solid.trims.len())).collect::<Option<_>>()?;
        let point = loops.i32()? == POINT_LOOP;
        loops.i32()?;
        solid.loops.push((trims, point));
    }
    let mut faces = data.chunk()?.body;
    let minor = faces.u8()? & 15;
    for _ in 0..faces.count(20)?.min(MOST_PARTS) {
        faces.i32()?;
        let loops = indices(&mut faces)?.into_iter().map(|l| index(l, solid.loops.len())).collect::<Option<_>>()?;
        let surface = index(faces.i32()?, solid.surfaces.len())?;
        let reversed = faces.i32()? != 0;
        faces.i32()?; // material
        solid.faces.push(FileFace { surface, loops, reversed, color: [0; 4] });
    }
    if minor >= 1 {
        faces.skip(16 * solid.faces.len())?;
    }
    // Colours of single faces, since Rhino 7; all bits set is none.
    if minor >= 2 && faces.u8() == Some(1) {
        for face in &mut solid.faces {
            let color: [u8; 4] = faces.bytes(4)?.try_into().ok()?;
            face.color = if color == [255; 4] { [0; 4] } else { opaque(color).unwrap_or([0; 4]) };
        }
    }
    data.skip(48)?; // box
    // 1: a solid with its front outside, 2: one inside out.
    if version & 15 >= 2 {
        data.chunk()?; // triangles to show
        data.chunk()?; // triangles for analysis
        solid.closed = matches!(data.i32(), Some(1 | 2));
    }
    Some(solid)
}

/// Solids of Rhino 2: the numbers of parts first, then the curves, the
/// surfaces, and the faces with their loops and trims in them.
fn read_loose(mut data: Reader) -> Option<Loose> {
    let faces = data.count(1)?.min(MOST_PARTS);
    let edges = data.count(1)?.min(MOST_PARTS);
    let _loops = data.count(1)?;
    let trims = data.count(1)?.min(MOST_PARTS);
    data.skip(4 + 48)?;
    for _ in 0..trims {
        shapes::skip_curve_of_curves(&mut data)?;
    }
    let mut solid = Loose::default();
    for _ in 0..edges {
        // A curve of a kind that is not known leaves out the faces at it.
        let mut curve = data;
        shapes::skip_curve_of_curves(&mut data)?;
        let edge = shapes::curve_of_curves(&mut curve).map(|c| LooseEdge { range: c.domain.map(|t| c.map.at(t)), curve: c.curve });
        solid.edges.push(edge);
    }
    let surfaces = (0..faces).map(|_| shapes::nurbs_surface(&mut data).map(Rc::new)).collect::<Option<Vec<_>>>()?;
    for surface in surfaces {
        data.skip(8)?;
        let reversed = data.i32()? != 0;
        data.skip(4 + 48)?;
        let mut loops = Vec::new();
        for _ in 0..data.count(44)? {
            data.skip(8 + 32)?;
            let mut row = Vec::new();
            for _ in 0..data.count(41)? {
                data.skip(8 + 1)?;
                let edge = usize::try_from(data.i32()?).ok().filter(|e| *e < edges);
                let reversed = data.i32()? != 0;
                data.skip(8 + 16)?;
                row.push((edge, reversed));
            }
            loops.push(row);
        }
        solid.faces.push(LooseFace { surface, reversed, loops });
    }
    Some(solid)
}

fn read_edges(mut data: Reader, newer: bool) -> Option<Vec<FileEdge>> {
    let mut edges = Vec::new();
    for _ in 0..count(&mut data, 44)? {
        data.i32()?;
        let curve = usize::try_from(data.i32()?).ok()?;
        let reversed = data.i32()? != 0;
        let part = data.numbers()?;
        let ends = [usize::try_from(data.i32()?).ok()?, usize::try_from(data.i32()?).ok()?];
        indices(&mut data)?;
        data.f64()?;
        if newer {
            data.skip(16)?;
        }
        edges.push(FileEdge { curve, ends, reversed, part });
    }
    // Lists of newer files end in a checksum.
    matches!(data.left(), 0 | 4).then_some(edges)
}

/// Trims are all of one size; the parts read here are at their start.
fn read_trims(mut data: Reader, edges: usize) -> Option<Vec<(Option<usize>, bool)>> {
    let count = count(&mut data, TRIM)?;
    let mut trims = Vec::with_capacity(count);
    for _ in 0..count {
        let mut trim = Reader::new(data.bytes(TRIM)?, false);
        trim.skip(4 + 4 + 16)?;
        let edge = trim.i32()?;
        trim.skip(8)?;
        let reversed = trim.i32()? != 0;
        // A trim at a pole has no edge.
        let edge = if edge == -1 { None } else { Some(index(edge, edges)?) };
        trims.push((edge, reversed));
    }
    Some(trims)
}

/// The curves or surfaces of a solid, each read with `read`. A part of a kind
/// that is not known is left empty; only the faces that use it are left out.
fn objects<T>(data: &mut Reader, read: impl Fn(&Object) -> Option<T>) -> Option<Vec<Option<T>>> {
    let mut list = data.chunk()?.body;
    let count = count(&mut list, 4)?;
    let mut found = Vec::with_capacity(count);
    for _ in 0..count {
        found.push(match list.i32()? {
            0 => None,
            1 => list.object()?.as_ref().and_then(&read),
            _ => return None,
        });
    }
    Some(found)
}

/// The version of a list and the number of its items, each at least `size`
/// bytes.
fn count(data: &mut Reader, size: usize) -> Option<usize> {
    data.u8()?;
    data.count(size).filter(|count| *count <= MOST_PARTS)
}

fn indices(data: &mut Reader) -> Option<Vec<i32>> {
    let count = data.count(4)?;
    (0..count).map(|_| data.i32()).collect()
}

fn index(value: i32, count: usize) -> Option<usize> {
    usize::try_from(value).ok().filter(|i| *i < count)
}

impl Solid {
    /// Adds the solid as a body of `shape`; gives the body and the number of
    /// faces left out.
    fn add_to(mut self, shape: &mut Shape) -> (u32, usize) {
        let vertices: Vec<u32> = self.vertices.iter().map(|p| shape.vertex(*p)).collect();
        let mut curves = HashMap::new();
        let edges: Vec<Option<u32>> = self
            .edges
            .iter()
            .map(|edge| {
                let converted = self.curves.get_mut(edge.curve)?.as_mut()?;
                // The shape takes the curve; its way back stays here.
                let curve = *curves
                    .entry(edge.curve)
                    .or_insert_with(|| shape.curve(std::mem::replace(&mut converted.curve, Curve::Polyline(Vec::new()))));
                let [from, to] = edge.part.map(|t| converted.map.at(t));
                let range = if edge.reversed { [to, from] } else { [from, to] };
                let ends = edge.ends.map(|v| vertices[v]);
                Some(shape.edge(Edge { curve, ends, reversed: edge.reversed, range: Some(range) }))
            })
            .collect();
        let mut surfaces = HashMap::new();
        let body = shape.body();
        let mut left_out = 0;
        for face in &self.faces {
            let Some((surface, other_side)) = &self.surfaces[face.surface] else {
                left_out += 1;
                continue;
            };
            // A face with an edge that cannot be read is left out rather than
            // drawn with a wrong outline.
            let Some(rows) = face.loops.iter().filter(|l| !self.loops[**l].1).map(|l| self.coedges(*l, &edges)).collect::<Option<Vec<_>>>()
            else {
                left_out += 1;
                continue;
            };
            let number = *surfaces.entry(face.surface).or_insert_with(|| shape.surface(surface.clone()));
            shape.face(number, face.reversed != *other_side, face.color);
            for mut row in rows.into_iter().filter(|r| !r.is_empty()) {
                // Rhino keeps the face on the left seen from the front of the
                // surface; seen from outside a reversed face that is the right.
                if face.reversed {
                    row.reverse();
                    row.iter_mut().for_each(|c| c.reversed = !c.reversed);
                }
                shape.add_loop(row);
            }
        }
        (body, left_out)
    }

    fn coedges(&self, row: usize, edges: &[Option<u32>]) -> Option<Vec<Coedge>> {
        let mut coedges = Vec::with_capacity(self.loops[row].0.len());
        for trim in &self.loops[row].0 {
            if let (Some(edge), reversed) = self.trims[*trim] {
                coedges.push(Coedge::new(edges[edge]?, reversed));
            }
        }
        Some(coedges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{cube_solid, file, object, record};

    fn area_and_volume(mesh: &Mesh) -> (f64, f64) {
        let (mut area, mut volume) = (0.0, 0.0);
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            area += n.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0;
            volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0;
        }
        (area, volume)
    }

    #[test]
    fn meshes_a_solid_without_triangles() {
        let objects = vec![record(0x10, object(0x60B5_DBC5, &cube_solid(2.0)), 1, 0, &[])];
        let scene = crate::read(&file(2, &[(0x1000_0013, objects)])).expect("a model");
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
        let mesh = &scene.meshes[0];
        let (area, volume) = area_and_volume(mesh);
        assert!((area - 24.0).abs() < 1e-9 && (volume - 8.0).abs() < 1e-9, "{area} {volume}");
        assert_eq!(mesh.edges.as_ref().map(Vec::len), Some(12));
        let red = mesh.colors.iter().filter(|c| **c == [200, 30, 30, 255]).count();
        assert!(red >= 3 && red < mesh.colors.len(), "{red}");
    }

    #[test]
    fn survives_every_cut() {
        let document = Document { archive: 70, ..Document::default() };
        let data = cube_solid(1.0);
        assert!(read(Reader::new(&data, true), &document).is_some());
        for length in 0..data.len() {
            let _ = read(Reader::new(&data[..length], true), &document);
        }
    }
}
