//! Files of Rhino 1: tagged chunks without objects or tables. A solid is a
//! shell of faces, or a single face; each face holds its surface and loops of
//! trims, and an edge's curve is kept by one of the trims that meet at it.

use std::rc::Rc;

use uniview_brep::{Curve, NurbsCurve, NurbsSurface, Shape, Surface};
use uniview_model::{Mesh, Node, Scene};

use crate::archive::Reader;
use crate::document::millimetres;
use crate::model::points_of;
use crate::loose::{Joins, Loose, LooseEdge, LooseFace};
use crate::shapes::whole_knots;
use crate::solid::mesh_bodies;
use crate::ReadError;

const SHELL: u32 = 0x0001_0003;
const FACE: u32 = 0x0001_0004;
const BOUNDARY: u32 = 0x0001_0005;
const TRIM: u32 = 0x0001_0006;
const SURFACE: u32 = 0x0001_0007;
const CURVE: u32 = 0x0001_0008;
const SPLINE: u32 = 0x0001_0009;
/// Each of the above holds its own data in a chunk of its code plus this.
const DATA: u32 = 0x100;
const UNITS: u32 = 0x0200_0010;
const POINT: u32 = 0x0010_0001;
const MESH: u32 = 0x0010_0015;
/// Objects as Rhino 1.1 writes them, one kind per code.
const OBJECTS: u32 = 0x0002;
/// Parts of one kind in a solid, or splines in a curve, beyond this are
/// refused.
const MOST_PARTS: usize = 1 << 16;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let mut scale = 1.0;
    let (mut solids, mut lines) = (Vec::new(), Vec::new());
    let (mut unread, mut curves, mut points, mut others) = (0, 0, 0, 0);
    for chunk in Reader::new(bytes.get(32..).unwrap_or_default(), false).chunks() {
        match chunk.code {
            UNITS => scale = units(chunk.body).unwrap_or(1.0),
            SHELL | FACE => match solid(chunk.code, chunk.body) {
                Some(solid) => solids.push(solid),
                None => unread += 1,
            },
            CURVE => match data_of(chunk.body, CURVE).and_then(curve).and_then(|(curve, [from, to])| points_of(&curve, from, to, 1.0)) {
                Some(line) => lines.push(line),
                None => curves += 1,
            },
            POINT => points += 1,
            MESH => others += 1,
            code if code >> 16 == OBJECTS => others += 1,
            _ => {}
        }
    }
    let mut shape = Shape::default();
    let (mut left_out, mut faces) = (0, 0);
    let mut bodies = Vec::with_capacity(solids.len());
    for solid in solids {
        faces += solid.faces.len();
        let (body, missing, closed) = solid.add_to(&mut shape);
        left_out += missing;
        bodies.push((body, closed));
    }
    let mut scene = Scene { version: "Rhino 1".to_owned(), ..Scene::default() };
    let root = scene.add_node(Node::new("Model", None));
    scene.pack_early();
    left_out += mesh_bodies(&shape, &bodies, |i, mesh| {
        let Some(mut mesh) = mesh else {
            unread += 1;
            return;
        };
        let lines = mesh.edges.iter_mut().flatten().flatten();
        mesh.positions.iter_mut().chain(lines).flatten().for_each(|v| *v *= scale);
        let mesh = scene.add_mesh(mesh);
        let node = scene.add_node(Node::new(format!("Body {}", i + 1), Some(root)));
        scene.nodes[node as usize].meshes.push(mesh);
        scene.look();
    });
    if !lines.is_empty() {
        lines.iter_mut().flatten().flatten().for_each(|v| *v *= scale);
        let mesh = scene.add_mesh(Mesh { edges: Some(lines), ..Mesh::default() });
        scene.add_node(Node { meshes: vec![mesh], ..Node::new("Curves", Some(root)) });
    }
    if scene.mesh_count() == 0 {
        return Err(ReadError::Empty);
    }
    if left_out > 0 {
        scene.notes.push(format!("{left_out} of {faces} faces of solids could not be drawn."));
    }
    if unread > 0 {
        let (solids, are) = if unread == 1 { ("solid", "is") } else { ("solids", "are") };
        scene.notes.push(format!("{unread} {solids} of this file could not be read and {are} missing here."));
    }
    let counts = [(curves, "curve", "curves"), (points, "point", "points"), (others, "other object", "other objects")];
    let items: Vec<_> = counts.iter().filter(|c| c.0 > 0).map(|(n, one, many)| format!("{n} {}", if *n == 1 { one } else { many })).collect();
    if let Some((last, first)) = items.split_last() {
        scene.notes.push(if first.is_empty() { format!("Not shown: {last}.") } else { format!("Not shown: {} and {last}.", first.join(", ")) });
    }
    Ok(scene)
}

/// Millimetres per unit of the file.
fn units(mut data: Reader) -> Option<f64> {
    (data.i32()? == 1).then_some(())?;
    let unit = data.i32()?;
    Some(if unit == 0 { 1.0 } else { millimetres(unit)? })
}

/// The data of a chunk: the chunk of its code plus [`DATA`] inside.
fn data_of(body: Reader, code: u32) -> Option<Reader> {
    body.chunks().find(|c| c.code == code + DATA).map(|c| c.body)
}

/// How a trim meets the others.
#[derive(Clone, Copy, PartialEq)]
enum Mate {
    /// A pole, or an edge that only this face has.
    None,
    /// The other side of a seam of the same face.
    Seam,
    /// A trim of another face.
    Other,
}

struct Trim {
    mate: Mate,
    reversed: bool,
    /// The curve of the edge, which only one of the trims at it has.
    curve: Option<(Curve, [f64; 2])>,
}

struct Face {
    surface: Rc<Surface>,
    reversed: bool,
    /// For each seam trim the number of its mate among them.
    seams: Vec<usize>,
    loops: Vec<Vec<Trim>>,
}

fn solid(code: u32, body: Reader) -> Option<Loose> {
    let (faces, mates) = if code == FACE {
        (vec![face(body)?], Vec::new())
    } else {
        let mut data = data_of(body, SHELL)?;
        data.skip(4)?;
        let count = data.count(8)?.min(MOST_PARTS);
        data.skip(48)?;
        let mates = glue(&mut data)?;
        let faces = (0..count).map(|_| face(take(&mut data, FACE)?)).collect::<Option<Vec<_>>>()?;
        (faces, mates)
    };
    Some(join(faces, &mates))
}

/// Takes the next chunk, which has to be of `code`, and gives its body.
fn take<'a>(data: &mut Reader<'a>, code: u32) -> Option<Reader<'a>> {
    let chunk = data.chunk()?;
    (chunk.code == code).then_some(chunk.body)
}

/// A list of numbers of mates.
fn glue(data: &mut Reader) -> Option<Vec<usize>> {
    let count = data.count(2)?;
    (0..count).map(|_| data.u16().map(usize::from)).collect()
}

fn face(body: Reader) -> Option<Face> {
    let mut data = data_of(body, FACE)?;
    let reversed = match data.i32()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    data.skip(4)?;
    let boundaries = usize::try_from(data.i32()? / 2).ok()?.min(MOST_PARTS);
    data.skip(48)?;
    let seams = glue(&mut data)?;
    let surface = Rc::new(surface(data_of(take(&mut data, SURFACE)?, SURFACE)?)?);
    let mut loops = Vec::with_capacity(boundaries);
    for _ in 0..boundaries {
        let mut boundary = data_of(take(&mut data, BOUNDARY)?, BOUNDARY)?;
        let count = boundary.count(8)?.min(MOST_PARTS);
        boundary.skip(4 + 32)?;
        loops.push((0..count).map(|_| trim(take(&mut boundary, TRIM)?)).collect::<Option<Vec<_>>>()?);
    }
    Some(Face { surface, reversed, seams, loops })
}

fn trim(body: Reader) -> Option<Trim> {
    let mut data = data_of(body, TRIM)?;
    let flags = data.u8()?;
    let reversed = data.i32()? != 0;
    data.skip(4 + 4 + 8 + 8)?;
    take(&mut data, CURVE)?; // the trim in the parameters of the surface
    let curve = if flags & 1 != 0 { Some(curve(data_of(take(&mut data, CURVE)?, CURVE)?)?) } else { None };
    let mate = match flags {
        _ if flags & 2 != 0 => Mate::Seam,
        _ if flags & 4 != 0 => Mate::Other,
        _ => Mate::None,
    };
    Some(Trim { mate, reversed, curve })
}

/// A curve of splines one after the other, with its parameters at both ends.
fn curve(mut data: Reader) -> Option<(Curve, [f64; 2])> {
    let dimension = usize::from(data.u8()?);
    data.skip(1)?;
    let count = usize::from(data.u16()?).min(MOST_PARTS);
    data.skip(dimension * 16)?;
    let mut pieces = Vec::with_capacity(count);
    for _ in 0..count {
        let piece = spline(data_of(take(&mut data, SPLINE)?, SPLINE)?)?;
        let domain = piece.range();
        pieces.push((Curve::Nurbs(piece), domain));
    }
    match pieces.len() {
        0 => None,
        1 => pieces.pop(),
        n => Some((Curve::Composite(pieces), [0.0, n as f64])),
    }
}

fn spline(mut data: Reader) -> Option<NurbsCurve> {
    let dimension = usize::from(data.u8()?);
    // Rhino 1 marks some splines as if their points were multiplied by their
    // weights, but stores the plain points all the same.
    let rational = data.u8()? != 0;
    let order = usize::from(data.u8()?);
    let count = usize::from(data.u16()?);
    data.skip(2 + dimension * 16)?;
    (matches!(dimension, 2 | 3) && order >= 2 && count >= order).then_some(())?;
    // Bit 1: the first knots are one, bit 2: the last ones; only one is stored.
    let clamped = if order > 2 { data.u8()? } else { 0 };
    let total = order + count - 2;
    let mut knots = vec![data.f64()?];
    if clamped & 1 != 0 {
        knots.resize(order - 1, knots[0]);
    }
    while knots.len() < count.min(total) {
        knots.push(data.f64()?);
    }
    let last = knots[knots.len() - 1];
    if clamped & 2 != 0 {
        knots.resize(total, last);
    }
    while knots.len() < total {
        knots.push(data.f64()?);
    }
    // Straight lines are sometimes written with their knots negated.
    if order == 2 && count == 2 && knots[0] > knots[1] {
        knots.iter_mut().for_each(|k| *k = -*k);
    }
    let mut points = Vec::with_capacity(count);
    let mut weights = Vec::with_capacity(count);
    for _ in 0..count {
        let mut p = [0.0; 3];
        for value in p.iter_mut().take(dimension) {
            *value = data.f64()?;
        }
        points.push(p);
        if rational {
            weights.push(data.f64().filter(|w| *w > 0.0)?);
        }
    }
    NurbsCurve::new(order - 1, whole_knots(knots, order, count)?, points, rational.then_some(&weights[..])).ok()
}

fn surface(mut data: Reader) -> Option<Surface> {
    let dimension = usize::from(data.u8()?);
    data.skip(1)?;
    let orders = [usize::from(data.u8()?) + 1, usize::from(data.u8()?) + 1];
    let counts = [orders[0] - 1 + usize::from(data.u16()?), orders[1] - 1 + usize::from(data.u16()?)];
    // 1: weights with plain points, 2: points multiplied by their weights.
    let rational = data.u8()?.max(data.u8()?);
    data.skip(4 + dimension * 16)?;
    (matches!(dimension, 2 | 3) && orders.iter().all(|o| *o >= 2) && rational <= 2).then_some(())?;
    let mut knots = [Vec::new(), Vec::new()];
    for (k, row) in knots.iter_mut().enumerate() {
        let read = (0..orders[k] + counts[k] - 2).map(|_| data.f64()).collect::<Option<Vec<_>>>()?;
        *row = whole_knots(read, orders[k], counts[k])?;
    }
    let total = counts[0] * counts[1];
    (total <= data.left() / 8).then_some(())?;
    let mut points = Vec::with_capacity(total);
    let mut weights = Vec::with_capacity(total);
    for _ in 0..total {
        let mut p = [0.0; 3];
        for value in p.iter_mut().take(dimension) {
            *value = data.f64()?;
        }
        if rational > 0 {
            let weight = data.f64().filter(|w| *w > 0.0)?;
            if rational == 2 {
                p = p.map(|v| v / weight);
            }
            weights.push(weight);
        }
        points.push(p);
    }
    let surface = NurbsSurface::new(orders.map(|o| o - 1), knots, points, (rational > 0).then_some(&weights[..])).ok()?;
    Some(Surface::Nurbs(surface))
}

/// Puts the faces together: trims glued to each other are one edge.
fn join(mut faces: Vec<Face>, mates: &[usize]) -> Loose {
    // For each trim its face, how it meets others, and whether it has a curve.
    let about: Vec<(usize, Mate, bool)> =
        faces.iter().enumerate().flat_map(|(f, face)| face.loops.iter().flatten().map(move |t| (f, t.mate, t.curve.is_some()))).collect();
    let mut groups = Joins::new(about.len());
    let mut glue = |list: &[usize], mates: &[usize]| {
        if list.len() != mates.len() {
            return;
        }
        for (i, mate) in mates.iter().enumerate() {
            // Of the two trims at an edge, one has the curve.
            if let Some(&other) = list.get(*mate) {
                if about[list[i]].2 != about[other].2 {
                    groups.join(list[i], other);
                }
            }
        }
    };
    for (f, face) in faces.iter().enumerate() {
        let seams: Vec<usize> = (0..about.len()).filter(|t| about[*t].0 == f && about[*t].1 == Mate::Seam).collect();
        glue(&seams, &face.seams);
    }
    let others: Vec<usize> = (0..about.len()).filter(|t| about[*t].1 == Mate::Other).collect();
    glue(&others, mates);

    let mut solid = Loose::default();
    let mut edge_of = vec![None; about.len()];
    let trims = faces.iter_mut().flat_map(|f| f.loops.iter_mut().flatten());
    for (t, trim) in trims.enumerate() {
        if let Some((curve, range)) = trim.curve.take() {
            edge_of[groups.root(t)] = Some(solid.edges.len());
            solid.edges.push(Some(LooseEdge { curve, range }));
        }
    }
    // A group without a curve is a pole if its trim meets no other, and a gap
    // that leaves out its faces otherwise.
    let mut edges = Vec::with_capacity(about.len());
    for (t, (_, mate, _)) in about.iter().enumerate() {
        let root = groups.root(t);
        if edge_of[root].is_none() && *mate != Mate::None {
            edge_of[root] = Some(solid.edges.len());
            solid.edges.push(None);
        }
        edges.push(edge_of[root]);
    }
    let mut edges = edges.into_iter();
    for face in faces {
        let loops = face.loops.iter().map(|row| row.iter().map(|trim| (edges.next().flatten(), trim.reversed)).collect()).collect();
        solid.faces.push(LooseFace { surface: face.surface, reversed: face.reversed, loops });
    }
    solid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::MAGIC;
    use crate::testing::{ints, reals};

    fn chunk(code: u32, body: &[u8]) -> Vec<u8> {
        [&code.to_le_bytes()[..], &(body.len() as i32).to_le_bytes(), body].concat()
    }

    /// A chunk with its data in a chunk inside.
    fn wrapped(code: u32, body: &[u8]) -> Vec<u8> {
        chunk(code, &chunk(code + DATA, body))
    }

    fn line(a: [f64; 3], b: [f64; 3]) -> Vec<u8> {
        let spline = [vec![3, 0, 2, 2, 0, 0, 0], vec![0; 48], reals(&[0.0, 1.0]), reals(&a), reals(&b)].concat();
        wrapped(CURVE, &[vec![3, 0, 1, 0], vec![0; 48], wrapped(SPLINE, &spline)].concat())
    }

    /// A flat four-sided face; each side has its flags and is reversed or not.
    fn square(c: [[f64; 3]; 4], sides: [(u8, bool); 4]) -> Vec<u8> {
        let points = [c[0], c[3], c[1], c[2]].concat();
        let surface = [vec![3, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0], vec![0; 48], reals(&[0.0, 1.0, 0.0, 1.0]), reals(&points)].concat();
        let mut trims = Vec::new();
        for (i, (flags, reversed)) in sides.into_iter().enumerate() {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            let (from, to) = if reversed { (b, a) } else { (a, b) };
            let curve = if flags & 1 != 0 { line(from, to) } else { Vec::new() };
            let stuff = [vec![flags], ints(&[i32::from(reversed), 0, 0]), vec![0; 16], line(a, b), curve].concat();
            trims.extend(wrapped(TRIM, &stuff));
        }
        let boundary = wrapped(BOUNDARY, &[ints(&[4, 0]), vec![0; 32], trims].concat());
        wrapped(FACE, &[ints(&[0, 0, 3]), vec![0; 48], ints(&[0]), wrapped(SURFACE, &surface), boundary].concat())
    }

    /// A floor and a wall that meet at one edge, which only the floor has.
    fn file() -> Vec<u8> {
        let floor = square([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]], [(1, false), (5, false), (1, true), (1, false)]);
        let wall = square([[2.0, 0.0, 0.0], [2.0, 0.0, 2.0], [2.0, 2.0, 2.0], [2.0, 2.0, 0.0]], [(1, false), (1, false), (1, false), (4, true)]);
        let shell = wrapped(SHELL, &[ints(&[0, 2]), vec![0; 48], ints(&[2]), vec![1, 0, 0, 0], floor, wall].concat());
        let units = chunk(UNITS, &[ints(&[1, 8]), reals(&[0.01; 3])].concat());
        [MAGIC, b"       1", &units, &shell, &chunk(CURVE, &[])].concat()
    }

    #[test]
    fn joins_faces_at_the_edges_they_share() {
        let scene = crate::read(&file()).expect("a model");
        assert_eq!(scene.notes, ["Not shown: 1 curve."]);
        assert_eq!(scene.nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["Model", "Body 1"]);
        let mesh = &scene.meshes[0];
        let area: f64 = mesh
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
                let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                n.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0
            })
            .sum();
        // Two squares of 2 inches.
        assert!((area - 8.0 * 25.4 * 25.4).abs() < 1e-6, "{area}");
        assert_eq!(mesh.edges.as_ref().map(Vec::len), Some(7));
    }

    #[test]
    fn survives_every_cut() {
        let data = file();
        for length in 0..data.len() {
            let _ = crate::read(&data[..length]);
        }
    }
}
