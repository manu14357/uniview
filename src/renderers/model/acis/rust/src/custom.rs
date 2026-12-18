//! Shapes that only ACIS has.

use std::f64::consts::{PI, TAU};

use uniview_brep::math::{add, along, cross, dot, length, scale, sub, unit, Frame, Point, Uv};
use uniview_brep::{Curve, CustomCurve, CustomSurface, Spot};

use crate::stream::{Cursor, Token};

/// A curve from its end to its start, at the parameter `-t`.
pub struct Reversed(pub Curve);

impl CustomCurve for Reversed {
    fn eval(&self, t: f64) -> (Point, Point) {
        let (point, slope) = self.0.eval(-t);
        (point, scale(slope, -1.0))
    }

    fn range(&self) -> [f64; 2] {
        let [from, to] = self.0.range().unwrap_or([0.0, 1.0]);
        [-to, -from]
    }
}

/// A cone around an ellipse. U is the angle, V the height.
pub struct EllipticCone {
    pub frame: Frame,
    pub radius: f64,
    pub ratio: f64,
    /// How much the larger radius grows per height.
    pub slope: f64,
}

impl CustomSurface for EllipticCone {
    fn eval(&self, u: f64, v: f64) -> Spot {
        let (s, c) = u.sin_cos();
        let r = self.radius + v * self.slope;
        let f = &self.frame;
        Spot {
            point: f.at(r * c, r * self.ratio * s, v),
            du: f.direction(-r * s, r * self.ratio * c, 0.0),
            dv: f.direction(self.slope * c, self.slope * self.ratio * s, 1.0),
        }
    }

    fn range(&self) -> [[f64; 2]; 2] {
        [[-PI, PI], [f64::NEG_INFINITY, f64::INFINITY]]
    }

    fn closed(&self) -> [bool; 2] {
        [true, false]
    }

    fn locate(&self, point: Point) -> Option<Uv> {
        let p = self.frame.local(point);
        let side = if self.radius + p[2] * self.slope < 0.0 { -1.0 } else { 1.0 };
        Some([(side * p[1] / self.ratio).atan2(side * p[0]), p[2]])
    }
}

/// One curve moved along another: `a(u) + b(v) - origin`.
pub struct Sum {
    curves: [Curve; 2],
    origin: Point,
    range: [[f64; 2]; 2],
}

impl Sum {
    pub fn new(curves: [Curve; 2], origin: Point) -> Option<Self> {
        let range = [curves[0].range()?, curves[1].range().unwrap_or([f64::NEG_INFINITY, f64::INFINITY])];
        Some(Self { curves, origin, range })
    }
}

impl CustomSurface for Sum {
    fn eval(&self, u: f64, v: f64) -> Spot {
        let ((a, du), (b, dv)) = (self.curves[0].eval(u), self.curves[1].eval(v));
        Spot { point: sub(add(a, b), self.origin), du, dv }
    }

    fn range(&self) -> [[f64; 2]; 2] {
        self.range
    }

    fn closed(&self) -> [bool; 2] {
        [self.curves[0].is_closed(), self.curves[1].is_closed()]
    }
}

/// `center + s (major cos t + minor sin t) + pitch q`, where `q` is the turn
/// `t / 2 pi` and `s = 1 + growth q`.
#[derive(Debug, Clone, PartialEq)]
pub struct Helix {
    pub range: [f64; 2],
    pub center: Point,
    pub major: Point,
    pub minor: Point,
    pub pitch: Point,
    pub growth: f64,
}

impl Helix {
    pub fn read(c: &mut Cursor, versioned: bool) -> Option<Self> {
        if versioned {
            c.take(|token| matches!(token, Token::Int(_)).then_some(()));
        }
        let mut angle = || c.bound().flatten().or_else(|| c.real());
        let range = [angle()?, angle()?];
        let helix = Self { range, center: c.point()?, major: c.point()?, minor: c.point()?, pitch: c.point()?, growth: c.real()? };
        (range[0] < range[1] && length(helix.major) > 0.0 && length(helix.minor) > 0.0).then_some(helix)
    }

    /// The arm from the axis, how it changes, and the place on the axis.
    fn arm(&self, t: f64) -> (Point, Point, Point) {
        let (sin, cos) = t.sin_cos();
        let q = t / TAU;
        let grown = 1.0 + self.growth * q;
        let arm = add(scale(self.major, cos), scale(self.minor, sin));
        let turn = add(scale(self.major, -sin), scale(self.minor, cos));
        let change = add(add(scale(turn, grown), scale(arm, self.growth / TAU)), scale(self.pitch, 1.0 / TAU));
        (scale(arm, grown), change, along(self.center, self.pitch, q))
    }
}

impl CustomCurve for Helix {
    fn eval(&self, t: f64) -> (Point, Point) {
        let (arm, change, at) = self.arm(t);
        (add(at, arm), change)
    }

    fn range(&self) -> [f64; 2] {
        self.range
    }
}

/// The side of a thread: a line or a circle that follows a helix. U runs along
/// the profile, V is the angle of the helix.
pub struct Thread {
    path: Helix,
    range: [[f64; 2]; 2],
    profile: Profile,
}

enum Profile {
    /// Around the path, in the plane of its axis.
    Circle(f64),
    /// Along the arm of the helix, sideways and along its axis.
    Line(Point),
}

impl Thread {
    pub fn read(c: &mut Cursor, circle: bool) -> Option<Self> {
        let mut number = || c.bound().flatten().or_else(|| c.real());
        let range = [[number()?, number()?], [number()?, number()?]];
        if circle {
            c.real()?;
        }
        let path = Helix::read(c, false)?;
        // The axis, then no surfaces and no curves on them.
        c.point()?;
        while c.word().is_some() {}
        let profile = if circle { Profile::Circle(c.real()?) } else { Profile::Line(c.point()?) };
        (range[0][0] < range[0][1] && range[1][0] < range[1][1]).then_some(Self { path, range, profile })
    }

    fn point(&self, u: f64, v: f64) -> Point {
        let (arm, _, at) = self.path.arm(v);
        let axis = unit(cross(self.path.major, self.path.minor)).unwrap_or([0.0, 0.0, 1.0]);
        let on_path = add(at, arm);
        match &self.profile {
            Profile::Circle(radius) => {
                let out = unit(arm).unwrap_or(axis);
                let (sin, cos) = u.sin_cos();
                along(along(on_path, out, radius * cos), axis, radius * sin)
            }
            Profile::Line(way) => {
                // `x` and `y` are shares of the arm, which has the radius as length.
                let (sin, cos) = v.sin_cos();
                let rho = add(scale(self.path.major, cos), scale(self.path.minor, sin));
                let tau = add(scale(self.path.major, -sin), scale(self.path.minor, cos));
                along(along(along(on_path, rho, u * way[0]), tau, u * way[1]), axis, u * way[2])
            }
        }
    }
}

/// Slopes of a surface from points close by.
pub fn slopes(point: impl Fn(f64, f64) -> Point, u: f64, v: f64, range: &[[f64; 2]; 2]) -> Spot {
    let step = range.map(|[from, to]| (to - from) * 1e-5);
    // At the border only what is inside is certain.
    let pair = |x: f64, k: usize| [(x - step[k]).max(range[k][0]), (x + step[k]).min(range[k][1])];
    let ([u0, u1], [v0, v1]) = (pair(u, 0), pair(v, 1));
    let slope = |a: Point, b: Point, way: f64| if way > 0.0 { scale(sub(b, a), 1.0 / way) } else { [0.0; 3] };
    Spot { point: point(u, v), du: slope(point(u0, v), point(u1, v), u1 - u0), dv: slope(point(u, v0), point(u, v1), v1 - v0) }
}

impl CustomSurface for Thread {
    fn eval(&self, u: f64, v: f64) -> Spot {
        slopes(|u, v| self.point(u, v), u, v, &self.range)
    }

    fn range(&self) -> [[f64; 2]; 2] {
        self.range
    }

    /// A long thread has too many turns to search them all for each point.
    fn locate(&self, point: Point) -> Option<Uv> {
        let path = &self.path;
        let (radius, axis) = (length(path.major), unit(cross(path.major, path.minor))?);
        let arm = sub(point, path.center);
        let (x, y) = (dot(arm, path.major) / radius, dot(arm, path.minor) / length(path.minor));
        // The place in the plane of the axis, as it is after no turn, and how
        // far the profile moves in it with each turn.
        let place = [x.hypot(y) - radius, dot(arm, axis)];
        let step = [path.growth * radius, dot(path.pitch, axis)];
        let angle = y.atan2(x) / TAU;
        let after = |turn: f64| [place[0] - step[0] * turn, place[1] - step[1] * turn];
        let [[u0, u1], [v0, v1]] = self.range;
        // The turn to look at first, and for a turn the place along the
        // profile and how far off it is.
        let along_line = |way: &Point, p: Uv| {
            let way = [way[0] * radius, way[2]];
            let u = (p[0] * way[0] + p[1] * way[1]) / (way[0] * way[0] + way[1] * way[1]);
            let inside = u.clamp(u0, u1);
            (u, (p[0] - inside * way[0]).hypot(p[1] - inside * way[1]))
        };
        let first = match &self.profile {
            Profile::Line(way) if way[1].abs() > 1e-6 || way[0].hypot(way[2]) == 0.0 => return None,
            Profile::Line(way) => {
                let middle = (u0 + u1) / 2.0;
                let across = [way[2], -way[0] * radius];
                let speed = across[0] * step[0] + across[1] * step[1];
                if speed.abs() > 1e-3 * across[0].hypot(across[1]) * step[0].hypot(step[1]) {
                    (across[0] * place[0] + across[1] * place[1]) / speed
                } else {
                    (place[1] - middle * way[2]) / step[1]
                }
            }
            Profile::Circle(_) => place[1] / step[1],
        };
        let near = (first - angle).round() + angle;
        let mut best = (f64::INFINITY, [u0, v0]);
        for turn in [near, near - 1.0, near + 1.0] {
            let p = after(turn);
            let (u, off) = match &self.profile {
                Profile::Line(way) => along_line(way, p),
                Profile::Circle(size) => {
                    let u = p[1].atan2(p[0]);
                    (u0 + (u - u0).rem_euclid(TAU), (p[0].hypot(p[1]) - size).abs())
                }
            };
            let v = turn * TAU;
            let off = off + (v0 - v).max(v - v1).max(0.0);
            if off < best.0 {
                best = (off, [u, v]);
            }
        }
        best.0.is_finite().then_some(best.1)
    }
}

