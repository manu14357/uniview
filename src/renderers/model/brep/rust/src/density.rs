//! How many triangles a surface needs where.

use crate::curve::{Curve, Limits};
use crate::math::{cross, distance, dot, length as length3, sub, Uv};
use crate::surface::{Finder, Surface};

/// Turns U or V into a number that grows by one for each step that the
/// surface needs, so that triangles of good shape there are no larger than
/// the limits allow.
#[derive(Debug, Clone)]
pub(crate) enum Ruler {
    Even { start: f64, per_unit: f64 },
    /// Parameters and the numbers they stand for; both grow.
    Table(Vec<[f64; 2]>),
}

impl Ruler {
    fn over([from, to]: [f64; 2], steps: f64) -> Self {
        let width = to - from;
        Self::Even { start: from, per_unit: if width > 0.0 { steps / width } else { 1.0 } }
    }

    pub fn measure(&self, value: f64) -> f64 {
        match self {
            Self::Even { start, per_unit } => (value - start) * per_unit,
            Self::Table(table) => convert(table, value, 0),
        }
    }

    /// The parameter that a number stands for.
    pub fn back(&self, number: f64) -> f64 {
        match self {
            Self::Even { start, per_unit } => start + number / per_unit,
            Self::Table(table) => convert(table, number, 1),
        }
    }
}

/// Goes from column `from` of a table to the other one, also past its ends.
fn convert(table: &[[f64; 2]], value: f64, from: usize) -> f64 {
    let i = table[1..table.len() - 1].partition_point(|row| row[from] <= value);
    let (a, b) = (table[i], table[i + 1]);
    a[1 - from] + (value - a[from]) * (b[1 - from] - a[1 - from]) / (b[from] - a[from])
}

/// Rulers for both directions, and how many steps the part of the surface
/// between `low` and `high` takes in each.
pub(crate) struct Density {
    pub rulers: [Ruler; 2],
    pub steps: [f64; 2],
}

impl Density {
    pub fn measure(&self, uv: Uv) -> Uv {
        [self.rulers[0].measure(uv[0]), self.rulers[1].measure(uv[1])]
    }

    pub fn back(&self, at: Uv) -> Uv {
        [self.rulers[0].back(at[0]), self.rulers[1].back(at[1])]
    }

    /// The rulers of rows that are evenly far apart.
    fn even(low: Uv, high: Uv, steps: [f64; 2]) -> Self {
        Self { rulers: [0, 1].map(|k| Ruler::over([low[k], high[k]], steps[k])), steps }
    }

    pub fn new(finder: &Finder, low: Uv, high: Uv, limits: Limits) -> Self {
        let size = [high[0] - low[0], high[1] - low[1]];
        let one = |steps: f64| steps.max(1.0);
        match finder.surface {
            Surface::Plane(_) => {
                let most = size[0].max(size[1]).max(1e-300);
                Self::even(low, high, size.map(|s| s / most))
            }
            Surface::Cylinder { radius, .. } => Self::even(low, high, [one(size[0] / limits.step(*radius)), 1.0]),
            Surface::Cone { radius, slope, .. } => {
                let most = (radius + slope * low[1]).abs().max((radius + slope * high[1]).abs());
                let lengths = [size[0] * most, size[1] * slope.hypot(1.0)];
                let bends = [size[0] * slope.abs() / slope.hypot(1.0), 0.0];
                Self::even(low, high, unfolded([one(size[0] / limits.step(most)), 1.0], lengths, bends))
            }
            Surface::Sphere { radius, .. } => Self::even(low, high, size.map(|s| one(s / limits.step(*radius)))),
            Surface::Torus { major, minor, .. } => {
                let lengths = [size[0] * (major.abs() + minor), size[1] * minor];
                let steps = [size[0] / limits.step(major.abs() + minor), size[1] / limits.step(*minor)].map(one);
                Self::even(low, high, unfolded(steps, lengths, [size[0], 0.0]))
            }
            _ => Self::measured(finder, low, high, limits),
        }
    }

    /// Looks at how the surface bends between rows of points on it.
    fn measured(finder: &Finder, low: Uv, high: Uv, limits: Limits) -> Self {
        // A thread has many knots along and few across, other surfaces many
        // both ways, where fewer do.
        let mut most = [256; 2];
        let mut lines = [0, 1].map(|k| marks(finder.surface, k, low[k], high[k], most[k]));
        while lines[0].len() * lines[1].len() > 2000 {
            let k = usize::from(lines[1].len() > lines[0].len());
            if most[k] <= 16 {
                break;
            }
            most[k] /= 2;
            lines[k] = marks(finder.surface, k, low[k], high[k], most[k]);
        }
        let (nu, nv) = (lines[0].len(), lines[1].len());
        let mut spots = Vec::with_capacity(nu * nv);
        for u in &lines[0] {
            for v in &lines[1] {
                let spot = finder.eval([*u, *v]);
                spots.push((spot.point, spot.normal()));
            }
        }
        let (mut lengths, mut bends) = ([0.0f64; 2], [0.0f64; 2]);
        let mut sums = [vec![0.0f64; nu], vec![0.0f64; nv]];
        for k in 0..2 {
            let (along, across) = if k == 0 { (nu, nv) } else { (nv, nu) };
            let mut length = vec![0.0f64; across];
            let mut bend = vec![0.0f64; across];
            for i in 1..along {
                let mut most = 0.0f64;
                for j in 0..across {
                    let at = |i: usize| if k == 0 { i * nv + j } else { j * nv + i };
                    let ((p, n), (q, m)) = (spots[at(i - 1)], spots[at(i)]);
                    let way = distance(p, q);
                    length[j] += way;
                    if let (Some(n), true) = (n, i > 1) {
                        let (back, on) = (sub(p, spots[at(i - 2)].0), sub(q, p));
                        let sizes = length3(back) * length3(on);
                        bend[j] += if sizes > 0.0 { dot(cross(back, on), n).abs() / sizes } else { 0.0 };
                    }
                    if let (Some(n), Some(m)) = (n, m) {
                        let turn = distance(n, m) * 1.02;
                        most = most.max(limits.steps(way, turn));
                    }
                }
                sums[k][i] = sums[k][i - 1] + most;
            }
            lengths[k] = length.into_iter().fold(0.0, f64::max);
            bends[k] = bend.into_iter().fold(0.0, f64::max);
        }
        let one = |steps: f64| steps.max(1.0);
        let totals = [0, 1].map(|k| sums[k][sums[k].len() - 1]);
        if totals[0] <= 1.0 && totals[1] <= 1.0 {
            // As good as flat: what counts is the shape of the triangles.
            let most = lengths[0].max(lengths[1]).max(1e-300);
            return Self::even(low, high, lengths.map(|l| (l / most).max(1e-3)));
        }
        let steps = unfolded(totals.map(one), lengths, bends);
        let rulers = [0, 1].map(|k| {
            let (line, total) = (&lines[k], steps[k]);
            if totals[k] <= 1.0 || line.len() < 3 {
                return Ruler::over([low[k], high[k]], total);
            }
            let finer = total / totals[k];
            let sums: Vec<f64> = sums[k].iter().map(|s| s * finer).collect();
            let (first, width) = (line[0], line[line.len() - 1] - line[0]);
            // A part without any bend still has to get some room.
            let room = 0.1;
            let row = |i: usize| [line[i], sums[i] * (1.0 - room) + total * room * (line[i] - first) / width];
            Ruler::Table((0..line.len()).map(row).collect())
        });
        Self { rulers, steps }
    }
}

/// More steps where rows are so close to each other that a coarse triangle
/// would reach over the next one, as on a narrow ring with a large radius.
/// `bends` tells how much lines along U and V turn within the surface.
fn unfolded(steps: [f64; 2], lengths: [f64; 2], bends: [f64; 2]) -> [f64; 2] {
    [0, 1].map(|k| {
        let apart = lengths[1 - k] / steps[1 - k];
        let bulge = lengths[k] * bends[k] / (8.0 * steps[k] * steps[k]);
        if apart > 0.0 && bulge > 0.3 * apart { steps[k] * (bulge / (0.3 * apart)).sqrt().min(64.0) } else { steps[k] }
    })
}

/// Where to look at a surface along U or V.
/// `most` limits how many of the knots count.
fn marks(surface: &Surface, axis: usize, from: f64, to: f64, most: usize) -> Vec<f64> {
    let mut ends = vec![from];
    let mut parts = 3;
    let mut least = 9;
    match surface {
        Surface::Nurbs(s) => {
            s.breaks(axis, from, to, most, &mut ends);
            parts = s.degrees()[axis].min(3);
            least = if parts == 1 && ends.len() == 1 { 2 } else { 3 * parts };
        }
        Surface::Extrusion { .. } | Surface::Ruled(_) if axis == 1 => (parts, least) = (1, 1),
        Surface::Extrusion { curve, .. } => {
            curve.breaks(from, to, most, &mut ends);
            if matches!(**curve, Curve::Line { .. }) {
                (parts, least) = (1, 1);
            }
        }
        Surface::Revolution { curve, .. } if axis == 1 => curve.breaks(from, to, most, &mut ends),
        _ => {}
    }
    ends.push(to);
    let spans = ends.len() - 1;
    // Between many knots there is not much to see.
    let parts = parts.min(32_usize.div_ceil(spans).max(2)).max(least.div_ceil(spans));
    let mut marks = Vec::with_capacity(spans * parts + 1);
    for w in ends.windows(2) {
        marks.extend((0..parts).map(|i| w[0] + (w[1] - w[0]) * i as f64 / parts as f64));
    }
    marks.push(to);
    marks.dedup();
    marks
}

/// Places between `from` and `to`, without these, at which a line on the
/// surface needs a point.
pub(crate) fn between(finder: &Finder, from: Uv, to: Uv, limits: Limits) -> Vec<Uv> {
    let at = |share: f64| [0, 1].map(|k| from[k] + (to[k] - from[k]) * share);
    let steps = match finder.surface {
        Surface::Plane(_) | Surface::Cylinder { .. } | Surface::Cone { .. } if from[0] == to[0] => 1.0,
        Surface::Torus { minor, .. } if from[0] == to[0] => (to[1] - from[1]).abs() / limits.step(*minor),
        _ => {
            let spots = (0..=24).map(|i| finder.eval(at(f64::from(i) / 24.0))).map(|s| (s.point, s.normal())).collect::<Vec<_>>();
            spots
                .windows(2)
                .map(|w| {
                    let way = distance(w[0].0, w[1].0);
                    let turn = w[0].1.zip(w[1].1).map_or(0.0, |(n, m)| distance(n, m));
                    limits.steps(way, turn)
                })
                .sum()
        }
    };
    let count = steps.ceil().clamp(1.0, 1000.0) as usize;
    (1..count).map(|i| at(i as f64 / count as f64)).collect()
}
