//! Shapes in the text format of OpenCASCADE (`.brp`, `.brep`), as FreeCAD
//! stores them: tables of locations, curves and surfaces, then the topology,
//! each shape naming its parts by number.

use std::ops::Range;

/// Row-major 3x4 affine matrix, as the file writes it.
pub type Matrix = [[f64; 4]; 3];

pub const IDENTITY: Matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

/// Curves inside surfaces inside curves no deeper than this.
const DEEPEST: usize = 8;
/// No spline has more knots or poles than the file has numbers; this limits
/// what a broken count may reserve.
const fn fits(count: usize, left: usize) -> bool {
    count <= left / 2 + 1
}

/// Placement of a curve or surface: origin, main direction, X and Y. Y need
/// not be Z x X: surfaces of OpenCASCADE may be left-handed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axes {
    pub origin: [f64; 3],
    pub z: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Knots {
    pub degree: usize,
    pub periodic: bool,
    pub values: Vec<f64>,
    pub mults: Vec<usize>,
}

/// Curves in space, and curves in the (u, v) plane of a surface with Z = 0.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Line { origin: [f64; 3], direction: [f64; 3] },
    Ellipse { axes: Axes, a: f64, b: f64 },
    Parabola { axes: Axes, focal: f64 },
    Hyperbola { axes: Axes, a: f64, b: f64 },
    Spline { knots: Knots, poles: Vec<[f64; 3]>, weights: Option<Vec<f64>> },
    Offset { basis: Box<Curve>, distance: f64, normal: [f64; 3] },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    Plane(Axes),
    Cylinder(Axes, f64),
    /// Radius at the origin and half the opening angle.
    Cone(Axes, f64, f64),
    Sphere(Axes, f64),
    Torus(Axes, f64, f64),
    Extrusion { curve: Curve, direction: [f64; 3] },
    Revolution { curve: Curve, origin: [f64; 3], axis: [f64; 3] },
    /// Poles run along V first.
    Spline { u: Knots, v: Knots, poles: Vec<[f64; 3]>, weights: Option<Vec<f64>> },
    Trimmed { basis: Box<Surface>, range: [[f64; 2]; 2] },
    Offset { basis: Box<Surface>, distance: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Vertex,
    Edge,
    Wire,
    Face,
    Shell,
    Solid,
    CompSolid,
    Compound,
}

/// How a part is used by the shape that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Forward,
    Reversed,
    Internal,
    External,
}

impl Orientation {
    /// The orientation of a part of a part.
    pub fn then(self, inner: Self) -> Self {
        match (self, inner) {
            (Self::Reversed, Self::Forward) => Self::Reversed,
            (Self::Reversed, Self::Reversed) => Self::Forward,
            _ => inner,
        }
    }
}

/// A shape used by another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Use {
    pub shape: u32,
    pub orientation: Orientation,
    /// Number of a location, 0 for none.
    pub location: u32,
}

/// A curve of an edge in the (u, v) plane of one surface; edges on a closed
/// surface (seams) have a second one for their other side.
#[derive(Debug, Clone, PartialEq)]
pub struct OnSurface {
    pub curve: u32,
    pub second: u32,
    pub surface: u32,
    pub location: u32,
    pub range: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EdgeData {
    /// Curve, location and range; curve 0 for none.
    pub curve: (u32, u32, [f64; 2]),
    pub on_surfaces: Vec<OnSurface>,
    pub degenerated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FaceData {
    pub surface: u32,
    pub location: u32,
    /// Number of a triangulation, 0 for none.
    pub triangulation: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Vertex([f64; 3]),
    Edge(EdgeData),
    Face(FaceData),
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub data: Data,
    pub parts: Range<u32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Triangulation {
    pub nodes: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub normals: Vec<[f32; 3]>,
}

/// A whole file. Numbers in the tables count from 1; 0 stands for none.
#[derive(Debug, Default)]
pub struct Brep {
    pub locations: Vec<Matrix>,
    pub curves2d: Vec<Option<Curve>>,
    pub curves: Vec<Option<Curve>>,
    pub surfaces: Vec<Option<Surface>>,
    pub triangulations: Vec<Triangulation>,
    pub items: Vec<Item>,
    pub uses: Vec<Use>,
    pub root: Option<Use>,
}

impl Brep {
    pub fn location(&self, number: u32) -> &Matrix {
        number.checked_sub(1).and_then(|i| self.locations.get(i as usize)).unwrap_or(&IDENTITY)
    }

    pub fn curve(&self, number: u32) -> Option<&Curve> {
        self.curves.get(number.checked_sub(1)? as usize)?.as_ref()
    }

    pub fn curve2d(&self, number: u32) -> Option<&Curve> {
        self.curves2d.get(number.checked_sub(1)? as usize)?.as_ref()
    }

    pub fn surface(&self, number: u32) -> Option<&Surface> {
        self.surfaces.get(number.checked_sub(1)? as usize)?.as_ref()
    }

    pub fn triangulation(&self, number: u32) -> Option<&Triangulation> {
        self.triangulations.get(number.checked_sub(1)? as usize)
    }

    pub fn parts(&self, item: &Item) -> &[Use] {
        &self.uses[item.parts.start as usize..item.parts.end as usize]
    }

    /// Reads a file; `None` if it is not one or is damaged.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        const HEAD: &[u8] = b"CASCADE Topology V";
        let start = bytes.windows(HEAD.len()).take(4096).position(|w| w == HEAD)? + HEAD.len();
        let version = bytes.get(start).filter(|b| b.is_ascii_digit())? - b'0';
        let line = bytes[start..].iter().position(|b| *b == b'\n')? + start;
        let mut words = Words { data: bytes, at: line };
        let mut brep = Brep::default();
        loop {
            match words.word()? {
                b"Locations" => brep.read_locations(&mut words)?,
                b"Curve2ds" => brep.curves2d = words.table(|w| curve(w, true, 0))?,
                b"Curves" => brep.curves = words.table(|w| curve(w, false, 0))?,
                b"Polygon3D" => skip_polygons(&mut words)?,
                b"PolygonOnTriangulations" => skip_polygons_on_triangulations(&mut words)?,
                b"Surfaces" => brep.surfaces = words.table(|w| surface(w, 0))?,
                b"Triangulations" => brep.read_triangulations(&mut words, version)?,
                b"TShapes" => {
                    brep.read_shapes(&mut words, version)?;
                    return Some(brep);
                }
                _ => return None,
            }
        }
    }

    fn read_locations(&mut self, words: &mut Words) -> Option<()> {
        let count = words.count()?;
        self.locations.reserve(count);
        for _ in 0..count {
            let matrix = match words.int()? {
                1 => {
                    let mut m = [[0.0; 4]; 3];
                    for value in m.iter_mut().flatten() {
                        *value = words.real()?;
                    }
                    m
                }
                2 => {
                    let mut m = IDENTITY;
                    loop {
                        let number = words.int()?;
                        if number == 0 {
                            break;
                        }
                        let base = *self.locations.get(usize::try_from(number).ok()?.checked_sub(1)?)?;
                        m = multiply(&power(&base, words.int()?)?, &m);
                    }
                    m
                }
                _ => return None,
            };
            self.locations.push(matrix);
        }
        Some(())
    }

    fn read_triangulations(&mut self, words: &mut Words, version: u8) -> Option<()> {
        let count = words.count()?;
        for _ in 0..count {
            let (nodes, triangles) = (words.count()?, words.count()?);
            let has_uv = words.int()? != 0;
            let has_normals = version >= 3 && words.int()? != 0;
            words.real()?;
            if !fits(nodes * 3, words.left()) || !fits(triangles * 3, words.left()) {
                return None;
            }
            let mut t = Triangulation { nodes: Vec::with_capacity(nodes), triangles: Vec::with_capacity(triangles), normals: Vec::new() };
            for _ in 0..nodes {
                t.nodes.push([words.real()?, words.real()?, words.real()?]);
            }
            if has_uv {
                for _ in 0..nodes * 2 {
                    words.word()?;
                }
            }
            for _ in 0..triangles {
                let corner = |w: &mut Words| u32::try_from(w.int()?.checked_sub(1)?).ok().filter(|i| (*i as usize) < nodes);
                t.triangles.push([corner(words)?, corner(words)?, corner(words)?]);
            }
            if has_normals {
                t.normals.reserve(nodes);
                for _ in 0..nodes {
                    t.normals.push([words.real()? as f32, words.real()? as f32, words.real()? as f32]);
                }
            }
            self.triangulations.push(t);
        }
        Some(())
    }

    fn read_shapes(&mut self, words: &mut Words, version: u8) -> Option<()> {
        let count = words.count()?;
        self.items.reserve(count);
        for index in 0..count {
            let (kind, data) = match words.word()? {
                b"Ve" => {
                    words.real()?;
                    let point = [words.real()?, words.real()?, words.real()?];
                    skip_point_uses(words)?;
                    (Kind::Vertex, Data::Vertex(point))
                }
                b"Ed" => (Kind::Edge, Data::Edge(edge(words, version)?)),
                b"Wi" => (Kind::Wire, Data::None),
                b"Fa" => {
                    words.int()?;
                    words.real()?;
                    let (surface, location) = (words.number()?, words.number()?);
                    let mut triangulation = 0;
                    if words.peek()? == b"2" {
                        words.word()?;
                        triangulation = words.number()?;
                    }
                    (Kind::Face, Data::Face(FaceData { surface, location, triangulation }))
                }
                b"Sh" => (Kind::Shell, Data::None),
                b"So" => (Kind::Solid, Data::None),
                b"CS" => (Kind::CompSolid, Data::None),
                b"Co" => (Kind::Compound, Data::None),
                _ => return None,
            };
            words.word()?; // flags
            let first = self.uses.len() as u32;
            loop {
                let word = words.word()?;
                if word == b"*" {
                    break;
                }
                // A part names one written before it, so that no shape holds itself.
                let part = shape_use(word, words.number()?, count)?;
                if part.shape as usize >= index {
                    return None;
                }
                self.uses.push(part);
            }
            self.items.push(Item { kind, data, parts: first..self.uses.len() as u32 });
        }
        let word = words.word();
        self.root = match word {
            Some(word) if word != b"*" => Some(shape_use(word, words.number()?, count)?),
            _ => None,
        };
        Some(())
    }
}

/// `+12 3`: orientation, number counted from the end, location.
fn shape_use(word: &[u8], location: u32, count: usize) -> Option<Use> {
    let orientation = match word.first()? {
        b'+' => Orientation::Forward,
        b'-' => Orientation::Reversed,
        b'i' => Orientation::Internal,
        b'e' => Orientation::External,
        _ => return None,
    };
    let number: usize = std::str::from_utf8(&word[1..]).ok()?.parse().ok()?;
    let shape = count.checked_sub(number).filter(|_| number > 0)? as u32;
    Some(Use { shape, orientation, location })
}

fn edge(words: &mut Words, version: u8) -> Option<EdgeData> {
    words.real()?;
    words.int()?;
    words.int()?;
    let mut edge = EdgeData { degenerated: words.int()? != 0, ..EdgeData::default() };
    loop {
        match words.int()? {
            0 => return Some(edge),
            1 => edge.curve = (words.number()?, words.number()?, [words.real()?, words.real()?]),
            kind @ (2 | 3) => {
                let curve = words.number()?;
                let second = if kind == 3 {
                    // The second curve and the smoothness across it, often without a space.
                    let word = words.word()?;
                    let digits = word.iter().take_while(|b| b.is_ascii_digit()).count();
                    if digits == word.len() {
                        words.word()?;
                    }
                    std::str::from_utf8(&word[..digits]).ok()?.parse().ok()?
                } else {
                    0
                };
                let (surface, location) = (words.number()?, words.number()?);
                let range = [words.real()?, words.real()?];
                if version >= 2 {
                    for _ in 0..4 {
                        words.real()?;
                    }
                }
                edge.on_surfaces.push(OnSurface { curve, second, surface, location, range });
            }
            4 => {
                words.word()?;
                for _ in 0..4 {
                    words.int()?;
                }
            }
            5 => {
                words.int()?;
                words.int()?;
            }
            kind @ (6 | 7) => {
                for _ in 0..if kind == 7 { 4 } else { 3 } {
                    words.int()?;
                }
            }
            _ => return None,
        }
    }
}

fn skip_point_uses(words: &mut Words) -> Option<()> {
    loop {
        let kind = words.int()?;
        let count = match kind {
            0 => return words.int().map(drop),
            1 => 3,
            2 | 3 => 4,
            _ => return None,
        };
        for _ in 0..count {
            words.word()?;
        }
    }
}

fn skip_polygons(words: &mut Words) -> Option<()> {
    for _ in 0..words.count()? {
        let nodes = words.count()?;
        let params = words.int()? != 0;
        words.real()?;
        for _ in 0..nodes * if params { 4 } else { 3 } {
            words.word()?;
        }
    }
    Some(())
}

fn skip_polygons_on_triangulations(words: &mut Words) -> Option<()> {
    for _ in 0..words.count()? {
        for _ in 0..words.count()? {
            words.word()?;
        }
        if words.word()? != b"p" {
            return None;
        }
        words.real()?;
        if words.int()? != 0 {
            for _ in 0..words.count()? {
                words.word()?;
            }
        }
    }
    Some(())
}

fn point(words: &mut Words, flat: bool) -> Option<[f64; 3]> {
    Some([words.real()?, words.real()?, if flat { 0.0 } else { words.real()? }])
}

/// Origin, then Z (only in space), X and Y.
fn axes(words: &mut Words, flat: bool) -> Option<Axes> {
    let origin = point(words, flat)?;
    let z = if flat { [0.0, 0.0, 1.0] } else { point(words, false)? };
    let (x, y) = (point(words, flat)?, point(words, flat)?);
    // In the plane, Z follows from whether Y turns left of X.
    let z = if flat && x[0] * y[1] - x[1] * y[0] < 0.0 { [0.0, 0.0, -1.0] } else { z };
    Some(Axes { origin, z, x, y })
}

fn knots(words: &mut Words, degree: usize, periodic: bool, count: usize) -> Option<Knots> {
    let mut knots = Knots { degree, periodic, values: Vec::with_capacity(count), mults: Vec::with_capacity(count) };
    for _ in 0..count {
        knots.values.push(words.real()?);
        knots.mults.push(words.count()?);
    }
    Some(knots)
}

/// Poles, and weights if the spline has them.
type Poles = (Vec<[f64; 3]>, Option<Vec<f64>>);

fn poles(words: &mut Words, count: usize, rational: bool, flat: bool) -> Option<Poles> {
    if !fits(count, words.left()) {
        return None;
    }
    let mut points = Vec::with_capacity(count);
    let mut weights = Vec::with_capacity(if rational { count } else { 0 });
    for _ in 0..count {
        points.push(point(words, flat)?);
        if rational {
            weights.push(words.real()?);
        }
    }
    Some((points, rational.then_some(weights)))
}

fn curve(words: &mut Words, flat: bool, depth: usize) -> Option<Curve> {
    if depth > DEEPEST {
        return None;
    }
    let ends = |w: &mut Words| -> Option<[f64; 2]> { Some([w.real()?, w.real()?]) };
    Some(match words.int()? {
        1 => Curve::Line { origin: point(words, flat)?, direction: point(words, flat)? },
        2 => {
            let axes = axes(words, flat)?;
            let r = words.real()?;
            Curve::Ellipse { axes, a: r, b: r }
        }
        3 => {
            let axes = axes(words, flat)?;
            let [a, b] = ends(words)?;
            Curve::Ellipse { axes, a, b }
        }
        4 => Curve::Parabola { axes: axes(words, flat)?, focal: words.real()? },
        5 => {
            let axes = axes(words, flat)?;
            let [a, b] = ends(words)?;
            Curve::Hyperbola { axes, a, b }
        }
        6 => {
            let rational = words.int()? != 0;
            let degree = words.count()?;
            let (poles, weights) = poles(words, degree + 1, rational, flat)?;
            Curve::Spline { knots: bezier(degree), poles, weights }
        }
        7 => {
            let (rational, periodic) = (words.int()? != 0, words.int()? != 0);
            let (degree, count, knot_count) = (words.count()?, words.count()?, words.count()?);
            let (poles, weights) = poles(words, count, rational, flat)?;
            Curve::Spline { knots: knots(words, degree, periodic, knot_count)?, poles, weights }
        }
        // A trimmed curve has the parameters of the curve it trims; edges bring
        // their own ends.
        8 => {
            ends(words)?;
            curve(words, flat, depth + 1)?
        }
        9 => {
            let distance = words.real()?;
            let normal = if flat { [0.0, 0.0, 1.0] } else { point(words, false)? };
            Curve::Offset { distance, normal, basis: Box::new(curve(words, flat, depth + 1)?) }
        }
        _ => return None,
    })
}

fn bezier(degree: usize) -> Knots {
    Knots { degree, periodic: false, values: vec![0.0, 1.0], mults: vec![degree + 1; 2] }
}

fn surface(words: &mut Words, depth: usize) -> Option<Surface> {
    if depth > DEEPEST {
        return None;
    }
    Some(match words.int()? {
        1 => Surface::Plane(axes(words, false)?),
        2 => Surface::Cylinder(axes(words, false)?, words.real()?),
        3 => Surface::Cone(axes(words, false)?, words.real()?, words.real()?),
        4 => Surface::Sphere(axes(words, false)?, words.real()?),
        5 => Surface::Torus(axes(words, false)?, words.real()?, words.real()?),
        6 => {
            let direction = point(words, false)?;
            Surface::Extrusion { direction, curve: curve(words, false, depth + 1)? }
        }
        7 => {
            let (origin, axis) = (point(words, false)?, point(words, false)?);
            Surface::Revolution { origin, axis, curve: curve(words, false, depth + 1)? }
        }
        8 => {
            let rational = (words.int()? | words.int()?) != 0;
            let (du, dv) = (words.count()?, words.count()?);
            let (poles, weights) = poles(words, (du + 1).checked_mul(dv + 1)?, rational, false)?;
            Surface::Spline { u: bezier(du), v: bezier(dv), poles, weights }
        }
        9 => {
            let rational = (words.int()? | words.int()?) != 0;
            let (pu, pv) = (words.int()? != 0, words.int()? != 0);
            let (du, dv) = (words.count()?, words.count()?);
            let (nu, nv, ku, kv) = (words.count()?, words.count()?, words.count()?, words.count()?);
            let (poles, weights) = poles(words, nu.checked_mul(nv)?, rational, false)?;
            let u = knots(words, du, pu, ku)?;
            Surface::Spline { u, v: knots(words, dv, pv, kv)?, poles, weights }
        }
        10 => {
            let range = [[words.real()?, words.real()?], [words.real()?, words.real()?]];
            Surface::Trimmed { range, basis: Box::new(surface(words, depth + 1)?) }
        }
        11 => {
            let distance = words.real()?;
            Surface::Offset { distance, basis: Box::new(surface(words, depth + 1)?) }
        }
        _ => return None,
    })
}

/// The words of the file, separated by spaces and line ends.
pub struct Words<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Words<'a> {
    fn word(&mut self) -> Option<&'a [u8]> {
        let data = self.data;
        let start = self.at + data.get(self.at..)?.iter().position(|b| !b.is_ascii_whitespace())?;
        let end = data[start..].iter().position(u8::is_ascii_whitespace).map_or(data.len(), |n| start + n);
        self.at = end;
        Some(&data[start..end])
    }

    fn peek(&mut self) -> Option<&'a [u8]> {
        let at = self.at;
        let word = self.word();
        self.at = at;
        word
    }

    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }

    fn int(&mut self) -> Option<i64> {
        std::str::from_utf8(self.word()?).ok()?.parse().ok()
    }

    /// A number of things that follow, each at least one word.
    fn count(&mut self) -> Option<usize> {
        let count = usize::try_from(self.int()?).ok()?;
        fits(count, self.left()).then_some(count)
    }

    /// A number in a table, 0 for none.
    fn number(&mut self) -> Option<u32> {
        u32::try_from(self.int()?).ok()
    }

    fn real(&mut self) -> Option<f64> {
        let value: f64 = std::str::from_utf8(self.word()?).ok()?.parse().ok()?;
        value.is_finite().then_some(value)
    }

    fn table<T>(&mut self, mut read: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<Option<T>>> {
        let count = self.count()?;
        let mut rows = Vec::with_capacity(count);
        for _ in 0..count {
            rows.push(Some(read(self)?));
        }
        Some(rows)
    }
}

pub fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut m = [[0.0; 4]; 3];
    for (row, out) in a.iter().zip(&mut m) {
        for (column, value) in out.iter_mut().enumerate() {
            *value = row[0] * b[0][column] + row[1] * b[1][column] + row[2] * b[2][column];
        }
        out[3] += row[3];
    }
    m
}

pub fn inverse(m: &Matrix) -> Option<Matrix> {
    let [[a, b, c, _], [d, e, f, _], [g, h, i, _]] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-300 || !det.is_finite() {
        return None;
    }
    let r = [
        [(e * i - f * h) / det, (c * h - b * i) / det, (b * f - c * e) / det],
        [(f * g - d * i) / det, (a * i - c * g) / det, (c * d - a * f) / det],
        [(d * h - e * g) / det, (b * g - a * h) / det, (a * e - b * d) / det],
    ];
    let t = [m[0][3], m[1][3], m[2][3]];
    Some(std::array::from_fn(|k| {
        let row = r[k];
        [row[0], row[1], row[2], -(row[0] * t[0] + row[1] * t[1] + row[2] * t[2])]
    }))
}

fn power(m: &Matrix, power: i64) -> Option<Matrix> {
    let base = if power < 0 { inverse(m)? } else { *m };
    let mut result = IDENTITY;
    for _ in 0..power.unsigned_abs().min(64) {
        result = multiply(&result, &base);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX_EDGE: &str = "DBRep_DrawableShape\n\nCASCADE Topology V1, (c) Matra-Datavision\nLocations 2\n1\n 1 0 0 5\n 0 1 0 0\n 0 0 1 0\n2 1 -1 0\n\
        Curve2ds 1\n1 0 0 1 0\nCurves 1\n1 0 0 0 1 0 0\nPolygon3D 0\nPolygonOnTriangulations 0\nSurfaces 1\n1 0 0 0 0 0 1 1 0 0 0 1 0\n\
        Triangulations 0\n\nTShapes 3\nVe\n1e-07\n0 0 0\n0 0\n\n0101101\n*\nVe\n1e-07\n4 0 0\n0 0\n\n0101101\n*\n\
        Ed\n 1e-07 1 1 0\n1  1 0 0 4\n2  1 1 2 0 4\n0\n\n0101000\n+3 0 -2 0 *\n\n+1 1";

    #[test]
    fn reads_tables_and_topology() {
        let brep = Brep::read(BOX_EDGE.as_bytes()).unwrap();
        assert_eq!(brep.locations.len(), 2);
        assert_eq!(brep.location(1)[0][3], 5.0);
        assert!((brep.location(2)[0][3] + 5.0).abs() < 1e-12);
        assert_eq!(brep.items.len(), 3);
        assert_eq!(brep.root, Some(Use { shape: 2, orientation: Orientation::Forward, location: 1 }));
        let Data::Edge(edge) = &brep.items[2].data else { panic!() };
        assert_eq!(edge.curve, (1, 0, [0.0, 4.0]));
        assert_eq!(edge.on_surfaces[0].location, 2);
        let parts = brep.parts(&brep.items[2]);
        assert_eq!((parts[0].shape, parts[1].shape, parts[1].orientation), (0, 1, Orientation::Reversed));
    }

    #[test]
    fn refuses_broken_files() {
        for cut in [40, 120, 200, 300, BOX_EDGE.len() - 9] {
            assert!(Brep::read(&BOX_EDGE.as_bytes()[..cut]).is_none());
        }
        // Without the shape to show, there is nothing to show.
        assert_eq!(Brep::read(&BOX_EDGE.as_bytes()[..BOX_EDGE.len() - 6]).unwrap().root, None);
        let looped = BOX_EDGE.replace("+3 0 -2 0", "+1 0 -2 0");
        assert!(Brep::read(looped.as_bytes()).is_none());
    }

    #[test]
    fn reads_seams_written_without_a_space() {
        let text = BOX_EDGE.replace("2  1 1 2 0 4", "3  1 1CN 1 2 0 4");
        let brep = Brep::read(text.as_bytes()).unwrap();
        let Data::Edge(edge) = &brep.items[2].data else { panic!() };
        assert_eq!((edge.on_surfaces[0].curve, edge.on_surfaces[0].second, edge.on_surfaces[0].surface), (1, 1, 1));
    }
}
