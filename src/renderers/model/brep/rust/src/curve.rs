//! Curves, and the few points of them that are drawn.

use std::f64::consts::TAU;
use std::rc::Rc;

use crate::math::{add, along, angle, distance, dot, length, scale, sub, unit, cross, Frame, Point};
use crate::nurbs::NurbsCurve;
use crate::surface::Surface;

/// A curve of a kind only one format has.
pub trait CustomCurve {
    /// Point and slope at `t`.
    fn eval(&self, t: f64) -> (Point, Point);
    /// The parameters at which the curve starts and ends.
    fn range(&self) -> [f64; 2];
}

/// A curve with the parameter STEP gives it. Angles are in radians.
pub enum Curve {
    /// `origin + t * direction`
    Line { origin: Point, direction: Point },
    /// `a cos t x + b sin t y`; a circle when both are the same.
    Ellipse { frame: Frame, a: f64, b: f64 },
    /// `focal (t² x + 2t y)`
    Parabola { frame: Frame, focal: f64 },
    /// `a cosh t x + b sinh t y`
    Hyperbola { frame: Frame, a: f64, b: f64 },
    Nurbs(NurbsCurve),
    /// Straight lines from point to point; a point's number is its parameter.
    /// For points of a smooth curve see [`NurbsCurve::through`].
    Polyline(Vec<Point>),
    /// Parts of curves one after the other, each from one parameter to
    /// another. Part `i` takes the parameters from `i` to `i + 1`.
    Composite(Vec<(Curve, [f64; 2])>),
    /// `basis` moved by `distance` along its slope crossed with `normal`.
    Offset { basis: Box<Curve>, distance: f64, normal: Point },
    /// A curve in the parameter space of a surface; its X and Y are U and V.
    OnSurface { surface: Rc<Surface>, curve: Box<Curve> },
    Custom(Box<dyn CustomCurve>),
}

/// How close a row of points has to stay to its curve.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Distance between curve and line.
    pub chord: f64,
    /// Turn from one line to the next, in radians.
    pub angle: f64,
}

impl Limits {
    /// The largest step on a circle of this radius.
    pub(crate) fn step(&self, radius: f64) -> f64 {
        let radius = radius.abs();
        if radius <= self.chord {
            return self.angle_for(radius);
        }
        self.angle.min(2.0 * (1.0 - self.chord / radius).clamp(-1.0, 1.0).acos())
    }

    /// A roundness smaller than the chord cannot be seen, so it gets by with
    /// fewer steps.
    fn angle_for(&self, radius: f64) -> f64 {
        if radius >= self.chord { self.angle } else { self.angle * (self.chord / radius.max(1e-300)).min(5.0) }
    }

    /// How many steps it takes to go `way` while turning by `turn`.
    pub(crate) fn steps(&self, way: f64, turn: f64) -> f64 {
        if turn <= 0.0 {
            return 0.0;
        }
        (turn / self.angle_for(way / turn)).max((turn * way / (8.0 * self.chord)).sqrt())
    }
}

/// More than this many points make no edge rounder.
const MOST: usize = 4096;

impl Curve {
    pub fn circle(frame: Frame, radius: f64) -> Self {
        Self::Ellipse { frame, a: radius, b: radius }
    }

    /// Point and slope at `t`.
    pub fn eval(&self, t: f64) -> (Point, Point) {
        match self {
            Self::Line { origin, direction } => (along(*origin, *direction, t), *direction),
            Self::Ellipse { frame, a, b } => {
                let (s, c) = t.sin_cos();
                (frame.at(a * c, b * s, 0.0), frame.direction(-a * s, b * c, 0.0))
            }
            Self::Parabola { frame, focal } => {
                (frame.at(focal * t * t, 2.0 * focal * t, 0.0), frame.direction(2.0 * focal * t, 2.0 * focal, 0.0))
            }
            Self::Hyperbola { frame, a, b } => {
                let (s, c) = (t.sinh(), t.cosh());
                (frame.at(a * c, b * s, 0.0), frame.direction(a * s, b * c, 0.0))
            }
            Self::Nurbs(curve) => {
                let [from, to] = curve.range();
                curve.eval(t.clamp(from, to))
            }
            Self::Polyline(points) => {
                let Some(last) = points.len().checked_sub(2) else {
                    return (points.first().copied().unwrap_or_default(), [0.0; 3]);
                };
                let i = (t.max(0.0) as usize).min(last);
                let way = sub(points[i + 1], points[i]);
                (along(points[i], way, t - i as f64), way)
            }
            Self::Composite(parts) => {
                let Some(last) = parts.len().checked_sub(1) else { return ([0.0; 3], [0.0; 3]) };
                let i = (t.max(0.0) as usize).min(last);
                let (curve, [from, to]) = &parts[i];
                let (point, slope) = curve.eval(from + (to - from) * (t - i as f64));
                (point, scale(slope, to - from))
            }
            Self::Offset { basis, distance, normal } => {
                let side = |t: f64| {
                    let (point, slope) = basis.eval(t);
                    (along(point, unit(cross(slope, *normal)).unwrap_or([0.0; 3]), *distance), slope)
                };
                let (point, slope) = side(t);
                let h = 1e-6 * t.abs().max(1.0);
                let moved = scale(sub(side(t + h).0, side(t - h).0), 0.5 / h);
                (point, if length(moved) > 0.0 { moved } else { slope })
            }
            Self::OnSurface { surface, curve } => {
                let (uv, slope) = curve.eval(t);
                let spot = surface.eval(uv[0], uv[1]);
                (spot.point, add(scale(spot.du, slope[0]), scale(spot.dv, slope[1])))
            }
            Self::Custom(curve) => curve.eval(t),
        }
    }

    pub fn point(&self, t: f64) -> Point {
        self.eval(t).0
    }

    /// First and last parameter. Lines, parabolas and hyperbolas have none.
    pub fn range(&self) -> Option<[f64; 2]> {
        match self {
            Self::Line { .. } | Self::Parabola { .. } | Self::Hyperbola { .. } => None,
            Self::Ellipse { .. } => Some([0.0, TAU]),
            Self::Nurbs(curve) => Some(curve.range()),
            Self::Polyline(points) => Some([0.0, points.len().saturating_sub(1) as f64]),
            Self::Composite(parts) => Some([0.0, parts.len() as f64]),
            Self::Offset { basis, .. } => basis.range(),
            Self::OnSurface { curve, .. } => curve.range(),
            Self::Custom(curve) => Some(curve.range()),
        }
    }

    pub fn is_closed(&self) -> bool {
        match self {
            Self::Line { .. } | Self::Parabola { .. } | Self::Hyperbola { .. } => false,
            Self::Ellipse { .. } => true,
            Self::Nurbs(curve) => curve.is_closed(),
            _ => self.range().is_some_and(|[from, to]| {
                let (a, b, c) = (self.point(from), self.point(to), self.point((from + to) / 2.0));
                distance(a, b) <= 1e-6 * distance(a, c)
            }),
        }
    }

    /// The parameter at which the curve is closest to a point.
    pub fn parameter(&self, p: Point) -> f64 {
        match self {
            Self::Line { origin, direction } => {
                let square = dot(*direction, *direction);
                if square > 0.0 { dot(sub(p, *origin), *direction) / square } else { 0.0 }
            }
            Self::Ellipse { frame, a, b } => {
                let [x, y, _] = frame.local(p);
                let start = (y * a).atan2(x * b);
                if a == b { start } else { self.closest(p, start).0 }
            }
            Self::Parabola { frame, focal } => {
                let y = frame.local(p)[1];
                if *focal == 0.0 { 0.0 } else { y / (2.0 * focal) }
            }
            Self::Hyperbola { frame, b, .. } => {
                let y = frame.local(p)[1];
                if *b == 0.0 { 0.0 } else { (y / b).asinh() }
            }
            Self::Nurbs(curve) => {
                let [from, to] = curve.range();
                let mut best = (from, distance(self.point(from), p));
                let near: f64 = best.1.min(distance(self.point(to), p));
                if near < best.1 {
                    best = (to, near);
                }
                for start in curve.near(p) {
                    if best.1 <= 1e-9 {
                        break;
                    }
                    let found = self.closest(p, start);
                    if found.1 < best.1 {
                        best = found;
                    }
                }
                if best.1 > 1e-3 { self.search(p, best).0 } else { best.0 }
            }
            _ => self.search(p, (0.0, f64::INFINITY)).0,
        }
    }

    /// Looks for the closest point from many places on the curve.
    fn search(&self, p: Point, mut best: (f64, f64)) -> (f64, f64) {
        let [from, to] = self.range().unwrap_or([-1.0, 1.0]);
        let mut starts = vec![from];
        self.breaks(from, to, 64, &mut starts);
        starts.push(to);
        let parts = (64 / starts.len()).clamp(1, 16) as u32;
        let mut tries: Vec<(f64, f64)> = starts
            .windows(2)
            .flat_map(|w| (0..=parts).map(move |i| w[0] + (w[1] - w[0]) * f64::from(i) / f64::from(parts)))
            .map(|t| (t, distance(self.point(t), p)))
            .collect();
        tries.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (t, _) in tries.into_iter().take(4) {
            let found = self.closest(p, t);
            if found.1 < best.1 {
                best = found;
            }
        }
        best
    }

    /// Newton's method: the closest point near `t`, and its distance.
    fn closest(&self, p: Point, start: f64) -> (f64, f64) {
        let range = if matches!(self, Self::Ellipse { .. }) { None } else { self.range() };
        let mut t = start;
        let (mut point, mut slope) = self.eval(t);
        let mut away = distance(point, p);
        for _ in 0..20 {
            let square = dot(slope, slope);
            if square <= 0.0 {
                break;
            }
            let mut step = dot(sub(p, point), slope) / square;
            let mut better = false;
            for _ in 0..6 {
                let next = range.map_or(t + step, |[from, to]| (t + step).clamp(from, to));
                let spot = self.eval(next);
                let now = distance(spot.0, p);
                if now < away {
                    better = away - now > 1e-12 * away;
                    (t, point, slope, away) = (next, spot.0, spot.1, now);
                    break;
                }
                step /= 4.0;
            }
            if !better {
                break;
            }
        }
        (t, away)
    }

    /// Parameters between `from` and `to` where the curve may bend anew.
    pub(crate) fn breaks(&self, from: f64, to: f64, most: usize, out: &mut Vec<f64>) {
        match self {
            Self::Nurbs(curve) => curve.breaks(from, to, most, out),
            Self::Polyline(_) | Self::Composite(_) => {
                let (first, last) = (from.floor() + 1.0, to.ceil());
                let step = ((last - first) / most as f64).ceil().max(1.0);
                let mut at = first;
                while at < last {
                    out.push(at);
                    at += step;
                }
            }
            Self::Offset { basis, .. } => basis.breaks(from, to, most, out),
            Self::OnSurface { curve, .. } => curve.breaks(from, to, most, out),
            _ => {}
        }
    }

    /// Adds points from `from` to `to`, which may be the smaller one, with
    /// both ends and as few as the limits allow. Each comes with its parameter.
    pub fn sample(&self, from: f64, to: f64, limits: Limits, out: &mut Vec<(Point, f64)>) {
        let at = |t: f64| (self.point(t), t);
        match self {
            Self::Line { .. } => out.extend([at(from), at(to)]),
            Self::Nurbs(curve) if curve.is_straight() => out.extend([at(from), at(to)]),
            Self::Ellipse { a, b, .. } if a == b => {
                let steps = ((to - from).abs() / limits.step(*a)).ceil().clamp(1.0, MOST as f64) as usize;
                let part = (to - from) / steps as f64;
                out.extend((0..=steps).map(|i| at(if i == steps { to } else { from + part * i as f64 })));
            }
            Self::Polyline(points) => {
                let (low, high) = (from.min(to), from.max(to));
                let start = out.len();
                out.push(at(low));
                for i in low.floor() as usize + 1..(high.ceil() as usize).min(points.len()) {
                    out.push((points[i], i as f64));
                }
                out.push(at(high));
                thin(out, start, limits);
                if from > to {
                    out[start..].reverse();
                }
            }
            _ => self.sample_by_turn(from, to, limits, out),
        }
    }

    /// Measures how much the curve bends where, and spreads the points by it.
    fn sample_by_turn(&self, from: f64, to: f64, limits: Limits, out: &mut Vec<(Point, f64)>) {
        let (low, high) = (from.min(to), from.max(to));
        let at = |t: f64| (self.point(t), t);
        let mut ends = vec![low];
        self.breaks(low, high, 1024, &mut ends);
        ends.push(high);
        let spans = ends.len() - 1;
        let degree = match self {
            Self::Nurbs(curve) => curve.degree(),
            _ => 3,
        };
        let parts = degree.min(3).max((12 * degree.min(2)).div_ceil(spans).min(24));
        let mut look = Vec::with_capacity(spans * parts + 1);
        look.push(at(low));
        for span in ends.windows(2) {
            look.extend((1..parts).map(|i| at(span[0] + (span[1] - span[0]) * i as f64 / parts as f64)));
            look.push(at(span[1]));
        }
        let bend = |a: Point, b: Point, c: Point| angle(sub(b, a), sub(c, b));
        // Look again where the curve turns too fast for the first points.
        for _ in 0..4 {
            let mut more = Vec::new();
            for (i, w) in look.windows(3).enumerate() {
                let reach = distance(w[0].0, w[1].0).max(distance(w[1].0, w[2].0));
                if reach > limits.chord && bend(w[0].0, w[1].0, w[2].0) > 0.4 {
                    more.extend([i, i + 1]);
                }
            }
            more.dedup();
            if more.is_empty() || look.len() > MOST {
                break;
            }
            let between: Vec<f64> = more.into_iter().map(|i| (look[i].1 + look[i + 1].1) / 2.0).collect();
            look.extend(between.into_iter().map(at));
            look.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        // Points closer together than the tolerance only add noise.
        let whole: f64 = look.windows(2).map(|w| distance(w[0].0, w[1].0)).sum();
        let near = (limits.chord * 0.5).min(whole * 0.02);
        let last = look[look.len() - 1];
        let mut kept = vec![look[0]];
        for point in &look[1..look.len() - 1] {
            if distance(point.0, kept[kept.len() - 1].0) > near {
                kept.push(*point);
            }
        }
        if kept.len() > 1 && distance(last.0, kept[kept.len() - 1].0) <= near {
            kept.pop();
        }
        kept.push(last);
        let start = out.len();
        out.push(look[0]);
        let lengths: Vec<f64> = kept.windows(2).map(|w| distance(w[0].0, w[1].0)).collect();
        let turns: Vec<f64> = kept.windows(3).map(|w| bend(w[0].0, w[1].0, w[2].0)).collect();
        let mut first = 0;
        while first + 1 < kept.len() {
            // Up to the next corner.
            let end = (first + 1..kept.len() - 1).find(|i| turns[i - 1] > 0.7).unwrap_or(kept.len() - 1);
            let mut sums = vec![0.0];
            for i in first..end {
                // Each bend counts half for the piece before and half for the
                // one after; the outer halves of the first and last are guessed.
                let inner = |k: usize| if k > first && k < end { Some(turns[k - 1]) } else { None };
                let (before, after) = (inner(i), inner(i + 1));
                let turn = (before.or(after).unwrap_or(0.0) + after.or(before).unwrap_or(0.0)) / 2.0;
                sums.push(sums[i - first] + limits.steps(lengths[i], turn) + 1e-6);
            }
            let total = sums[sums.len() - 1];
            let count = (total - 0.05).ceil().clamp(1.0, MOST as f64) as usize;
            let mut i = 0;
            for step in 1..count {
                let want = total * step as f64 / count as f64;
                while sums[i + 1] < want {
                    i += 1;
                }
                let share = (want - sums[i]) / (sums[i + 1] - sums[i]);
                let (a, b) = (kept[first + i].1, kept[first + i + 1].1);
                out.push(at(a + (b - a) * share));
            }
            out.push(kept[end]);
            first = end;
        }
        if from > to {
            out[start..].reverse();
        }
    }
}

/// Leaves out points of `points[start..]` without which the line stays within
/// a part of the limits.
fn thin(points: &mut Vec<(Point, f64)>, start: usize, limits: Limits) {
    let all = points.split_off(start);
    let mut from = 0;
    points.push(all[0]);
    while from + 1 < all.len() {
        let mut to = from + 1;
        // Each step is tested against all points it would leave out.
        while to + 1 < all.len() && to - from < 64 {
            let way = sub(all[to + 1].0, all[from].0);
            let square = dot(way, way);
            let fits = square > 0.0
                && (from + 1..=to).all(|i| {
                    let d = sub(all[i].0, all[from].0);
                    length(along(d, way, -dot(d, way) / square)) <= limits.chord * 0.25
                })
                && angle(sub(all[from + 1].0, all[from].0), sub(all[to + 1].0, all[to].0)) <= limits.angle * 0.5;
            if !fits {
                break;
            }
            to += 1;
        }
        points.push(all[to]);
        from = to;
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    const LIMITS: Limits = Limits { chord: 0.01, angle: 0.3 };

    fn sampled(curve: &Curve, from: f64, to: f64) -> Vec<Point> {
        let mut points = Vec::new();
        curve.sample(from, to, LIMITS, &mut points);
        points.into_iter().map(|p| p.0).collect()
    }

    #[test]
    fn a_circle_keeps_both_limits() {
        for radius in [0.02, 1.0, 100.0] {
            let points = sampled(&Curve::circle(Frame::WORLD, radius), 0.0, TAU);
            for p in points.windows(2) {
                assert!(angle(p[0], p[1]) <= 0.3 + 1e-9);
                assert!(radius - length(scale(add(p[0], p[1]), 0.5)) <= 0.01 + 1e-9);
            }
            assert!(points.len() >= 21);
        }
    }

    #[test]
    fn many_pieces_make_no_more_points() {
        // A circle through 400 points, as some programs write a drilled hole.
        let points: Vec<_> = (0..=400).map(|i| (f64::from(i) * TAU / 400.0).sin_cos()).map(|(s, c)| [c, s, 0.0]).collect();
        let curve = Curve::Nurbs(NurbsCurve::through(&points).unwrap());
        let found = sampled(&curve, 0.0, 400.0);
        assert!((21..=24).contains(&found.len()), "{}", found.len());
        assert!(found.iter().all(|p| (length(*p) - 1.0).abs() < 1e-6));
    }

    #[test]
    fn a_smooth_curve_through_few_points_is_round() {
        let points: Vec<_> = (0..=18).map(|i| (f64::from(i) * TAU / 18.0).sin_cos()).map(|(s, c)| [c, s, 0.0]).collect();
        let curve = Curve::Nurbs(NurbsCurve::through(&points).unwrap());
        for i in 0..180 {
            assert!((length(curve.point(f64::from(i) / 10.0)) - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn corners_stay() {
        let curve = Curve::Polyline(vec![[0.0; 3], [5.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 4.0, 0.0]]);
        assert_eq!(sampled(&curve, 0.0, 3.0), [[0.0; 3], [10.0, 0.0, 0.0], [10.0, 4.0, 0.0]]);
        assert_eq!(sampled(&curve, 3.0, 0.0)[0], [10.0, 4.0, 0.0]);
        let parts = vec![
            (Curve::Line { origin: [0.0; 3], direction: [1.0, 0.0, 0.0] }, [0.0, 2.0]),
            (Curve::circle(Frame { origin: [2.0, 1.0, 0.0], ..Frame::WORLD }, 1.0), [-PI / 2.0, PI]),
        ];
        let points = sampled(&Curve::Composite(parts), 0.0, 2.0);
        assert!(points.iter().any(|p| distance(*p, [2.0, 0.0, 0.0]) < 0.2));
        assert!(distance(points[points.len() - 1], [1.0, 1.0, 0.0]) < 1e-9);
    }

    #[test]
    fn finds_parameters_again() {
        let ellipse = Curve::Ellipse { frame: Frame::WORLD, a: 5.0, b: 2.0 };
        let points = (0..9).map(|i| [f64::from(i), f64::from(i % 3) * 2.0, f64::from(i % 2)]).collect();
        let mut knots = vec![0.0; 4];
        knots.extend([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 6.0, 6.0, 6.0]);
        let spline = Curve::Nurbs(NurbsCurve::new(3, knots, points, None).unwrap());
        for i in 0..30 {
            let t = f64::from(i) / 10.0;
            assert!((ellipse.parameter(ellipse.point(t)) - t).abs() < 1e-5, "{t}");
            assert!((spline.parameter(spline.point(t)) - t).abs() < 1e-5, "{t}");
        }
    }
}
