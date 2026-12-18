//! Curves and surfaces of OpenCASCADE as those of the mesher, moved by a
//! location.

use uniview_brep::math::{cross, dot, scale, unit, Frame, Point};
use uniview_brep::{Curve, NurbsCurve, NurbsSurface, Surface};

use crate::occ::{self, Axes, Knots, Matrix};

fn at(m: &Matrix, p: [f64; 3]) -> Point {
    m.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3])
}

fn turned(m: &Matrix, v: [f64; 3]) -> Point {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

/// How much a location makes things larger, and whether it mirrors them.
pub fn size_of(m: &Matrix) -> (f64, bool) {
    let det = dot([m[0][0], m[1][0], m[2][0]], cross([m[0][1], m[1][1], m[2][1]], [m[0][2], m[1][2], m[2][2]]));
    (det.abs().cbrt(), det < 0.0)
}

/// How the (u, v) of a surface of the file become those of the mesher's: V is
/// multiplied, and the front may be the other side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chart {
    pub v: f64,
    /// The mesher's front is the back of the file's surface.
    pub flipped: bool,
    /// Curves in the (u, v) plane can be carried over.
    pub traces: bool,
}

const SAME: Chart = Chart { v: 1.0, flipped: false, traces: true };

pub fn curve(c: &occ::Curve, m: &Matrix) -> Option<Curve> {
    let frame = |a: &Axes| {
        let (x, y) = (turned(m, a.x), turned(m, a.y));
        Frame::new(at(m, a.origin), cross(x, y), x)
    };
    let (size, mirrored) = size_of(m);
    Some(match c {
        occ::Curve::Line { origin, direction } => Curve::Line { origin: at(m, *origin), direction: turned(m, unit(*direction)?) },
        occ::Curve::Ellipse { axes, a, b } => Curve::Ellipse { frame: frame(axes), a: a * size, b: b * size },
        // OpenCASCADE runs a parabola by t / (2 focal) of what the mesher does;
        // the edges find their ends on it.
        occ::Curve::Parabola { axes, focal } => Curve::Parabola { frame: frame(axes), focal: focal * size },
        occ::Curve::Hyperbola { axes, a, b } => Curve::Hyperbola { frame: frame(axes), a: a * size, b: b * size },
        occ::Curve::Spline { knots, poles, weights } => {
            let (flat, extra) = flat_knots(knots, poles.len())?;
            let points = wrapped(poles, extra).map(|p| at(m, *p)).collect();
            let weights: Option<Vec<f64>> = weights.as_ref().map(|w| wrapped(w, extra).copied().collect());
            Curve::Nurbs(NurbsCurve::new(knots.degree, flat, points, weights.as_deref()).ok()?)
        }
        occ::Curve::Offset { basis, distance, normal } => {
            let normal = scale(turned(m, *normal), if mirrored { -1.0 } else { 1.0 });
            Curve::Offset { basis: Box::new(curve(basis, m)?), distance: distance * size, normal }
        }
    })
}

/// A curve of the (u, v) plane of a surface, in the (u, v) of the mesher's.
pub fn trace(c: &occ::Curve, chart: Chart) -> Option<Curve> {
    if !chart.traces {
        return None;
    }
    if chart.v == 1.0 {
        return curve(c, &occ::IDENTITY);
    }
    let m = [[1.0, 0.0, 0.0, 0.0], [0.0, chart.v, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    match c {
        // Circles stay circles only if V keeps its length.
        occ::Curve::Ellipse { .. } | occ::Curve::Hyperbola { .. } | occ::Curve::Offset { .. } if chart.v.abs() != 1.0 => None,
        occ::Curve::Parabola { .. } => None,
        _ => curve(c, &m),
    }
}

/// Knots each as often as it counts, for a spline that does not repeat. A
/// periodic one gets the knots before its first and after its last one, and
/// `extra` of its first poles again at the end.
fn flat_knots(knots: &Knots, poles: usize) -> Option<(Vec<f64>, usize)> {
    let (values, mults, degree) = (&knots.values, &knots.mults, knots.degree);
    if values.len() != mults.len() || values.len() < 2 || degree == 0 {
        return None;
    }
    let total: usize = mults.iter().sum();
    if !knots.periodic {
        let mut flat = Vec::with_capacity(total);
        for (value, mult) in values.iter().zip(mults) {
            flat.extend(std::iter::repeat_n(*value, *mult));
        }
        return Some((flat, 0));
    }
    let n = values.len() - 1;
    let period = values[n] - values[0];
    let before = (degree + 1).checked_sub(mults[0])?;
    if total - mults[n] != poles || before > poles || period <= 0.0 {
        return None;
    }
    let mut flat = Vec::with_capacity(total + 2 * before);
    let mut back = Vec::with_capacity(before);
    for (value, mult) in values[..n].iter().zip(&mults[..n]).rev() {
        back.extend(std::iter::repeat_n(value - period, *mult));
        if back.len() >= before {
            break;
        }
    }
    back.truncate(before);
    flat.extend(back.iter().rev());
    for (value, mult) in values.iter().zip(mults) {
        flat.extend(std::iter::repeat_n(*value, *mult));
    }
    let mut ahead = 0;
    'outer: for (value, mult) in values[1..].iter().zip(&mults[1..]) {
        for _ in 0..*mult {
            if ahead == before {
                break 'outer;
            }
            flat.push(value + period);
            ahead += 1;
        }
    }
    let extra = flat.len().checked_sub(degree + 1 + poles)?;
    (ahead == before && extra <= poles).then_some((flat, extra))
}

fn wrapped<T>(items: &[T], extra: usize) -> impl Iterator<Item = &T> {
    items.iter().chain(&items[..extra.min(items.len())])
}

pub fn surface(s: &occ::Surface, m: &Matrix) -> Option<(Surface, Chart)> {
    let (size, mirrored) = size_of(m);
    let same = (size - 1.0).abs() < 1e-9;
    let chart = Chart { traces: same, ..SAME };
    // Round surfaces whose Y is not Z x X run the other way around; the
    // mesher's frames are right-handed, so their Z and V turn instead.
    let round = |a: &Axes| {
        let (x, y, z) = (turned(m, a.x), turned(m, a.y), turned(m, a.z));
        let right = dot(cross(z, x), y) >= 0.0;
        let frame = Frame::new(at(m, a.origin), if right { z } else { scale(z, -1.0) }, x);
        let chart = Chart { v: if right { 1.0 } else { -1.0 }, flipped: !right, traces: same };
        (frame, chart)
    };
    Some(match s {
        occ::Surface::Plane(a) => {
            let (x, y) = (turned(m, a.x), turned(m, a.y));
            (Surface::Plane(Frame::new(at(m, a.origin), cross(x, y), x)), chart)
        }
        occ::Surface::Cylinder(a, r) => {
            let (frame, chart) = round(a);
            (Surface::Cylinder { frame, radius: r * size }, chart)
        }
        occ::Surface::Cone(a, r, angle) => {
            let (frame, chart) = round(a);
            let (sin, cos) = angle.sin_cos();
            if cos.abs() < 1e-9 {
                return None;
            }
            let slope = sin / cos * chart.v;
            (Surface::Cone { frame, radius: r * size, slope }, Chart { v: chart.v * cos, ..chart })
        }
        occ::Surface::Sphere(a, r) => {
            let (frame, chart) = round(a);
            (Surface::Sphere { frame, radius: r * size }, chart)
        }
        occ::Surface::Torus(a, major, minor) => {
            let (frame, chart) = round(a);
            (Surface::Torus { frame, major: major * size, minor: minor * size }, chart)
        }
        occ::Surface::Extrusion { curve: c, direction } => {
            (Surface::Extrusion { curve: Box::new(curve(c, m)?), direction: turned(m, unit(*direction)?) }, chart)
        }
        occ::Surface::Revolution { curve: c, origin, axis } => {
            let axis = unit(scale(turned(m, *axis), if mirrored { -1.0 } else { 1.0 }))?;
            (Surface::Revolution { curve: Box::new(curve(c, m)?), origin: at(m, *origin), axis }, chart)
        }
        occ::Surface::Spline { u, v, poles, weights } => {
            let count_v = v_count(u, v, poles.len())?;
            let count_u = poles.len() / count_v;
            let (ku, extra_u) = flat_knots(u, count_u)?;
            let (kv, extra_v) = flat_knots(v, count_v)?;
            let index = |iu: usize, iv: usize| (iu % count_u) * count_v + iv % count_v;
            let rows = (0..count_u + extra_u).flat_map(|iu| (0..count_v + extra_v).map(move |iv| index(iu, iv)));
            let points = rows.clone().map(|i| at(m, poles[i])).collect();
            let weights: Option<Vec<f64>> = weights.as_ref().map(|w| rows.map(|i| w[i]).collect());
            let surface = NurbsSurface::new([u.degree, v.degree], [ku, kv], points, weights.as_deref()).ok()?;
            (Surface::Nurbs(surface), chart)
        }
        occ::Surface::Trimmed { basis, range } => {
            let (basis, chart) = surface(basis, m)?;
            let [v0, v1] = range[1].map(|v| v * chart.v);
            (Surface::Trimmed { basis: Box::new(basis), range: [range[0], [v0.min(v1), v0.max(v1)]] }, chart)
        }
        occ::Surface::Offset { basis, distance } => {
            let (basis, chart) = surface(basis, m)?;
            let distance = distance * size * if chart.flipped { -1.0 } else { 1.0 };
            (Surface::Offset { basis: Box::new(basis), distance }, chart)
        }
    })
}

/// The number of poles along V, from the knots of both directions.
fn v_count(u: &Knots, v: &Knots, poles: usize) -> Option<usize> {
    let count = |k: &Knots| {
        let sum: usize = k.mults.iter().sum();
        if k.periodic {
            sum.checked_sub(*k.mults.last()?)
        } else {
            sum.checked_sub(k.degree + 1)
        }
    };
    let (nu, nv) = (count(u)?, count(v)?);
    (nu > 0 && nv > 0 && nu.checked_mul(nv) == Some(poles)).then_some(nv)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle_spline() -> occ::Curve {
        // A periodic quadratic through the four corners of a square, as
        // OpenCASCADE writes it: knots 0..4 once each, poles not repeated.
        let poles = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]];
        let knots = Knots { degree: 2, periodic: true, values: vec![0.0, 1.0, 2.0, 3.0, 4.0], mults: vec![1; 5] };
        occ::Curve::Spline { knots, poles, weights: None }
    }

    #[test]
    fn unrolls_periodic_splines() {
        let Some(Curve::Nurbs(spline)) = curve(&circle_spline(), &occ::IDENTITY) else { panic!() };
        assert_eq!(spline.range(), [0.0, 4.0]);
        // A closed curve: the same point at both ends.
        let (a, b) = (spline.eval(0.0).0, spline.eval(4.0).0);
        assert!(uniview_brep::math::distance(a, b) < 1e-12);
        // Halfway between two poles, as a uniform quadratic is.
        let mid = spline.eval(2.0).0;
        assert!(uniview_brep::math::distance(mid, [-0.5, -0.5, 0.0]) < 1e-12, "{mid:?}");
    }

    #[test]
    fn keeps_parameters_of_left_handed_cylinders() {
        let axes = Axes { origin: [0.0; 3], z: [0.0, 0.0, 1.0], x: [1.0, 0.0, 0.0], y: [0.0, -1.0, 0.0] };
        let (s, chart) = surface(&occ::Surface::Cylinder(axes, 2.0), &occ::IDENTITY).unwrap();
        assert!(chart.flipped && chart.v == -1.0);
        // The file's (u, v) = (pi / 2, 3) is at y = -2, z = 3.
        let p = s.eval(std::f64::consts::FRAC_PI_2, 3.0 * chart.v).point;
        assert!(uniview_brep::math::distance(p, [0.0, -2.0, 3.0]) < 1e-12);
    }
}
