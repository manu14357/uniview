//! Curves and surfaces of ACIS, as those of the mesher.

use std::rc::Rc;

use uniview_brep::math::{length, scale, unit, Frame, Point};
use uniview_brep::{Curve, NurbsCurve, Surface};

use crate::custom::{EllipticCone, Helix, Sum};
use crate::spline;
use crate::stream::{Cursor, Stream, Token};

/// Shapes made from other shapes do not go deeper than this in real files.
const DEEPEST: u8 = 12;

/// Ways to store the result of a construction next to its recipe.
const FORMS: [&[u8]; 5] = [b"full", b"summary", b"none", b"historical", b"optimal"];

/// A surface, and how its parameters in the file become those of the mesher.
pub struct Carrier {
    pub surface: Surface,
    /// The front in the file is the back here.
    pub flipped: bool,
    pub chart: Chart,
}

#[derive(Debug, Clone, Copy)]
pub struct Chart {
    swapped: bool,
    scale: [f64; 2],
}

impl Chart {
    const SAME: Self = Self { swapped: false, scale: [1.0, 1.0] };

    pub fn place(&self, uv: Point) -> Point {
        let [u, v] = if self.swapped { [uv[1], uv[0]] } else { [uv[0], uv[1]] };
        [u * self.scale[0], v * self.scale[1], 0.0]
    }
}

impl From<Surface> for Carrier {
    fn from(surface: Surface) -> Self {
        Self { surface, flipped: false, chart: Chart::SAME }
    }
}

/// An edge in the parameters of a surface.
pub struct FlatCurve {
    pub curve: NurbsCurve,
    /// It counts as the curve of the edge does, and not as the side of the
    /// face that it is on.
    pub of_edge: bool,
    /// What those parameters are multiplied with.
    pub sign: f64,
}

/// Reads shapes out of records and scopes.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    pub stream: &'a Stream<'a>,
    depth: u8,
}

/// The same curve from its end to its start, at the parameter `-t`.
fn reversed(curve: Curve) -> Curve {
    match curve {
        Curve::Line { origin, direction } => Curve::Line { origin, direction: scale(direction, -1.0) },
        Curve::Ellipse { frame, a, b } => {
            Curve::Ellipse { frame: Frame { y: scale(frame.y, -1.0), z: scale(frame.z, -1.0), ..frame }, a, b }
        }
        other => Curve::Custom(Box::new(crate::custom::Reversed(other))),
    }
}

impl<'a> Reader<'a> {
    pub fn new(stream: &'a Stream<'a>) -> Self {
        Self { stream, depth: 0 }
    }

    fn deeper(&self) -> Option<Self> {
        (self.depth < DEEPEST).then_some(Self { stream: self.stream, depth: self.depth + 1 })
    }

    /// The inside of the scope that begins here, or the one it refers to.
    fn inside(&self, c: &Cursor<'a>) -> Option<Cursor<'a>> {
        let mut inner = *c;
        if !inner.is(Token::Open) {
            return None;
        }
        let mut ahead = inner;
        let number = match ahead.next()? {
            Token::Word(b"ref") => ahead.int()?,
            Token::Int(number) => number,
            _ => return Some(inner),
        };
        self.stream.scope(usize::try_from(number).ok()?)
    }

    /// Goes past the scope that begins here.
    fn pass(c: &mut Cursor) -> Option<()> {
        c.is(Token::Open).then(|| c.leave()).flatten()
    }

    /// Goes past the open or stated ends of a range.
    fn pass_bounds(&self, c: &mut Cursor, count: usize) {
        if self.stream.version >= 106 {
            for _ in 0..count {
                if c.bound().is_none() {
                    break;
                }
            }
        }
    }

    /// Reads the fields of a curve whose kind is known. `None` also for one
    /// that is only a point.
    pub fn curve(&self, c: &mut Cursor<'a>, kind: &[u8]) -> Option<Curve> {
        let curve = match kind {
            b"straight" => {
                let (origin, direction) = (c.point()?, c.point()?);
                let direction = scale(direction, c.real().unwrap_or(1.0));
                (length(direction) > 0.0).then_some(Curve::Line { origin, direction })?
            }
            b"ellipse" => {
                let (center, axis, major, ratio) = (c.point()?, c.point()?, c.point()?, c.real()?);
                let a = length(major);
                (a > 0.0 && ratio != 0.0 && length(axis) > 0.0).then(|| Curve::Ellipse { frame: Frame::new(center, axis, major), a, b: a * ratio })?
            }
            b"intcurve" => {
                let backwards = c.flag()?;
                let inner = self.inside(c);
                Self::pass(c);
                let curve = self.deeper()?.int_curve(inner?)?;
                if backwards { reversed(curve) } else { curve }
            }
            _ => return None,
        };
        self.pass_bounds(c, 2);
        Some(curve)
    }

    /// Reads a curve inside a recipe, where there may be none.
    pub fn curve_slot(&self, c: &mut Cursor<'a>) -> Option<Option<Curve>> {
        match c.word()? {
            b"null_curve" => Some(None),
            kind => self.curve(c, kind).map(Some),
        }
    }

    /// Reads a curve in the parameters of `chart`, where there may be none.
    pub fn flat_slot(&self, c: &mut Cursor<'a>, chart: Option<Chart>) -> Option<Option<NurbsCurve>> {
        if spline::is_next(c) {
            return spline::curve(c, true, |uv| chart.map_or(uv, |chart| chart.place(uv))).map(Some);
        }
        matches!(c.word()?, b"nullbs" | b"null_pcurve").then_some(None)
    }

    /// Goes past a surface inside a recipe.
    fn pass_surface(&self, c: &mut Cursor<'a>) -> Option<()> {
        match c.word()? {
            b"null_surface" => Some(()),
            b"spline" => {
                c.flag()?;
                Self::pass(c)?;
                self.pass_bounds(c, 4);
                Some(())
            }
            kind => self.surface(c, kind, true).map(drop),
        }
    }

    /// Reads a pcurve record: an edge in the parameters of a face. `fields`
    /// opens other records, for the curve of the edge may hold it.
    pub fn flat_curve(&self, mut c: Cursor<'a>, chart: Chart, fields: impl Fn(usize) -> Option<Cursor<'a>>) -> Option<FlatCurve> {
        let kind = c.int()?;
        let (inner, number, backwards) = if kind == 0 {
            let backwards = c.flag()?;
            let inner = self.inside(&c)?;
            Self::pass(&mut c)?;
            (inner, None, backwards)
        } else {
            let record = c.reference()??;
            let mut curve = fields(record)?;
            let backwards = curve.flag()?;
            (self.inside(&curve)?, Some(kind.unsigned_abs()), backwards)
        };
        let shift = [c.real().unwrap_or(0.0), c.real().unwrap_or(0.0)];
        let place = |uv: Point| chart.place([uv[0] + shift[0], uv[1] + shift[1], 0.0]);
        let sign = if backwards { -1.0 } else { 1.0 };
        let mut c = inner;
        c.word()?;
        if let Some(number) = number {
            c.take(|token| matches!(token, Token::Int(_)).then_some(()));
            c.choice(&FORMS);
            if spline::is_next(&c) {
                spline::pass_curve(&mut c)?;
                c.real()?;
            }
            (self.pass_surface(&mut c)?, self.pass_surface(&mut c)?);
            if number == 2 {
                self.flat_slot(&mut c, None)?;
            }
        }
        let curve = spline::is_next(&c).then(|| spline::curve(&mut c, true, place))??;
        Some(FlatCurve { curve, of_edge: number.is_some(), sign })
    }

    /// The curve that a scope describes: the B-spline stored with it, or what
    /// the recipe gives.
    fn int_curve(&self, mut c: Cursor<'a>) -> Option<Curve> {
        let name = c.word()?;
        if name == b"helix_int_cur" {
            return Helix::read(&mut c, true).map(|helix| Curve::Custom(Box::new(helix)));
        }
        let start = c;
        c.take(|token| matches!(token, Token::Int(_)).then_some(()));
        let form = c.choice(&FORMS);
        if form.unwrap_or(0) == 0 && spline::is_next(&c) && !spline::is_surface(c) {
            return spline::curve(&mut c, false, |p| p).map(Curve::Nurbs);
        }
        if matches!(form, Some(1 | 2)) {
            if let Some(curve) = self.curve_on_support(c, form == Some(1)) {
                return Some(curve);
            }
        }
        // Older recipes have the result after them. Its control points have
        // three coordinates, which those on a surface lack.
        let mut last = None;
        each_spline(start, |at| {
            if !spline::is_surface(at) {
                let mut at = at;
                let curve = spline::curve(&mut at, false, |p| p);
                if curve.is_some() && matches!(at.peek(), Some(Token::Real(_) | Token::Int(_))) {
                    last = curve;
                }
            }
        });
        last.map(Curve::Nurbs)
    }

    /// A curve stored without a B-spline in space, but as one on a surface.
    fn curve_on_support(&self, mut c: Cursor<'a>, summary: bool) -> Option<Curve> {
        if summary {
            (c.int()?, c.int()?, c.real()?, c.real()?, c.real()?);
        } else {
            (c.bound()?, c.bound()?);
        }
        c.choice(&FORMS)?;
        let supports = [self.surface_slot(&mut c)?, self.surface_slot(&mut c)?];
        for support in supports {
            let flat = self.flat_slot(&mut c, support.as_ref().map(|s| s.chart))?;
            if let (Some(support), Some(flat)) = (support, flat) {
                return Some(Curve::OnSurface { surface: Rc::new(support.surface), curve: Box::new(Curve::Nurbs(flat)) });
            }
        }
        None
    }

    /// Reads the fields of a surface whose kind is known. `embedded` surfaces
    /// have something behind them that is read next.
    pub fn surface(&self, c: &mut Cursor<'a>, kind: &[u8], embedded: bool) -> Option<Carrier> {
        let version = self.stream.version;
        let carrier = match kind {
            b"plane" => {
                let (origin, normal) = (c.point()?, c.point()?);
                unit(normal)?;
                let (across, backwards) = if version >= 103 { (c.point()?, c.flag()?) } else { ([0.0; 3], false) };
                let size = length(across);
                let chart = Chart { swapped: false, scale: [size, if backwards { -size } else { size }] };
                Carrier { surface: Surface::Plane(Frame::new(origin, normal, across)), flipped: false, chart }
            }
            b"cone" => self.cone(c)?,
            b"sphere" => {
                let (center, radius) = (c.point()?, c.real()?);
                let (x, z, backwards) = if version >= 103 { (c.point()?, c.point()?, c.flag()?) } else { ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], false) };
                (radius != 0.0).then_some(())?;
                let chart = Chart { swapped: true, scale: [if backwards { -1.0 } else { 1.0 }, 1.0] };
                Carrier { surface: Surface::Sphere { frame: Frame::new(center, z, x), radius: radius.abs() }, flipped: radius < 0.0, chart }
            }
            b"torus" => {
                let (center, axis, major, minor) = (c.point()?, c.point()?, c.real()?, c.real()?);
                let (x, backwards) = if version >= 103 { (c.point()?, c.flag()?) } else { ([0.0; 3], false) };
                (minor != 0.0 && unit(axis).is_some()).then_some(())?;
                let chart = Chart { swapped: true, scale: [if backwards { -1.0 } else { 1.0 }, 1.0] };
                Carrier { surface: Surface::Torus { frame: Frame::new(center, axis, x), major, minor: minor.abs() }, flipped: minor < 0.0, chart }
            }
            b"spline" => {
                let backwards = c.flag()?;
                // Some recipes hold the B-spline without a scope around it.
                let mut carrier = if spline::is_next(c) {
                    Carrier::from(Surface::Nurbs(spline::surface(c)?))
                } else {
                    let inner = self.inside(c)?;
                    if embedded {
                        Self::pass(c)?;
                    }
                    self.deeper()?.spline_surface(inner)?
                };
                carrier.flipped ^= backwards;
                carrier
            }
            _ => return None,
        };
        if embedded {
            self.pass_bounds(c, 4);
        }
        Some(carrier)
    }

    /// Reads a surface inside a recipe, where there may be none.
    pub fn surface_slot(&self, c: &mut Cursor<'a>) -> Option<Option<Carrier>> {
        match c.word()? {
            b"null_surface" => Some(None),
            kind => self.surface(c, kind, true).map(Some),
        }
    }

    /// Cones, cylinders and those with an ellipse in place of the circle.
    fn cone(&self, c: &mut Cursor<'a>) -> Option<Carrier> {
        let version = self.stream.version;
        let (center, axis, major, ratio) = (c.point()?, c.point()?, c.point()?, c.real()?);
        self.pass_bounds(c, 2);
        let (sine, cosine) = (c.real()?, c.real()?);
        let radius = length(major);
        let along = if version >= 400 { c.real()? } else { radius };
        let backwards = version >= 103 && c.flag()?;
        (radius > 0.0 && ratio != 0.0 && unit(axis).is_some()).then_some(())?;
        // A direction that only looks like a slope is a rounding error.
        let slope = if sine.abs() < 1e-10 || cosine == 0.0 { 0.0 } else { sine / cosine };
        let step = cosine.abs() * along;
        let chart = Chart { swapped: true, scale: [1.0, if backwards { -step } else { step }] };
        let frame = Frame::new(center, axis, major);
        let surface = if (ratio.abs() - 1.0).abs() > 1e-9 {
            if slope == 0.0 {
                let curve = Box::new(Curve::Ellipse { frame, a: radius, b: radius * ratio.abs() });
                Surface::Extrusion { curve, direction: frame.z }
            } else {
                Surface::Custom(Box::new(EllipticCone { frame, radius, ratio: ratio.abs(), slope }))
            }
        } else if slope == 0.0 {
            Surface::Cylinder { frame, radius }
        } else {
            Surface::Cone { frame, radius, slope }
        };
        Some(Carrier { surface, flipped: cosine < 0.0, chart })
    }

    /// The surface that a scope describes: the B-spline stored with it, or
    /// what the recipe gives.
    fn spline_surface(&self, mut c: Cursor<'a>) -> Option<Carrier> {
        let name = c.word()?;
        let start = c;
        c.take(|token| matches!(token, Token::Int(_)).then_some(()));
        if c.choice(&FORMS).unwrap_or(0) == 0 && spline::is_next(&c) && spline::is_surface(c) {
            return spline::surface(&mut c).map(|s| Surface::Nurbs(s).into());
        }
        // Other recipes have the result at the end.
        let mut last = None;
        if name != b"sub_spl_sur" {
            each_spline(start, |at| {
                if spline::is_surface(at) {
                    last = Some(at);
                }
            });
        }
        if let Some(mut at) = last {
            return spline::surface(&mut at).map(|s| Surface::Nurbs(s).into());
        }
        self.recipe(name, start)
    }

    /// Surfaces whose file holds only how they are made.
    fn recipe(&self, name: &[u8], mut c: Cursor<'a>) -> Option<Carrier> {
        // The version of the kernel that wrote the recipe.
        c.take(|token| matches!(token, Token::Int(_)).then_some(()));
        let surface = match name {
            b"cyl_spl_sur" | b"cylsur" => {
                let curve = Box::new(self.curve_slot(&mut c)??);
                let direction = c.point()?;
                (length(direction) > 0.0).then_some(Surface::Extrusion { curve, direction })?
            }
            b"rot_spl_sur" | b"rotsur" => {
                let curve = Box::new(self.curve_slot(&mut c)??);
                let (origin, axis) = (c.point()?, unit(c.point()?)?);
                let chart = Chart { swapped: true, scale: [1.0, 1.0] };
                return Some(Carrier { surface: Surface::Revolution { curve, origin, axis }, flipped: true, chart });
            }
            b"sum_spl_sur" | b"sumsur" => {
                let curves = [self.curve_slot(&mut c)??, self.curve_slot(&mut c)??];
                Surface::Custom(Box::new(Sum::new(curves, c.point()?)?))
            }
            b"rule_sur" | b"rulesur" => Surface::Ruled(Box::new([self.curve_slot(&mut c)??, self.curve_slot(&mut c)??])),
            b"off_spl_sur" | b"offsur" => {
                let basis = self.surface_slot(&mut c)??;
                let distance = c.real()?;
                // The distance counts along the front that the file means.
                let distance = if basis.flipped { -distance } else { distance };
                return Some(Carrier { surface: Surface::Offset { basis: Box::new(basis.surface), distance }, ..basis });
            }
            b"sub_spl_sur" | b"subsur" => {
                self.pass_bounds(&mut c, 4);
                return self.surface_slot(&mut c)?;
            }
            b"helix_spl_circ" | b"helix_spl_line" => Surface::Custom(Box::new(crate::custom::Thread::read(&mut c, name == b"helix_spl_circ")?)),
            _ => return None,
        };
        Some(surface.into())
    }
}

/// Calls `each` with the start of every B-spline of a scope that is not inside
/// another scope of it.
fn each_spline<'a>(mut c: Cursor<'a>, mut each: impl FnMut(Cursor<'a>)) {
    let mut depth = 0;
    loop {
        let at = c;
        match c.next() {
            None | Some(Token::End) => return,
            Some(Token::Open) => depth += 1,
            Some(Token::Close) if depth == 0 => return,
            Some(Token::Close) => depth -= 1,
            Some(Token::Word(b"nubs" | b"nurbs")) if depth == 0 => each(at),
            _ => {}
        }
    }
}

