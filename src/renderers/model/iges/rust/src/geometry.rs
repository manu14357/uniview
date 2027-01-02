//! Curves and surfaces of IGES entities, placed by their matrices.

use std::f64::consts::TAU;

use uniview_brep::math::{across, length, sub, Frame, Point};
use uniview_brep::{Curve, NurbsCurve, NurbsSurface, Surface, MAX_DEGREE, NONE};

use crate::file::{Iges, Token};

/// Row-major 3x4 affine matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [[f64; 4]; 3]);

impl Matrix {
    pub const IDENTITY: Self = Self([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);

    /// This matrix after `inner`.
    pub fn then(&self, inner: &Self) -> Self {
        let (a, b) = (&self.0, &inner.0);
        Self(std::array::from_fn(|r| {
            std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c] + if c == 3 { a[r][3] } else { 0.0 })
        }))
    }

    pub fn point(&self, p: Point) -> Point {
        self.0.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }

    pub fn direction(&self, v: Point) -> Point {
        self.0.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }

    /// A frame whose axes are those of `frame` moved by this matrix, at any
    /// length, so that points along them land where the matrix puts them.
    fn frame(&self, frame: Frame) -> Frame {
        Frame { origin: self.point(frame.origin), x: self.direction(frame.x), y: self.direction(frame.y), z: self.direction(frame.z) }
    }
}

/// Part of a curve, from one parameter to another.
pub struct Piece {
    pub curve: Curve,
    pub range: [f64; 2],
}

impl Piece {
    pub fn ends(&self) -> [Point; 2] {
        self.range.map(|t| self.curve.point(t))
    }
}

/// Why an entity gives no geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// An entity type this reader does not know, or one without shape.
    Unknown(u16),
    Broken,
}

/// Curves inside curves, and matrices of matrices, no deeper than this.
const DEEPEST: u32 = 24;

/// Most points or poles taken from one entity.
const MOST: usize = 1 << 22;

/// A copy of a curve made by this reader, which never makes custom ones.
pub fn copy(curve: &Curve) -> Curve {
    match curve {
        Curve::Line { origin, direction } => Curve::Line { origin: *origin, direction: *direction },
        Curve::Ellipse { frame, a, b } => Curve::Ellipse { frame: *frame, a: *a, b: *b },
        Curve::Parabola { frame, focal } => Curve::Parabola { frame: *frame, focal: *focal },
        Curve::Hyperbola { frame, a, b } => Curve::Hyperbola { frame: *frame, a: *a, b: *b },
        Curve::Nurbs(nurbs) => Curve::Nurbs(nurbs.clone()),
        Curve::Polyline(points) => Curve::Polyline(points.clone()),
        Curve::Composite(parts) => Curve::Composite(parts.iter().map(|(c, r)| (copy(c), *r)).collect()),
        Curve::Offset { basis, distance, normal } => Curve::Offset { basis: Box::new(copy(basis)), distance: *distance, normal: *normal },
        Curve::OnSurface { surface, curve } => Curve::OnSurface { surface: surface.clone(), curve: Box::new(copy(curve)) },
        Curve::Custom(_) => Curve::Polyline(Vec::new()),
    }
}

/// Pieces as one curve whose parameter runs from 0 to 1, or back.
pub fn normalized(mut pieces: Vec<Piece>, backwards: bool) -> Curve {
    let way = |from: f64, to: f64| if backwards { [to, from] } else { [from, to] };
    if pieces.len() == 1 {
        let piece = pieces.pop().expect("one piece");
        return Curve::Composite(vec![(piece.curve, way(piece.range[0], piece.range[1]))]);
    }
    let count = pieces.len() as f64;
    Curve::Composite(vec![(Curve::Composite(pieces.into_iter().map(|p| (p.curve, p.range)).collect()), way(0.0, count))])
}

/// Pieces as one curve and its range.
pub fn joined(mut pieces: Vec<Piece>) -> Option<Piece> {
    match pieces.len() {
        0 => None,
        1 => pieces.pop(),
        n => Some(Piece { curve: Curve::Composite(pieces.into_iter().map(|p| (p.curve, p.range)).collect()), range: [0.0, n as f64] }),
    }
}

/// Reads geometry entities.
pub struct Geometry<'a> {
    pub iges: &'a Iges,
}

/// A surface and the range of its parameters as IGES gives them.
pub struct Sheet {
    pub surface: Surface,
    pub range: [[f64; 2]; 2],
}

const ALL: [f64; 2] = [f64::NEG_INFINITY, f64::INFINITY];

impl<'a> Geometry<'a> {
    pub fn new(iges: &'a Iges) -> Self {
        Self { iges }
    }

    /// The matrix of an entity, with the matrices that matrix has in turn.
    pub fn own(&self, entity: u32) -> Matrix {
        let mut matrix = Matrix::IDENTITY;
        let mut at = self.iges.entries.get(entity as usize).map_or(NONE, |e| e.matrix);
        for _ in 0..DEEPEST {
            if at == NONE || self.iges.kind(at) != 124 {
                break;
            }
            let p = self.iges.params(at);
            let n = |i: usize| number(p, i);
            let step = Matrix([[n(0), n(1), n(2), n(3)], [n(4), n(5), n(6), n(7)], [n(8), n(9), n(10), n(11)]]);
            if step.0.iter().flatten().any(|v| !v.is_finite()) {
                break;
            }
            matrix = step.then(&matrix);
            at = self.iges.entries[at as usize].matrix;
        }
        matrix
    }

    /// The pieces of a curve entity, placed by `outer` after its own matrix.
    pub fn curve(&self, entity: u32, outer: &Matrix, out: &mut Vec<Piece>) -> Result<(), Lost> {
        self.curve_in(entity, outer, out, 0)
    }

    fn curve_in(&self, entity: u32, outer: &Matrix, out: &mut Vec<Piece>, depth: u32) -> Result<(), Lost> {
        let entry = self.iges.entries.get(entity as usize).ok_or(Lost::Broken)?;
        if depth > DEEPEST {
            return Err(Lost::Broken);
        }
        let m = outer.then(&self.own(entity));
        let p = self.iges.params(entity);
        let n = |i: usize| number(p, i);
        let mut push = |curve: Curve, range: [f64; 2]| {
            if range.iter().all(|t| t.is_finite()) {
                out.push(Piece { curve, range });
            }
        };
        match entry.kind {
            100 => {
                let (z, centre) = (n(0), [n(1), n(2)]);
                let (start, end) = ([n(3) - centre[0], n(4) - centre[1]], [n(5) - centre[0], n(6) - centre[1]]);
                let radius = start[0].hypot(start[1]);
                if !(radius > 0.0) {
                    return Ok(());
                }
                let from = start[1].atan2(start[0]);
                let mut to = end[1].atan2(end[0]);
                // Counter-clockwise from start to end; the same point is a full circle.
                if to <= from + 1e-12 {
                    to += TAU;
                }
                let frame = m.frame(Frame { origin: [centre[0], centre[1], z], ..Frame::WORLD });
                push(Curve::Ellipse { frame, a: radius, b: radius }, [from, to]);
            }
            102 => {
                let count = count(p, 0);
                for i in 0..count {
                    let part = self.iges.pointer(token(p, 1 + i));
                    // A composite may hold points, which add nothing.
                    if self.iges.kind(part) != 116 {
                        self.curve_in(part, &m, out, depth + 1)?;
                    }
                }
            }
            104 => {
                let (curve, range) = conic([n(0), n(1), n(2), n(3), n(4), n(5)], [n(7), n(8)], [n(9), n(10)], entry.form).ok_or(Lost::Broken)?;
                push(moved(curve, &m.then(&Matrix([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, n(6)]]))), range);
            }
            106 => {
                let (kind, count) = (n(0) as i64, count(p, 1));
                if !matches!(entry.form, 1..=3 | 11..=13 | 63) || !(2..=MOST).contains(&count) {
                    return Err(Lost::Unknown(106));
                }
                let points: Vec<Point> = match kind {
                    1 => (0..count).map(|i| m.point([n(3 + 2 * i), n(4 + 2 * i), n(2)])).collect(),
                    2 => (0..count).map(|i| m.point([n(2 + 3 * i), n(3 + 3 * i), n(4 + 3 * i)])).collect(),
                    3 => (0..count).map(|i| m.point([n(2 + 6 * i), n(3 + 6 * i), n(4 + 6 * i)])).collect(),
                    _ => return Err(Lost::Broken),
                };
                if entry.form <= 3 {
                    let curve = NurbsCurve::through(&points).map_err(|_| Lost::Broken)?;
                    let range = curve.range();
                    push(Curve::Nurbs(curve), range);
                } else {
                    let last = (points.len() - 1) as f64;
                    push(Curve::Polyline(points), [0.0, last]);
                }
            }
            110 => {
                let (a, b) = (m.point([n(0), n(1), n(2)]), m.point([n(3), n(4), n(5)]));
                push(Curve::Line { origin: a, direction: sub(b, a) }, [0.0, 1.0]);
            }
            112 => {
                let (curve, range) = spline_curve(p, &m).ok_or(Lost::Broken)?;
                push(curve, range);
            }
            126 => {
                let (count, degree) = (count(p, 0) + 1, count(p, 1));
                let knots = count + degree + 1;
                if degree == 0 || degree > MAX_DEGREE || count > MOST || p.len() < 6 + knots + 4 * count + 2 {
                    return Err(Lost::Broken);
                }
                let knot_values: Vec<f64> = (0..knots).map(|i| n(6 + i)).collect();
                let weights: Vec<f64> = (0..count).map(|i| n(6 + knots + i)).collect();
                let at = 6 + knots + count;
                let points: Vec<Point> = (0..count).map(|i| m.point([n(at + 3 * i), n(at + 3 * i + 1), n(at + 3 * i + 2)])).collect();
                let rational = weights.iter().any(|w| (w - weights[0]).abs() > 1e-12 * weights[0].abs());
                let curve = NurbsCurve::new(degree, knot_values, points, rational.then_some(&weights[..])).map_err(|_| Lost::Broken)?;
                let range = within(curve.range(), [n(at + 3 * count), n(at + 3 * count + 1)]);
                push(Curve::Nurbs(curve), range);
            }
            kind => return Err(Lost::Unknown(kind)),
        }
        Ok(())
    }

    /// The surface of an entity, placed by `outer` after its own matrix.
    pub fn surface(&self, entity: u32, outer: &Matrix) -> Result<Sheet, Lost> {
        self.surface_in(entity, outer, 0)
    }

    fn surface_in(&self, entity: u32, outer: &Matrix, depth: u32) -> Result<Sheet, Lost> {
        let entry = self.iges.entries.get(entity as usize).ok_or(Lost::Broken)?;
        if depth > DEEPEST {
            return Err(Lost::Broken);
        }
        let m = outer.then(&self.own(entity));
        let p = self.iges.params(entity);
        let n = |i: usize| number(p, i);
        let pointer = |i: usize| self.iges.pointer(token(p, i));
        let pieces = |i: usize| -> Result<Vec<Piece>, Lost> {
            let mut out = Vec::new();
            self.curve(pointer(i), &m, &mut out)?;
            if out.is_empty() { Err(Lost::Broken) } else { Ok(out) }
        };
        let sheet = |surface: Surface, range: [[f64; 2]; 2]| Ok(Sheet { surface, range });
        match entry.kind {
            108 => {
                let normal = [n(0), n(1), n(2)];
                let square = normal.iter().map(|c| c * c).sum::<f64>();
                if !(square > 0.0) {
                    return Err(Lost::Broken);
                }
                let origin = normal.map(|c| c * n(3) / square);
                let (origin, axis) = (m.point(origin), m.direction(normal));
                sheet(Surface::Plane(Frame::new(origin, axis, across(axis))), [ALL; 2])
            }
            114 => {
                let (surface, range) = spline_surface(p, &m).ok_or(Lost::Broken)?;
                sheet(surface, range)
            }
            118 => {
                let (first, second) = (pieces(0)?, pieces(1)?);
                let curves = [normalized(first, false), normalized(second, n(2) as i64 == 1)];
                sheet(Surface::Ruled(Box::new(curves)), [[0.0, 1.0]; 2])
            }
            120 => {
                let axis = self.points_of_line(pointer(0), &m)?;
                let profile = joined(pieces(1)?).ok_or(Lost::Broken)?;
                let direction = sub(axis[1], axis[0]);
                let size = length(direction);
                if !(size > 0.0) {
                    return Err(Lost::Broken);
                }
                let range = [[n(2), n(3)], profile.range];
                let surface = Surface::Revolution { curve: Box::new(profile.curve), origin: axis[0], axis: direction.map(|c| c / size) };
                sheet(surface, range)
            }
            122 => {
                let path = pieces(0)?;
                let start = path[0].curve.point(path[0].range[0]);
                let end = m.point([n(1), n(2), n(3)]);
                sheet(Surface::Extrusion { curve: Box::new(normalized(path, false)), direction: sub(end, start) }, [[0.0, 1.0]; 2])
            }
            128 => {
                let (surface, range) = nurbs_surface(p, &m).ok_or(Lost::Broken)?;
                sheet(surface, range)
            }
            140 => {
                let basis = self.surface_in(pointer(4), &m, depth + 1)?;
                sheet(Surface::Offset { basis: Box::new(basis.surface), distance: n(3) }, basis.range)
            }
            190..=198 => {
                let origin = self.point(pointer(0), &m)?;
                let frame = |axis: usize, reference: usize| -> Result<Frame, Lost> {
                    let axis = self.direction(pointer(axis), &m)?;
                    let reference = if entry.form == 1 { self.direction(pointer(reference), &m).unwrap_or([0.0; 3]) } else { [0.0; 3] };
                    Ok(Frame::new(origin, axis, reference))
                };
                match entry.kind {
                    190 => sheet(Surface::Plane(frame(1, 2)?), [ALL; 2]),
                    192 => sheet(Surface::Cylinder { frame: frame(1, 3)?, radius: n(2) }, [[0.0, TAU], ALL]),
                    194 => {
                        let slope = n(3).to_radians().tan();
                        sheet(Surface::Cone { frame: frame(1, 4)?, radius: n(2), slope }, [[0.0, TAU], ALL])
                    }
                    196 => sheet(Surface::Sphere { frame: frame(2, 3)?, radius: n(1) }, [[0.0, TAU], [-TAU / 4.0, TAU / 4.0]]),
                    198 => sheet(Surface::Torus { frame: frame(1, 4)?, major: n(2), minor: n(3) }, [[0.0, TAU]; 2]),
                    kind => Err(Lost::Unknown(kind)),
                }
            }
            kind => Err(Lost::Unknown(kind)),
        }
    }

    fn points_of_line(&self, line: u32, m: &Matrix) -> Result<[Point; 2], Lost> {
        if self.iges.kind(line) != 110 {
            return Err(Lost::Broken);
        }
        let m = m.then(&self.own(line));
        let p = self.iges.params(line);
        let n = |i: usize| number(p, i);
        Ok([m.point([n(0), n(1), n(2)]), m.point([n(3), n(4), n(5)])])
    }

    /// A point entity (116).
    fn point(&self, entity: u32, m: &Matrix) -> Result<Point, Lost> {
        if self.iges.kind(entity) != 116 {
            return Err(Lost::Broken);
        }
        let p = self.iges.params(entity);
        Ok(m.then(&self.own(entity)).point([number(p, 0), number(p, 1), number(p, 2)]))
    }

    /// A direction entity (123).
    fn direction(&self, entity: u32, m: &Matrix) -> Result<Point, Lost> {
        if self.iges.kind(entity) != 123 {
            return Err(Lost::Broken);
        }
        let p = self.iges.params(entity);
        Ok(m.then(&self.own(entity)).direction([number(p, 0), number(p, 1), number(p, 2)]))
    }
}

pub fn token(p: &[Token], i: usize) -> Token {
    p.get(i).copied().unwrap_or(Token::Empty)
}

pub fn number(p: &[Token], i: usize) -> f64 {
    match p.get(i) {
        Some(Token::Number(value)) => *value,
        _ => 0.0,
    }
}

/// A count from the file, which must fit in the parameters that follow.
pub fn count(p: &[Token], i: usize) -> usize {
    let value = number(p, i);
    if value >= 0.0 && value <= p.len() as f64 { value as usize } else { 0 }
}

/// The range a file asks for, kept inside the one the curve has.
fn within([low, high]: [f64; 2], [from, to]: [f64; 2]) -> [f64; 2] {
    if from.is_finite() && to.is_finite() && from < to && to > low && from < high {
        [from.max(low), to.min(high)]
    } else {
        [low, high]
    }
}

/// A curve moved by a matrix; conics only, which is all that needs it.
fn moved(curve: Curve, m: &Matrix) -> Curve {
    match curve {
        Curve::Ellipse { frame, a, b } => Curve::Ellipse { frame: m.frame(frame), a, b },
        Curve::Parabola { frame, focal } => Curve::Parabola { frame: m.frame(frame), focal },
        Curve::Hyperbola { frame, a, b } => Curve::Hyperbola { frame: m.frame(frame), a, b },
        Curve::Line { origin, direction } => Curve::Line { origin: m.point(origin), direction: m.direction(direction) },
        other => other,
    }
}

/// `A x² + B xy + C y² + D x + E y + F = 0` from `start` to `end`,
/// counter-clockwise, in the XY plane.
fn conic([a, b, c, d, e, f]: [f64; 6], start: [f64; 2], end: [f64; 2], form: i32) -> Option<(Curve, [f64; 2])> {
    // Files that round to a few places lose the smallest number first. The ends
    // are on the curve, and so they tell it.
    let constant = |[x, y]: [f64; 2]| -(a * x * x + b * x * y + c * y * y + d * x + e * y);
    let (at_start, at_end) = (constant(start), constant(end));
    let close = |one: f64, other: f64| (one - other).abs() <= 0.05 * one.abs().max(other.abs());
    let f = if close(at_start, at_end) && !close(f, at_start) { (at_start + at_end) / 2.0 } else { f };
    let angle = 0.5 * b.atan2(a - c);
    let (s, co) = angle.sin_cos();
    // The axes of the conic.
    let a2 = a * co * co + b * co * s + c * s * s;
    let c2 = a * s * s - b * co * s + c * co * co;
    let d2 = d * co + e * s;
    let e2 = -d * s + e * co;
    let axes = |x: [f64; 2], y: [f64; 2], origin: [f64; 2]| Frame { origin: [origin[0], origin[1], 0.0], x: [x[0], x[1], 0.0], y: [y[0], y[1], 0.0], z: [0.0, 0.0, 1.0] };
    let (ux, uy) = ([co, s], [-s, co]);
    let scale = a2.abs().max(c2.abs());
    let parabola = form == 3 || a2.abs() < 1e-12 * scale || c2.abs() < 1e-12 * scale;
    if parabola {
        // Along which rotated axis the parabola opens, and the vertex.
        let (k, lin, other, x_axis, y_axis, swap) =
            if a2.abs() < c2.abs() { (c2, d2, e2, ux, uy, false) } else { (a2, e2, d2, uy, [-co, -s], true) };
        if lin == 0.0 || k == 0.0 {
            return None;
        }
        // k w² + other w + lin q + f = 0, with q along the opening axis.
        let w0 = -other / (2.0 * k);
        let q0 = -(k * w0 * w0 + other * w0 + f) / lin;
        let mut focal = -lin / (4.0 * k);
        let (mut x_axis, mut y_axis) = (x_axis, y_axis);
        if focal < 0.0 {
            focal = -focal;
            x_axis = [-x_axis[0], -x_axis[1]];
            y_axis = [-y_axis[0], -y_axis[1]];
        }
        let (q_dir, w_dir) = if swap { (uy, ux) } else { (ux, uy) };
        let origin = [q_dir[0] * q0 + w_dir[0] * w0, q_dir[1] * q0 + w_dir[1] * w0];
        let frame = axes(x_axis, y_axis, origin);
        let t = |p: [f64; 2]| {
            let local = frame.local([p[0], p[1], 0.0]);
            local[1] / (2.0 * focal)
        };
        return Some((Curve::Parabola { frame, focal }, [t(start), t(end)]));
    }
    let (x0, y0) = (-d2 / (2.0 * a2), -e2 / (2.0 * c2));
    let constant = f - a2 * x0 * x0 - c2 * y0 * y0;
    let (p, q) = (-constant / a2, -constant / c2);
    let centre = [ux[0] * x0 + uy[0] * y0, ux[1] * x0 + uy[1] * y0];
    if p > 0.0 && q > 0.0 {
        let frame = axes(ux, uy, centre);
        let (ra, rb) = (p.sqrt(), q.sqrt());
        let t = |pt: [f64; 2]| {
            let l = frame.local([pt[0], pt[1], 0.0]);
            (l[1] / rb).atan2(l[0] / ra)
        };
        let from = t(start);
        let mut to = t(end);
        if to <= from + 1e-12 {
            to += TAU;
        }
        return Some((Curve::Ellipse { frame, a: ra, b: rb }, [from, to]));
    }
    if p * q < 0.0 {
        let (mut x, mut y, ra, rb) = if p > 0.0 { (ux, uy, p.sqrt(), (-q).sqrt()) } else { (uy, [-ux[0], -ux[1]], q.sqrt(), (-p).sqrt()) };
        let probe = axes(x, y, centre).local([start[0], start[1], 0.0]);
        if probe[0] < 0.0 {
            x = [-x[0], -x[1]];
            y = [-y[0], -y[1]];
        }
        let frame = axes(x, y, centre);
        let t = |pt: [f64; 2]| (frame.local([pt[0], pt[1], 0.0])[1] / rb).asinh();
        return Some((Curve::Hyperbola { frame, a: ra, b: rb }, [t(start), t(end)]));
    }
    None
}

/// Cubic pieces in power form (112) as one spline of Bézier pieces.
fn spline_curve(p: &[Token], m: &Matrix) -> Option<(Curve, [f64; 2])> {
    let n = |i: usize| number(p, i);
    let segments = count(p, 3);
    if segments == 0 || p.len() < 4 + segments + 1 + 12 * segments {
        return None;
    }
    let breaks: Vec<f64> = (0..=segments).map(|i| n(4 + i)).collect();
    let mut points: Vec<Point> = Vec::with_capacity(3 * segments + 1);
    let mut knots = vec![breaks[0]; 4];
    for s in 0..segments {
        let at = 5 + segments + 12 * s;
        let h = breaks[s + 1] - breaks[s];
        let coefficient = |axis: usize, power: usize| n(at + 4 * axis + power);
        let control = |k: usize| -> Point {
            std::array::from_fn(|axis| {
                let [a, b, c, d] = [0, 1, 2, 3].map(|power| coefficient(axis, power));
                match k {
                    0 => a,
                    1 => a + b * h / 3.0,
                    2 => a + 2.0 * b * h / 3.0 + c * h * h / 3.0,
                    _ => a + b * h + c * h * h + d * h * h * h,
                }
            })
        };
        if s == 0 {
            points.push(m.point(control(0)));
        }
        points.extend((1..4).map(|k| m.point(control(k))));
        knots.extend([breaks[s + 1]; 3]);
    }
    knots.push(breaks[segments]);
    let curve = NurbsCurve::new(3, knots, points, None).ok()?;
    Some((Curve::Nurbs(curve), [breaks[0], breaks[segments]]))
}

/// Bicubic patches in power form (114) as one spline of Bézier patches.
fn spline_surface(p: &[Token], m: &Matrix) -> Option<(Surface, [[f64; 2]; 2])> {
    let n = |i: usize| number(p, i);
    let (mu, mv) = (count(p, 2), count(p, 3));
    if mu == 0 || mv == 0 || p.len() < 4 + mu + mv + 2 + 48 * mu * (mv + 1) {
        return None;
    }
    let tu: Vec<f64> = (0..=mu).map(|i| n(4 + i)).collect();
    let tv: Vec<f64> = (0..=mv).map(|j| n(5 + mu + j)).collect();
    let start = 6 + mu + mv;
    let (nu, nv) = (3 * mu + 1, 3 * mv + 1);
    let mut points = vec![[0.0; 3]; nu * nv];
    // Power to Bernstein form for a cubic: row k, column i.
    let bernstein = |c: [f64; 4]| [c[0], c[0] + c[1] / 3.0, c[0] + 2.0 * c[1] / 3.0 + c[2] / 3.0, c[0] + c[1] + c[2] + c[3]];
    for i in 0..mu {
        for j in 0..mv {
            let at = start + 48 * (i * (mv + 1) + j);
            let (hu, hv) = (tu[i + 1] - tu[i], tv[j + 1] - tv[j]);
            let mut block = [[[0.0; 3]; 4]; 4];
            for axis in 0..3 {
                // Coefficient of s^a t^b, scaled to the unit square.
                let c = |a: usize, b: usize| n(at + 16 * axis + 4 * b + a) * hu.powi(a as i32) * hv.powi(b as i32);
                let rows: [[f64; 4]; 4] = std::array::from_fn(|b| bernstein([c(0, b), c(1, b), c(2, b), c(3, b)]));
                for ku in 0..4 {
                    let column = bernstein([rows[0][ku], rows[1][ku], rows[2][ku], rows[3][ku]]);
                    for kv in 0..4 {
                        block[ku][kv][axis] = column[kv];
                    }
                }
            }
            for ku in 0..4 {
                for kv in 0..4 {
                    points[(3 * i + ku) * nv + 3 * j + kv] = m.point(block[ku][kv]);
                }
            }
        }
    }
    let knots = |t: &[f64]| {
        let mut k = vec![t[0]; 4];
        for value in &t[1..t.len() - 1] {
            k.extend([*value; 3]);
        }
        k.extend([t[t.len() - 1]; 4]);
        k
    };
    let surface = NurbsSurface::new([3, 3], [knots(&tu), knots(&tv)], points, None).ok()?;
    Some((Surface::Nurbs(surface), [[tu[0], tu[mu]], [tv[0], tv[mv]]]))
}

/// A rational B-spline surface (128). The file lists poles with U running
/// fastest; the crate wants V fastest.
fn nurbs_surface(p: &[Token], m: &Matrix) -> Option<(Surface, [[f64; 2]; 2])> {
    let n = |i: usize| number(p, i);
    let (ku, kv, du, dv) = (count(p, 0), count(p, 1), count(p, 2), count(p, 3));
    let (nu, nv) = (ku + 1, kv + 1);
    if du == 0 || dv == 0 || du > MAX_DEGREE || dv > MAX_DEGREE || nu.checked_mul(nv)? > MOST {
        return None;
    }
    let (knots_u, knots_v) = (nu + du + 1, nv + dv + 1);
    let poles = nu * nv;
    let at_knots = 9;
    let at_weights = at_knots + knots_u + knots_v;
    let at_points = at_weights + poles;
    if p.len() < at_points + 3 * poles + 4 {
        return None;
    }
    let ku_values: Vec<f64> = (0..knots_u).map(|i| n(at_knots + i)).collect();
    let kv_values: Vec<f64> = (0..knots_v).map(|i| n(at_knots + knots_u + i)).collect();
    let mut points = vec![[0.0; 3]; poles];
    let mut weights = vec![0.0; poles];
    for j in 0..nv {
        for i in 0..nu {
            let file = i + nu * j;
            weights[i * nv + j] = n(at_weights + file);
            let at = at_points + 3 * file;
            points[i * nv + j] = m.point([n(at), n(at + 1), n(at + 2)]);
        }
    }
    let rational = weights.iter().any(|w| (w - weights[0]).abs() > 1e-12 * weights[0].abs());
    let surface = NurbsSurface::new([du, dv], [ku_values, kv_values], points, rational.then_some(&weights[..])).ok()?;
    let at = at_points + 3 * poles;
    let full = surface.range();
    let range = [within(full[0], [n(at), n(at + 1)]), within(full[1], [n(at + 2), n(at + 3)])];
    Some((Surface::Nurbs(surface), range))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_brep::math::distance;

    #[test]
    fn conics_go_through_their_ends() {
        // x²/16 + y²/4 = 1, from (4, 0) to (0, 2).
        let (curve, range) = conic([1.0, 0.0, 4.0, 0.0, 0.0, -16.0], [4.0, 0.0], [0.0, 2.0], 1).unwrap();
        assert!(distance(curve.point(range[0]), [4.0, 0.0, 0.0]) < 1e-9);
        assert!(distance(curve.point(range[1]), [0.0, 2.0, 0.0]) < 1e-9);
        // The same in metres, as a file writes it that leaves out small numbers.
        let (curve, range) = conic([0.0000000025, 0.0, 0.00000001, 0.0, 0.0, 0.0], [0.004, 0.0], [0.0, 0.002], 1).unwrap();
        assert!(distance(curve.point(range[0]), [0.004, 0.0, 0.0]) < 1e-9);
        assert!(distance(curve.point(range[1]), [0.0, 0.002, 0.0]) < 1e-9);
        // y = x², from (-1, 1) to (2, 4).
        let (curve, range) = conic([1.0, 0.0, 0.0, 0.0, -1.0, 0.0], [-1.0, 1.0], [2.0, 4.0], 3).unwrap();
        assert!(distance(curve.point(range[0]), [-1.0, 1.0, 0.0]) < 1e-9);
        assert!(distance(curve.point(range[1]), [2.0, 4.0, 0.0]) < 1e-9);
        // x² - y² = 1, turned by 30 degrees, from its vertex outwards.
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let turn = |x: f64, y: f64| [cos * x - sin * y, sin * x + cos * y];
        let coefficients = [cos * cos - sin * sin, 4.0 * cos * sin, sin * sin - cos * cos, 0.0, 0.0, -1.0];
        let (from, to) = (turn(1.0, 0.0), turn(2f64.cosh(), 2f64.sinh()));
        let (curve, range) = conic(coefficients, from, to, 2).unwrap();
        assert!(distance(curve.point(range[0]), [from[0], from[1], 0.0]) < 1e-9);
        assert!(distance(curve.point(range[1]), [to[0], to[1], 0.0]) < 1e-9);
    }

    #[test]
    fn matrices_compose_in_order() {
        let shift = Matrix([[1.0, 0.0, 0.0, 5.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        let turn = Matrix([[0.0, -1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        assert_eq!(turn.then(&shift).point([1.0, 0.0, 0.0]), [0.0, 6.0, 0.0]);
    }
}
