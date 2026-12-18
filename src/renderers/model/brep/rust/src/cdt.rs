//! Delaunay triangles between points and lines of a plane.
//!
//! Points are moved to a grid of whole numbers small enough that the test on
//! which side of a line a point lies is exact in `f64`. Nearly collinear points
//! therefore never lead to triangles that overlap.

use crate::math::Uv;

/// Points lie within `-REACH..=REACH`, the outer corners at twice that.
const REACH: f64 = 16_777_216.0;
const NONE: u32 = u32::MAX;
/// How far inside a circle a point has to be, on the grid.
const DEPTH: f64 = 3.0;

/// Twice the area of a triangle; exact, and positive if it turns left.
fn turn(a: Uv, b: Uv, c: Uv) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether `d` is inside the circle around `a`, `b`, `c` by more than the
/// points were moved to the grid. All points of a round edge are on one circle,
/// and without this each new one would turn the sides between the others.
fn in_circle(a: Uv, b: Uv, c: Uv, d: Uv) -> bool {
    let (ax, ay, bx, by, cx, cy) = (a[0] - d[0], a[1] - d[1], b[0] - d[0], b[1] - d[1], c[0] - d[0], c[1] - d[1]);
    let (aa, bb, cc) = (ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy);
    let (bc, cb, ca, ac, ab, ba) = (bx * cy, cx * by, cx * ay, ax * cy, ax * by, bx * ay);
    let value = aa * (bc - cb) + bb * (ca - ac) + cc * (ab - ba);
    if value <= 0.0 {
        return false;
    }
    let square = |p: Uv, q: Uv| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
    value * value > DEPTH * DEPTH * square(a, b) * square(b, c) * square(c, a)
}

#[derive(Clone, Copy)]
struct Triangle {
    /// Corners, turning left.
    v: [u32; 3],
    /// Triangle across the side opposite each corner.
    n: [u32; 3],
    /// How many lines run along each of these sides: those of the outline in
    /// the lower half of the bits, those of holes in the upper half.
    lines: [u8; 3],
    inside: bool,
}

enum Found {
    In(u32),
    On(u32, usize),
    At(u32),
}

/// A line still to be drawn, and what it adds to the count of its side.
type Line = (u32, u32, u8);

/// A line of the outline.
pub(crate) const OUTLINE: u8 = 1;
/// A line around a hole. A hole may reach over the outline.
pub(crate) const HOLE: u8 = 16;

/// The count of a side with more lines along it. Only whether it is odd
/// matters, so it stays small.
fn count(lines: u8, more: u8) -> u8 {
    let half = |a: u8, b: u8| if a + b > 14 { (a + b) % 2 + 12 } else { a + b };
    half(lines & 15, more & 15) | half(lines >> 4, more >> 4) << 4
}

/// A triangulation. [`Self::reset`] makes it ready for the next one without
/// giving its memory back.
#[derive(Default)]
pub(crate) struct Cdt {
    points: Vec<Uv>,
    /// One of the triangles at each point.
    at: Vec<u32>,
    triangles: Vec<Triangle>,
    last: u32,
    scale: f64,
    center: Uv,
    stack: Vec<u32>,
    crossing: Vec<(u32, u32)>,
    todo: Vec<Line>,
    /// How many times lines cut each other.
    pub cuts: usize,
    /// Work left before lines that cannot be drawn are given up.
    patience: usize,
}

const fn next(i: usize) -> usize {
    (i + 1) % 3
}

const fn last(i: usize) -> usize {
    (i + 2) % 3
}

impl Cdt {
    /// Starts over, for points between `low` and `high`.
    pub fn reset(&mut self, low: Uv, high: Uv) {
        self.points.clear();
        self.at.clear();
        self.triangles.clear();
        self.cuts = 0;
        self.patience = 1_000_000;
        self.last = 0;
        self.center = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
        let size = (high[0] - low[0]).max(high[1] - low[1]) / 2.0;
        self.scale = if size > 0.0 { REACH / size } else { 1.0 };
        let far = REACH * 2.0 - 1.0;
        self.points.extend([[-far, -far], [far, -far], [far, far], [-far, far]]);
        self.at.extend([0, 0, 0, 1]);
        let triangle = |v, n| Triangle { v, n, lines: [0; 3], inside: false };
        self.triangles.push(triangle([0, 1, 2], [NONE, 1, NONE]));
        self.triangles.push(triangle([0, 2, 3], [NONE, NONE, 0]));
    }

    fn to_grid(&self, p: Uv) -> Uv {
        [0, 1].map(|k| ((p[k] - self.center[k]) * self.scale).round().clamp(-REACH, REACH))
    }

    /// How many points there are, with the four outer corners.
    pub fn count(&self) -> usize {
        self.points.len()
    }

    /// Where a point of the grid is in the caller's plane.
    pub fn place(&self, point: u32) -> Uv {
        let p = self.points[point as usize];
        [0, 1].map(|k| p[k] / self.scale + self.center[k])
    }

    fn corners(&self, t: &Triangle) -> [Uv; 3] {
        t.v.map(|v| self.points[v as usize])
    }

    /// The corner of `u` opposite its side to `t`.
    fn facing(&self, u: u32, t: u32) -> Option<usize> {
        self.triangles[u as usize].n.iter().position(|n| *n == t)
    }

    /// Walks to the triangle that holds `p`.
    fn locate(&self, p: Uv) -> Found {
        let mut t = self.last;
        let mut from = NONE;
        for _ in 0..self.triangles.len() * 2 + 16 {
            let triangle = &self.triangles[t as usize];
            let c = self.corners(triangle);
            let mut on = None;
            let mut go = NONE;
            for i in 0..3 {
                let side = turn(c[next(i)], c[last(i)], p);
                if side == 0.0 {
                    on = Some(i);
                } else if side < 0.0 && triangle.n[i] != NONE {
                    go = triangle.n[i];
                    // Straight back only if there is no other way.
                    if go != from {
                        break;
                    }
                }
            }
            if go == NONE {
                return self.within(t, p, on);
            }
            (from, t) = (t, go);
        }
        // Among lines that were forced in, a walk may go round in circles.
        for (t, triangle) in self.triangles.iter().enumerate() {
            let c = self.corners(triangle);
            let sides = [0, 1, 2].map(|i| turn(c[next(i)], c[last(i)], p));
            if sides.iter().all(|s| *s >= 0.0) {
                return self.within(t as u32, p, sides.iter().position(|s| *s == 0.0));
            }
        }
        Found::In(self.last)
    }

    fn within(&self, t: u32, p: Uv, on: Option<usize>) -> Found {
        let triangle = &self.triangles[t as usize];
        match triangle.v.into_iter().find(|v| self.points[*v as usize] == p) {
            Some(v) => Found::At(v),
            None => on.map_or(Found::In(t), |i| Found::On(t, i)),
        }
    }

    fn relink(&mut self, t: u32, old: u32, new: u32) {
        if t != NONE {
            if let Some(side) = self.triangles[t as usize].n.iter_mut().find(|n| **n == old) {
                *side = new;
            }
        }
    }

    /// Adds a point and returns its number, which may be that of a point
    /// already there.
    pub fn insert(&mut self, p: Uv) -> u32 {
        let p = self.to_grid(p);
        self.insert_on_grid(p)
    }

    fn insert_on_grid(&mut self, p: Uv) -> u32 {
        match self.locate(p) {
            Found::At(v) => v,
            Found::In(t) => self.split_triangle(t, p),
            Found::On(t, i) => self.split_side(t, i, p),
        }
    }

    /// Adds a point inside the outline if nothing is closer to it than `away`.
    /// The distance is in the caller's plane.
    pub fn insert_inside(&mut self, p: Uv, away: f64) -> Option<u32> {
        let p = self.to_grid(p);
        let (t, on) = match self.locate(p) {
            Found::In(t) => (t, None),
            Found::On(t, i) => (t, Some(i)),
            Found::At(_) => return None,
        };
        self.last = t;
        let triangle = self.triangles[t as usize];
        if !triangle.inside {
            return None;
        }
        let away = away * self.scale;
        let c = self.corners(&triangle);
        for i in 0..3 {
            if (c[i][0] - p[0]).hypot(c[i][1] - p[1]) < away {
                return None;
            }
            if triangle.lines[i] > 0 {
                let (a, b) = (c[next(i)], c[last(i)]);
                if turn(a, b, p) < away * 0.7 * (b[0] - a[0]).hypot(b[1] - a[1]) {
                    return None;
                }
            }
        }
        Some(match on {
            None => self.split_triangle(t, p),
            Some(i) => self.split_side(t, i, p),
        })
    }

    fn split_triangle(&mut self, t: u32, p: Uv) -> u32 {
        let v = self.points.len() as u32;
        self.points.push(p);
        let old = self.triangles[t as usize];
        let b = self.triangles.len() as u32;
        let c = b + 1;
        let [x, y, z] = old.v;
        let part = |v, n, line| Triangle { v, n, lines: [line, 0, 0], inside: old.inside };
        self.triangles[t as usize] = part([v, y, z], [old.n[0], b, c], old.lines[0]);
        self.triangles.push(part([v, z, x], [old.n[1], c, t], old.lines[1]));
        self.triangles.push(part([v, x, y], [old.n[2], t, b], old.lines[2]));
        self.relink(old.n[1], t, b);
        self.relink(old.n[2], t, c);
        self.at.push(t);
        self.at[x as usize] = b;
        self.at[y as usize] = t;
        self.at[z as usize] = t;
        self.last = t;
        self.settle(&[t, b, c]);
        v
    }

    fn split_side(&mut self, t: u32, i: usize, p: Uv) -> u32 {
        let v = self.points.len() as u32;
        self.points.push(p);
        let old = self.triangles[t as usize];
        let (top, a, b) = (old.v[i], old.v[next(i)], old.v[last(i)]);
        let (u, line) = (old.n[i], old.lines[i]);
        let t2 = self.triangles.len() as u32;
        let u2 = if u == NONE { NONE } else { t2 + 1 };
        // `t` keeps `a` and the new one gets `b`.
        let part = |from: &Triangle, v, n, lines| Triangle { v, n, lines, inside: from.inside };
        self.triangles[t as usize] = part(&old, [v, top, a], [old.n[last(i)], u, t2], [old.lines[last(i)], line, 0]);
        self.triangles.push(part(&old, [v, b, top], [old.n[next(i)], t, u2], [old.lines[next(i)], 0, line]));
        self.relink(old.n[next(i)], t, t2);
        self.at.push(t);
        self.at[a as usize] = t;
        self.at[top as usize] = t;
        self.at[b as usize] = t2;
        if u == NONE {
            self.settle(&[t, t2]);
        } else {
            let other = self.triangles[u as usize];
            let j = other.n.iter().position(|n| *n == t).unwrap_or(0);
            let low = other.v[j];
            // Seen from there `b` comes first, then `a`.
            self.triangles[u as usize] = part(&other, [v, a, low], [other.n[next(j)], u2, t], [other.lines[next(j)], 0, line]);
            self.triangles.push(part(&other, [v, low, b], [other.n[last(j)], t2, u], [other.lines[last(j)], line, 0]));
            self.relink(other.n[last(j)], u, u2);
            self.at[low as usize] = u;
            self.settle(&[t, t2, u, u2]);
        }
        self.last = t;
        v
    }

    /// Turns sides around until no circle around a triangle of the new point
    /// holds another one. The new point is the first corner of these triangles.
    fn settle(&mut self, triangles: &[u32]) {
        self.stack.clear();
        self.stack.extend(triangles);
        while let Some(t) = self.stack.pop() {
            let triangle = self.triangles[t as usize];
            let u = triangle.n[0];
            if u == NONE || triangle.lines[0] > 0 {
                continue;
            }
            let Some(j) = self.facing(u, t) else { continue };
            let [a, b, c] = self.corners(&triangle);
            if in_circle(a, b, c, self.points[self.triangles[u as usize].v[j] as usize]) {
                self.flip(t, 0, u, j);
                self.stack.extend([t, u]);
            }
        }
    }

    /// Replaces the side between `t` (opposite its corner `i`) and `u` by the
    /// other diagonal. Corner `i` comes first in both afterwards.
    fn flip(&mut self, t: u32, i: usize, u: u32, j: usize) {
        let (a, b) = (self.triangles[t as usize], self.triangles[u as usize]);
        let (top, x, y, low) = (a.v[i], a.v[next(i)], a.v[last(i)], b.v[j]);
        // `a` is top, x, y and `b` is low, y, x.
        self.triangles[t as usize] = Triangle {
            v: [top, x, low],
            n: [b.n[next(j)], u, a.n[last(i)]],
            lines: [b.lines[next(j)], 0, a.lines[last(i)]],
            inside: a.inside,
        };
        self.triangles[u as usize] = Triangle {
            v: [top, low, y],
            n: [b.n[last(j)], a.n[next(i)], t],
            lines: [b.lines[last(j)], a.lines[next(i)], 0],
            inside: a.inside,
        };
        self.relink(b.n[next(j)], u, t);
        self.relink(a.n[next(i)], t, u);
        self.at[top as usize] = t;
        self.at[x as usize] = t;
        self.at[low as usize] = t;
        self.at[y as usize] = u;
    }

    /// Calls `each` with the triangles around a point and its corner in them,
    /// until that returns true.
    fn around(&self, v: u32, mut each: impl FnMut(u32, usize) -> bool) {
        let start = self.at[v as usize];
        // Around an outer corner there is no full round: then back the other way.
        for way in [1, 2] {
            let mut t = start;
            for _ in 0..self.triangles.len() {
                let triangle = &self.triangles[t as usize];
                let Some(i) = triangle.v.iter().position(|c| *c == v) else { return };
                if each(t, i) {
                    return;
                }
                t = triangle.n[(i + way) % 3];
                if t == start {
                    return;
                }
                if t == NONE {
                    break;
                }
            }
        }
    }

    /// The triangle and corner opposite the side from `a` to `b`.
    fn side(&self, a: u32, b: u32) -> Option<(u32, usize)> {
        let mut found = None;
        self.around(a, |t, i| {
            let v = self.triangles[t as usize].v;
            if v[next(i)] == b {
                found = Some((t, last(i)));
            } else if v[last(i)] == b {
                found = Some((t, next(i)));
            }
            found.is_some()
        });
        found
    }

    /// `None` takes all lines of a side away.
    fn add_line(&mut self, t: u32, i: usize, more: Option<u8>) {
        let set = |lines: &mut u8| *lines = more.map_or(0, |more| count(*lines, more));
        set(&mut self.triangles[t as usize].lines[i]);
        let u = self.triangles[t as usize].n[i];
        if u != NONE {
            if let Some(j) = self.facing(u, t) {
                set(&mut self.triangles[u as usize].lines[j]);
            }
        }
    }

    /// Makes the straight line between two points a side of triangles. `kind`
    /// is [`OUTLINE`] or [`HOLE`]. False if that was given up.
    pub fn line(&mut self, a: u32, b: u32, kind: u8) -> bool {
        let mut todo = std::mem::take(&mut self.todo);
        todo.clear();
        todo.push((a, b, kind));
        let mut done = true;
        while let (Some((a, b, kind)), true) = (todo.pop(), done) {
            if a == b {
                continue;
            }
            if let Some((t, i)) = self.side(a, b) {
                self.add_line(t, i, Some(kind));
                continue;
            }
            done = self.patience > 0 && self.force((a, b, kind), &mut todo);
            self.patience = self.patience.saturating_sub(1);
        }
        self.todo = todo;
        done
    }

    /// Clears the way for a line, or splits it at what is on it.
    fn force(&mut self, (a, b, kind): Line, todo: &mut Vec<Line>) -> bool {
        let (pa, pb) = (self.points[a as usize], self.points[b as usize]);
        let (mut first, mut through) = (None, None);
        self.around(a, |t, i| {
            let v = self.triangles[t as usize].v;
            let (x, y) = (v[next(i)], v[last(i)]);
            let [px, py] = [x, y].map(|v| self.points[v as usize]);
            let (right, left) = (turn(pa, pb, px), turn(pa, pb, py));
            let ahead = |p: Uv| (p[0] - pa[0]) * (pb[0] - pa[0]) + (p[1] - pa[1]) * (pb[1] - pa[1]) > 0.0;
            if right == 0.0 && ahead(px) {
                through = Some(x);
            } else if left == 0.0 && ahead(py) {
                through = Some(y);
            } else if right < 0.0 && left > 0.0 {
                first = Some((t, i));
            }
            through.is_some() || first.is_some()
        });
        if let Some(v) = through {
            todo.extend([(v, b, kind), (a, v, kind)]);
            return true;
        }
        let Some(start) = first else { return false };
        // A point where lines cross lies on neither once it is on the grid;
        // lines that run along each other would cross again and again.
        if self.cuts >= 64 + 2 * (self.points.len() - self.cuts) {
            return false;
        }
        let mut crossing = std::mem::take(&mut self.crossing);
        let done = match self.collect((a, b), start, &mut crossing) {
            None => false,
            Some(Err((t, i))) => {
                self.cut((a, b, kind), t, i, todo);
                true
            }
            Some(Ok(end)) => {
                todo.push((end, b, kind));
                self.clear((a, end, kind), &mut crossing)
            }
        };
        self.crossing = crossing;
        done
    }

    /// Every side that the line from `a` to `b` crosses, up to the first point
    /// on it, which is returned; or a side that is a line itself.
    fn collect(
        &self,
        (a, b): (u32, u32),
        (mut t, mut i): (u32, usize),
        crossing: &mut Vec<(u32, u32)>,
    ) -> Option<Result<u32, (u32, usize)>> {
        let (pa, pb) = (self.points[a as usize], self.points[b as usize]);
        crossing.clear();
        loop {
            let triangle = &self.triangles[t as usize];
            if triangle.lines[i] > 0 {
                return Some(Err((t, i)));
            }
            crossing.push((triangle.v[next(i)], triangle.v[last(i)]));
            let u = triangle.n[i];
            if u == NONE || crossing.len() > self.triangles.len() {
                return None;
            }
            let j = self.facing(u, t)?;
            let tip = self.triangles[u as usize].v[j];
            let side = turn(pa, pb, self.points[tip as usize]);
            if tip == b || side == 0.0 {
                return Some(Ok(tip));
            }
            // Out through the side between the tip and the corner across the line.
            t = u;
            i = if side < 0.0 { last(j) } else { next(j) };
        }
    }

    /// Turns the crossing sides around until none is left.
    fn clear(&mut self, (a, b, kind): Line, crossing: &mut Vec<(u32, u32)>) -> bool {
        let (pa, pb) = (self.points[a as usize], self.points[b as usize]);
        let mut made = Vec::with_capacity(crossing.len());
        let mut left = crossing.len() * crossing.len() * 4 + 64;
        let mut at = 0;
        while at < crossing.len() {
            left -= 1;
            if left == 0 {
                return false;
            }
            let (x, y) = crossing[at];
            at += 1;
            let Some((t, i)) = self.side(x, y) else { continue };
            let triangle = self.triangles[t as usize];
            let u = triangle.n[i];
            if u == NONE {
                continue;
            }
            let Some(j) = self.facing(u, t) else { continue };
            let (top, low) = (triangle.v[i], self.triangles[u as usize].v[j]);
            let [pt, pl, px, py] = [top, low, triangle.v[next(i)], triangle.v[last(i)]].map(|v| self.points[v as usize]);
            // Only a quad without a dent has another diagonal.
            if turn(pt, px, pl) <= 0.0 || turn(pt, pl, py) <= 0.0 {
                crossing.push((x, y));
                continue;
            }
            self.flip(t, i, u, j);
            let apart = (turn(pa, pb, pt) < 0.0) != (turn(pa, pb, pl) < 0.0);
            if apart && ![top, low].iter().any(|v| *v == a || *v == b) {
                crossing.push((top, low));
            } else {
                made.push((top, low));
            }
        }
        let Some((t, i)) = self.side(a, b) else { return false };
        self.add_line(t, i, Some(kind));
        self.tidy(made);
        true
    }

    /// Turns new sides around where that gives better triangles.
    fn tidy(&mut self, mut sides: Vec<(u32, u32)>) {
        let mut left = sides.len() * 8 + 16;
        while let (Some((x, y)), 1..) = (sides.pop(), left) {
            left -= 1;
            let Some((t, i)) = self.side(x, y) else { continue };
            let triangle = self.triangles[t as usize];
            let u = triangle.n[i];
            if triangle.lines[i] > 0 || u == NONE {
                continue;
            }
            let Some(j) = self.facing(u, t) else { continue };
            let low = self.triangles[u as usize].v[j];
            let [a, b, c] = self.corners(&triangle);
            if in_circle(a, b, c, self.points[low as usize]) {
                let [top, q, r] = [i, next(i), last(i)].map(|k| triangle.v[k]);
                self.flip(t, i, u, j);
                sides.extend([(top, q), (top, r), (low, q), (low, r)]);
            }
        }
    }

    /// A line crosses another, opposite corner `i` of `t`: both go through a
    /// new point there.
    fn cut(&mut self, (a, b, kind): Line, t: u32, i: usize, todo: &mut Vec<Line>) {
        self.cuts += 1;
        let triangle = self.triangles[t as usize];
        let (x, y, other) = (triangle.v[next(i)], triangle.v[last(i)], triangle.lines[i]);
        let [pa, pb, px, py] = [a, b, x, y].map(|v| self.points[v as usize]);
        let (s, t_) = (turn(pa, pb, px), turn(pa, pb, py));
        let p = [0, 1].map(|k| (px[k] + (py[k] - px[k]) * s / (s - t_)).round());
        self.add_line(t, i, None);
        let v = self.insert_on_grid(p);
        todo.extend([(v, b, kind), (a, v, kind), (x, v, other), (v, y, other)]);
    }

    /// Finds out what is inside: whoever comes from outside crosses an odd
    /// number of lines of the outline and an even number of those of holes.
    pub fn fill(&mut self) {
        const UNSEEN: u8 = 255;
        let mut crossed = vec![UNSEEN; self.triangles.len()];
        let start = self.at[0];
        crossed[start as usize] = 0;
        self.stack.clear();
        self.stack.push(start);
        while let Some(t) = self.stack.pop() {
            let triangle = &mut self.triangles[t as usize];
            let so_far = crossed[t as usize];
            triangle.inside = so_far == OUTLINE;
            for (n, lines) in triangle.n.into_iter().zip(triangle.lines) {
                if n != NONE && crossed[n as usize] == UNSEEN {
                    crossed[n as usize] = so_far ^ (lines & (OUTLINE | HOLE));
                    self.stack.push(n);
                }
            }
        }
    }

    /// The triangles inside the outline.
    pub fn inside(&self) -> impl Iterator<Item = [u32; 3]> + '_ {
        self.triangles.iter().filter(|t| t.inside).map(|t| t.v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(cdt: &Cdt) {
        for (t, triangle) in cdt.triangles.iter().enumerate() {
            let [a, b, c] = cdt.corners(triangle);
            assert!(turn(a, b, c) > 0.0, "every triangle turns left");
            for i in 0..3 {
                let n = triangle.n[i];
                if n != NONE {
                    let other = &cdt.triangles[n as usize];
                    let j = cdt.facing(n, t as u32).expect("neighbours know each other");
                    assert_eq!((triangle.v[next(i)], triangle.lines[i]), (other.v[last(j)], other.lines[j]));
                }
            }
        }
    }

    fn area(cdt: &Cdt) -> f64 {
        cdt.inside().map(|t| t.map(|v| cdt.place(v))).map(|[a, b, c]| turn(a, b, c) / 2.0).sum()
    }

    fn polygon(cdt: &mut Cdt, points: &[Uv]) {
        let numbers: Vec<u32> = points.iter().map(|p| cdt.insert(*p)).collect();
        for i in 0..numbers.len() {
            assert!(cdt.line(numbers[i], numbers[(i + 1) % numbers.len()], OUTLINE));
        }
    }

    #[test]
    fn a_square_with_a_hole() {
        let mut cdt = Cdt::default();
        cdt.reset([0.0; 2], [10.0; 2]);
        polygon(&mut cdt, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]);
        polygon(&mut cdt, &[[4.0, 4.0], [4.0, 6.0], [6.0, 6.0], [6.0, 4.0]]);
        cdt.fill();
        check(&cdt);
        assert!((area(&cdt) - 96.0).abs() < 1e-4);
        assert!(cdt.insert_inside([5.0, 5.0], 0.1).is_none() && cdt.insert_inside([2.0, 2.0], 0.1).is_some());
        check(&cdt);
        assert!((area(&cdt) - 96.0).abs() < 1e-4);
    }

    #[test]
    fn a_hole_may_reach_over_the_outline() {
        let mut cdt = Cdt::default();
        cdt.reset([0.0; 2], [12.0, 10.0]);
        polygon(&mut cdt, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]);
        let hole: Vec<u32> = [[8.0, 4.0], [8.0, 6.0], [12.0, 6.0], [12.0, 4.0]].iter().map(|p| cdt.insert(*p)).collect();
        for i in 0..4 {
            assert!(cdt.line(hole[i], hole[(i + 1) % 4], HOLE));
        }
        cdt.fill();
        check(&cdt);
        assert!((area(&cdt) - 96.0).abs() < 1e-4);
    }

    #[test]
    fn a_long_comb_needs_lines_that_are_not_there() {
        let mut points = vec![[0.0, 0.0], [100.0, 0.0]];
        for i in (0..50).rev() {
            points.extend([[f64::from(i) * 2.0 + 1.0, 30.0], [f64::from(i) * 2.0 + 0.01, 0.5]]);
        }
        let mut cdt = Cdt::default();
        cdt.reset([0.0; 2], [100.0, 30.0]);
        polygon(&mut cdt, &points);
        cdt.fill();
        check(&cdt);
        let n = points.len();
        let exact: f64 = (0..n).map(|i| turn([0.0; 2], points[i], points[(i + 1) % n]) / 2.0).sum();
        assert!((area(&cdt) - exact).abs() < 1e-2);
        assert_eq!(cdt.cuts, 0);
    }

    #[test]
    fn random_lines_that_cross() {
        let mut seed = 7u64;
        let mut random = move |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        let mut cdt = Cdt::default();
        for round in 0..300 {
            cdt.reset([0.0; 2], [1000.0; 2]);
            // Many of them on the same few lines.
            let size = [4, 30, 1000][round % 3];
            let points: Vec<Uv> = (0..24).map(|_| [0; 2].map(|_| random(size) as f64 * 1000.0 / size as f64)).collect();
            let numbers: Vec<u32> = points.iter().map(|p| cdt.insert(*p)).collect();
            check(&cdt);
            for i in 0..numbers.len() {
                assert!(cdt.line(numbers[i], numbers[(i + 1) % numbers.len()], OUTLINE), "{round}");
                check(&cdt);
            }
            cdt.fill();
            for _ in 0..50 {
                cdt.insert_inside([random(1000) as f64, random(1000) as f64], 1.0);
            }
            check(&cdt);
        }
    }
    #[test]
    fn a_loop_that_runs_back_over_itself_is_given_up() {
        let points: Vec<Uv> = vec![
            [1.657831675362935, 0.2026235705785372],
            [1.9762404045833344, 1.143014040521995],
            [2.0500968274898725, 2.252272642318581],
            [0.726529737202828, 2.2540041821815753],
            [0.7164960307046151, 1.462915033984904],
            [0.0, 0.922682065993069],
            [0.19749281009741174, 0.7558313879551735],
            [1.5316578781766657, 0.22959336211393577],
            [1.3820368261392546, 0.12769100897209168],
            [0.0, 0.5114385614094011],
            [0.0, 0.4010951308345502],
            [0.0, 0.29234154827487707],
            [1.3830082593843493, 0.0],
            [1.6957334502066492, 0.0],
            [0.7763257657401921, 0.14519557965115065],
            [0.0, 0.29039115930229886],
            [1.0796193448514164, 0.14519557965115065],
            [2.1636917136396, 0.0],
            [2.2787843181377263, 0.0],
            [1.1625989848848985, 0.22572308284209303],
            [0.0, 0.451446165684174],
            [1.1625989848848985, 0.22572308284209303],
            [2.2787843181377263, 0.0],
            [1.1625989848848985, 0.285772563138027],
            [0.0, 0.5715451262760431],
            [0.0, 0.6396347290618748],
            [1.1625989848848985, 0.3198173645309409],
            [2.2787843181377263, 0.0],
            [1.1625989848848985, 0.39358418106106474],
            [0.0, 0.7871683621221293],
            [1.1625989848848985, 0.39358418106106474],
            [2.2787843181377263, 0.0],
            [2.2787843181377263, 0.0],
            [1.6734158281434446, 0.2644922269081544],
            [0.8650792197218056, 0.5289844538162953],
            [1.6734158281434446, 0.2644922269081544],
            [2.2787843181377263, 0.0],
        ];
        let mut cdt = Cdt::default();
        cdt.reset([0.0; 2], [2.2787843181377263, 2.2540041821815753]);
        let numbers: Vec<u32> = points.iter().map(|p| cdt.insert(*p)).collect();
        let drawn = (0..numbers.len()).all(|i| cdt.line(numbers[i], numbers[(i + 1) % numbers.len()], OUTLINE));
        assert!(!drawn && cdt.count() < 200);
        check(&cdt);
    }
}
