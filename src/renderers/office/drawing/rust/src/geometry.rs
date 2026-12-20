//! Points, rectangles, transforms and paths.

use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

pub const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Point {
    pub fn lerp(self, to: Point, t: f32) -> Point {
        point(self.x + (to.x - self.x) * t, self.y + (to.y - self.y) * t)
    }

    pub fn distance(self, to: Point) -> f32 {
        (to.x - self.x).hypot(to.y - self.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    /// The smallest rectangle around both corners, whichever way they lie.
    pub fn around(a: Point, b: Point) -> Self {
        Self::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        point(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    /// Larger by `by` on every side; smaller if it is negative, never below 0.
    pub fn grown(&self, by: f32) -> Self {
        let by = by.max(-self.width.min(self.height) / 2.0);
        Self::new(self.x - by, self.y - by, self.width + 2.0 * by, self.height + 2.0 * by)
    }

    /// What is left after taking these off the sides.
    pub fn inset(&self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        let (width, height) = ((self.width - left - right).max(0.0), (self.height - top - bottom).max(0.0));
        Self::new(self.x + left, self.y + top, width, height)
    }

    pub fn union(&self, other: &Rect) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self::new(x, y, self.right().max(other.right()) - x, self.bottom().max(other.bottom()) - y)
    }

    pub fn corners(&self) -> [Point; 4] {
        let (r, b) = (self.right(), self.bottom());
        [point(self.x, self.y), point(r, self.y), point(r, b), point(self.x, b)]
    }
}

/// A transform in the order of canvas: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Default for Matrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix {
    pub const IDENTITY: Self = Self::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub const fn new(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Self { a, b, c, d, e, f }
    }

    pub const fn translate(x: f32, y: f32) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub const fn scale(x: f32, y: f32) -> Self {
        Self::new(x, 0.0, 0.0, y, 0.0, 0.0)
    }

    /// Clockwise, in degrees. Quarter turns are exact.
    pub fn rotate(degrees: f32) -> Self {
        let (sin, cos) = match degrees.rem_euclid(360.0) {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            270.0 => (-1.0, 0.0),
            other => other.to_radians().sin_cos(),
        };
        Self::new(cos, sin, -sin, cos, 0.0, 0.0)
    }

    /// Turn and mirror something in place, as Office does with shapes.
    pub fn turned(around: Point, degrees: f32, flip_x: bool, flip_y: bool) -> Self {
        let sign = |flip: bool| if flip { -1.0 } else { 1.0 };
        Self::translate(-around.x, -around.y)
            .then(Self::scale(sign(flip_x), sign(flip_y)))
            .then(Self::rotate(degrees))
            .then(Self::translate(around.x, around.y))
    }

    /// Maps the rectangle `from` onto `to`. An empty side keeps its scale.
    pub fn fit(from: Rect, to: Rect) -> Self {
        let scale = |from: f32, to: f32| if from.abs() > f32::EPSILON { to / from } else { 1.0 };
        Self::translate(-from.x, -from.y)
            .then(Self::scale(scale(from.width, to.width), scale(from.height, to.height)))
            .then(Self::translate(to.x, to.y))
    }

    /// First this, then `next`.
    pub fn then(self, next: Self) -> Self {
        let (p, q) = (next, self);
        Self::new(
            p.a * q.a + p.c * q.b,
            p.b * q.a + p.d * q.b,
            p.a * q.c + p.c * q.d,
            p.b * q.c + p.d * q.d,
            p.a * q.e + p.c * q.f + p.e,
            p.b * q.e + p.d * q.f + p.f,
        )
    }

    pub fn apply(&self, p: Point) -> Point {
        point(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }

    /// The rectangle around a transformed rectangle.
    pub fn apply_rect(&self, rect: Rect) -> Rect {
        let corners = rect.corners().map(|corner| self.apply(corner));
        let start = Rect { x: corners[0].x, y: corners[0].y, ..Rect::default() };
        corners[1..].iter().fold(start, |all, p| all.union(&Rect { x: p.x, y: p.y, ..Rect::default() }))
    }

    /// How much lengths grow, on average.
    pub fn mean_scale(&self) -> f32 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    pub fn values(&self) -> [f32; 6] {
        [self.a, self.b, self.c, self.d, self.e, self.f]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

/// An outline made of lines and curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub segments: Vec<Segment>,
}

/// How far the handles of a quarter circle reach.
const QUARTER: f32 = 0.552_284_8;

impl Path {
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.segments.push(Segment::Move(point(x, y)));
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.segments.push(Segment::Line(point(x, y)));
        self
    }

    pub fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) -> &mut Self {
        self.segments.push(Segment::Quad(point(x1, y1), point(x, y)));
        self
    }

    pub fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) -> &mut Self {
        self.segments.push(Segment::Cubic(point(x1, y1), point(x2, y2), point(x, y)));
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.segments.push(Segment::Close);
        self
    }

    /// Where the next segment starts.
    pub fn end(&self) -> Option<Point> {
        match *self.segments.last()? {
            Segment::Move(p) | Segment::Line(p) | Segment::Quad(_, p) | Segment::Cubic(_, _, p) => Some(p),
            Segment::Close => self.segments.iter().rev().find_map(|segment| match segment {
                Segment::Move(p) => Some(*p),
                _ => None,
            }),
        }
    }

    pub fn rect(rect: Rect) -> Self {
        let mut path = Self::default();
        path.add_rect(rect);
        path
    }

    pub fn add_rect(&mut self, rect: Rect) -> &mut Self {
        self.polygon(&rect.corners(), true)
    }

    pub fn polygon(&mut self, points: &[Point], closed: bool) -> &mut Self {
        for (i, p) in points.iter().enumerate() {
            self.segments.push(if i == 0 { Segment::Move(*p) } else { Segment::Line(*p) });
        }
        if closed && !points.is_empty() {
            self.close();
        }
        self
    }

    pub fn ellipse(rect: Rect) -> Self {
        let mut path = Self::default();
        let (center, rx, ry) = (rect.center(), rect.width / 2.0, rect.height / 2.0);
        path.move_to(rect.right(), center.y);
        path.arc(rx, ry, 0.0, 360.0).close();
        path
    }

    pub fn round_rect(rect: Rect, radius: f32) -> Self {
        let r = radius.clamp(0.0, rect.width.min(rect.height).max(0.0) / 2.0);
        if r == 0.0 {
            return Self::rect(rect);
        }
        let (x, y, right, bottom, k) = (rect.x, rect.y, rect.right(), rect.bottom(), r * (1.0 - QUARTER));
        let mut path = Self::default();
        path.move_to(x + r, y)
            .line_to(right - r, y)
            .cubic_to(right - k, y, right, y + k, right, y + r)
            .line_to(right, bottom - r)
            .cubic_to(right, bottom - k, right - k, bottom, right - r, bottom)
            .line_to(x + r, bottom)
            .cubic_to(x + k, bottom, x, bottom - k, x, bottom - r)
            .line_to(x, y + r)
            .cubic_to(x, y + k, x + k, y, x + r, y)
            .close();
        path
    }

    /// Go on along an ellipse with these radii: the end of the path lies on it
    /// at `start` degrees, and the arc covers `sweep` degrees.
    pub fn arc(&mut self, rx: f32, ry: f32, start: f32, sweep: f32) -> &mut Self {
        let Some(from) = self.end() else { return self };
        let (start, sweep) = (start.to_radians(), sweep.clamp(-720.0, 720.0).to_radians());
        let center = point(from.x - rx * start.cos(), from.y - ry * start.sin());
        let steps = (sweep.abs() / (PI / 2.0) - 1e-4).ceil().max(0.0);
        let step = sweep / steps.max(1.0);
        let reach = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..steps as usize {
            let (a, b) = (start + step * i as f32, start + step * (i + 1) as f32);
            let at = |angle: f32, reach: f32| {
                let (sin, cos) = angle.sin_cos();
                point(center.x + rx * (cos - reach * sin), center.y + ry * (sin + reach * cos))
            };
            self.segments.push(Segment::Cubic(at(a, reach), at(b, -reach), at(b, 0.0)));
        }
        self
    }

    pub fn transformed(&self, matrix: &Matrix) -> Self {
        let m = |p: Point| matrix.apply(p);
        let segments = self.segments.iter().map(|segment| match *segment {
            Segment::Move(p) => Segment::Move(m(p)),
            Segment::Line(p) => Segment::Line(m(p)),
            Segment::Quad(a, p) => Segment::Quad(m(a), m(p)),
            Segment::Cubic(a, b, p) => Segment::Cubic(m(a), m(b), m(p)),
            Segment::Close => Segment::Close,
        });
        Self { segments: segments.collect() }
    }

    pub fn extend(&mut self, other: &Path) -> &mut Self {
        self.segments.extend_from_slice(&other.segments);
        self
    }

    /// The rectangle around all points and handles, which is at least the path.
    pub fn bounds(&self) -> Rect {
        let mut low = point(f32::INFINITY, f32::INFINITY);
        let mut high = point(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut add = |p: Point| {
            low = point(low.x.min(p.x), low.y.min(p.y));
            high = point(high.x.max(p.x), high.y.max(p.y));
        };
        for segment in &self.segments {
            match *segment {
                Segment::Move(p) | Segment::Line(p) => add(p),
                Segment::Quad(a, p) => [a, p].into_iter().for_each(&mut add),
                Segment::Cubic(a, b, p) => [a, b, p].into_iter().for_each(&mut add),
                Segment::Close => {}
            }
        }
        if low.x > high.x { Rect::default() } else { Rect::around(low, high) }
    }

    /// The path as lines, each open or closed, for geometry that needs points.
    pub fn flattened(&self) -> Vec<(Vec<Point>, bool)> {
        let mut lines: Vec<(Vec<Point>, bool)> = Vec::new();
        let mut at = Point::default();
        for segment in &self.segments {
            if !matches!(segment, Segment::Move(_)) && lines.last().is_none_or(|(_, closed)| *closed) {
                lines.push((vec![at], false));
            }
            let mut curve = |controls: &[Point]| {
                let Some((line, _)) = lines.last_mut() else { return };
                let length: f32 = controls.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
                let steps = (length / 4.0).sqrt().ceil().clamp(2.0, 64.0) as usize;
                line.extend((1..=steps).map(|i| on_curve(controls, i as f32 / steps as f32)));
            };
            match *segment {
                Segment::Move(p) => {
                    lines.push((vec![p], false));
                    at = p;
                }
                Segment::Line(p) => {
                    curve(&[at, p]);
                    // Straight lines need their end only.
                    if let Some((line, _)) = lines.last_mut() {
                        let start = line.iter().rposition(|q| *q == at).unwrap_or(0);
                        line.truncate(start + 1);
                        line.push(p);
                    }
                    at = p;
                }
                Segment::Quad(a, p) => {
                    curve(&[at, a, p]);
                    at = p;
                }
                Segment::Cubic(a, b, p) => {
                    curve(&[at, a, b, p]);
                    at = p;
                }
                Segment::Close => {
                    if let Some((line, closed)) = lines.last_mut() {
                        *closed = true;
                        at = line[0];
                    }
                }
            }
        }
        lines.retain(|(line, _)| line.len() > 1);
        lines
    }
}

/// De Casteljau: the point at `t` of the curve with these control points.
fn on_curve(controls: &[Point], t: f32) -> Point {
    let mut points = [Point::default(); 4];
    let count = controls.len().min(4);
    points[..count].copy_from_slice(&controls[..count]);
    for left in (1..count).rev() {
        for i in 0..left {
            points[i] = points[i].lerp(points[i + 1], t);
        }
    }
    points[0]
}

/// The direction from `a` to `b` in degrees, 0 to 360.
pub fn direction(a: Point, b: Point) -> f32 {
    (b.y - a.y).atan2(b.x - a.x).rem_euclid(TAU).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        a.distance(b) < 0.01
    }

    #[test]
    fn transforms_combine_in_order() {
        let m = Matrix::scale(2.0, 3.0).then(Matrix::translate(10.0, 0.0)).then(Matrix::rotate(90.0));
        assert!(close(m.apply(point(1.0, 1.0)), point(-3.0, 12.0)));
        assert!((m.mean_scale() - 6f32.sqrt()).abs() < 1e-5);
        let turned = Matrix::turned(point(5.0, 5.0), 90.0, true, false);
        assert!(close(turned.apply(point(0.0, 0.0)), point(10.0, 10.0)));
        let fit = Matrix::fit(Rect::new(10.0, 10.0, 5.0, 0.0), Rect::new(0.0, 0.0, 10.0, 7.0));
        assert!(close(fit.apply(point(15.0, 11.0)), point(10.0, 1.0)));
    }

    #[test]
    fn an_ellipse_is_round() {
        let path = Path::ellipse(Rect::new(0.0, 0.0, 20.0, 20.0));
        assert_eq!(path.segments.len(), 6);
        for (line, closed) in path.flattened() {
            assert!(closed && line.len() > 8);
            assert!(line.iter().all(|p| (p.distance(point(10.0, 10.0)) - 10.0).abs() < 0.02));
        }
    }

    #[test]
    fn an_arc_ends_where_it_should() {
        let mut path = Path::default();
        path.move_to(10.0, 0.0).arc(10.0, 5.0, 0.0, 450.0);
        assert!(close(path.end().unwrap(), point(0.0, 5.0)));
        path.arc(10.0, 5.0, 90.0, -90.0);
        assert!(close(path.end().unwrap(), point(10.0, 0.0)));
        assert!(Path::default().arc(1.0, 1.0, 0.0, 90.0).is_empty());
    }

    #[test]
    fn flattening_keeps_corners_and_parts() {
        let mut path = Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        path.line_to(5.0, 5.0).move_to(1.0, 1.0).line_to(2.0, 2.0);
        let lines = path.flattened();
        assert_eq!(lines.len(), 3);
        assert_eq!((lines[0].0.len(), lines[0].1), (4, true));
        assert_eq!(lines[1].0, [point(0.0, 0.0), point(5.0, 5.0)]);
        assert_eq!(path.bounds(), Rect::new(0.0, 0.0, 10.0, 10.0));
    }

    #[test]
    fn corners_are_never_rounder_than_the_rectangle() {
        let path = Path::round_rect(Rect::new(0.0, 0.0, 10.0, 4.0), 99.0);
        assert_eq!(path.bounds(), Rect::new(0.0, 0.0, 10.0, 4.0));
        assert_eq!(Path::round_rect(Rect::new(0.0, 0.0, 1.0, 1.0), 0.0).segments.len(), 5);
    }

    #[test]
    fn directions_are_clockwise_from_the_right() {
        assert_eq!(direction(point(0.0, 0.0), point(0.0, 1.0)).round(), 90.0);
        assert_eq!(direction(point(0.0, 0.0), point(0.0, -1.0)).round(), 270.0);
    }
}
