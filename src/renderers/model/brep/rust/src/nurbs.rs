//! B-spline curves and surfaces, with and without weights.

use crate::math::{distance, Point, Uv};
use crate::surface::Spot;
use crate::wire::{fields, Wire};

/// Higher degrees do not occur in practice; a file that states one is broken.
pub const MAX_DEGREE: usize = 25;
const ORDER: usize = MAX_DEGREE + 1;
/// Enough for nearly all files, and faster.
const LOW: usize = 6;

type Pole = [f64; 4];

/// Why numbers do not make a B-spline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadSpline;

/// Control points multiplied by their weights, or with weight 1.
fn poles(points: Vec<Point>, weights: Option<&[f64]>) -> Result<(Vec<Pole>, bool), BadSpline> {
    if points.iter().flatten().any(|c| !c.is_finite()) {
        return Err(BadSpline);
    }
    match weights {
        Some(w) if w.len() != points.len() || w.iter().any(|w| !w.is_finite() || *w <= 0.0) => Err(BadSpline),
        Some(w) if w.iter().any(|v| (*v - w[0]).abs() > 1e-12 * w[0]) => {
            Ok((points.iter().zip(w).map(|(p, w)| [p[0] * w, p[1] * w, p[2] * w, *w]).collect(), true))
        }
        _ => Ok((points.iter().map(|p| [p[0], p[1], p[2], 1.0]).collect(), false)),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Knots {
    degree: usize,
    /// Every knot as often as it counts; `poles + degree + 1` of them.
    values: Vec<f64>,
}

impl Wire for Knots {
    fn put(&self, out: &mut Vec<u8>) {
        (self.degree as u32).put(out);
        self.values.put(out);
    }
    fn get(data: &mut &[u8]) -> Option<Self> {
        Some(Self { degree: u32::get(data)? as usize, values: Wire::get(data)? })
    }
}

impl Knots {
    fn new(degree: usize, values: Vec<f64>, poles: usize) -> Result<Self, BadSpline> {
        let fits = (1..=MAX_DEGREE).contains(&degree) && poles > degree && values.len() == poles + degree + 1;
        if !fits || values.iter().any(|k| !k.is_finite()) || values.windows(2).any(|k| k[0] > k[1]) {
            return Err(BadSpline);
        }
        let knots = Self { degree, values };
        let [from, to] = knots.range();
        if from < to { Ok(knots) } else { Err(BadSpline) }
    }

    fn poles(&self) -> usize {
        self.values.len() - self.degree - 1
    }

    fn range(&self) -> [f64; 2] {
        [self.values[self.degree], self.values[self.poles()]]
    }

    /// The last of the poles that count at `t`.
    fn span(&self, t: f64) -> usize {
        let (low, high) = (self.degree, self.poles());
        let mut span = low + self.values[low + 1..high].partition_point(|k| *k <= t);
        while span > low && self.values[span] == self.values[span + 1] {
            span -= 1;
        }
        span
    }

    /// Weights of the `degree + 1` poles that end with the span's, and those
    /// of the derivative.
    fn basis<const N: usize>(&self, span: usize, t: f64) -> ([f64; N], [f64; N]) {
        let (p, k) = (self.degree.min(N - 1), &self.values[..]);
        let mut n = [0.0; N];
        let mut d = [0.0; N];
        n[0] = 1.0;
        for j in 1..=p {
            let mut saved = 0.0;
            let mut slope = 0.0;
            for r in 0..j {
                let (left, right) = (k[span + 1 + r - j], k[span + 1 + r]);
                let width = right - left;
                let part = if width > 0.0 { n[r] / width } else { 0.0 };
                if j == p {
                    d[r] = p as f64 * (slope - part);
                    slope = part;
                }
                n[r] = saved + (right - t) * part;
                saved = (t - left) * part;
            }
            n[j] = saved;
            if j == p {
                d[p] = p as f64 * slope;
            }
        }
        (n, d)
    }

    /// Where the curve may change its nature, inside `from..to`, at most about
    /// `most` of them.
    fn breaks(&self, from: f64, to: f64, most: usize, out: &mut Vec<f64>) {
        let start = self.values.partition_point(|k| *k <= from);
        let end = self.values.partition_point(|k| *k < to);
        let first = out.len();
        for k in self.values.get(start..end).unwrap_or_default() {
            if out.len() == first || out[out.len() - 1] < *k {
                out.push(*k);
            }
        }
        let found = out.len() - first;
        if found > most {
            let step = found.div_ceil(most);
            let mut at = first;
            for i in (first..out.len()).step_by(step) {
                out[at] = out[i];
                at += 1;
            }
            out.truncate(at);
        }
    }

    /// The parameter at which a pole has the most weight.
    fn greville(&self, pole: usize) -> f64 {
        self.values[pole + 1..=pole + self.degree].iter().sum::<f64>() / self.degree as f64
    }
}

fn over_weight(p: Pole, d: Pole, rational: bool) -> (Point, Point) {
    if !rational {
        return ([p[0], p[1], p[2]], [d[0], d[1], d[2]]);
    }
    let w = 1.0 / p[3];
    let at = [p[0] * w, p[1] * w, p[2] * w];
    (at, [0, 1, 2].map(|k| (d[k] - at[k] * d[3]) * w))
}

#[derive(Debug, Clone, PartialEq)]
pub struct NurbsCurve {
    knots: Knots,
    poles: Vec<Pole>,
    rational: bool,
}

fields!(NurbsCurve { knots, poles, rational });

impl NurbsCurve {
    /// `knots` lists a knot as often as it counts, `points.len() + degree + 1`
    /// in all.
    pub fn new(degree: usize, knots: Vec<f64>, points: Vec<Point>, weights: Option<&[f64]>) -> Result<Self, BadSpline> {
        let knots = Knots::new(degree, knots, points.len())?;
        let (poles, rational) = poles(points, weights)?;
        Ok(Self { knots, poles, rational })
    }

    /// A smooth curve through points, for an intersection that a file gives
    /// as a row of exact points. It keeps corners of more than 40 degrees.
    /// The parameter of a point is its number.
    pub fn through(points: &[Point]) -> Result<Self, BadSpline> {
        if points.len() < 2 {
            return Err(BadSpline);
        }
        let poles = crate::smooth::cubic_through(points);
        let last = points.len() - 1;
        let mut knots = vec![0.0];
        knots.extend((0..=last).flat_map(|i| [i as f64; 3]));
        knots.push(last as f64);
        Self::new(3, knots, poles, None)
    }

    pub fn degree(&self) -> usize {
        self.knots.degree
    }

    pub fn range(&self) -> [f64; 2] {
        self.knots.range()
    }

    /// The first and the last point are the same.
    pub fn is_closed(&self) -> bool {
        let [from, to] = self.range();
        let size = self.poles.iter().map(|p| distance(self.pole(p), self.pole(&self.poles[0]))).fold(0.0, f64::max);
        distance(self.eval(from).0, self.eval(to).0) < size * 1e-6
    }

    fn pole(&self, p: &Pole) -> Point {
        [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
    }

    /// Whether all poles are on one straight line.
    pub fn is_straight(&self) -> bool {
        let first = self.pole(&self.poles[0]);
        let last = self.pole(&self.poles[self.poles.len() - 1]);
        let way = crate::math::sub(last, first);
        let length = crate::math::length(way);
        let mut done = 0.0;
        length > 0.0
            && self.poles.iter().all(|p| {
                let d = crate::math::sub(self.pole(p), first);
                let share = crate::math::dot(d, way) / (length * length);
                let off = crate::math::length(crate::math::along(d, way, -share));
                let on = off <= length * 1e-9 && share >= done - 1e-9 && share < 1.0 + 1e-9;
                done = share;
                on
            })
    }

    pub fn eval(&self, t: f64) -> (Point, Point) {
        let span = self.knots.span(t);
        let (n, d) = self.knots.basis::<ORDER>(span, t);
        let degree = self.knots.degree;
        let mut point = [0.0; 4];
        let mut slope = [0.0; 4];
        for (i, pole) in self.poles[span - degree..=span].iter().enumerate() {
            for k in 0..4 {
                point[k] += pole[k] * n[i];
                slope[k] += pole[k] * d[i];
            }
        }
        over_weight(point, slope, self.rational)
    }

    pub(crate) fn breaks(&self, from: f64, to: f64, most: usize, out: &mut Vec<f64>) {
        self.knots.breaks(from, to, most, out);
    }

    /// Parameters near which the curve may come close to a point, best first.
    pub(crate) fn near(&self, p: Point) -> impl Iterator<Item = f64> + '_ {
        let mut best = [(f64::INFINITY, 0usize); 3];
        for (i, pole) in self.poles.iter().enumerate() {
            let away = distance(self.pole(pole), p);
            if away < best[2].0 {
                best[2] = (away, i);
                best.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
        }
        let [from, to] = self.range();
        best.into_iter().filter(|b| b.0.is_finite()).map(move |b| self.knots.greville(b.1).clamp(from, to))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NurbsSurface {
    u: Knots,
    v: Knots,
    /// Row by row: the poles of one `u` next to each other.
    poles: Vec<Pole>,
    rational: bool,
}

fields!(NurbsSurface { u, v, poles, rational });

impl NurbsSurface {
    /// `points` and `weights` run along V first: `points[iu * count_v + iv]`.
    pub fn new(
        degrees: [usize; 2],
        knots: [Vec<f64>; 2],
        points: Vec<Point>,
        weights: Option<&[f64]>,
    ) -> Result<Self, BadSpline> {
        let [ku, kv] = knots;
        let count = |knots: &[f64], degree: usize| knots.len().checked_sub(degree + 1).ok_or(BadSpline);
        let (nu, nv) = (count(&ku, degrees[0])?, count(&kv, degrees[1])?);
        if nu.checked_mul(nv) != Some(points.len()) {
            return Err(BadSpline);
        }
        let (u, v) = (Knots::new(degrees[0], ku, nu)?, Knots::new(degrees[1], kv, nv)?);
        let (poles, rational) = poles(points, weights)?;
        Ok(Self { u, v, poles, rational })
    }

    pub fn range(&self) -> [[f64; 2]; 2] {
        [self.u.range(), self.v.range()]
    }

    pub(crate) fn degrees(&self) -> [usize; 2] {
        [self.u.degree, self.v.degree]
    }

    fn pole(&self, iu: usize, iv: usize) -> Point {
        let p = &self.poles[iu * self.v.poles() + iv];
        [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
    }

    pub fn eval(&self, u: f64, v: f64) -> Spot {
        if self.u.degree.max(self.v.degree) < LOW {
            self.eval_up_to::<LOW>(u, v)
        } else {
            self.eval_up_to::<ORDER>(u, v)
        }
    }

    fn eval_up_to<const N: usize>(&self, u: f64, v: f64) -> Spot {
        let (su, sv) = (self.u.span(u), self.v.span(v));
        let (nu, du) = self.u.basis::<N>(su, u);
        let (nv, dv) = self.v.basis::<N>(sv, v);
        let (pu, pv, row) = (self.u.degree, self.v.degree, self.v.poles());
        let mut at = [0.0; 4];
        let mut slope_u = [0.0; 4];
        let mut slope_v = [0.0; 4];
        for i in 0..=pu {
            let start = (su - pu + i) * row + sv - pv;
            let mut point = [0.0; 4];
            let mut slope = [0.0; 4];
            for (j, pole) in self.poles[start..=start + pv].iter().enumerate() {
                for k in 0..4 {
                    point[k] += pole[k] * nv[j];
                    slope[k] += pole[k] * dv[j];
                }
            }
            for k in 0..4 {
                at[k] += point[k] * nu[i];
                slope_u[k] += point[k] * du[i];
                slope_v[k] += slope[k] * nu[i];
            }
        }
        let (point, du) = over_weight(at, slope_u, self.rational);
        Spot { point, du, dv: over_weight(at, slope_v, self.rational).1 }
    }

    pub(crate) fn breaks(&self, axis: usize, from: f64, to: f64, most: usize, out: &mut Vec<f64>) {
        [&self.u, &self.v][axis].breaks(from, to, most, out);
    }

    /// Places near which the surface may come close to a point: the poles
    /// closest to it, best first.
    pub(crate) fn near(&self, p: Point) -> [Option<Uv>; 4] {
        let row = self.v.poles();
        let mut best = [(f64::INFINITY, 0usize); 4];
        for (i, pole) in self.poles.iter().enumerate() {
            let d = if self.rational {
                let w = 1.0 / pole[3];
                [pole[0] * w - p[0], pole[1] * w - p[1], pole[2] * w - p[2]]
            } else {
                [pole[0] - p[0], pole[1] - p[1], pole[2] - p[2]]
            };
            let away = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if away < best[3].0 {
                best[3] = (away, i);
                let mut k = 3;
                while k > 0 && best[k].0 < best[k - 1].0 {
                    best.swap(k, k - 1);
                    k -= 1;
                }
            }
        }
        let [ru, rv] = self.range();
        best.map(|(away, i)| {
            away.is_finite().then(|| {
                [self.u.greville(i / row).clamp(ru[0], ru[1]), self.v.greville(i % row).clamp(rv[0], rv[1])]
            })
        })
    }

    fn size(&self) -> f64 {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for p in &self.poles {
            for k in 0..3 {
                low[k] = low[k].min(p[k] / p[3]);
                high[k] = high[k].max(p[k] / p[3]);
            }
        }
        distance(low, high)
    }

    fn runs_to_its_ends(knots: &Knots) -> bool {
        let (k, p) = (&knots.values, knots.degree);
        k[0] == k[p] && k[k.len() - 1] == k[k.len() - 1 - p]
    }

    /// Whether the surface meets itself at the ends of U and of V.
    pub(crate) fn closed(&self) -> [bool; 2] {
        let near = self.size() * 1e-6;
        let (nu, nv) = (self.u.poles(), self.v.poles());
        let [[u0, u1], [v0, v1]] = self.range();
        // Between its ends a closed surface is not a fold of itself.
        let same = |a: Uv, b: Uv| distance(self.eval(a[0], a[1]).point, self.eval(b[0], b[1]).point) <= near;
        let u = if Self::runs_to_its_ends(&self.u) {
            (0..nv).all(|j| distance(self.pole(0, j), self.pole(nu - 1, j)) <= near)
        } else {
            (0..=8).all(|j| {
                let v = v0 + (v1 - v0) * f64::from(j) / 8.0;
                same([u0, v], [u1, v])
            })
        };
        let v = if Self::runs_to_its_ends(&self.v) {
            (0..nu).all(|i| distance(self.pole(i, 0), self.pole(i, nv - 1)) <= near)
        } else {
            (0..=8).all(|i| {
                let u = u0 + (u1 - u0) * f64::from(i) / 8.0;
                same([u, v0], [u, v1])
            })
        };
        [u, v]
    }

    /// Whether the sides `u = first`, `u = last`, `v = first` and `v = last`
    /// are a single point.
    pub(crate) fn pointed(&self) -> [bool; 4] {
        let near = self.size() * 1e-6;
        let (nu, nv) = (self.u.poles(), self.v.poles());
        let at = |i: usize, along_v: bool, n: usize| {
            let pole = |j| if along_v { self.pole(i, j) } else { self.pole(j, i) };
            (1..n).all(|j| distance(pole(0), pole(j)) <= near)
        };
        let ends = [Self::runs_to_its_ends(&self.u), Self::runs_to_its_ends(&self.v)];
        [
            ends[0] && at(0, true, nv),
            ends[0] && at(nu - 1, true, nv),
            ends[1] && at(0, false, nu),
            ends[1] && at(nv - 1, false, nu),
        ]
    }

    /// A plane through all poles, if there is one: a point and its normal on
    /// the side of `du x dv`.
    pub(crate) fn plane(&self) -> Option<(Point, Point)> {
        let [[u0, u1], [v0, v1]] = self.range();
        let spot = self.eval((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let normal = spot.normal()?;
        let near = self.size() * 1e-7;
        let flat = self.poles.iter().all(|p| {
            let d = [0, 1, 2].map(|k| p[k] / p[3] - spot.point[k]);
            crate::math::dot(d, normal).abs() <= near
        });
        flat.then_some((spot.point, normal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quarter() -> NurbsCurve {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let points = vec![[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        NurbsCurve::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], points, Some(&[1.0, half, 1.0])).unwrap()
    }

    #[test]
    fn a_curve_with_weights_is_a_circle() {
        let curve = quarter();
        for i in 0..=10 {
            let t = f64::from(i) / 10.0;
            let (p, d) = curve.eval(t);
            assert!((p[0].hypot(p[1]) - 1.0).abs() < 1e-14);
            assert!((p[0] * d[0] + p[1] * d[1]).abs() < 1e-14, "the slope is along the circle");
        }
        assert_eq!(curve.eval(1.0).0, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn slopes_are_those_of_the_curve() {
        let points = (0..7).map(|i| [f64::from(i), f64::from(i * i % 5), f64::from(i % 3)]).collect();
        let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.5, 4.0, 5.0, 5.0, 5.0, 5.0];
        let curve = NurbsCurve::new(3, knots, points, None).unwrap();
        for i in 1..50 {
            let t = f64::from(i) / 10.0;
            let (a, b) = (curve.eval(t - 1e-6).0, curve.eval(t + 1e-6).0);
            let d = curve.eval(t).1;
            for k in 0..3 {
                assert!(((b[k] - a[k]) / 2e-6 - d[k]).abs() < 1e-4, "{t}");
            }
        }
    }

    #[test]
    fn refuses_numbers_that_make_no_spline() {
        let points = || vec![[0.0; 3], [1.0; 3]];
        assert!(NurbsCurve::new(1, vec![0.0, 0.0, 1.0], points(), None).is_err());
        assert!(NurbsCurve::new(1, vec![0.0, 0.0, 0.0, 0.0], points(), None).is_err());
        assert!(NurbsCurve::new(1, vec![0.0, 1.0, 0.0, 1.0], points(), None).is_err());
        assert!(NurbsCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], points(), Some(&[1.0, 0.0])).is_err());
        assert!(NurbsCurve::new(0, vec![0.0, 0.0, 1.0], points(), None).is_err());
        assert!(NurbsCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], points(), None).is_ok());
    }
}
