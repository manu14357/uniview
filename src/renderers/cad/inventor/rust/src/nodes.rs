//! The nodes that Inventor draws a sheet from: groups with a place, lines,
//! curves, texts and filled triangles. Lengths are centimetres.

use crate::bytes::{f64_at, u32_at, utf16, vector, Reader};
use crate::segment::{Kind, Segment};

pub const GROUP: Kind = 0xcfac9ea7d11181c2;
/// A line with dashes of its own.
const DASHED_LINE: Kind = 0x3161e287d2117929;
const POLYLINE: Kind = 0xcbac9ea7d11181c2;
const LINE: Kind = 0xc7ac9ea7d11181c2;
const ARC: Kind = 0xccac9ea7d11181c2;
const CIRCLE: Kind = 0xcdac9ea7d11181c2;
const ELLIPSE: Kind = 0xebced5afd11171e0;
const FLAT_ELLIPSE: Kind = 0x56dc574bd2116f25;
/// Splines with points on the sheet and in space.
const SPLINES: [Kind; 2] = [0x0157a5d3d111bbeb, 0x0257a5d3d111bbeb];
const TEXT: Kind = 0xd5ac9ea7d11181c2;
const TRIANGLES: Kind = 0xd2ac9ea7d11181c2;
/// Places to pick something at. Inventor does not print them.
const MARKS: [Kind; 3] = [0x14513041d2115064, 0xd3ac9ea7d11181c2, 0xc5cd79a9d211243e];

const LIST: Kind = 0x0786eb48d2110c07;
const LAYER: Kind = 0x5d35fbf2d442c807;
const VISIBLE: Kind = 0xa3f62bb3d211f409;
const LINE_LOOK: Kind = 0xacf62bb3d211f409;
const COLOR: Kind = 0x0886eb48d2110c07;

pub type Point = [f64; 3];

/// Three rows; the fourth column moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [[f64; 4]; 3]);

impl Matrix {
    pub const NONE: Self = Self([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);

    /// Only the numbers are stored that are not 0, 1 or -1. Two bits for each tell.
    pub fn read(reader: &mut Reader) -> Option<Self> {
        const START: u32 = 0x0203;
        if reader.clone().u32()? == START {
            reader.u32()?;
        }
        let (ones, known) = (reader.u16()?, reader.u16()?);
        // The last row is always 0, 0, 0 and 1.
        if (ones >> 12, known >> 12) != (0b1000, 0b0111) {
            return None;
        }
        let mut rows = [[0.0; 4]; 3];
        for (i, value) in rows.iter_mut().flatten().enumerate() {
            *value = match (known >> i & 1, ones >> i & 1) {
                (0, 0) => reader.f64()?,
                (0, _) => 1.0,
                (_, 0) => 0.0,
                _ => -1.0,
            };
        }
        rows.iter().flatten().all(|v| v.is_finite()).then_some(Self(rows))
    }

    pub fn apply(&self, p: Point) -> Point {
        self.0.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3])
    }

    /// Without the move.
    pub fn turn(&self, p: Point) -> Point {
        self.0.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2])
    }

    /// First the other one, then this one.
    pub fn after(&self, first: &Self) -> Self {
        let column = |i: usize| self.turn([0, 1, 2].map(|k| first.0[k][i]));
        let [x, y, z, moved] = [column(0), column(1), column(2), column(3)];
        Self([0, 1, 2].map(|k| [x[k], y[k], z[k], moved[k] + self.0[k][3]]))
    }
}

#[derive(Debug, PartialEq)]
pub enum Shape {
    Group { children: Vec<u32>, place: Option<Matrix> },
    Lines(Vec<Point>),
    /// `start` is where in the dashes the line starts.
    DashedLine { ends: [Point; 2], dashes: Vec<f64>, start: f64 },
    /// From an angle to another one: the middle, and the ways to the points at 0 and 90 degrees.
    Ellipse { middle: Point, axes: [Point; 2], angles: [f64; 2] },
    Spline(Spline),
    Text { text: String, at: Point, direction: Point, font: u32 },
    Triangles { points: Vec<Point>, corners: Vec<u32> },
    Mark,
}

#[derive(Debug, PartialEq)]
pub struct Spline {
    pub degree: usize,
    pub knots: Vec<f64>,
    /// None when all are the same.
    pub weights: Vec<f64>,
    pub points: Vec<Point>,
}

pub struct Node {
    /// The list of what the node looks like.
    pub look: u32,
    pub shape: Shape,
}

/// Inventor 2010 wrote the places of some values in front of them. This is
/// how long such a number is: nothing in newer files.
pub fn gap(segment: &Segment) -> usize {
    const WIDE: u8 = 14;
    if segment.version > WIDE { 0 } else { 4 }
}

/// The node, if it is one that is known and nothing of it is left over.
pub fn node(segment: &Segment, reference: u32) -> Option<Node> {
    let (kind, record) = segment.record(reference)?;
    let gap = gap(segment);
    let mut reader = Reader::new(record, 10 + gap);
    let look = reader.u32()?;
    // Another list, the group it is in, and a number that is always 0.
    reader.take(12 + gap)?;
    let small = 12 + gap;
    let shape = match kind {
        GROUP => {
            let children = references(&mut reader)?;
            let place = if reader.u8()? == 0 { None } else { Some(Matrix::read(&mut reader)?) };
            Shape::Group { children, place }
        }
        LINE => Shape::Lines(vec![point(&mut reader)?, point(&mut reader)?]),
        DASHED_LINE => {
            let ends = [point(&mut reader)?, point(&mut reader)?];
            let count = reader.count()?;
            let dashes = reader.take(count.checked_mul(8)?)?.chunks_exact(8).filter_map(|b| f64_at(b, 0)).collect();
            Shape::DashedLine { ends, dashes, start: reader.f64()? }
        }
        POLYLINE => {
            let points = list(&mut reader, small)?.chunks_exact(small).filter_map(small_point).collect();
            reader.u8()?;
            Shape::Lines(points)
        }
        ARC => {
            let [middle, normal, x] = [point(&mut reader)?, point(&mut reader)?, point(&mut reader)?];
            let radius = reader.f64()?;
            let angles = [reader.f64()?, reader.f64()?];
            reader.u8()?;
            Shape::Ellipse { middle, axes: [x, cross(normal, x)].map(|axis| axis.map(|v| v * radius)), angles }
        }
        CIRCLE => {
            let [middle, normal] = [point(&mut reader)?, point(&mut reader)?];
            let radius = reader.f64()?;
            reader.u8()?;
            // Any direction across the normal will do.
            let along = if normal[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
            let x = cross(along, normal);
            let size = radius / x.iter().map(|v| v * v).sum::<f64>().sqrt();
            let axes = [x, cross(normal, x)].map(|axis| axis.map(|v| v * size));
            Shape::Ellipse { middle, axes, angles: [0.0, std::f64::consts::TAU] }
        }
        ELLIPSE => {
            let middle = point(&mut reader)?;
            let radii = [reader.f64()?, reader.f64()?];
            let directions = [point(&mut reader)?, point(&mut reader)?];
            let angles = [reader.f64()?, reader.f64()?];
            reader.u8()?;
            Shape::Ellipse { middle, axes: [0, 1].map(|i| directions[i].map(|v| v * radii[i])), angles }
        }
        FLAT_ELLIPSE => {
            let mut pair = || Some([reader.f64()?, reader.f64()?]);
            // The axis at 90 degrees comes before the one at 0.
            let ([x, y], radii, up, along, angles) = (pair()?, pair()?, pair()?, pair()?, pair()?);
            let axes = [along.map(|v| v * radii[1]), up.map(|v| v * radii[0])].map(|[x, y]| [x, y, 0.0]);
            Shape::Ellipse { middle: [x, y, 0.0], axes, angles }
        }
        _ if SPLINES.contains(&kind) => return Some(Node { look, shape: Shape::Spline(spline(&mut reader, kind == SPLINES[0])?) }),
        TEXT => {
            let text = reader.text()?;
            let [at, direction] = [point(&mut reader)?, point(&mut reader)?];
            reader.u16()?;
            let font = reader.u32()?;
            reader.u8()?;
            Shape::Text { text, at, direction, font }
        }
        TRIANGLES => {
            let points = list(&mut reader, small)?.chunks_exact(small).filter_map(small_point).collect();
            let corners = numbers(list(&mut reader, 4)?);
            return Some(Node { look, shape: Shape::Triangles { points, corners } });
        }
        _ if MARKS.contains(&kind) => return Some(Node { look, shape: Shape::Mark }),
        _ => return None,
    };
    (reader.at == record.len()).then_some(Node { look, shape })
}

fn spline(reader: &mut Reader, is_flat: bool) -> Option<Spline> {
    // Whether it has weights, whether it is closed, and what it is exact to.
    reader.take(8)?;
    let degree = reader.u32()? as usize;
    reader.f64()?;
    let mut values = |size: usize| {
        let count = reader.count()?;
        reader.take(8)?;
        let data = reader.take(count.checked_mul(8 * size)?)?;
        Some(data.chunks_exact(8).filter_map(|b| f64_at(b, 0)).collect::<Vec<f64>>())
    };
    let (knots, weights) = (values(1)?, values(1)?);
    let size = if is_flat { 2 } else { 3 };
    let points: Vec<Point> = values(size)?.chunks_exact(size).map(|p| [p[0], p[1], p.get(2).copied().unwrap_or_default()]).collect();
    let fits = (1..=25).contains(&degree) && points.len() > degree && knots.len() == points.len() + degree + 1;
    let has_weights = weights.is_empty() || weights.len() == points.len();
    let is_sound = knots.windows(2).all(|pair| pair[0] <= pair[1]) && points.iter().flatten().all(|v| v.is_finite());
    (fits && has_weights && is_sound).then_some(Spline { degree, knots, weights, points })
}

/// What is said about a node, and passed on to those in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// The number of a link to the layer.
    pub layer: Option<u32>,
    pub is_hidden: bool,
    pub weight: Option<f64>,
    pub line: Option<Line>,
    pub rgb: Option<[u8; 3]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The number of a line type.
    pub kind: u32,
    /// Lengths of dashes, and those of gaps below zero.
    pub dashes: Vec<f64>,
    /// Where in the dashes a line starts. `None` when they are adjusted to its length.
    pub start: Option<f64>,
}

impl Look {
    /// Takes over what the list with this number says.
    pub fn read(&mut self, segment: &Segment, reference: u32) {
        let gap = gap(segment);
        let items = match segment.record(reference) {
            Some((LIST, record)) => references(&mut Reader::new(record, gap)).unwrap_or_default(),
            Some(_) => vec![reference],
            None => return,
        };
        for (kind, record) in items.into_iter().filter_map(|item| segment.record(item)) {
            match kind {
                LAYER => self.layer = u32_at(record, 4 + 2 * gap),
                VISIBLE => self.is_hidden = record.get(4 + 2 * gap) == Some(&0),
                LINE_LOOK => self.read_line(record, gap).unwrap_or_default(),
                COLOR => self.rgb = record.get(4 + 2 * gap..).and_then(rgb),
                _ => {}
            }
        }
    }

    fn read_line(&mut self, record: &[u8], gap: usize) -> Option<()> {
        const WEIGHT: u32 = 1;
        const KIND: u32 = 2;
        /// In place of where the dashes start.
        const FITTED: f32 = -10000.0;
        let mut reader = Reader::new(record, 6 + 2 * gap);
        let weight = f32::from_bits(reader.u32()?);
        reader.take(7)?;
        let count = usize::from(reader.u16()?);
        let dashes = reader.take(8 * count)?.chunks_exact(8).filter_map(|b| f64_at(b, 0)).collect();
        let [start, _, _] = vector(reader.take(12 + gap)?)?;
        let kind = reader.u32()?;
        let says = reader.u32()?;
        if says & WEIGHT != 0 && weight > 0.0 {
            self.weight = Some(f64::from(weight));
        }
        if says & KIND != 0 {
            self.line = Some(Line { kind, dashes, start: (start != FITTED).then(|| f64::from(start)) });
        }
        Some(())
    }
}

/// `None` for numbers that stand for no colour.
pub fn rgb(data: &[u8]) -> Option<[u8; 3]> {
    let color = vector(data)?;
    color.iter().all(|v| (0.0..=1.0).contains(v)).then(|| color.map(|v| (v * 255.0).round() as u8))
}

fn point(reader: &mut Reader) -> Option<Point> {
    let point = [reader.f64()?, reader.f64()?, reader.f64()?];
    point.iter().all(|v| v.is_finite()).then_some(point)
}

fn small_point(data: &[u8]) -> Option<Point> {
    vector(data).map(|point| point.map(f64::from))
}

/// The bytes of a list. After the mark come the count and, when there are
/// items, the count again and what they are. Another kind of list has one number less.
pub fn list<'a>(reader: &mut Reader<'a>, size: usize) -> Option<&'a [u8]> {
    const MARKS: [u32; 2] = [0x3000_0002, 0x3000_0003];
    let mark = reader.u32()?;
    let count = reader.count()?;
    if !MARKS.contains(&mark) {
        return None;
    }
    if count > 0 {
        reader.take(if mark == MARKS[0] { 8 } else { 4 })?;
    }
    reader.take(count.checked_mul(size)?)
}

pub fn references(reader: &mut Reader) -> Option<Vec<u32>> {
    list(reader, 4).map(numbers)
}

fn numbers(data: &[u8]) -> Vec<u32> {
    data.chunks_exact(4).filter_map(|b| u32_at(b, 0)).collect()
}

fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The first text in a record that ends like this.
pub fn text_ending(record: &[u8], end: &str) -> Option<String> {
    const LONGEST: usize = 256;
    (0..record.len()).find_map(|at| {
        let length = 2 * u32_at(record, at).map(|length| length as usize).filter(|length| (end.len()..LONGEST).contains(length))?;
        let text = record.get(at + 4..)?.get(..length)?;
        // Most places are no text at all.
        (text[1] == 0 && text[length - 1] == 0).then(|| utf16(text)).filter(|text| text.ends_with(end))
    })
}
