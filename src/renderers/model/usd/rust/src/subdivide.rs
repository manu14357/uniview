//! Meshes that are the cage of a smooth surface (Catmull-Clark).

use std::collections::HashSet;

use uniview_model::Mesh;

use crate::mesh::Polygons;
use crate::stage::Stage;

type Point = [f64; 3];

/// A mesh is refined until it has about this many corners.
const ENOUGH: usize = 30_000;
const MOST_STEPS: usize = 2;

/// Edges and points that stay sharp.
#[derive(Debug, Default)]
pub struct Creases {
    edges: HashSet<u64>,
    points: HashSet<u32>,
}

fn pair(a: u32, b: u32) -> u64 {
    u64::from(a.min(b)) << 32 | u64::from(a.max(b))
}

fn mean(points: impl Iterator<Item = Point>) -> Point {
    let mut sum = [0.0; 3];
    let mut count = 0.0;
    for p in points {
        (0..3).for_each(|k| sum[k] += p[k]);
        count += 1.0;
    }
    sum.map(|c| c / f64::max(count, 1.0))
}

impl Creases {
    pub fn read(stage: &Stage, prim: u32, count: usize) -> Self {
        let list = |name: &str| stage.value(prim, name).and_then(|v| v.integers()).unwrap_or_default();
        let known = |p: &i32| (*p as u32 as usize) < count;
        let mut result = Self { edges: HashSet::new(), points: list("cornerIndices").iter().filter(|p| known(p)).map(|p| *p as u32).collect() };
        let points = list("creaseIndices");
        let mut rest = &points[..];
        for length in list("creaseLengths") {
            let Some((crease, others)) = rest.split_at_checked(usize::try_from(length).unwrap_or(0)) else {
                break;
            };
            rest = others;
            result.edges.extend(crease.windows(2).filter(|e| e.iter().all(known)).map(|e| pair(e[0] as u32, e[1] as u32)));
        }
        result
    }

    pub fn is_empty(&self) -> bool {
        self.edges.is_empty() && self.points.is_empty()
    }
}

/// The edges of a mesh, each once.
struct Edges {
    ends: Vec<[u32; 2]>,
    /// Up to two faces; an edge with more or less is sharp.
    faces: Vec<[u32; 2]>,
    uses: Vec<u32>,
    /// Per corner the edge that leads from it to the next one.
    of_corner: Vec<u32>,
}

impl Edges {
    fn new(polygons: &Polygons) -> Self {
        // In buckets by their lower end, as sorting all of them is slow.
        let mut starts = vec![0u32; polygons.points.len() + 1];
        let sides = || {
            polygons.faces().flat_map(|(face, range)| {
                let next = move |corner| if corner + 1 == range.end { range.start } else { corner + 1 };
                let ends = polygons.corners[range.clone()].iter().enumerate();
                ends.map(move |(i, a)| (*a, polygons.corners[next(range.start + i)], (range.start + i) as u32, face as u32))
            })
        };
        sides().for_each(|(a, b, ..)| starts[a.min(b) as usize + 1] += 1);
        (1..starts.len()).for_each(|i| starts[i] += starts[i - 1]);
        let mut filled = starts.clone();
        let mut sorted = vec![(0, 0, 0); polygons.corners.len()];
        for (a, b, corner, face) in sides() {
            let place = &mut filled[a.min(b) as usize];
            sorted[*place as usize] = (a.max(b), corner, face);
            *place += 1;
        }
        let mut edges = Self { ends: Vec::new(), faces: Vec::new(), uses: Vec::new(), of_corner: vec![0; sorted.len()] };
        for (low, range) in starts.windows(2).enumerate() {
            let bucket = &mut sorted[range[0] as usize..range[1] as usize];
            bucket.sort_unstable();
            for same in bucket.chunk_by(|a, b| a.0 == b.0) {
                same.iter().for_each(|side| edges.of_corner[side.1 as usize] = edges.ends.len() as u32);
                edges.ends.push([low as u32, same[0].0]);
                edges.faces.push([same[0].2, same[same.len() - 1].2]);
                edges.uses.push(same.len() as u32);
            }
        }
        edges
    }
}

/// Replaces the cage by a finer one, closer to the surface it stands for.
pub fn refine(polygons: &mut Polygons, mut creases: Creases, left: &mut usize) {
    for _ in 0..MOST_STEPS {
        let more = polygons.corners.len() * 4;
        if more > ENOUGH || more > *left {
            return;
        }
        *left -= more;
        creases = step(polygons, &creases);
    }
}

fn step(polygons: &mut Polygons, creases: &Creases) -> Creases {
    let edges = Edges::new(polygons);
    let (points, corners) = (&polygons.points, &polygons.corners);
    let at = |p: u32| points[p as usize];
    let centers: Vec<Point> = polygons.faces().map(|(_, range)| mean(corners[range].iter().map(|c| at(*c)))).collect();
    let mut finer = Creases { edges: HashSet::new(), points: creases.points.clone() };
    let (first_edge, first_face) = (points.len() as u32, (points.len() + edges.ends.len()) as u32);

    // Around each point: the sums of its faces and edges, and of its sharp edges.
    #[derive(Clone, Copy, Default)]
    struct Around {
        faces: Point,
        face_count: f64,
        edges: Point,
        edge_count: f64,
        sharp: Point,
        sharp_count: u32,
    }
    let add = |sum: &mut Point, p: Point| (0..3).for_each(|k| sum[k] += p[k]);
    let mut around = vec![Around::default(); points.len()];
    for (face, range) in polygons.faces() {
        for corner in &corners[range] {
            add(&mut around[*corner as usize].faces, centers[face]);
            around[*corner as usize].face_count += 1.0;
        }
    }
    let mut middles = Vec::with_capacity(edges.ends.len());
    for (edge, [a, b]) in edges.ends.iter().copied().enumerate() {
        let middle = mean([at(a), at(b)].into_iter());
        let sharp = edges.uses[edge] != 2 || creases.edges.contains(&pair(a, b));
        for (from, to) in [(a, b), (b, a)] {
            let around = &mut around[from as usize];
            add(&mut around.edges, middle);
            around.edge_count += 1.0;
            if sharp {
                add(&mut around.sharp, at(to));
                around.sharp_count += 1;
            }
        }
        if creases.edges.contains(&pair(a, b)) {
            finer.edges.extend([pair(a, first_edge + edge as u32), pair(first_edge + edge as u32, b)]);
        }
        let [f, g] = edges.faces[edge];
        middles.push(if sharp { middle } else { mean([at(a), at(b), centers[f as usize], centers[g as usize]].into_iter()) });
    }
    let moved = around.iter().enumerate().map(|(i, around)| {
        let p = points[i];
        if around.edge_count == 0.0 || around.sharp_count > 2 || creases.points.contains(&(i as u32)) {
            return p;
        }
        if around.sharp_count == 2 {
            return [0, 1, 2].map(|k| (6.0 * p[k] + around.sharp[k]) / 8.0);
        }
        let n = around.edge_count;
        [0, 1, 2].map(|k| (around.faces[k] / around.face_count + 2.0 * around.edges[k] / n + (n - 3.0) * p[k]) / n)
    });
    let mut all: Vec<Point> = Vec::with_capacity(points.len() + middles.len() + centers.len());
    all.extend(moved);
    all.extend(middles);
    all.extend(centers);

    let mut quads = Vec::with_capacity(corners.len() * 4);
    let mut origin = Vec::with_capacity(corners.len());
    for (face, range) in polygons.faces() {
        for corner in range.clone() {
            let before = if corner == range.start { range.end - 1 } else { corner - 1 };
            let [next, last] = [corner, before].map(|c| first_edge + edges.of_corner[c]);
            quads.extend([corners[corner], next, first_face + face as u32, last]);
            origin.push(polygons.origin[face]);
        }
    }
    *polygons = Polygons { points: all, starts: (0..=origin.len() as u32).map(|i| i * 4).collect(), corners: quads, origin };
    finer
}

/// The open ends of a mesh.
pub fn ends(polygons: &Polygons) -> Vec<Vec<Point>> {
    let edges = Edges::new(polygons);
    let open = edges.ends.iter().zip(&edges.uses).filter(|(_, uses)| **uses == 1);
    open.map(|(ends, _)| ends.iter().map(|p| polygons.points[*p as usize]).collect()).collect()
}

/// One normal for each point, whatever the angle between its faces. Vertices
/// that differ only in colour get the same.
pub fn normals(mesh: &Mesh) -> Vec<[f32; 3]> {
    let mut sums = vec![[0.0; 3]; mesh.positions.len()];
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        for i in t {
            (0..3).for_each(|k| sums[*i as usize][k] += n[k]);
        }
    }
    if !mesh.colors.is_empty() {
        let mut order: Vec<u32> = (0..sums.len() as u32).collect();
        let place = |i: &u32| mesh.positions[*i as usize].map(f64::to_bits);
        order.sort_unstable_by_key(place);
        for same in order.chunk_by(|a, b| place(a) == place(b)) {
            let sum = same.iter().fold([0.0; 3], |s: Point, i| [0, 1, 2].map(|k| s[k] + sums[*i as usize][k]));
            same.iter().for_each(|i| sums[*i as usize] = sum);
        }
    }
    let unit = |n: Point| {
        let length = n.iter().map(|c| c * c).sum::<f64>().sqrt();
        if length > 0.0 { n.map(|c| (c / length) as f32) } else { [0.0, 0.0, 1.0] }
    };
    sums.into_iter().map(unit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Polygons {
        let points = (0..8).map(|i| [0, 1, 2].map(|k| f64::from(i >> k & 1) * 2.0 - 1.0)).collect();
        let corners = vec![0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5];
        Polygons { points, starts: (0..=6).map(|i| i * 4).collect(), corners, origin: (0..6).collect() }
    }

    #[test]
    fn a_cube_becomes_a_ball() {
        let mut ball = cube();
        refine(&mut ball, Creases::default(), &mut 100_000);
        assert_eq!((ball.points.len(), ball.origin.len()), (98, 96));
        let sizes = ball.points.iter().map(|p| p.iter().map(|c| c * c).sum::<f64>().sqrt());
        assert!(sizes.clone().fold(f64::MAX, f64::min) > 0.8 && sizes.fold(0.0, f64::max) < 1.05);
        assert!(ends(&ball).is_empty());
        assert_eq!(ball.origin.iter().filter(|o| **o == 3).count(), 16);
    }

    #[test]
    fn creases_stay() {
        let mut still = cube();
        let edges = Edges::new(&still).ends.iter().map(|[a, b]| pair(*a, *b)).collect();
        refine(&mut still, Creases { edges, points: HashSet::new() }, &mut 100_000);
        assert!(still.points.iter().all(|p| p.iter().any(|c| c.abs() == 1.0)), "all on the cube");
        assert!(still.points.contains(&[1.0; 3]));
    }

    #[test]
    fn keeps_within_its_limit() {
        let mut left = 100;
        let mut mesh = cube();
        refine(&mut mesh, Creases::default(), &mut left);
        assert_eq!((left, mesh.origin.len()), (4, 24));
    }
}
