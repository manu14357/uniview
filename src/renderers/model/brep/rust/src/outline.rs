//! From the loops of a face to closed outlines in the parameter space of its
//! surface.
//!
//! A loop that goes once around a cylinder is no closed line there. Two such
//! loops are joined by a cut, as is one loop with the tip of a cone. A cut is
//! there twice, once at each end of the round, with the same points in space.

use crate::cdt::{HOLE, OUTLINE};
use crate::curve::Limits;
use crate::density::between;
use crate::math::{distance, length, Point, Uv};
use crate::shape::NONE;
use crate::surface::{Finder, Surface};

/// Why a face is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Numbers of the file that make no point.
    Broken,
    /// The loops do not say where the face ends.
    Unbounded,
    /// The loops are not on the surface.
    OffSurface,
    /// The loops run over each other.
    Tangled,
}

/// What joins a corner to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// An edge of the shape, or `NONE` if it is not known which.
    Edge(u32),
    /// A line on the surface that is no edge of the face.
    Open,
    /// A line that is a single point in space.
    Pole,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Corner {
    pub point: Point,
    pub uv: Uv,
    pub next: Side,
}

/// A point of a loop, with its place on the surface if the file tells.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Dot {
    pub point: Point,
    pub hint: Option<Uv>,
    pub edge: u32,
}

pub(crate) struct Outline {
    pub corners: Vec<Corner>,
    /// [`OUTLINE`] or [`HOLE`].
    pub kind: u8,
}

/// A loop in parameter space, and how often it goes around in U and V.
struct Track {
    corners: Vec<Corner>,
    wind: [i32; 2],
}

/// The outlines of a face.
pub(crate) fn outlines(finder: &mut Finder, loops: &[Vec<Dot>], limits: Limits) -> Result<Vec<Outline>, Refusal> {
    let tracks: Vec<Track> = loops.iter().filter_map(|dots| track(finder, dots)).collect();
    if tracks.iter().flat_map(|t| &t.corners).any(|c| !c.uv.iter().all(|v| v.is_finite())) {
        return Err(Refusal::Broken);
    }
    let (rings, mut closed): (Vec<_>, Vec<_>) = tracks.into_iter().partition(|t| t.wind != [0; 2]);
    let period = finder.chart.period;
    if rings.is_empty() && period == [0.0; 2] && !closed.is_empty() {
        return Ok(closed.into_iter().map(|t| Outline { corners: t.corners, kind: OUTLINE }).collect());
    }
    // A line there and back, as along the seam of a ball, bounds nothing.
    closed.retain(|t| {
        let (low, high) = bounds(&t.corners);
        area(&t.corners).abs() > 1e-7 * (high[0] - low[0]) * (high[1] - low[1])
    });
    let mut found = Vec::new();
    if !rings.is_empty() {
        strips(finder, rings, &closed, limits, &mut found)?;
    } else {
        let mut biggest = 0;
        for (i, track) in closed.iter().enumerate() {
            if area(&track.corners).abs() > area(&closed[biggest].corners).abs() {
                biggest = i;
            }
        }
        let endless = (0..2).all(|k| period[k] > 0.0 || finder.chart.poles.iter().flatten().filter(|p| p.0 == k).count() == 2);
        if closed.is_empty() || endless && area(&closed[biggest].corners) < 0.0 {
            found.push(whole(finder, limits)?);
        } else {
            found.push(Outline { corners: closed.swap_remove(biggest).corners, kind: OUTLINE });
            let front = area(&found[0].corners) > 0.0;
            let mut holes = Vec::new();
            for track in closed {
                let apart = (area(&track.corners) > 0.0) == front && !holds(&found[0].corners, &track.corners, period);
                if apart {
                    found.push(Outline { corners: track.corners, kind: OUTLINE });
                } else {
                    holes.push(track);
                }
            }
            closed = holes;
        }
    }
    // A hole may lie one round further than the outline, or across a cut.
    let (mut low, mut high) = bounds(&found[0].corners);
    for outline in &found[1..] {
        let (l, h) = bounds(&outline.corners);
        low = [low[0].min(l[0]), low[1].min(l[1])];
        high = [high[0].max(h[0]), high[1].max(h[1])];
    }
    for hole in &closed {
        let (l, h) = bounds(&hole.corners);
        let turns = |k: usize| {
            if period[k] > 0.0 {
                // At most a few rounds, however odd the numbers are.
                let first = ((low[k] - h[k]) / period[k]).ceil().max(-3.0) as i32;
                first..=((high[k] - l[k]) / period[k]).floor().min(3.0) as i32
            } else {
                0..=0
            }
        };
        for i in turns(0) {
            for j in turns(1) {
                let shift = [f64::from(i) * period[0], f64::from(j) * period[1]];
                let corners = hole.corners.iter().map(|c| moved(c, shift)).collect();
                found.push(Outline { corners, kind: HOLE });
            }
        }
    }
    Ok(found)
}

fn moved(corner: &Corner, by: Uv) -> Corner {
    Corner { uv: [corner.uv[0] + by[0], corner.uv[1] + by[1]], ..*corner }
}

pub(crate) fn bounds(corners: &[Corner]) -> (Uv, Uv) {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for c in corners {
        for k in 0..2 {
            low[k] = low[k].min(c.uv[k]);
            high[k] = high[k].max(c.uv[k]);
        }
    }
    (low, high)
}

/// Positive if the corners turn left.
fn area(corners: &[Corner]) -> f64 {
    let Some(first) = corners.first() else { return 0.0 };
    let d = |c: &Corner| [c.uv[0] - first.uv[0], c.uv[1] - first.uv[1]];
    corners.windows(2).map(|w| (d(&w[0]), d(&w[1]))).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>() / 2.0
}

/// Whether the first corner of `inner` is inside `outer`, in any round.
fn holds(outer: &[Corner], inner: &[Corner], period: [f64; 2]) -> bool {
    let turns = |k: usize| if period[k] > 0.0 { -2..=2 } else { 0..=0 };
    turns(0).any(|i| {
        turns(1).any(|j| {
            let [x, y] = moved(&inner[0], [f64::from(i) * period[0], f64::from(j) * period[1]]).uv;
            let mut odd = false;
            for k in 0..outer.len() {
                let (a, b) = (outer[k].uv, outer[(k + 1) % outer.len()].uv);
                if (a[1] > y) != (b[1] > y) && x < a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) {
                    odd = !odd;
                }
            }
            odd
        })
    })
}

/// Follows a loop on the surface, past the seam and over poles.
fn track(finder: &mut Finder, dots: &[Dot]) -> Option<Track> {
    let (chart, near) = (finder.chart, finder.near);
    let poles: Vec<(usize, f64, Point)> = (chart.poles.iter().flatten())
        .map(|(axis, value)| {
            let mut uv = [0, 1].map(|k| if chart.range[k][0].is_finite() { chart.range[k][0] } else { 0.0 });
            uv[*axis] = *value;
            (*axis, *value, finder.eval(uv).point)
        })
        .collect();
    let pole_at = |p: Point| poles.iter().find(|pole| distance(pole.2, p) <= near);
    let start = dots.iter().position(|d| pole_at(d.point).is_none())?;
    let mut corners: Vec<Corner> = Vec::with_capacity(dots.len() + 4);
    let mut pending = None;
    // Where a path turned back at a pole: it may as well have gone around.
    let mut unsure = None;
    let mut wind = [0; 2];
    for i in 0..=dots.len() {
        let dot = &dots[(start + i) % dots.len()];
        if let Some(pole) = pole_at(dot.point) {
            pending = Some(pole);
            continue;
        }
        let before = corners.last().map(|c| c.uv);
        let mut uv = if i == dots.len() {
            corners[0].uv
        } else {
            match dot.hint {
                Some(hint) if distance(finder.eval(hint).point, dot.point) <= near => hint,
                hint => finder.locate(dot.point, hint.or(before)),
            }
        };
        if let Some(before) = before {
            uv = [0, 1].map(|k| chart.closest(k, uv[k], before[k]));
            if let Some((axis, value, point)) = pending.take() {
                let other = 1 - axis;
                let period = chart.period[other];
                if period > 0.0 {
                    // The face is on the left, so the way over the pole is known.
                    let forward = (*value > before[*axis]) != (*axis == 1);
                    let way = if forward { 1.0 } else { -1.0 };
                    let length = ((uv[other] - before[other]) * way).rem_euclid(period);
                    if length < 1e-6 * period || length > (1.0 - 1e-6) * period {
                        uv[other] = before[other];
                        unsure = Some((corners.len() + 1, other));
                    } else {
                        uv[other] = before[other] + length * way;
                    }
                }
                let mut at = before;
                at[*axis] = *value;
                corners.push(Corner { point: *point, uv: at, next: Side::Pole });
                at[other] = uv[other];
                corners.push(Corner { point: *point, uv: at, next: Side::Edge(NONE) });
            }
            if i == dots.len() {
                for k in 0..2 {
                    if chart.period[k] > 0.0 {
                        wind[k] = ((uv[k] - corners[0].uv[k]) / chart.period[k]).round() as i32;
                    }
                }
                break;
            }
        }
        corners.push(Corner { point: dot.point, uv, next: Side::Edge(dot.edge) });
    }
    if let Some((from, axis)) = unsure.filter(|(_, axis)| wind[*axis] != 0) {
        let back = f64::from(wind[axis]) * chart.period[axis];
        corners[from..].iter_mut().for_each(|c| c.uv[axis] -= back);
        wind[axis] = 0;
    }
    Some(Track { corners, wind })
}

/// A corner on an open line.
fn open(finder: &Finder, uv: Uv) -> Corner {
    Corner { point: finder.eval(uv).point, uv, next: Side::Open }
}

/// The whole surface, from one end to the other.
fn whole(finder: &Finder, limits: Limits) -> Result<Outline, Refusal> {
    let [[u0, u1], [v0, v1]] = finder.chart.range;
    if ![u0, u1, v0, v1].iter().all(|v| v.is_finite()) {
        return Err(Refusal::Unbounded);
    }
    let pole = |axis: usize, value: f64| finder.chart.poles.iter().flatten().any(|p| *p == (axis, value));
    let side = |from: Uv, to: Uv, is_pole: bool| -> Vec<Corner> {
        let mut line = vec![open(finder, from)];
        if is_pole {
            line.extend((1..24).map(|i| [0, 1].map(|k| from[k] + (to[k] - from[k]) * f64::from(i) / 24.0)).map(|uv| open(finder, uv)));
            let point = line[0].point;
            line.iter_mut().for_each(|c| (c.next, c.point) = (Side::Pole, point));
        } else {
            line.extend(between(finder, from, to, limits).into_iter().map(|uv| open(finder, uv)));
        }
        line
    };
    // Opposite sides have the same points, in case they meet in space.
    let mut corners = side([u0, v0], [u1, v0], pole(1, v0));
    corners.extend(side([u1, v0], [u1, v1], pole(0, u1)));
    corners.extend(back(side([u0, v1], [u1, v1], pole(1, v1)), open(finder, [u1, v1])));
    corners.extend(back(side([u0, v0], [u0, v1], pole(0, u0)), open(finder, [u0, v1])));
    Ok(Outline { corners, kind: OUTLINE })
}

/// A line the other way round: from `end`, with its first corner left out.
fn back(line: Vec<Corner>, mut end: Corner) -> Vec<Corner> {
    let mut turned = Vec::with_capacity(line.len());
    for corner in line.into_iter().rev() {
        end.next = corner.next;
        turned.push(end);
        end = corner;
    }
    turned
}

/// The slope of the slimmest cone that is drawn up to its tip: about 3.5 degrees.
const SLIMMEST_TIP: f64 = 0.06;

/// Joins loops that go around.
fn strips(finder: &Finder, rings: Vec<Track>, closed: &[Track], limits: Limits, found: &mut Vec<Outline>) -> Result<(), Refusal> {
    let axis = usize::from(rings[0].wind[0] == 0);
    let other = 1 - axis;
    if rings.iter().any(|r| r.wind[axis].abs() != 1 || r.wind[other] != 0) {
        // Around both ways at once, as a thread on a ring: only with a partner.
        return helix(finder, &rings, limits, found);
    }
    let level = |r: &Ring| r.corners.iter().map(|c| c.uv[other]).sum::<f64>() / r.corners.len() as f64;
    let mut rings: Vec<Ring> = rings.into_iter().map(|r| Ring::new(r, axis)).collect();
    rings.sort_by(|a, b| level(a).total_cmp(&level(b)));
    let period = finder.chart.period[other];
    let count = rings.len();
    if period > 0.0 && count.is_multiple_of(2) {
        // Start with one that has the face on its upper side.
        let first = rings.iter().position(|r| r.up).unwrap_or(0);
        rings.rotate_left(first);
        for pair in rings.chunks(2) {
            let mut shift = [0.0; 2];
            shift[other] = if level(&pair[1]) > level(&pair[0]) { 0.0 } else { period };
            let top = Ring { corners: pair[1].corners.iter().map(|c| moved(c, shift)).collect(), up: pair[1].up };
            found.push(join(finder, &pair[0], &top, axis, closed, limits));
        }
        return Ok(());
    }
    // One that ends at a pole or at an end of the surface is left over.
    let alone = match count % 2 {
        0 => None,
        _ if !rings[0].up || count > 1 && rings[1].up => Some(0),
        _ => Some(count - 1),
    };
    if let Some(i) = alone {
        let ring = rings.remove(i);
        let at = level(&ring);
        let low = ring.corners.iter().map(|c| c.uv[other]).fold(f64::INFINITY, f64::min);
        let high = ring.corners.iter().map(|c| c.uv[other]).fold(f64::NEG_INFINITY, f64::max);
        let chart = &finder.chart;
        let end = |up: bool| {
            let rounds = if period > 0.0 { -1..=1 } else { 0..=0 };
            let poles = chart.poles.iter().flatten().filter(|p| p.0 == other);
            let poles = poles.flat_map(|p| rounds.clone().map(|r| (p.1 + f64::from(r) * period, true)));
            let ends = chart.range[other].into_iter().filter(|e| e.is_finite() && period == 0.0).map(|e| (e, false));
            poles.chain(ends).filter(|e| if up { e.0 > high } else { e.0 < low }).min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
        };
        let (value, is_pole) = end(ring.up).or_else(|| end(!ring.up)).ok_or(Refusal::Unbounded)?;
        // A slightly tapered wall whose other end the file has lost: up to the tip, it would be a long needle.
        if is_pole && matches!(finder.surface, Surface::Cone { slope, .. } if slope.abs() < SLIMMEST_TIP) {
            return Err(Refusal::Unbounded);
        }
        found.push(close(finder, &ring, axis, value, is_pole, closed, limits));
    }
    for pair in rings.chunks(2) {
        found.push(join(finder, &pair[0], &pair[1], axis, closed, limits));
    }
    Ok(())
}

/// A loop that goes around once, turned so that it runs forward.
struct Ring {
    corners: Vec<Corner>,
    /// The face is on the side of larger values.
    up: bool,
}

impl Ring {
    fn new(track: Track, axis: usize) -> Self {
        let forward = track.wind[axis] > 0;
        let mut corners = track.corners;
        if !forward {
            corners.reverse();
            // Each side now belongs to the corner at its other end.
            let sides: Vec<Side> = corners.iter().map(|c| c.next).collect();
            let count = sides.len();
            corners.iter_mut().enumerate().for_each(|(i, c)| c.next = sides[(i + 1) % count]);
        }
        Self { corners, up: forward == (axis == 0) }
    }

    /// Corner `i`, where the numbers go on past the last for the next round.
    fn at(&self, i: usize, axis: usize, period: f64) -> Corner {
        let mut corner = self.corners[i % self.corners.len()];
        corner.uv[axis] += period * (i / self.corners.len()) as f64;
        corner
    }
}

/// The lines that a cut must not cross: the loops inside a strip and the rings
/// themselves, which may go around many times as a thread does.
fn obstacles(closed: &[Track], rings: &[&Ring], axis: usize, period: f64) -> Vec<Vec<Uv>> {
    let inside = closed.iter().map(|t| t.corners.iter().chain(t.corners.first()).map(|c| c.uv).collect());
    inside.chain(rings.iter().map(|r| (0..=r.corners.len()).map(|i| r.at(i, axis, period).uv).collect())).collect()
}

/// How many sides of lines a cut would cross. Those that start or end at one
/// of its ends do not count.
fn crossings(a: Uv, b: Uv, lines: &[Vec<Uv>], period: [f64; 2]) -> usize {
    let turn = |p: Uv, q: Uv, r: Uv| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let size = (a[0] - b[0]).abs() + (a[1] - b[1]).abs();
    let same = |p: Uv, q: Uv| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() <= 1e-9 * size;
    let mut count = 0;
    for side in lines.iter().flat_map(|line| line.windows(2)) {
        // The same side in the round that the cut is in.
        let shift = [0, 1].map(|k| if period[k] > 0.0 { period[k] * ((a[k] - side[0][k]) / period[k]).round() } else { 0.0 });
        let [p, q] = [side[0], side[1]].map(|p| [p[0] + shift[0], p[1] + shift[1]]);
        if same(p, a) || same(p, b) || same(q, a) || same(q, b) {
            continue;
        }
        if (turn(a, b, p) > 0.0) != (turn(a, b, q) > 0.0) && (turn(p, q, a) > 0.0) != (turn(p, q, b) > 0.0) {
            count += 1;
        }
    }
    count
}

/// The first of a few places with the fewest crossings.
fn best_cut<T: Copy>(places: impl Iterator<Item = T>, cost: impl Fn(T) -> usize) -> Option<T> {
    let mut best: Option<(usize, T)> = None;
    for place in places {
        let cost = cost(place);
        if best.is_none_or(|b| cost < b.0) {
            best = Some((cost, place));
        }
        if cost == 0 {
            break;
        }
    }
    best.map(|b| b.1)
}

/// A few numbers below `count`.
fn few(count: usize) -> std::iter::StepBy<std::ops::Range<usize>> {
    (0..count).step_by(count.div_ceil(12).max(1))
}

/// The strip between two rings.
fn join(finder: &Finder, low: &Ring, high: &Ring, axis: usize, closed: &[Track], limits: Limits) -> Outline {
    let period = finder.chart.period[axis];
    // The corner of a ring closest to a place, and how many rounds apart.
    let spot = finder.eval(low.corners[0].uv);
    let size = [length(spot.du), length(spot.dv)];
    let partner = |uv: Uv, ring: &Ring| {
        let rounds = |c: &Corner| ((uv[axis] - c.uv[axis]) / period).round();
        let off = |c: &Corner| {
            let d = moved(c, if axis == 0 { [rounds(c) * period, 0.0] } else { [0.0, rounds(c) * period] }).uv;
            ((d[0] - uv[0]) * size[0]).hypot((d[1] - uv[1]) * size[1])
        };
        let mut best = (f64::INFINITY, 0);
        for (i, corner) in ring.corners.iter().enumerate() {
            let off = off(corner);
            if off < best.0 {
                best = (off, i);
            }
        }
        (best.1, rounds(&ring.corners[best.1]) * period)
    };
    let from_low = few(low.corners.len()).map(|i| {
        let (j, shift) = partner(low.corners[i].uv, high);
        (i, j, shift)
    });
    let from_high = few(high.corners.len()).map(|j| {
        let (i, shift) = partner(high.corners[j].uv, low);
        (i, j, -shift)
    });
    let lines = obstacles(closed, &[low, high], axis, period);
    let (i, j, shift) = best_cut(from_low.chain(from_high), |(i, j, shift)| {
        let mut to = high.corners[j].uv;
        to[axis] += shift;
        crossings(low.corners[i].uv, to, &lines, finder.chart.period)
    })
    .unwrap_or_default();
    let mut round = [0.0; 2];
    round[axis] = period;
    let mut back = [0.0; 2];
    back[axis] = shift;

    let mut corners: Vec<Corner> = (0..=low.corners.len()).map(|k| low.at(i + k, axis, period)).collect();
    let (start, end) = (low.corners[i].uv, moved(&high.corners[j], back).uv);
    corners[low.corners.len()].next = Side::Open;
    let cut: Vec<Corner> = between(finder, start, end, limits).into_iter().map(|uv| open(finder, uv)).collect();
    corners.extend(cut.iter().map(|c| moved(c, round)));
    let upper: Vec<Corner> = (0..=high.corners.len()).map(|k| moved(&high.at(j + k, axis, period), back)).collect();
    for k in (0..upper.len()).rev() {
        corners.push(Corner { next: if k > 0 { upper[k - 1].next } else { Side::Open }, ..upper[k] });
    }
    corners.extend(cut.iter().rev());
    Outline { corners, kind: OUTLINE }
}

/// The part between a ring and an end of the surface.
fn close(finder: &Finder, ring: &Ring, axis: usize, value: f64, is_pole: bool, closed: &[Track], limits: Limits) -> Outline {
    let other = 1 - axis;
    let period = finder.chart.period[axis];
    let end_of = |uv: Uv| {
        let mut uv = uv;
        uv[other] = value;
        uv
    };
    let lines = obstacles(closed, &[ring], axis, period);
    let i = best_cut(few(ring.corners.len()), |i| {
        let from = ring.corners[i].uv;
        crossings(from, end_of(from), &lines, finder.chart.period)
    })
    .unwrap_or_default();
    let mut round = [0.0; 2];
    round[axis] = period;
    let mut corners: Vec<Corner> = (0..=ring.corners.len()).map(|k| ring.at(i + k, axis, period)).collect();
    let count = corners.len();
    corners[count - 1].next = Side::Open;
    let from = corners[0].uv;
    let cut: Vec<Corner> = between(finder, from, end_of(from), limits).into_iter().map(|uv| open(finder, uv)).collect();
    let along: Vec<Uv> = corners.iter().map(|c| end_of(c.uv)).collect();
    corners.extend(cut.iter().map(|c| moved(c, round)));
    if is_pole {
        let point = finder.eval(end_of(from)).point;
        let start = corners.len();
        corners.extend(along.into_iter().rev().map(|uv| Corner { point, uv, next: Side::Pole }));
        // The same place twice is one corner, and there is no way back.
        let mut lowest = f64::INFINITY;
        let mut at = start;
        for k in start..corners.len() {
            if corners[k].uv[axis] < lowest {
                lowest = corners[k].uv[axis];
                corners[at] = corners[k];
                at += 1;
            }
        }
        corners.truncate(at);
    } else {
        let (to, from) = (end_of(from), moved(&open(finder, end_of(from)), round).uv);
        corners.push(open(finder, from));
        corners.extend(between(finder, from, to, limits).into_iter().map(|uv| open(finder, uv)));
        corners.push(open(finder, to));
    }
    if let Some(last) = corners.last_mut() {
        last.next = Side::Open;
    }
    corners.extend(cut.iter().rev());
    Outline { corners, kind: OUTLINE }
}

/// Two loops that go around in both directions at once.
fn helix(finder: &Finder, rings: &[Track], limits: Limits, found: &mut Vec<Outline>) -> Result<(), Refusal> {
    let [a, b] = rings else { return Err(Refusal::Tangled) };
    let opposite = a.wind[0] == -b.wind[0] && a.wind[1] == -b.wind[1];
    if !opposite || a.wind.iter().any(|w| w.abs() > 1) {
        return Err(Refusal::Tangled);
    }
    let period = finder.chart.period;
    let round = [0, 1].map(|k| f64::from(a.wind[k]) * period[k]);
    let start = a.corners[0];
    let near = |c: &Corner| [0, 1].map(|k| c.uv[k] + if period[k] > 0.0 { period[k] * ((start.uv[k] - c.uv[k]) / period[k]).round() } else { 0.0 });
    let off = |c: &Corner| {
        let uv = near(c);
        (uv[0] - start.uv[0]).hypot(uv[1] - start.uv[1])
    };
    let j = (0..b.corners.len()).min_by(|x, y| off(&b.corners[*x]).total_cmp(&off(&b.corners[*y]))).unwrap_or(0);
    let shift = [0, 1].map(|k| near(&b.corners[j])[k] - b.corners[j].uv[k] + round[k]);
    let mut corners = a.corners.clone();
    corners.push(Corner { next: Side::Open, ..moved(&start, round) });
    let cut: Vec<Corner> = between(finder, start.uv, near(&b.corners[j]), limits).into_iter().map(|uv| open(finder, uv)).collect();
    corners.extend(cut.iter().map(|c| moved(c, round)));
    // The other loop runs back on its own.
    for k in 0..=b.corners.len() {
        let again = if j + k >= b.corners.len() { [-round[0], -round[1]] } else { [0.0; 2] };
        let corner = moved(&moved(&b.corners[(j + k) % b.corners.len()], shift), again);
        corners.push(Corner { next: if k == b.corners.len() { Side::Open } else { corner.next }, ..corner });
    }
    corners.extend(cut.iter().rev());
    found.push(Outline { corners, kind: OUTLINE });
    Ok(())
}
