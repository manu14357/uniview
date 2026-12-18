//! Surfaces: points on them, and the way back from a point to its place.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::curve::Curve;
use crate::math::{across, add, along, cross, distance, dot, length, scale, sub, unit, Frame, Point, Uv};
use crate::nurbs::NurbsSurface;

/// A point of a surface and its slopes along U and V.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spot {
    pub point: Point,
    pub du: Point,
    pub dv: Point,
}

impl Spot {
    /// The side of `du x dv`. `None` where the surface has no direction, as at
    /// the tip of a cone.
    pub fn normal(&self) -> Option<Point> {
        let normal = cross(self.du, self.dv);
        let square = dot(normal, normal);
        (square > 1e-20 * dot(self.du, self.du) * dot(self.dv, self.dv)).then(|| unit(normal)).flatten()
    }
}

/// A surface of a kind only one format has, such as a blend. The reader brings
/// the points and slopes; the mesher finds the rest by itself.
pub trait CustomSurface {
    fn eval(&self, u: f64, v: f64) -> Spot;
    /// First and last parameter of U and of V.
    fn range(&self) -> [[f64; 2]; 2];
    /// Whether the surface closes in itself in U and in V.
    fn closed(&self) -> [bool; 2] {
        [false; 2]
    }
    /// The place of a point, if there is a faster way than to search for it.
    fn locate(&self, _point: Point) -> Option<Uv> {
        None
    }
}

/// A surface with the parameters STEP gives it; angles are in radians. The
/// side of `du x dv` is the front, which for round surfaces is outside.
pub enum Surface {
    /// The XY plane of the frame.
    Plane(Frame),
    /// U is the angle around Z, V the height.
    Cylinder { frame: Frame, radius: f64 },
    /// `radius` at height 0; `slope` is how much it grows per height.
    Cone { frame: Frame, radius: f64, slope: f64 },
    /// U is the longitude and V the latitude.
    Sphere { frame: Frame, radius: f64 },
    /// U goes around Z, V around the tube from its outer side.
    Torus { frame: Frame, major: f64, minor: f64 },
    Nurbs(NurbsSurface),
    /// `curve(u) + v * direction`
    Extrusion { curve: Box<Curve>, direction: Point },
    /// `curve(v)` turned by `u` around an axis, whose direction is a unit vector.
    Revolution { curve: Box<Curve>, origin: Point, axis: Point },
    /// Straight lines from one curve (`v = 0`) to another (`v = 1`). U is the
    /// same share, from 0 to 1, of both.
    Ruled(Box<[Curve; 2]>),
    /// `basis` moved by `distance` towards its front.
    Offset { basis: Box<Surface>, distance: f64 },
    /// A part of `basis` from one U and V to another.
    Trimmed { basis: Box<Surface>, range: [[f64; 2]; 2] },
    Custom(Box<dyn CustomSurface>),
}

/// How the parameters of a surface run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chart {
    /// Ends of U and V; infinite for a plane or along a cylinder.
    pub range: [[f64; 2]; 2],
    /// After which the surface repeats, or 0.
    pub period: [f64; 2],
    /// Lines of constant U (0) or V (1) that are a single point in space.
    pub poles: [Option<(usize, f64)>; 4],
}

impl Chart {
    /// The same place inside the range.
    pub fn wrap(&self, mut uv: Uv) -> Uv {
        for k in 0..2 {
            let [from, to] = self.range[k];
            if self.period[k] > 0.0 {
                if uv[k] < from || uv[k] > to {
                    uv[k] = from + (uv[k] - from).rem_euclid(self.period[k]);
                }
            } else {
                uv[k] = uv[k].clamp(from, to);
            }
        }
        uv
    }

    /// The value that stands for the same place as `value` and is closest to
    /// `near`.
    pub fn closest(&self, axis: usize, value: f64, near: f64) -> f64 {
        let period = self.period[axis];
        if period > 0.0 { value + period * ((near - value) / period).round() } else { value }
    }
}

/// How many places a search for a point starts from. Next to each other on a
/// thread many look right at first.
const MOST_STARTS: usize = 8;

const ALL: [f64; 2] = [f64::NEG_INFINITY, f64::INFINITY];

fn turned(v: Point, axis: Point, angle: f64) -> Point {
    let (s, c) = angle.sin_cos();
    let high = dot(v, axis) * (1.0 - c);
    let side = cross(axis, v);
    [0, 1, 2].map(|k| v[k] * c + side[k] * s + axis[k] * high)
}

/// The part of `v` at a right angle to a unit vector.
fn flat(v: Point, axis: Point) -> Point {
    along(v, axis, -dot(v, axis))
}

impl Surface {
    pub fn eval(&self, u: f64, v: f64) -> Spot {
        match self {
            Self::Plane(f) => Spot { point: f.at(u, v, 0.0), du: f.x, dv: f.y },
            Self::Cylinder { frame, radius } => {
                let (s, c) = u.sin_cos();
                Spot { point: frame.at(radius * c, radius * s, v), du: frame.direction(-radius * s, radius * c, 0.0), dv: frame.z }
            }
            Self::Cone { frame, radius, slope } => {
                let (s, c) = u.sin_cos();
                let r = radius + v * slope;
                Spot {
                    point: frame.at(r * c, r * s, v),
                    du: frame.direction(-r * s, r * c, 0.0),
                    dv: frame.direction(slope * c, slope * s, 1.0),
                }
            }
            Self::Sphere { frame, radius } => {
                let ((s, c), (sv, cv)) = (u.sin_cos(), v.sin_cos());
                let r = radius * cv;
                Spot {
                    point: frame.at(r * c, r * s, radius * sv),
                    du: frame.direction(-r * s, r * c, 0.0),
                    dv: frame.direction(-radius * sv * c, -radius * sv * s, r),
                }
            }
            Self::Torus { frame, major, minor } => {
                let ((s, c), (sv, cv)) = (u.sin_cos(), v.sin_cos());
                let r = major + minor * cv;
                Spot {
                    point: frame.at(r * c, r * s, minor * sv),
                    du: frame.direction(-r * s, r * c, 0.0),
                    dv: frame.direction(-minor * sv * c, -minor * sv * s, minor * cv),
                }
            }
            Self::Nurbs(surface) => surface.eval(u, v),
            Self::Extrusion { curve, direction } => {
                let (point, du) = curve.eval(u);
                Spot { point: along(point, *direction, v), du, dv: *direction }
            }
            Self::Revolution { curve, origin, axis } => {
                let (point, slope) = curve.eval(v);
                let arm = turned(sub(point, *origin), *axis, u);
                Spot { point: add(*origin, arm), du: cross(*axis, arm), dv: turned(slope, *axis, u) }
            }
            Self::Ruled(curves) => {
                let [(p, dp), (q, dq)] = [0, 1].map(|i| {
                    let [from, to] = curves[i].range().unwrap_or([0.0, 1.0]);
                    let (point, slope) = curves[i].eval(from + (to - from) * u);
                    (point, scale(slope, to - from))
                });
                let way = sub(q, p);
                Spot { point: along(p, way, v), du: along(dp, sub(dq, dp), v), dv: way }
            }
            Self::Offset { basis, distance } => {
                let spot = basis.eval(u, v);
                let Some(normal) = spot.normal() else { return spot };
                let chart = basis.chart();
                // How the front turns, over a small step within the range.
                let turn = |k: usize, slope: Point| {
                    let [from, to] = chart.range[k];
                    let mut h = (1e-4 / length(slope).max(1e-12)).min(1e-4 * (to - from));
                    let mut next = [u, v];
                    if next[k] + h > to {
                        h = -h;
                    }
                    next[k] += h;
                    let front = basis.eval(next[0], next[1]).normal();
                    front.map_or([0.0; 3], |n| scale(sub(n, normal), distance / h))
                };
                Spot {
                    point: along(spot.point, normal, *distance),
                    du: add(spot.du, turn(0, spot.du)),
                    dv: add(spot.dv, turn(1, spot.dv)),
                }
            }
            Self::Trimmed { basis, .. } => basis.eval(u, v),
            Self::Custom(surface) => surface.eval(u, v),
        }
    }

    pub fn chart(&self) -> Chart {
        let mut poles = [None; 4];
        let length_of = |range: [f64; 2], closed: bool| if closed { range[1] - range[0] } else { 0.0 };
        let (range, period) = match self {
            Self::Plane(_) => ([ALL; 2], [0.0; 2]),
            Self::Cylinder { .. } => ([[-PI, PI], ALL], [TAU, 0.0]),
            Self::Cone { radius, slope, .. } => {
                if *slope != 0.0 {
                    poles[0] = Some((1, -radius / slope));
                }
                ([[-PI, PI], ALL], [TAU, 0.0])
            }
            Self::Sphere { .. } => {
                poles = [Some((1, -FRAC_PI_2)), Some((1, FRAC_PI_2)), None, None];
                ([[-PI, PI], [-FRAC_PI_2, FRAC_PI_2]], [TAU, 0.0])
            }
            Self::Torus { major, minor, .. } => {
                if major.abs() <= *minor {
                    // The tube reaches the axis: only its outer part counts.
                    let v = (-major / minor).acos();
                    poles[0] = Some((1, -v));
                    poles[1] = Some((1, v));
                    ([[-PI, PI], [-v, v]], [TAU, 0.0])
                } else {
                    ([[-PI, PI]; 2], [TAU; 2])
                }
            }
            Self::Nurbs(surface) => {
                let range = surface.range();
                for (i, pointed) in surface.pointed().into_iter().enumerate() {
                    if pointed {
                        poles[i] = Some((i / 2, range[i / 2][i % 2]));
                    }
                }
                let closed = surface.closed();
                (range, [0, 1].map(|k| length_of(range[k], closed[k])))
            }
            Self::Extrusion { curve, .. } => {
                let range = curve.range().unwrap_or(ALL);
                ([range, ALL], [length_of(range, curve.is_closed()), 0.0])
            }
            Self::Revolution { curve, origin, axis } => {
                let range = curve.range().unwrap_or(ALL);
                let reach = |t: f64| length(flat(sub(curve.point(t), *origin), *axis));
                if let Curve::Line { origin: at, direction } = **curve {
                    // Where the line comes closest to the axis.
                    let (d, w) = (flat(direction, *axis), flat(sub(at, *origin), *axis));
                    if dot(d, d) > 0.0 {
                        let t = -dot(d, w) / dot(d, d);
                        if reach(t) <= 1e-9 * (1.0 + length(w)) {
                            poles[0] = Some((1, t));
                        }
                    }
                } else if range[0].is_finite() {
                    let size = (0..=8).map(|i| reach(range[0] + (range[1] - range[0]) * f64::from(i) / 8.0)).fold(0.0, f64::max);
                    for (i, t) in range.into_iter().enumerate() {
                        if reach(t) <= 1e-6 * size {
                            poles[i] = Some((1, t));
                        }
                    }
                }
                if let Curve::Ellipse { frame, a, b } = **curve {
                    for (pole, t) in poles.iter_mut().zip(axis_crossings(&frame, [a, b], *origin, *axis).into_iter().flatten()) {
                        *pole = Some((1, t));
                    }
                }
                let closed = curve.is_closed();
                ([[-PI, PI], range], [TAU, length_of(range, closed)])
            }
            Self::Ruled(curves) => {
                for (i, curve) in curves.iter().enumerate() {
                    let [from, to] = curve.range().unwrap_or([0.0, 1.0]);
                    let [a, b, c] = [0.0, 0.3, 0.5].map(|s| curve.point(from + (to - from) * s));
                    if distance(a, b) + distance(a, c) <= 1e-9 {
                        poles[i] = Some((1, i as f64));
                    }
                }
                ([[0.0, 1.0]; 2], [f64::from(u8::from(curves.iter().all(Curve::is_closed))), 0.0])
            }
            Self::Offset { basis, .. } => return basis.chart(),
            Self::Trimmed { basis, range } => {
                let chart = basis.chart();
                let sorted = range.map(|[a, b]| [a.min(b), a.max(b)]);
                return Chart { range: [0, 1].map(|k| if sorted[k][0] < sorted[k][1] { sorted[k] } else { chart.range[k] }), ..chart };
            }
            Self::Custom(surface) => {
                let (range, closed) = (surface.range(), surface.closed());
                (range, [0, 1].map(|k| length_of(range[k], closed[k])))
            }
        };
        Chart { range, period, poles }
    }

    /// A plane, cylinder, cone or torus in place of a surface that is one in
    /// fact, because these are faster and exact. The second value tells
    /// whether its front is on the other side. The parameters are others, so
    /// this is not for faces with curves in parameter space.
    pub fn simplified(self) -> (Self, bool) {
        match self {
            Self::Nurbs(surface) => match surface.plane() {
                Some((point, normal)) => {
                    let [[u, _], [v, _]] = surface.range();
                    (Self::Plane(Frame::new(point, normal, sub(surface.eval(u, v).point, point))), false)
                }
                None => (Self::Nurbs(surface), false),
            },
            Self::Extrusion { curve, direction } => {
                if let Some((origin, way)) = straight(&curve) {
                    let normal = cross(way, direction);
                    if length(normal) > 1e-9 * length(way) * length(direction) {
                        return (Self::Plane(Frame::new(origin, normal, way)), false);
                    }
                }
                if let Curve::Ellipse { frame, a, b } = *curve {
                    if a == b && length(cross(frame.z, direction)) <= 1e-9 * length(direction) {
                        return (Self::Cylinder { frame, radius: a }, dot(frame.z, direction) < 0.0);
                    }
                }
                (Self::Extrusion { curve, direction }, false)
            }
            Self::Revolution { curve, origin, axis } => {
                turned_simply(&curve, origin, axis).unwrap_or((Self::Revolution { curve, origin, axis }, false))
            }
            Self::Offset { basis, distance } => {
                let (basis, other_side) = basis.simplified();
                let d = if other_side { -distance } else { distance };
                let moved = match basis {
                    Self::Plane(f) => Self::Plane(Frame { origin: along(f.origin, f.z, d), ..f }),
                    Self::Cylinder { frame, radius } if radius + d > 0.0 => Self::Cylinder { frame, radius: radius + d },
                    Self::Cone { frame, radius, slope } => Self::Cone { frame, radius: radius + d * slope.hypot(1.0), slope },
                    Self::Sphere { frame, radius } if radius + d > 0.0 => Self::Sphere { frame, radius: radius + d },
                    Self::Torus { frame, major, minor } if minor + d > 0.0 => Self::Torus { frame, major, minor: minor + d },
                    other => return (Self::Offset { basis: Box::new(other), distance: d }, other_side),
                };
                (moved, other_side)
            }
            Self::Trimmed { basis, range } => match basis.simplified() {
                // The range still tells where a face without loops ends.
                (basis @ (Self::Nurbs(_) | Self::Extrusion { .. } | Self::Revolution { .. }), other_side) => {
                    (Self::Trimmed { basis: Box::new(basis), range }, other_side)
                }
                other => other,
            },
            other => (other, false),
        }
    }
}

/// Start and direction of a curve that is a straight line.
fn straight(curve: &Curve) -> Option<(Point, Point)> {
    match curve {
        Curve::Line { origin, direction } => Some((*origin, *direction)),
        Curve::Nurbs(c) if c.is_straight() => {
            let [from, to] = c.range().map(|t| c.eval(t).0);
            Some((from, sub(to, from)))
        }
        _ => None,
    }
}

/// Where an ellipse in one plane with an axis crosses it.
fn axis_crossings(frame: &Frame, [a, b]: [f64; 2], origin: Point, axis: Point) -> [Option<f64>; 2] {
    let Some(out) = unit(cross(axis, frame.z)) else { return [None; 2] };
    let arm = sub(frame.origin, origin);
    let size = a.max(b);
    if dot(frame.z, axis).abs() > 1e-9 || dot(frame.z, arm).abs() > 1e-6 * size {
        return [None; 2];
    }
    let (x, y) = (a * dot(frame.x, out), b * dot(frame.y, out));
    let share = -dot(arm, out) / x.hypot(y);
    if share.abs() > 1.0 {
        return [None; 2];
    }
    let (middle, half) = (y.atan2(x), share.acos());
    [Some((middle - half).rem_euclid(TAU)), Some((middle + half).rem_euclid(TAU))]
}

fn turned_simply(curve: &Curve, origin: Point, axis: Point) -> Option<(Surface, bool)> {
    if let Some((start, way)) = straight(curve) {
        let arm = sub(start, origin);
        let (out, height) = (flat(arm, axis), dot(arm, axis));
        let (spread, rise) = (flat(way, axis), dot(way, axis));
        let (radius, size) = (length(out), length(way));
        // Only a line in one plane with the axis makes a cone.
        if rise.abs() <= 1e-9 * size || length(cross(out, spread)) > 1e-9 * size * radius {
            return None;
        }
        let x = unit(out).filter(|_| radius > 1e-9).or_else(|| unit(spread)).unwrap_or_else(|| across(axis));
        let frame = Frame::new(along(origin, axis, height), axis, x);
        let slope = dot(spread, frame.x) / rise;
        let surface = if slope.abs() <= 1e-9 { Surface::Cylinder { frame, radius } } else { Surface::Cone { frame, radius, slope } };
        return Some((surface, rise < 0.0));
    }
    if let Curve::Ellipse { frame: circle, a, b } = curve {
        let arm = sub(circle.origin, origin);
        let out = flat(arm, axis);
        let major = length(out);
        let upright = dot(circle.z, axis).abs() <= 1e-9 && dot(circle.z, out).abs() <= 1e-9 * major;
        if a == b && upright && major > *a {
            let frame = Frame::new(along(origin, axis, dot(arm, axis)), axis, out);
            // The tube runs from its outer side up.
            return Some((Surface::Torus { frame, major, minor: *a }, dot(cross(frame.x, axis), circle.z) < 0.0));
        }
    }
    None
}

/// Finds the places of points on one surface.
pub struct Finder<'a> {
    pub surface: &'a Surface,
    pub chart: Chart,
    /// Points of the surface to start a search from, made when first needed.
    samples: Vec<(Uv, Point)>,
    /// How many of the samples have the same U.
    row: usize,
    /// Points closer together than this count as the same.
    pub near: f64,
    /// How far the last point searched for was off the surface.
    off: f64,
}

impl<'a> Finder<'a> {
    /// `near` is how far a point may be off the surface; a search is content
    /// with that.
    pub fn new(surface: &'a Surface, near: f64) -> Self {
        let inner = match surface {
            Surface::Trimmed { basis, .. } => basis,
            other => other,
        };
        Self { surface: inner, chart: surface.chart(), samples: Vec::new(), row: 1, near, off: f64::INFINITY }
    }

    pub fn eval(&self, uv: Uv) -> Spot {
        let [u, v] = self.chart.wrap(uv);
        self.surface.eval(u, v)
    }

    /// The front of the surface, also next to a pole.
    pub fn normal(&self, uv: Uv, spot: &Spot) -> Point {
        if let Some(normal) = spot.normal() {
            return normal;
        }
        for share in [1e-4, 1e-3, 1e-2] {
            let near = [0, 1].map(|k| {
                let [from, to] = self.chart.range[k];
                let ends = from.is_finite() && to.is_finite();
                let at_pole = self.chart.poles.iter().flatten().any(|p| p.0 == k && p.1 == uv[k]);
                if ends && (at_pole || uv[k] <= from || uv[k] >= to) {
                    uv[k] + ((from + to) / 2.0 - uv[k]) * share
                } else if at_pole {
                    uv[k] + share
                } else {
                    uv[k]
                }
            });
            if let Some(normal) = self.eval(near).normal() {
                return normal;
            }
        }
        [0.0; 3]
    }

    /// The place of the point closest to `p`. `hint` is a place close to it,
    /// as of the point before on an edge.
    pub fn locate(&mut self, p: Point, hint: Option<Uv>) -> Uv {
        match self.surface {
            Surface::Plane(frame) => {
                let [x, y, _] = frame.local(p);
                return [x, y];
            }
            Surface::Cylinder { frame, .. } => {
                let [x, y, z] = frame.local(p);
                return [y.atan2(x), z];
            }
            Surface::Cone { frame, radius, slope } => {
                let [x, y, z] = frame.local(p);
                let r = x.hypot(y);
                let place = |r: f64| ((r - radius) * slope + z) / (1.0 + slope * slope);
                let off = |r: f64| (r - radius - z * slope).abs();
                // Beyond the tip the radius is negative.
                return if off(-r) < off(r) { [(-y).atan2(-x), place(-r)] } else { [y.atan2(x), place(r)] };
            }
            Surface::Sphere { frame, .. } => {
                let [x, y, z] = frame.local(p);
                return [y.atan2(x), z.atan2(x.hypot(y))];
            }
            Surface::Torus { frame, major, minor } => {
                let [x, y, z] = frame.local(p);
                let r = x.hypot(y);
                if major.abs() <= *minor && ((-r - major).hypot(z) - minor).abs() < ((r - major).hypot(z) - minor).abs() {
                    return [(-y).atan2(-x), z.atan2(-r - major)];
                }
                return [y.atan2(x), z.atan2(r - major)];
            }
            Surface::Custom(surface) => {
                if let Some(uv) = surface.locate(p) {
                    return uv;
                }
            }
            _ => {}
        }
        let mut best = ([0.0; 2], f64::INFINITY);
        if let Some(hint) = hint {
            best = self.closest(p, hint);
            // Edges of a file are off their faces by about the same all along,
            // often by more than `near`; a wrong place is much further off.
            let last = std::mem::replace(&mut self.off, best.1);
            if best.1 <= self.near || best.1 <= (2.0 * last + self.near).min(20.0 * self.near) {
                return best.0;
            }
        }
        for start in self.starts(p) {
            let found = self.closest(p, start);
            if found.1 < best.1 {
                best = found;
            }
            if best.1 <= self.near * 0.1 {
                return best.0;
            }
        }
        if best.1 > self.near && matches!(self.surface, Surface::Nurbs(_)) {
            for start in self.nearest_samples(p, |q| distance(p, q)) {
                let found = self.closest(p, start);
                if found.1 < best.1 {
                    best = found;
                }
            }
        }
        self.off = best.1;
        best.0
    }

    fn starts(&mut self, p: Point) -> Vec<Uv> {
        match self.surface {
            Surface::Nurbs(surface) => surface.near(p).into_iter().flatten().collect(),
            Surface::Extrusion { direction, .. } => {
                let d = *direction;
                let square = dot(d, d).max(1e-300);
                let off = |q: Point| {
                    let w = sub(p, q);
                    length(along(w, d, -dot(w, d) / square))
                };
                let place = |[u, _]: Uv| [u, dot(sub(p, self.surface.eval(u, 0.0).point), d) / square];
                self.nearest_samples(p, off).into_iter().map(place).collect()
            }
            Surface::Revolution { origin, axis, .. } => {
                let (origin, axis) = (*origin, *axis);
                let place = |q: Point| {
                    let d = sub(q, origin);
                    [length(flat(d, axis)), dot(d, axis)]
                };
                let at = place(p);
                let off = |q: Point| {
                    let b = place(q);
                    (at[0] - b[0]).hypot(at[1] - b[1])
                };
                let turn = |[_, v]: Uv| {
                    let [from, to] = [self.surface.eval(0.0, v).point, p].map(|q| flat(sub(q, origin), axis));
                    [dot(cross(from, to), axis).atan2(dot(from, to)), v]
                };
                self.nearest_samples(p, off).into_iter().map(turn).collect()
            }
            _ => self.nearest_samples(p, |q| distance(p, q)),
        }
    }

    /// The samples that are closer than those around them, best first. A
    /// search from any other sample would only end at one of these.
    fn nearest_samples(&mut self, p: Point, off: impl Fn(Point) -> f64) -> Vec<Uv> {
        if self.samples.is_empty() {
            (self.samples, self.row) = self.sampled(p);
        }
        let row = self.row;
        let away: Vec<f64> = self.samples.iter().map(|s| off(s.1)).collect();
        let mut best: Vec<(f64, Uv)> = Vec::with_capacity(MOST_STARTS + 1);
        for (i, at) in away.iter().enumerate() {
            let (u, v) = (i / row, i % row);
            let closer = |other: Option<usize>| other.and_then(|k| away.get(k)).is_some_and(|d| d < at);
            let is_least = !closer((v > 0).then(|| i - 1))
                && !closer((v + 1 < row).then_some(i + 1))
                && !closer((u > 0).then(|| i - row))
                && !closer(Some(i + row));
            if is_least && (best.len() < MOST_STARTS || *at < best[MOST_STARTS - 1].0) {
                best.insert(best.partition_point(|b| b.0 <= *at), (*at, self.samples[i].0));
                best.truncate(MOST_STARTS);
            }
        }
        best.into_iter().map(|b| b.1).collect()
    }

    /// Points all over the surface, and how many of them have the same U.
    fn sampled(&self, p: Point) -> (Vec<(Uv, Point)>, usize) {
        // Along an extrusion and around an axis one sample is enough.
        let (single, most) = match self.surface {
            Surface::Extrusion { .. } => (1, 96),
            Surface::Revolution { .. } => (0, 96),
            _ => (2, 24),
        };
        let mut lines: [Vec<f64>; 2] = Default::default();
        for (k, line) in lines.iter_mut().enumerate() {
            if k == single {
                line.push(0.0);
                continue;
            }
            let [mut from, mut to] = self.chart.range[k];
            if !(from.is_finite() && to.is_finite()) {
                // A curve without ends: look where the point is.
                let t = match self.surface {
                    Surface::Extrusion { curve, .. } | Surface::Revolution { curve, .. } => curve.parameter(p),
                    _ => 0.0,
                };
                [from, to] = [t - 1.0, t + 1.0];
            }
            let mut ends = vec![from];
            if let Surface::Nurbs(s) = self.surface {
                s.breaks(k, from, to, 100, &mut ends);
            }
            ends.push(to);
            let spans = ends.len() - 1;
            let parts = (most / spans).max(if spans > 50 { 1 } else { 2 });
            for w in ends.windows(2) {
                line.extend((0..parts).map(|i| w[0] + (w[1] - w[0]) * i as f64 / parts as f64));
            }
            line.push(to);
            // At a pole no way is better than another, so there a search does
            // not find the right one.
            for pole in self.chart.poles.iter().flatten().filter(|pole| pole.0 == k) {
                let width = to - from;
                line.iter_mut().filter(|t| **t == pole.1).for_each(|t| *t += if *t == from { width * 0.01 } else { width * -0.01 });
            }
        }
        let [us, vs] = &lines;
        (us.iter().flat_map(|u| vs.iter().map(|v| ([*u, *v], self.surface.eval(*u, *v).point))).collect(), vs.len())
    }

    /// Newton's method: the closest place near `start`, and how far it is off.
    fn closest(&self, p: Point, start: Uv) -> (Uv, f64) {
        let mut uv = start;
        let mut spot = self.eval(uv);
        let mut off = sub(p, spot.point);
        let mut away = length(off);
        for _ in 0..30 {
            let (uu, vv, uv_) = (dot(spot.du, spot.du), dot(spot.dv, spot.dv), dot(spot.du, spot.dv));
            let (ru, rv) = (dot(spot.du, off), dot(spot.dv, off));
            let det = uu * vv - uv_ * uv_;
            let only = |rest: f64, square: f64| if square > 0.0 { rest / square } else { 0.0 };
            let mut step = if det > 1e-12 * uu * vv {
                [(ru * vv - rv * uv_) / det, (rv * uu - ru * uv_) / det]
            } else {
                [only(ru, uu), only(rv, vv)]
            };
            // At an end of the range only the other direction is left.
            for k in 0..2 {
                let [from, to] = self.chart.range[k];
                if self.chart.period[k] == 0.0 && (uv[k] <= from && step[k] < 0.0 || uv[k] >= to && step[k] > 0.0) {
                    step = if k == 0 { [0.0, only(rv, vv)] } else { [only(ru, uu), 0.0] };
                }
            }
            let way = add(scale(spot.du, step[0]), scale(spot.dv, step[1]));
            if dot(way, way) <= (self.near * 1e-3).powi(2) {
                break;
            }
            let mut better = false;
            for _ in 0..6 {
                let mut next = [uv[0] + step[0], uv[1] + step[1]];
                for k in 0..2 {
                    if self.chart.period[k] == 0.0 {
                        next[k] = next[k].clamp(self.chart.range[k][0], self.chart.range[k][1]);
                    }
                }
                let there = self.eval(next);
                let o = sub(p, there.point);
                let now = length(o);
                if now < away {
                    better = away - now > 1e-9 * away + 1e-12;
                    (uv, spot, off, away) = (next, there, o, now);
                    break;
                }
                step = [step[0] / 4.0, step[1] / 4.0];
            }
            if !better {
                break;
            }
        }
        (uv, away)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nurbs::NurbsCurve;

    fn frame() -> Frame {
        Frame::new([1.0, 2.0, 3.0], [0.2, 0.3, 1.0], [1.0, 0.0, 0.0])
    }

    fn profile() -> Curve {
        let points = vec![[4.0, 2.0, 3.0], [6.0, 2.0, 5.0], [3.0, 2.0, 7.0], [5.0, 2.0, 9.0]];
        Curve::Nurbs(NurbsCurve::new(3, vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0], points, None).unwrap())
    }

    fn patch() -> NurbsSurface {
        let points = (0..20).map(|i| {
            let (u, v) = (f64::from(i / 5), f64::from(i % 5));
            [u, v, (u * 1.3).sin() + (v * 0.9).cos()]
        });
        let u = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let v = vec![0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 3.0, 3.0];
        NurbsSurface::new([3, 2], [u, v], points.collect(), None).unwrap()
    }

    fn all() -> Vec<Surface> {
        let f = frame();
        let far = Frame { origin: [0.0, 30.0, 0.0], ..f };
        vec![
            Surface::Plane(f),
            Surface::Cylinder { frame: f, radius: 2.0 },
            Surface::Cone { frame: f, radius: 2.0, slope: 0.5 },
            Surface::Sphere { frame: f, radius: 2.0 },
            Surface::Torus { frame: f, major: 5.0, minor: 2.0 },
            Surface::Nurbs(patch()),
            Surface::Extrusion { curve: Box::new(profile()), direction: [0.0, 2.0, 1.0] },
            Surface::Revolution { curve: Box::new(profile()), origin: [1.0, 2.0, 3.0], axis: [0.0, 0.0, 1.0] },
            Surface::Ruled(Box::new([profile(), Curve::circle(far, 3.0)])),
            Surface::Offset { basis: Box::new(Surface::Nurbs(patch())), distance: 0.1 },
        ]
    }

    #[test]
    fn slopes_and_places_belong_together() {
        for (i, surface) in all().iter().enumerate() {
            let mut finder = Finder::new(surface, 1e-6);
            for uv in [[0.2, 0.3], [0.7, 0.1], [0.4, 0.8]] {
                let spot = finder.eval(uv);
                let h = 1e-5;
                for (k, slope) in [spot.du, spot.dv].into_iter().enumerate() {
                    let mut ends = [uv, uv];
                    ends[0][k] -= h;
                    ends[1][k] += h;
                    let near = scale(sub(finder.eval(ends[1]).point, finder.eval(ends[0]).point), 0.5 / h);
                    assert!(distance(near, slope) < 1e-2 * length(slope).max(0.1), "{i} {uv:?} {near:?} {slope:?}");
                }
                let found = finder.locate(spot.point, None);
                assert!(distance(finder.eval(found).point, spot.point) < 1e-5, "{i} {uv:?} {found:?}");
            }
        }
    }

    #[test]
    fn simple_surfaces_keep_their_front() {
        let line = |a: Point, b: Point| Curve::Line { origin: a, direction: sub(b, a) };
        let z = [0.0, 0.0, 1.0];
        let circle = |normal: Point| Curve::circle(Frame::new([5.0, 0.0, 1.0], normal, [1.0, 0.0, 0.0]), 2.0);
        let around = |curve| Surface::Revolution { curve: Box::new(curve), origin: [0.0; 3], axis: z };
        let pulled = |curve, direction| Surface::Extrusion { curve: Box::new(curve), direction };
        for case in 0..8 {
            let build = || match case {
                0 => around(line([3.0, 0.0, 0.0], [3.0, 0.0, 2.0])),
                1 => around(line([3.0, 0.0, 2.0], [4.0, 0.0, 0.0])),
                2 => around(circle([0.0, 1.0, 0.0])),
                3 => around(circle([0.0, -1.0, 0.0])),
                4 => pulled(line([3.0, 0.0, 0.0], [4.0, 1.0, 2.0]), [0.0, 1.0, 0.0]),
                5 => pulled(circle(z), [0.0, 0.0, 2.0]),
                6 => pulled(circle(z), [0.0, 0.0, -2.0]),
                _ => Surface::Offset { basis: Box::new(around(line([3.0, 0.0, 2.0], [4.0, 0.0, 0.0]))), distance: 0.5 },
            };
            let (first, (simple, other_side)) = (build(), build().simplified());
            let same_kind = matches!(simple, Surface::Revolution { .. } | Surface::Extrusion { .. } | Surface::Offset { .. });
            assert!(!same_kind, "{case}");
            let mut finder = Finder::new(&simple, 1e-6);
            for uv in [[0.1, 0.2], [2.0, 0.9]] {
                let spot = first.eval(uv[0], uv[1]);
                let place = finder.locate(spot.point, None);
                let same = finder.eval(place);
                assert!(distance(same.point, spot.point) < 1e-9, "{case}");
                let side = dot(same.normal().unwrap(), spot.normal().unwrap());
                assert!((side - if other_side { -1.0 } else { 1.0 }).abs() < 1e-6, "{case} {side}");
            }
        }
    }
}
