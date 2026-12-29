//! Curves, surfaces, edges and faces.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::ops::Range;
use std::rc::Rc;

use uniview_brep::math::{across, add, cross, length, scale, sub, unit, Frame, Point};
use uniview_brep::{Coedge, Curve, Edge, NurbsCurve, NurbsSurface, Shape, Surface, NONE};

use crate::file::{Args, Entity, File};
use crate::kind::Kind;
use crate::style::Styles;

/// How deep shapes may be made of other shapes. A broken file could otherwise
/// go round in circles.
const MOST_DEPTH: usize = 24;

/// What the numbers of a representation stand for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Units {
    /// In millimetres.
    pub length: f64,
    /// In radians.
    pub angle: f64,
}

impl Units {
    pub const DEFAULT: Self = Self { length: 1.0, angle: 1.0 };

    /// The units of a context, or those of `others` where it names none.
    pub fn of(file: &File, context: Entity, others: Self) -> Self {
        let mut units = others;
        if let Some(mut args) = file.part(context, Kind::UnitContext) {
            if file.kind(context) != Kind::Complex {
                args.skip_many(2);
            }
            for unit in args.list() {
                if file.part(unit, Kind::LengthUnit).is_some() {
                    units.length = unit_size(file, unit, 0).map_or(units.length, |metres| metres * 1000.0);
                } else if file.part(unit, Kind::PlaneAngleUnit).is_some() {
                    units.angle = unit_size(file, unit, 0).unwrap_or(units.angle);
                }
            }
        }
        units
    }
}

/// A unit in metres or radians.
fn unit_size(file: &File, unit: Entity, depth: usize) -> Option<f64> {
    if let Some(mut si) = file.part(unit, Kind::SiUnit) {
        return Some(match si.word() {
            b"EXA" => 1e18,
            b"PETA" => 1e15,
            b"TERA" => 1e12,
            b"GIGA" => 1e9,
            b"MEGA" => 1e6,
            b"KILO" => 1e3,
            b"HECTO" => 1e2,
            b"DECA" => 1e1,
            b"DECI" => 1e-1,
            b"CENTI" => 1e-2,
            b"MILLI" => 1e-3,
            b"MICRO" => 1e-6,
            b"NANO" => 1e-9,
            b"PICO" => 1e-12,
            _ => 1.0,
        });
    }
    let mut conversion = file.part(unit, Kind::ConversionUnit)?;
    conversion.skip();
    let measure = conversion.entity()?;
    let read = |mut args: Args| Some((args.number()?, args.entity()?));
    let (value, base) = match file.kind(measure) {
        Kind::Complex => file.parts(measure).find_map(|(_, args)| read(args))?,
        _ => read(file.args(measure))?,
    };
    (depth < 4 && value > 0.0).then(|| unit_size(file, base, depth + 1).map(|size| size * value)).flatten()
}

pub struct Geometry<'a> {
    file: &'a File<'a>,
    styles: &'a Styles,
    pub shape: Shape,
    /// Number in `shape` of what was made of each entity.
    made: Vec<u32>,
    pub units: Units,
    /// Faces that could not be read.
    pub lost: usize,
    /// The last body has faces of straight edges only, as a mesh does.
    pub faceted: bool,
    /// The faces of each shell of the last body if that is a solid.
    pub shells: Vec<Range<u32>>,
    depth: usize,
}

impl<'a> Geometry<'a> {
    pub fn new(file: &'a File<'a>, styles: &'a Styles) -> Self {
        Self { file, styles, shape: Shape::default(), made: vec![NONE; file.count()], units: Units::DEFAULT, lost: 0, faceted: false, shells: Vec::new(), depth: 0 }
    }

    /// Runs `read` one level deeper, unless that is too deep.
    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= MOST_DEPTH {
            return None;
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    pub fn point(&self, entity: Entity) -> Option<Point> {
        if self.file.kind(entity) != Kind::CartesianPoint {
            return None;
        }
        self.file.triple(entity).map(|p| scale(p, self.units.length))
    }

    /// `AXIS1_PLACEMENT`, `AXIS2_PLACEMENT_3D` or the one for a plane.
    pub fn frame(&self, entity: Entity) -> Option<Frame> {
        let mut args = self.file.args(entity);
        let origin = self.point(args.skip_many(1).entity()?)?;
        let is_3d = matches!(self.file.kind(entity), Kind::Axis1 | Kind::Axis2);
        let z = if is_3d { args.entity().and_then(|e| self.file.triple(e)) } else { None }.unwrap_or([0.0, 0.0, 1.0]);
        let x = args.entity().and_then(|e| self.file.triple(e)).unwrap_or([1.0, 0.0, 0.0]);
        Some(Frame::new(origin, z, x))
    }

    /// Rows of a matrix for a `CARTESIAN_TRANSFORMATION_OPERATOR_3D` or a
    /// placement.
    pub fn transform(&self, entity: Entity) -> Option<[[f64; 4]; 3]> {
        let (frame, size) = if let Some(mut args) = self.file.part(entity, Kind::Operator) {
            if self.file.kind(entity) != Kind::Complex {
                args.skip_many(3);
            }
            let mut axis = || args.entity().and_then(|e| self.file.triple(e));
            let (x, y) = (axis(), axis());
            let origin = args.entity().and_then(|e| self.point(e))?;
            let size = args.number().unwrap_or(1.0);
            let z = args.entity().and_then(|e| self.file.triple(e)).unwrap_or([0.0, 0.0, 1.0]);
            let mut frame = Frame::new(origin, z, x.unwrap_or([1.0, 0.0, 0.0]));
            if y.is_some_and(|y| uniview_brep::math::dot(y, frame.y) < 0.0) {
                frame.y = scale(frame.y, -1.0);
            }
            (frame, size)
        } else {
            (self.frame(entity)?, 1.0)
        };
        Some([0, 1, 2].map(|k| [frame.x[k] * size, frame.y[k] * size, frame.z[k] * size, frame.origin[k]]))
    }

    fn vector(&self, entity: Entity) -> Option<Point> {
        let mut args = self.file.args(entity);
        let direction = unit(self.file.triple(args.skip_many(1).entity()?)?)?;
        Some(scale(direction, args.number().unwrap_or(1.0) * self.units.length))
    }

    fn points(&self, args: &mut Args) -> Option<Vec<Point>> {
        args.list().into_iter().map(|e| self.point(e)).collect()
    }

    pub fn curve(&mut self, entity: Entity) -> Option<Curve> {
        self.deeper(|g| g.read_curve(entity))
    }

    /// The curve in space that a curve on a surface stands for. One with ends
    /// is mostly written as an entity of several types.
    fn in_space(&self, mut entity: Entity) -> Entity {
        for _ in 0..MOST_DEPTH {
            let inner = match self.file.kind(entity) {
                Kind::SurfaceCurve | Kind::SeamCurve | Kind::IntersectionCurve | Kind::BoundedSurfaceCurve => self.file.args(entity).skip_many(1).entity(),
                Kind::Complex => self.file.part(entity, Kind::SurfaceCurve).and_then(|mut args| args.entity()),
                _ => None,
            };
            let Some(inner) = inner else { break };
            entity = inner;
        }
        entity
    }

    fn read_curve(&mut self, entity: Entity) -> Option<Curve> {
        let file = self.file;
        let entity = self.in_space(entity);
        let mut args = file.args(entity);
        let length = self.units.length;
        match file.kind(entity) {
            Kind::Line => {
                let origin = self.point(args.skip_many(1).entity()?)?;
                Some(Curve::Line { origin, direction: self.vector(args.entity()?)? })
            }
            Kind::Circle => {
                let frame = self.frame(args.skip_many(1).entity()?)?;
                Some(Curve::circle(frame, args.number()? * length))
            }
            kind @ (Kind::Ellipse | Kind::Hyperbola) => {
                let frame = self.frame(args.skip_many(1).entity()?)?;
                let (a, b) = (args.number()? * length, args.number()? * length);
                Some(if kind == Kind::Ellipse { Curve::Ellipse { frame, a, b } } else { Curve::Hyperbola { frame, a, b } })
            }
            Kind::Parabola => {
                let frame = self.frame(args.skip_many(1).entity()?)?;
                Some(Curve::Parabola { frame, focal: args.number()? * length })
            }
            Kind::Polyline => self.points(args.skip_many(1)).filter(|p| p.len() > 1).map(Curve::Polyline),
            Kind::TrimmedCurve => self.curve(args.skip_many(1).entity()?),
            Kind::CompositeCurve | Kind::CompositeOnSurface | Kind::BoundaryCurve | Kind::OuterBoundaryCurve => {
                self.pieces(entity).filter(|parts| !parts.is_empty()).map(Curve::Composite)
            }
            Kind::OffsetCurve => {
                let basis = self.curve(args.skip_many(1).entity()?)?;
                let distance = args.number()? * length;
                let normal = unit(self.file.triple(args.skip_many(1).entity()?)?)?;
                Some(Curve::Offset { basis: Box::new(basis), distance, normal })
            }
            Kind::ParameterCurve => {
                let surface = self.surface(args.skip_many(1).entity()?, false)?.0;
                let flat = file.args(args.entity()?).skip_many(1).list();
                // Parameters have no unit of length.
                let units = self.units;
                self.units.length = 1.0;
                let curve = flat.first().and_then(|e| self.piece(*e));
                self.units = units;
                Some(Curve::OnSurface { surface: Rc::new(surface), curve: Box::new(Curve::Composite(vec![curve?])) })
            }
            Kind::CurveReplica => {
                // Only where it stays in place; moving a curve is not worth it.
                let basis = args.skip_many(1).entity()?;
                (self.transform(args.entity()?)? == IDENTITY).then(|| self.curve(basis)).flatten()
            }
            _ => self.spline_curve(entity).map(Curve::Nurbs),
        }
    }

    /// The pieces of a composite curve, each from its start to its end.
    fn pieces(&mut self, entity: Entity) -> Option<Vec<(Curve, [f64; 2])>> {
        let segments = self.file.args(entity).skip_many(1).list();
        let piece = |segment| {
            let mut args = self.file.args(segment);
            let same = args.skip_many(1).flag() != Some(false);
            let (curve, [from, to]) = self.piece(args.entity()?)?;
            Some((curve, if same { [from, to] } else { [to, from] }))
        };
        segments.into_iter().map(piece).collect()
    }

    /// A curve with the part of it that is meant.
    fn piece(&mut self, entity: Entity) -> Option<(Curve, [f64; 2])> {
        let entity = self.in_space(entity);
        let curve = self.curve(entity)?;
        if self.file.kind(entity) != Kind::TrimmedCurve {
            return curve.range().map(|range| (curve, range));
        }
        let mut args = self.file.args(entity);
        args.skip_many(2);
        let angle = if matches!(curve, Curve::Ellipse { .. }) { self.units.angle } else { 1.0 };
        let mut trims = [0.0; 2];
        for trim in &mut trims {
            let mut choices = args;
            // Points are more exact than parameters.
            let point = choices.list().into_iter().find_map(|e| self.point(e));
            let mut numbers = Vec::new();
            args.numbers(&mut numbers);
            *trim = match point {
                Some(point) => curve.parameter(point),
                None => numbers.first()? * angle,
            };
        }
        let [from, mut to] = trims;
        let same = args.flag() != Some(false);
        let round = match (&curve, curve.range()) {
            (Curve::Ellipse { .. }, _) => TAU,
            (_, Some([a, b])) if curve.is_closed() => b - a,
            _ => 0.0,
        };
        if round > 0.0 && (to > from) != same {
            to += if same { round } else { -round };
        }
        Some((curve, [from, to]))
    }

    /// Takes the points or weights apart from a spline's other values, in a
    /// simple entity or in one of several types.
    fn spline_parts(&self, entity: Entity, kinds: [Kind; 3]) -> Option<(Args<'a>, Option<Args<'a>>, Option<Args<'a>>)> {
        let file = self.file;
        if file.kind(entity) != Kind::Complex {
            let mut args = file.args(entity);
            args.skip();
            return Some((args, None, None));
        }
        let [basis, knots, rational] = kinds;
        Some((file.part(entity, basis)?, file.part(entity, knots), file.part(entity, rational)))
    }

    fn spline_curve(&self, entity: Entity) -> Option<NurbsCurve> {
        let kind = self.file.kind(entity);
        let known = [Kind::Complex, Kind::KnotCurve, Kind::SplineCurve, Kind::BezierCurve, Kind::UniformCurve, Kind::QuasiUniformCurve];
        if !known.contains(&kind) {
            return None;
        }
        let (mut args, knots, weights) = self.spline_parts(entity, [Kind::SplineCurve, Kind::KnotCurve, Kind::RationalCurve])?;
        let degree = args.number()? as usize;
        let points = self.points(&mut args)?;
        args.skip_many(3);
        let knots = match (kind, knots) {
            (Kind::KnotCurve, _) => read_knots(&mut args),
            (_, Some(mut knots)) => read_knots(&mut knots),
            _ => {
                let is = |k: Kind| kind == k || kind == Kind::Complex && self.file.part(entity, k).is_some();
                even_knots(degree, points.len(), is(Kind::BezierCurve), is(Kind::UniformCurve))
            }
        };
        let weights = weights.map(|mut w| numbers(&mut w));
        NurbsCurve::new(degree, knots, points, weights.as_deref()).ok()
    }

    fn spline_surface(&self, entity: Entity) -> Option<NurbsSurface> {
        let kind = self.file.kind(entity);
        let known =
            [Kind::Complex, Kind::KnotSurface, Kind::SplineSurface, Kind::BezierSurface, Kind::UniformSurface, Kind::QuasiUniformSurface];
        if !known.contains(&kind) {
            return None;
        }
        let (mut args, knots, weights) =
            self.spline_parts(entity, [Kind::SplineSurface, Kind::KnotSurface, Kind::RationalSurface])?;
        let degrees = [args.number()? as usize, args.number()? as usize];
        // The length of the first row is needed only without knots.
        let mut first = args;
        first.open();
        let columns = first.list().len();
        let points = self.points(&mut args)?;
        args.skip_many(4);
        let pair = |args: &mut Args| {
            let [mu, mv, ku, kv] = [(); 4].map(|()| numbers(args));
            [repeated(&mu, &ku), repeated(&mv, &kv)]
        };
        let knots = match (kind, knots) {
            (Kind::KnotSurface, _) => pair(&mut args),
            (_, Some(mut knots)) => pair(&mut knots),
            _ => {
                let is = |k: Kind| kind == k || kind == Kind::Complex && self.file.part(entity, k).is_some();
                let (bezier, uniform) = (is(Kind::BezierSurface), is(Kind::UniformSurface));
                let rows = points.len().checked_div(columns)?;
                [even_knots(degrees[0], rows, bezier, uniform), even_knots(degrees[1], columns, bezier, uniform)]
            }
        };
        let weights = weights.map(|mut w| numbers(&mut w));
        NurbsSurface::new(degrees, knots, points, weights.as_deref()).ok()
    }

    /// A surface, and whether its front is on the other side than the file
    /// means. With `simple`, one that is a plane or so in fact becomes one.
    pub fn surface(&mut self, entity: Entity, simple: bool) -> Option<(Surface, bool)> {
        let surface = self.deeper(|g| g.read_surface(entity))?;
        Some(if simple { surface.simplified() } else { (surface, false) })
    }

    fn read_surface(&mut self, entity: Entity) -> Option<Surface> {
        let file = self.file;
        let kind = file.kind(entity);
        let mut args = file.args(entity);
        let Units { length: long, angle: turn } = self.units;
        args.skip();
        match kind {
            Kind::Plane | Kind::CylindricalSurface | Kind::ConicalSurface | Kind::SphericalSurface | Kind::ToroidalSurface | Kind::DegenerateTorus => {
                let frame = self.frame(args.entity()?)?;
                if kind == Kind::Plane {
                    return Some(Surface::Plane(frame));
                }
                let radius = args.number()? * long;
                Some(match kind {
                    Kind::CylindricalSurface => Surface::Cylinder { frame, radius },
                    Kind::SphericalSurface => Surface::Sphere { frame, radius },
                    Kind::ConicalSurface => {
                        let stated = args.number()?;
                        // Some files say radians and write degrees.
                        let angle = if (stated * turn).abs() < FRAC_PI_2 { stated * turn } else { stated.to_radians() };
                        Surface::Cone { frame, radius, slope: angle.tan() }
                    }
                    _ => {
                        let minor = args.number()? * long;
                        let inner = kind == Kind::DegenerateTorus && args.flag() == Some(false);
                        Surface::Torus { frame, major: if inner { -radius } else { radius }, minor }
                    }
                })
            }
            Kind::Extrusion => {
                let curve = self.profile(args.entity()?)?;
                Some(Surface::Extrusion { curve: Box::new(curve), direction: self.vector(args.entity()?)? })
            }
            Kind::Revolution => {
                let curve = self.profile(args.entity()?)?;
                let axis = self.frame(args.entity()?)?;
                Some(Surface::Revolution { curve: Box::new(curve), origin: axis.origin, axis: axis.z })
            }
            Kind::OffsetSurface => {
                let basis = self.surface(args.entity()?, false)?.0;
                Some(Surface::Offset { basis: Box::new(basis), distance: args.number()? * long })
            }
            Kind::RectangularTrimmed => {
                let basis = self.surface(args.entity()?, false)?.0;
                let [u, v] = match basis {
                    Surface::Plane(_) => [long; 2],
                    Surface::Cylinder { .. } | Surface::Cone { .. } => [turn, long],
                    Surface::Sphere { .. } | Surface::Torus { .. } => [turn; 2],
                    Surface::Revolution { .. } => [turn, 1.0],
                    _ => [1.0; 2],
                };
                let mut ends = || args.number();
                let range = [[ends()? * u, ends()? * u], [ends()? * v, ends()? * v]];
                Some(Surface::Trimmed { basis: Box::new(basis), range })
            }
            Kind::CurveBoundedSurface => self.surface(args.entity()?, false).map(|s| s.0),
            Kind::SurfaceReplica => {
                let basis = args.entity()?;
                (self.transform(args.entity()?)? == IDENTITY).then(|| self.surface(basis, false)).flatten().map(|s| s.0)
            }
            _ => self.spline_surface(entity).map(Surface::Nurbs),
        }
    }

    /// The curve that a surface is swept from, only as long as it is meant.
    fn profile(&mut self, entity: Entity) -> Option<Curve> {
        if self.file.kind(entity) == Kind::TrimmedCurve {
            return self.piece(entity).map(|piece| Curve::Composite(vec![piece]));
        }
        self.curve(entity)
    }

    /// The vertex of a `VERTEX_POINT` or `CARTESIAN_POINT`.
    fn vertex(&mut self, entity: Entity) -> Option<u32> {
        if self.made[entity as usize] == NONE {
            let point = match self.file.kind(entity) {
                Kind::VertexPoint => self.point(self.file.args(entity).skip_many(1).entity()?)?,
                _ => self.point(entity)?,
            };
            self.made[entity as usize] = self.shape.vertex(point);
        }
        Some(self.made[entity as usize])
    }

    fn edge(&mut self, entity: Entity) -> Option<u32> {
        if self.made[entity as usize] == NONE {
            let mut args = self.file.part(entity, Kind::EdgeCurve)?;
            args.skip();
            let ends = [self.vertex(args.entity()?)?, self.vertex(args.entity()?)?];
            let curve = args.entity();
            // Between two vertices there is only one straight line.
            let curve = match curve {
                Some(c) if self.file.kind(c) != Kind::Line => self.curve(c).map_or(NONE, |c| self.shape.curve(c)),
                _ => NONE,
            };
            let reversed = args.flag() == Some(false);
            self.made[entity as usize] = self.shape.edge(Edge { curve, ends, reversed, range: None });
        }
        Some(self.made[entity as usize])
    }

    /// An `ORIENTED_EDGE`, or an edge itself.
    fn coedge(&mut self, entity: Entity) -> Option<Coedge> {
        if self.file.kind(entity) == Kind::OrientedEdge {
            let mut args = self.file.args(entity);
            let edge = self.edge(args.skip_many(3).entity()?)?;
            return Some(Coedge::new(edge, args.flag() == Some(false)));
        }
        Some(Coedge::new(self.edge(entity)?, false))
    }

    /// A loop of edges or of points; empty for a vertex loop.
    fn coedges(&mut self, entity: Entity, reversed: bool) -> Option<Vec<Coedge>> {
        let list = match self.file.kind(entity) {
            Kind::VertexLoop => return Some(Vec::new()),
            _ => self.file.args(entity).skip_many(1).list(),
        };
        let mut coedges: Vec<Coedge> = match self.file.kind(entity) {
            Kind::PolyLoop => {
                let vertices: Vec<u32> = list.into_iter().map(|e| self.vertex(e)).collect::<Option<_>>()?;
                let ends = (0..vertices.len()).map(|i| [vertices[i], vertices[(i + 1) % vertices.len()]]);
                ends.filter(|[a, b]| a != b)
                    .map(|ends| Coedge::new(self.shape.edge(Edge { curve: NONE, ends, reversed: false, range: None }), false))
                    .collect()
            }
            _ => list.into_iter().map(|e| self.coedge(e)).collect::<Option<_>>()?,
        };
        if reversed {
            coedges.reverse();
            coedges.iter_mut().for_each(|c| c.reversed = !c.reversed);
        }
        Some(coedges)
    }

    /// Adds a face to the last body.
    fn face(&mut self, entity: Entity, turned: bool, color: Option<[u8; 4]>) {
        if self.styles.is_hidden(entity) {
            return;
        }
        let color = self.styles.color(entity).or(color);
        if self.deeper(|g| g.read_face(entity, turned, color)).is_none() {
            self.lost += 1;
        }
    }

    fn read_face(&mut self, entity: Entity, turned: bool, color: Option<[u8; 4]>) -> Option<()> {
        let file = self.file;
        let mut args = file.args(entity);
        args.skip();
        if file.kind(entity) == Kind::OrientedFace {
            let face = args.skip_many(1).entity()?;
            let other_side = args.flag() == Some(false);
            let color = self.styles.color(face).or(color);
            return self.deeper(|g| g.read_face(face, turned != other_side, color));
        }
        if !matches!(file.kind(entity), Kind::AdvancedFace | Kind::FaceSurface | Kind::Face) {
            return None;
        }
        let bounds = args.list();
        let mut loops = Vec::with_capacity(bounds.len());
        for bound in bounds {
            let mut args = file.args(bound);
            let entity = args.skip_many(1).entity()?;
            let reversed = (args.flag() == Some(false)) != turned;
            self.faceted |= file.kind(entity) == Kind::PolyLoop;
            loops.push(self.coedges(entity, reversed)?);
        }
        loops.retain(|l| !l.is_empty());
        let (surface, reversed) = match args.entity() {
            Some(surface) if file.kind(entity) != Kind::Face => {
                let (surface, other_side) = self.surface(surface, true)?;
                (surface, (args.flag() == Some(false)) != other_side)
            }
            _ => (self.plane_through(loops.first()?)?, turned),
        };
        let has_surface = file.kind(entity) != Kind::Face;
        let surface = self.shape.surface(surface);
        self.shape.face(surface, if has_surface { reversed != turned } else { false }, color.unwrap_or_default());
        loops.into_iter().for_each(|l| self.shape.add_loop(l));
        Some(())
    }

    /// The plane of a loop whose face states none, seen from where the loop
    /// turns left.
    fn plane_through(&self, coedges: &[Coedge]) -> Option<Surface> {
        let start = |c: &Coedge| {
            let edge = self.shape.edges[c.edge as usize];
            self.shape.vertices[edge.ends[usize::from(c.reversed)] as usize]
        };
        let first = start(coedges.first()?);
        let arms: Vec<Point> = coedges.iter().map(|c| sub(start(c), first)).collect();
        let normal = arms.windows(2).fold([0.0; 3], |sum, w| add(sum, cross(w[0], w[1])));
        let z = unit(normal).filter(|_| length(normal) > 0.0)?;
        Some(Surface::Plane(Frame::new(first, z, across(z))))
    }

    /// Adds the faces of a shell to the last body.
    fn shell(&mut self, entity: Entity, turned: bool, color: Option<[u8; 4]>) {
        if self.styles.is_hidden(entity) {
            return;
        }
        let color = self.styles.color(entity).or(color);
        let mut args = self.file.args(entity);
        args.skip();
        match self.file.kind(entity) {
            Kind::OrientedClosedShell | Kind::OrientedOpenShell => {
                if let Some(shell) = args.skip_many(1).entity() {
                    let other_side = args.flag() == Some(false);
                    self.deeper(|g| {
                        g.shell(shell, turned != other_side, color);
                        Some(())
                    });
                }
            }
            _ => args.list().into_iter().for_each(|face| self.face(face, turned, color)),
        }
    }

    /// Makes a body of a solid, a surface model or a set of curves. `None` if
    /// the entity is no shape. `color` is for what has none of its own.
    pub fn body(&mut self, entity: Entity, color: Option<[u8; 4]>) -> Option<u32> {
        let mut args = self.file.args(entity);
        args.skip();
        let color = self.styles.color(entity).or(color);
        self.faceted = false;
        self.shells.clear();
        match self.file.kind(entity) {
            Kind::ManifoldSolid | Kind::FacetedBrep | Kind::BrepWithVoids | Kind::ShellBasedModel | Kind::FaceBasedModel => {
                let body = self.shape.body();
                let mut shells = args.list();
                // The shells of voids follow the outer one.
                if self.file.kind(entity) == Kind::BrepWithVoids {
                    shells.extend(args.list());
                }
                for shell in shells {
                    let first = self.shape.faces.len() as u32;
                    self.shell(shell, false, color);
                    self.shells.push(first..self.shape.faces.len() as u32);
                }
                if matches!(self.file.kind(entity), Kind::ShellBasedModel | Kind::FaceBasedModel) {
                    self.shells.clear();
                }
                Some(body)
            }
            Kind::ClosedShell | Kind::OpenShell | Kind::OrientedClosedShell | Kind::OrientedOpenShell | Kind::ConnectedFaceSet | Kind::ConnectedFaceSubSet => {
                let body = self.shape.body();
                self.shell(entity, false, color);
                Some(body)
            }
            Kind::GeometricSet | Kind::GeometricCurveSet => {
                let body = self.shape.body();
                args.list().into_iter().for_each(|item| self.loose(item, color));
                // Often there are only points in it.
                (!self.shape.faces_of(body).is_empty() || !self.shape.wires_of(body).is_empty()).then_some(body)
            }
            Kind::EdgeBasedWireframe | Kind::ShellBasedWireframe => {
                let body = self.shape.body();
                for set in args.list() {
                    // Sets of edges, or shells of loops of edges.
                    for item in self.file.args(set).skip_many(1).list() {
                        let edges = if self.file.kind(item) == Kind::EdgeLoop { self.file.args(item).skip_many(1).list() } else { vec![item] };
                        for edge in edges {
                            if let Some(coedge) = self.coedge(edge) {
                                self.shape.wire(coedge.edge);
                            }
                        }
                    }
                }
                Some(body)
            }
            Kind::AdvancedFace | Kind::FaceSurface => {
                let body = self.shape.body();
                self.face(entity, false, color);
                Some(body)
            }
            Kind::RectangularTrimmed | Kind::CurveBoundedSurface => {
                let body = self.shape.body();
                self.loose(entity, color);
                Some(body)
            }
            _ => None,
        }
    }

    /// Adds a curve or surface that is in no topology.
    fn loose(&mut self, entity: Entity, color: Option<[u8; 4]>) {
        if self.styles.is_hidden(entity) {
            return;
        }
        let color = self.styles.color(entity).or(color);
        match self.file.kind(entity) {
            Kind::CartesianPoint | Kind::Axis2 | Kind::Axis1 | Kind::Other => {}
            Kind::RectangularTrimmed | Kind::CurveBoundedSurface | Kind::KnotSurface => {
                let Some((surface, other_side)) = self.surface(entity, self.file.kind(entity) != Kind::RectangularTrimmed) else {
                    self.lost += 1;
                    return;
                };
                let mut loops = Vec::new();
                if self.file.kind(entity) == Kind::CurveBoundedSurface {
                    for boundary in self.file.args(entity).skip_many(2).list() {
                        let Some(coedges) = self.boundary(boundary) else {
                            self.lost += 1;
                            return;
                        };
                        loops.push(coedges);
                    }
                }
                let surface = self.shape.surface(surface);
                self.shape.face(surface, other_side, color.unwrap_or_default());
                loops.into_iter().for_each(|coedges| self.shape.add_loop(coedges));
            }
            _ => {
                if let Some(edge) = self.loose_edge(entity) {
                    self.shape.wire(edge);
                }
            }
        }
    }

    /// The loop of a `BOUNDARY_CURVE`, whose pieces meet at its corners.
    fn boundary(&mut self, entity: Entity) -> Option<Vec<Coedge>> {
        let composite = [Kind::CompositeCurve, Kind::CompositeOnSurface, Kind::BoundaryCurve, Kind::OuterBoundaryCurve];
        if !composite.contains(&self.file.kind(entity)) {
            return Some(vec![Coedge::new(self.loose_edge(entity)?, false)]);
        }
        let pieces = self.pieces(entity)?;
        let corners: Vec<u32> = pieces.iter().map(|(curve, [from, _])| self.shape.vertex(curve.point(*from))).collect();
        let next = corners.iter().skip(1).chain(corners.first()).copied();
        let sides = pieces.into_iter().zip(corners.iter().copied().zip(next));
        Some(
            sides
                .map(|((curve, [from, to]), (start, end))| {
                    let curve = self.shape.curve(curve);
                    Coedge::new(self.shape.edge(Edge { curve, ends: [start, end], reversed: from > to, range: Some([from, to]) }), false)
                })
                .collect(),
        )
    }

    /// A curve from one of its ends to the other as an edge.
    fn loose_edge(&mut self, entity: Entity) -> Option<u32> {
        let (curve, range) = self.piece(entity)?;
        let [a, b] = range.map(|t| curve.point(t));
        let start = self.shape.vertex(a);
        let end = if curve.is_closed() && a == b { start } else { self.shape.vertex(b) };
        let curve = self.shape.curve(curve);
        Some(self.shape.edge(Edge { curve, ends: [start, end], reversed: false, range: Some(range) }))
    }
}

pub const IDENTITY: [[f64; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

fn numbers(args: &mut Args) -> Vec<f64> {
    let mut out = Vec::new();
    args.numbers(&mut out);
    out
}

/// Each knot as often as it counts.
fn repeated(counts: &[f64], knots: &[f64]) -> Vec<f64> {
    // A count above any degree would only use up memory.
    knots.iter().zip(counts).flat_map(|(knot, count)| std::iter::repeat_n(*knot, count.clamp(0.0, 100.0) as usize)).collect()
}

fn read_knots(args: &mut Args) -> Vec<f64> {
    let counts = numbers(args);
    repeated(&counts, &numbers(args))
}

/// Knots of a spline that states none.
fn even_knots(degree: usize, count: usize, bezier: bool, uniform: bool) -> Vec<f64> {
    if degree == 0 || count <= degree {
        return Vec::new();
    }
    if uniform {
        return (0..=count + degree).map(|i| i as f64 - degree as f64).collect();
    }
    // Pieces that share only their end points, or one smooth curve.
    let repeat = if bezier { degree } else { 1 };
    let inner = count - degree - 1;
    let mut knots = vec![0.0; degree + 1];
    knots.extend((0..inner).map(|i| (i / repeat + 1) as f64));
    knots.extend(std::iter::repeat_n((inner.div_ceil(repeat) + 1) as f64, degree + 1));
    knots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knots_that_are_not_stated() {
        assert_eq!(even_knots(2, 5, true, false), [0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 2.0, 2.0]);
        assert_eq!(even_knots(2, 5, false, false), [0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 3.0, 3.0]);
        assert_eq!(even_knots(1, 3, false, true), [-1.0, 0.0, 1.0, 2.0, 3.0]);
        assert_eq!(repeated(&[2.0, 1.0], &[0.0, 1.0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn units_by_conversion() {
        let text = "ISO-10303-21;DATA;#1=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\
            #2=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#1);#3=(CONVERSION_BASED_UNIT('INCH',#2)LENGTH_UNIT()NAMED_UNIT(#9));\
            #4=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));#5=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.5),#4);\
            #6=(CONVERSION_BASED_UNIT('DEGREE',#5)NAMED_UNIT(#9)PLANE_ANGLE_UNIT());\
            #7=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#3,#6))REPRESENTATION_CONTEXT('',''));";
        let file = File::new(text.as_bytes()).unwrap();
        let units = Units::of(&file, 6, Units::DEFAULT);
        assert!((units.length - 25.4).abs() < 1e-12 && units.angle == 0.5);
    }
}
