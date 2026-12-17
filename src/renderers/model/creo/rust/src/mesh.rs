//! Triangles for the faces of a part.

use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, Triangulation};

use crate::outline::Fineness;
use crate::surface::Shape;
use crate::vector::{add, cross, distance, dot, length, scale, sub, unit, Point};

type Place = [f64; 2];

/// A corner of the border of a face.
#[derive(Clone, Copy)]
pub struct Corner {
    pub point: Point,
    pub place: Place,
}

#[derive(Default)]
pub struct Surface {
    pub points: Vec<Point>,
    pub normals: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// Fills the loops of a face. `None` if they do not enclose anything.
pub fn fill(shape: &Shape, loops: &[Vec<Corner>], flipped: bool, fineness: Fineness) -> Option<Surface> {
    let corners = || loops.iter().flatten();
    let mut range = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for corner in corners() {
        for k in 0..2 {
            range[k] = [range[k][0].min(corner.place[k]), range[k][1].max(corner.place[k])];
        }
    }
    let size = range.map(|[low, high]| high - low);
    if !size.iter().all(|size| size.is_finite() && *size > 0.0) {
        return None;
    }
    let grid = Grid::new(shape, range, fineness);
    let mut flat: Vec<Place> = corners().map(|corner| grid.flatten(corner.place)).collect();
    let mut starts = vec![0];
    for border in loops {
        starts.push(starts[starts.len() - 1] + border.len());
    }
    let simple = if loops.len() == 1 && grid.is_low() { between_sides(&flat) } else { None };
    let mut inner = Vec::new();
    let triangles = match simple {
        Some(triangles) => triangles,
        None => {
            inner = grid.inside(&flat, &starts);
            flat.extend(inner.iter().map(|place| grid.flatten(*place)));
            triangulate(&flat, &starts)
        }
    };
    if triangles.is_empty() {
        return None;
    }
    let places = corners().map(|corner| corner.place).chain(inner.iter().copied());
    let side = if flipped { -1.0 } else { 1.0 };
    let normals = places.map(|place| scale(normal(shape, place, &range), side).map(|c| c as f32)).collect();
    let points = corners().map(|corner| corner.point).chain(inner.iter().map(|[u, v]| shape.at(*u, *v))).collect();
    let triangles = if flipped { triangles.into_iter().map(|[a, b, c]| [a, c, b]).collect() } else { triangles };
    Some(Surface { points, normals, triangles })
}

fn normal(shape: &Shape, place: Place, range: &[[f64; 2]; 2]) -> Point {
    let direct = |[u, v]: Place| {
        if let Some([along_u, along_v]) = shape.slopes(u, v) {
            return unit(cross(along_u, along_v));
        }
        let slope = |k: usize| {
            let [low, high] = range[k];
            let step = (high - low) * 1e-4;
            let (mut from, mut to) = ([u, v], [u, v]);
            from[k] = (from[k] - step).max(low);
            to[k] = (to[k] + step).min(high);
            sub(shape.at(to[0], to[1]), shape.at(from[0], from[1]))
        };
        let (along_u, along_v) = (slope(0), slope(1));
        let normal = cross(along_u, along_v);
        (length(normal) > 1e-9 * length(along_u) * length(along_v)).then(|| unit(normal)).flatten()
    };
    // At the tip of a cone there is none, but there is one close by.
    let inwards = || [0, 1].map(|k| place[k] + (0.5 * (range[k][0] + range[k][1]) - place[k]) * 1e-3);
    direct(place).or_else(|| direct(inwards())).unwrap_or_default()
}

/// Lines across a surface so close together that it is nearly flat in between.
/// Seen with all of them at distance 1, good triangles are about equal-sided.
struct Grid {
    lines: [Vec<f64>; 2],
}

impl Grid {
    fn new(shape: &Shape, range: [[f64; 2]; 2], fineness: Fineness) -> Self {
        let [[u0, u1], [v0, v1]] = range;
        let even = |[low, high]: [f64; 2], step: f64| {
            let pieces = ((high - low) / step).ceil().clamp(1.0, 256.0) as usize;
            (0..=pieces).map(|i| low + (high - low) * i as f64 / pieces as f64).collect::<Vec<_>>()
        };
        let across_v = [0.0, 0.5, 1.0].map(|s| v0 + s * (v1 - v0));
        let across_u = [0.0, 0.25, 0.5, 0.75, 1.0].map(|s| u0 + s * (u1 - u0));
        let lines = match shape {
            Shape::Plane(_) => {
                // Scaled alike in both directions.
                let size = (u1 - u0).max(v1 - v0);
                return Self { lines: [vec![u0, u0 + size], vec![v0, v0 + size]] };
            }
            Shape::Cylinder(_, radius) => [even(range[0], fineness.step(*radius)), vec![v0, v1]],
            Shape::Cone(_, slope) => [even(range[0], fineness.step(slope * v0.abs().max(v1.abs()))), vec![v0, v1]],
            Shape::Torus(_, major, minor) => [
                even(range[0], fineness.step(major.abs() + minor.abs())),
                even(range[1], fineness.step(*minor)),
            ],
            Shape::Extruded(..) => [split(range[0], fineness, |u| [shape.at(u, v0); 1]), vec![v0, v1]],
            Shape::Ruled(..) => [split(range[0], fineness, |u| across_v.map(|v| shape.at(u, v))), split(range[1], fineness, |v| across_u.map(|u| shape.at(u, v)))],
            _ => [
                split(range[0], fineness, |u| across_v.map(|v| shape.at(u, v))),
                split(range[1], fineness, |v| across_u.map(|u| shape.at(u, v))),
            ],
        };
        Self { lines }
    }

    /// Whether the surface has no bend in one direction.
    fn is_low(&self) -> bool {
        self.lines[1].len() == 2
    }

    fn flatten(&self, place: Place) -> Place {
        [0, 1].map(|k| {
            let lines = &self.lines[k];
            let i = lines.partition_point(|line| *line <= place[k]).clamp(1, lines.len() - 1) - 1;
            let flat = i as f64 + (place[k] - lines[i]) / (lines[i + 1] - lines[i]);
            // Places that are the same but for rounding have to be equal.
            (flat * GRAIN).round() / GRAIN
        })
    }

    /// The crossings of the lines that are inside of the border, and not so
    /// close to it that they would make slivers.
    fn inside(&self, border: &[Place], starts: &[usize]) -> Vec<Place> {
        const CLEAR: f64 = 0.35;
        let [columns, rows] = [&self.lines[0], &self.lines[1]].map(|lines| lines.len() - 1);
        if columns < 2 || rows < 2 {
            return Vec::new();
        }
        let mut near = vec![false; (columns + 1) * (rows + 1)];
        let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); columns + 1];
        for [a, b] in sides(starts).map(|side| side.map(|i| border[i])) {
            for (column, crossings) in crossings.iter_mut().enumerate() {
                let x = column as f64;
                if (a[0] <= x) != (b[0] <= x) {
                    crossings.push(a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]));
                }
            }
            let bounds = |k: usize, most: usize| {
                let low = (a[k].min(b[k]) - CLEAR).ceil().max(0.0) as usize;
                low..=((a[k].max(b[k]) + CLEAR).floor() as usize).min(most)
            };
            for column in bounds(0, columns) {
                for row in bounds(1, rows) {
                    let p = [column as f64, row as f64];
                    let (along, out) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
                    let square = along[0] * along[0] + along[1] * along[1];
                    let s = if square > 0.0 { ((out[0] * along[0] + out[1] * along[1]) / square).clamp(0.0, 1.0) } else { 0.0 };
                    let beside = [out[0] - s * along[0], out[1] - s * along[1]];
                    if beside[0] * beside[0] + beside[1] * beside[1] < CLEAR * CLEAR {
                        near[column * (rows + 1) + row] = true;
                    }
                }
            }
        }
        let mut result = Vec::new();
        for (column, crossings) in crossings.iter_mut().enumerate() {
            crossings.sort_unstable_by(f64::total_cmp);
            for pair in crossings.as_chunks::<2>().0 {
                for row in pair[0].ceil().max(0.0) as usize..=(pair[1].floor().max(0.0) as usize).min(rows) {
                    if !near[column * (rows + 1) + row] && row as f64 >= pair[0] {
                        result.push([self.lines[0][column], self.lines[1][row]]);
                    }
                }
            }
        }
        result
    }
}

const GRAIN: f64 = (1u64 << 32) as f64;

/// Splits a range until the surface hardly leaves the straight lines.
fn split<const N: usize>([low, high]: [f64; 2], fineness: Fineness, at: impl Fn(f64) -> [Point; N]) -> Vec<f64> {
    const FIRST: usize = 4;
    const DEPTH: usize = 6;
    let mut lines = vec![low];
    let place = |i: usize| low + (high - low) * i as f64 / FIRST as f64;
    let firsts: Vec<_> = (0..=FIRST).map(|i| (place(i), at(place(i)))).collect();
    let mut waiting: Vec<_> = (0..FIRST).rev().map(|i| (firsts[i], firsts[i + 1], 0)).collect();
    let mut straight = true;
    while let Some((from, to, depth)) = waiting.pop() {
        let place = 0.5 * (from.0 + to.0);
        let middle = (place, at(place));
        let [a, b, c] = [&from.1, &middle.1, &to.1];
        let bends = (0..N).any(|i| {
            let chord = distance(a[i], c[i]);
            let beside = distance(b[i], scale(add(a[i], c[i]), 0.5));
            // Beside the line, and not only further along it.
            let along = unit(sub(c[i], a[i])).map_or(0.0, |along| dot(sub(b[i], a[i]), along) - 0.5 * chord);
            let beside = (beside * beside - along * along).max(0.0).sqrt();
            beside > fineness.chord || beside > chord * fineness.angle / 8.0 && beside > fineness.chord * 0.05
        });
        straight &= !bends && depth == 0;
        if bends && depth < DEPTH {
            waiting.push((middle, to, depth + 1));
            waiting.push((from, middle, depth + 1));
        } else {
            lines.push(to.0);
        }
    }
    if straight && (0..N).all(|i| {
        let [a, b, c] = [firsts[0].1, firsts[FIRST / 2].1, firsts[FIRST].1];
        distance(b[i], scale(add(a[i], c[i]), 0.5)) <= fineness.chord
    }) {
        return vec![low, high];
    }
    lines
}

/// The sides of all loops as pairs of corners.
fn sides(starts: &[usize]) -> impl Iterator<Item = [usize; 2]> + '_ {
    starts.windows(2).flat_map(|ends| {
        let (start, end) = (ends[0], ends[1]);
        (start..end).map(move |i| [i, if i + 1 == end { start } else { i + 1 }])
    })
}

/// Triangles between the two sides of a border that runs once from left to
/// right and back. `None` for other borders.
fn between_sides(border: &[Place]) -> Option<Vec<[u32; 3]>> {
    let count = border.len();
    let order = |a: &usize, b: &usize| border[*a][0].total_cmp(&border[*b][0]);
    let first = (0..count).min_by(order)?;
    let last = (0..count).max_by(order)?;
    let area = |t: [usize; 3]| {
        let [a, b, c] = t.map(|i| border[i]);
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let total: f64 = (1..count - 1).map(|i| area([0, i, i + 1])).sum();
    let step = |i: usize, forward: bool| if forward == (total > 0.0) { (i + 1) % count } else { (i + count - 1) % count };
    let (mut low, mut high) = (first, first);
    let mut triangles = Vec::with_capacity(count);
    let mut sum = 0.0;
    while triangles.len() + 2 < count {
        let (next_low, next_high) = (step(low, true), step(high, false));
        let take_low = high == last || (low != last && border[next_low][0] <= border[next_high][0]);
        let (from, to) = if take_low { (low, next_low) } else { (high, next_high) };
        if border[to][0] < border[from][0] {
            return None;
        }
        let triangle = if take_low { [low, next_low, high] } else { [low, next_high, high] };
        if triangle[0] != triangle[2] {
            let area = area(triangle);
            if area < 0.0 {
                return None;
            }
            sum += area;
            triangles.push(triangle.map(|i| i as u32));
        }
        if take_low {
            low = next_low;
        } else {
            high = next_high;
        }
        if low == high && low != first {
            break;
        }
    }
    ((sum - total.abs()).abs() <= total.abs() * 1e-6).then_some(triangles)
}

#[derive(Clone, Copy)]
struct Vertex {
    position: Point2<f64>,
    index: u32,
}

impl HasPosition for Vertex {
    type Scalar = f64;
    fn position(&self) -> Point2<f64> {
        self.position
    }
}

fn triangulate(points: &[Place], starts: &[usize]) -> Vec<[u32; 3]> {
    let vertices = points.iter().enumerate().map(|(i, p)| Vertex { position: Point2::new(p[0], p[1]), index: i as u32 }).collect();
    let borders: Vec<_> = sides(starts).filter(|[a, b]| points[*a] != points[*b]).collect();
    let mut crossed = false;
    let net = ConstrainedDelaunayTriangulation::<Vertex>::try_bulk_load_cdt(vertices, borders, |_| crossed = true);
    let Ok(net) = net else { return Vec::new() };
    let mut triangles = Vec::with_capacity(net.num_inner_faces());
    if crossed {
        // The border crosses itself somewhere, so each triangle is looked at
        // by itself.
        let border: Vec<_> = sides(starts).map(|side| side.map(|i| points[i])).collect();
        for face in net.inner_faces() {
            let center = face.center();
            let left = |a: Place, b: Place| a[0] + (b[0] - a[0]) * (center.y - a[1]) / (b[1] - a[1]) < center.x;
            let crossings = border.iter().filter(|[a, b]| (a[1] <= center.y) != (b[1] <= center.y) && left(*a, *b)).count();
            if crossings % 2 == 1 {
                triangles.push(face.vertices().map(|v| v.data().index));
            }
        }
        return triangles;
    }
    // From outside inwards, every border passed changes sides.
    let mut state = vec![0u8; net.num_all_faces()];
    let outer = net.outer_face();
    let mut waiting = Vec::new();
    for edge in net.convex_hull() {
        let edge = if edge.face() == outer { edge.rev() } else { edge };
        let Some(face) = edge.face().as_inner() else { continue };
        if state[face.index()] == 0 {
            state[face.index()] = 1 + u8::from(edge.is_constraint_edge());
            waiting.push(face);
        }
        while let Some(face) = waiting.pop() {
            let side = state[face.index()];
            if side == 2 {
                triangles.push(face.vertices().map(|v| v.data().index));
            }
            for edge in face.adjacent_edges() {
                let Some(next) = edge.rev().face().as_inner() else { continue };
                if state[next.index()] == 0 {
                    state[next.index()] = if edge.is_constraint_edge() { 3 - side } else { side };
                    waiting.push(next);
                }
            }
        }
    }
    triangles
}
