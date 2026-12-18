//! The tables of faces and edges of a part.

use crate::container::find;
use crate::spline::{BSpline, Curve, Net, Patch, Row, Through};
use crate::surface::{Frame, Shape};
use crate::values::Values;

pub struct Face {
    pub id: u32,
    pub role: Role,
    pub shape: Shape,
    /// The normal points the other way than the shape has it.
    pub flipped: bool,
    /// The box around the face.
    pub extent: [f64; 6],
    /// The first edge of every loop.
    pub loops: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Solid,
    /// Of a surface that does not belong to a solid.
    Surface,
    /// Of one of the two; files before Creo 5 do not tell.
    Unclear,
    /// A datum plane, or left over from modelling.
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Sharp,
    /// Where a surface was cut in two, and nobody sees an edge.
    Seam,
    Tangent,
}

pub struct Edge {
    pub id: u32,
    pub kind: Kind,
    /// On which of the two sides the points run in the direction of the loop.
    pub forward: [bool; 2],
    /// Places on the surfaces of both faces.
    pub points: Vec<[f64; 4]>,
    pub faces: [u32; 2],
    /// The edge that follows in the loop of each face.
    pub next: [u32; 2],
}

#[derive(Default)]
pub struct Tables {
    pub faces: Vec<Face>,
    pub edges: Vec<Edge>,
    /// Rows that could not be read.
    pub unread: usize,
}

/// Lengths of the lists in the rows so far; see [`Values::count`].
#[derive(Default)]
struct Counts {
    edge: usize,
    grid: [usize; 6],
    net: [usize; 4],
    net_weighted: bool,
    /// Fillets count on their own.
    fillet: CurveCounts,
    curve: CurveCounts,
}

#[derive(Default)]
struct CurveCounts {
    points: usize,
    b_params: usize,
    b_weights: usize,
    b_points: usize,
    /// Fields that only some versions of Creo write.
    colored: [bool; 2],
    weighted: bool,
}

pub fn read(data: &[u8]) -> Tables {
    let mut tables = Tables::default();
    let (faces, edges): (&[u8], &[u8]) = (b"\xe0\0srf_array\0", b"\xe0\0crv_array\0");
    let mut at = 0;
    if let Some(start) = find(data, faces) {
        let mut counts = Counts::default();
        at = start + faces.len();
        tables.faces = rows(data, &mut at, &mut tables.unread, is_face, |values| face(values, &mut counts));
    }
    let start = find(&data[at..], edges).map(|start| at + start).or_else(|| find(data, edges));
    if let Some(start) = start {
        let mut counts = Counts::default();
        at = start + edges.len();
        tables.edges = rows(data, &mut at, &mut tables.unread, is_edge, |values| edge(values, &mut counts));
    }
    tables
}

/// Reads the rows of a table. After one that cannot be read it goes on with
/// the next place that looks like the start of a row.
fn rows<T>(data: &[u8], at: &mut usize, unread: &mut usize, looks_right: fn(Values) -> Option<()>, mut read: impl FnMut(&mut Values) -> Option<T>) -> Vec<T> {
    let mut values = Values::new(data, *at);
    let count = values.rows().unwrap_or(0);
    let mut rows = Vec::with_capacity(count.min(data.len() / 16));
    let mut failed = 0;
    while rows.len() + failed < count {
        let start = values.at;
        // Rows are parted by this mark.
        if values.skip().is_none() || values.byte() != Some(0xe3) {
            values.at = start;
        }
        if values.skip().is_some() {
            if let Some(row) = read(&mut values) {
                rows.push(row);
                continue;
            }
        }
        failed += 1;
        let next = (start + 1..data.len()).find(|at| data[*at] == 0xe3 && looks_right(Values::new(data, at + 1)).is_some());
        let Some(next) = next else {
            values.at = start;
            failed = count - rows.len();
            break;
        };
        values.at = next;
    }
    *at = values.at;
    *unread += failed;
    rows
}

const PLANE: u8 = 0x22;
const CYLINDER: u8 = 0x24;
const CONE: u8 = 0x25;
const TORUS: u8 = 0x26;
const SPLINE: u8 = 0x28;
const FILLET: u8 = 0x29;
const RULED: u8 = 0x2a;
const REVOLVED: u8 = 0x2b;
const EXTRUDED: u8 = 0x2c;
const NET: u8 = 0x2d;
const WOUND: u8 = 0x30;

fn is_face(mut values: Values) -> Option<()> {
    values.int()?;
    let known = matches!(values.byte()?, PLANE..=WOUND);
    values.int()?;
    let orient = values.byte()?;
    let bounded = values.byte()?;
    values.int()?;
    (known && matches!(orient, 1 | 0xf6) && matches!(bounded, 0..=8 | 0xf6)).then_some(())
}

fn is_edge(mut values: Values) -> Option<()> {
    values.int()?;
    let known = values.byte()? < 0x10;
    values.int()?;
    let sides = [values.byte()?, values.byte()?];
    (known && matches!(sides, [0 | 1 | 0xf6, 0 | 1 | 0xf6 | 0xe4])).then_some(())
}

fn face(values: &mut Values, counts: &mut Counts) -> Option<Face> {
    let id = values.next_int()?;
    let kind = values.next_byte()?;
    values.next_int()?; // the operation that made it
    let flipped = values.next_byte()? != 1;
    let bounds = values.next_byte()?;
    values.next_int()?; // the next face
    values.list::<4>()?; // least and greatest place on the surface
    let extent = values.list()?;
    values.skip()?;
    values.expect(0xe3)?;
    let shape = shape(values, kind, counts)?;
    let mut loops = Vec::new();
    values.skip()?;
    while values.peek()? == 0xe3 {
        values.at += 1;
        loops.push(values.next_int()?);
        values.next_byte()?; // direction
        values.list::<4>()?;
        values.skip()?;
    }
    values.expect(0xe1)?;
    let role = match (bounds, origin(values, is_face)?) {
        _ if loops.is_empty() => Role::Hidden,
        (0 | 1, 0x62) => Role::Solid,
        (0, 0x39) | (1, _) => Role::Surface,
        (0, _) => Role::Unclear,
        _ => Role::Hidden,
    };
    Some(Face { id, role, shape, flipped, extent, loops })
}

/// Skips what a face or an edge was made from, and returns the kind of list
/// the face is in: 0 if the row does not state it.
fn origin(values: &mut Values, is_row: fn(Values) -> Option<()>) -> Option<u32> {
    values.skip()?;
    values.expect(0xe3)?;
    loop {
        let start = values.at;
        values.name = b"";
        values.skip()?;
        if values.name.ends_with(b"_array") {
            // The next table, where nothing ends the last row of this one.
            values.at = start;
            return Some(0);
        }
        match values.peek()? {
            0xe1 => {
                values.at += 1;
                break;
            }
            0xf5 => break,
            0xf8 => {
                values.count(0)?;
            }
            // Either more of the origin or, where nothing ends it, the next row.
            0xe3 => {
                if is_row(Values::new(values.data, values.at + 1)).is_some() {
                    return Some(0);
                }
                values.at += 1;
            }
            _ => {
                values.int()?;
            }
        }
    }
    values.skip();
    match values.peek() {
        Some(0xf5) => values.at += 1,
        Some(0x00..=0xdf | 0xf6) => {}
        _ => return Some(0),
    }
    // After the last row comes something else.
    Some(values.int().and_then(|_number| values.next_int()).unwrap_or(0))
}

fn edge(values: &mut Values, counts: &mut Counts) -> Option<Edge> {
    let id = values.next_int()?;
    let kind = match values.next_byte()? {
        1 => Kind::Seam,
        8 => Kind::Tangent,
        _ => Kind::Sharp,
    };
    values.next_int()?; // feature
    values.skip()?;
    if values.peek()? == 0xf8 {
        values.count(0)?;
    }
    let first = values.next_byte()?;
    let second = match values.next_byte()? {
        0xe4 => first,
        other => other,
    };
    if ![first, second].iter().all(|side| matches!(side, 0 | 1 | 0xf6)) {
        return None;
    }
    let forward = [first == 1, second == 1];
    counts.edge = values.count(counts.edge)?;
    let numbers = values.numbers(counts.edge.checked_mul(4)?)?;
    let points: Vec<[f64; 4]> = numbers.as_chunks().0.to_vec();
    let faces = [values.next_int()?, values.next_int()?];
    let next = [values.next_int()?, values.next_int()?];
    values.next_int()?;
    values.next_int()?;
    origin(values, is_edge)?;
    Some(Edge { id, kind, forward, points, faces, next })
}

fn shape(values: &mut Values, kind: u8, counts: &mut Counts) -> Option<Shape> {
    values.skip()?;
    match kind {
        SPLINE => return grid(values, counts).map(Shape::Patch),
        NET => return net(values, counts).map(Shape::Net),
        FILLET => return fillet(values, counts),
        _ => {}
    }
    let frame = Frame::new(values.list()?);
    Some(match kind {
        PLANE => Shape::Plane(frame),
        CYLINDER => Shape::Cylinder(frame, values.list::<1>()?[0]),
        CONE => Shape::Cone(frame, values.list::<1>()?[0].tan()),
        TORUS => {
            let [[major], [minor]] = [values.list()?, values.list()?];
            Shape::Torus(frame, major, minor)
        }
        RULED => {
            values.list::<1>()?; // height
            Shape::Ruled(frame, row(values, &mut counts.curve)?, row(values, &mut counts.curve)?)
        }
        REVOLVED => Shape::Revolved(frame, row(values, &mut counts.curve)?),
        EXTRUDED => Shape::Extruded(frame, row(values, &mut counts.curve)?),
        WOUND => {
            values.skip()?;
            values.expect(0xe2)?;
            Shape::Wound(frame, grid(values, counts)?)
        }
        _ => return None,
    })
}

fn row(values: &mut Values, counts: &mut CurveCounts) -> Option<Row> {
    values.skip()?;
    values.expect(0xe3)?;
    values.next_int()?; // number
    let kind = values.next_byte()?;
    let is_b_spline = match kind {
        0x0c => false,
        0x13 => true,
        0x16 => return arc(values).map(|curve| Row { curve, reversed: false }),
        0x1e => return conic(values).map(|curve| Row { curve, reversed: false }),
        _ => return None,
    };
    values.skip()?;
    values.expect(0xe2)?;
    values.name = b"";
    values.skip()?;
    let colored = &mut counts.colored[usize::from(is_b_spline)];
    if !values.name.is_empty() {
        *colored = values.name == b"color";
    }
    if *colored {
        values.next_int()?;
    }
    let reversed = values.next_byte()? != 1;
    let closed = values.next_byte()? == 4; // what is known about the tangents
    let curve = if is_b_spline { Curve::B(b_spline(values, counts)?) } else { Curve::Through(through(values, counts, closed)?) };
    Some(Row { curve, reversed })
}

fn conic(values: &mut Values) -> Option<Curve> {
    values.skip()?;
    values.expect(0xe2)?;
    values.next_int()?; // direction
    values.list::<3>()?; // both ends
    values.list::<3>()?;
    let [[first], [last], [a], [b]] = [values.list()?, values.list()?, values.list()?, values.list()?];
    Some(Curve::Conic { frame: Frame::new(values.list()?), radii: [a, b], range: [first, last] })
}

fn arc(values: &mut Values) -> Option<Curve> {
    values.skip()?;
    values.expect(0xe2)?;
    values.next_byte()?; // direction
    let origin = values.list()?;
    let [[radius], [first], [last]] = [values.list()?, values.list()?, values.list()?];
    let frame = Frame { axes: [values.list()?, values.list()?, values.list()?], origin };
    Some(Curve::Conic { frame, radii: [radius; 2], range: [first, last] })
}

fn through(values: &mut Values, counts: &mut CurveCounts, closed: bool) -> Option<Through> {
    counts.points = values.count(counts.points)?;
    let points = values.points(counts.points)?;
    let start = values.clone();
    let choices = if closed { [0, points.len()] } else { [2, points.len()] };
    for tangents in choices {
        *values = start.clone();
        let mut read = || {
            let count = if tangents == 0 { 0 } else { values.count(tangents)? };
            let tangents = values.points(count)?;
            let length = values.count(points.len())?;
            let params = (length == points.len()).then(|| values.numbers(length))??;
            Some((tangents, params))
        };
        let Some((tangents, params)) = read() else { continue };
        if let Some(through) = Through::new(&points, &tangents, params) {
            return Some(through);
        }
    }
    None
}

fn b_spline(values: &mut Values, counts: &mut CurveCounts) -> Option<BSpline> {
    let degree = values.next_int()? as usize;
    counts.b_params = values.count(counts.b_params)?;
    let knots = values.numbers(counts.b_params)?;
    values.name = b"";
    values.skip()?;
    if !values.name.is_empty() {
        counts.weighted = values.name == b"weights";
    }
    let mut weights = Vec::new();
    if counts.weighted {
        counts.b_weights = values.count(counts.b_weights)?;
        weights = values.numbers(counts.b_weights)?;
    }
    counts.b_points = values.count(counts.b_points)?;
    let mut points = Vec::with_capacity(counts.b_points.min(values.data.len()));
    for _ in 0..counts.b_points {
        values.skip()?;
        values.expect(0xe2)?;
        points.push(values.list()?);
    }
    values.next_int()?; // degree for something quicker
    BSpline::new(degree, knots, points, weights)
}

/// A list whose length is stated only when it changes.
fn points(values: &mut Values, last: &mut usize) -> Option<Vec<[f64; 3]>> {
    *last = values.count(*last)?;
    values.points(*last)
}

fn numbers(values: &mut Values, last: &mut usize) -> Option<Vec<f64>> {
    *last = values.count(*last)?;
    values.numbers(*last)
}

fn grid(values: &mut Values, counts: &mut Counts) -> Option<Patch> {
    // A closed direction has no ends, and so no tangents there.
    let closed = values.pair()?.map(|kind| kind == 4);
    let [a, b, c, d, e, f] = &mut counts.grid;
    let grid = points(values, a)?;
    let u_ends = if closed[0] { Vec::new() } else { points(values, b)? };
    let v_ends = if closed[1] { Vec::new() } else { points(values, c)? };
    let twists = if closed[0] || closed[1] { Vec::new() } else { points(values, d)? };
    Patch::new(&grid, &u_ends, &v_ends, &twists, numbers(values, e)?, numbers(values, f)?)
}

fn net(values: &mut Values, counts: &mut Counts) -> Option<Net> {
    values.pair()?; // what is known about the tangents
    let degrees = values.pair()?.map(|degree| degree as usize);
    let [a, b, c, d] = &mut counts.net;
    let (u, v) = (numbers(values, a)?, numbers(values, b)?);
    values.name = b"";
    values.skip()?;
    if !values.name.is_empty() {
        counts.net_weighted = values.name == b"weights";
    }
    let weights = if counts.net_weighted { numbers(values, c)? } else { Vec::new() };
    let points = points(values, d)?;
    values.next_int()?; // degree for something quicker
    Net::new(degrees, u, v, points, &weights)
}

fn fillet(values: &mut Values, counts: &mut Counts) -> Option<Shape> {
    let curve = &mut counts.fillet;
    let (side, center, axis) = (row(values, curve)?, row(values, curve)?, row(values, curve)?);
    values.list::<1>()?; // least and greatest place along the curves
    values.list::<1>()?;
    values.next_int()?; // kind of offset
    Some(Shape::Fillet { side, center, axis })
}
