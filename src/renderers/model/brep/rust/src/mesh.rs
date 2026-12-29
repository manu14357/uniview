//! Triangles and edge lines of a body.

use std::ops::Range;

use crate::cdt::{Cdt, HOLE, OUTLINE};
use crate::curve::Limits;
use crate::density::Density;
use crate::edge::Samples;
use crate::math::{add, across, along, cross, distance, dot, length, scale, sub, unit, Point, Uv};
use crate::outline::{bounds, outlines, Corner, Dot, Outline, Side};
use crate::shape::{Coedge, Shape, NONE};
use crate::surface::{Finder, Surface};
use crate::Refusal;

/// More points than this inside one face make no better picture.
const MOST_POINTS: f64 = 60_000.0;
/// Rounds of meshing faces again with finer edges.
const MOST_ROUNDS: u32 = 8;

/// What a body looks like. The vertices of a face are next to each other, and
/// no two faces share one.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub positions: Vec<Point>,
    /// The front of the surface at each position.
    pub normals: Vec<[f32; 3]>,
    /// The colour of the face at each position.
    pub colors: Vec<[u8; 4]>,
    pub triangles: Vec<[u32; 3]>,
    /// The edges, without those where a face only meets itself.
    pub edges: Vec<Vec<Point>>,
    /// For each face that is drawn its number and where its triangles end.
    pub faces: Vec<(u32, u32)>,
    /// Faces that are not drawn, and why.
    pub refused: Vec<(u32, Refusal)>,
}

impl Mesh {
    /// Turns closed shells so that their front is where no material is: to the
    /// outside for the first one, which is the body, and into the hollow for
    /// those that follow. Files are not of one mind about the hollows, and some
    /// solids are inside out. `shells` holds the faces of each.
    pub fn turn_shells(&mut self, shells: &[Range<u32>]) {
        if !self.refused.is_empty() {
            // A shell with a gap has no inside.
            return;
        }
        for (i, shell) in shells.iter().enumerate() {
            let mut parts: Vec<Range<usize>> = Vec::new();
            let mut from = 0;
            for (face, to) in &self.faces {
                if shell.contains(face) {
                    parts.push(from..*to as usize);
                }
                from = *to as usize;
            }
            let Some(first) = parts.iter().find_map(|p| self.triangles.get(p.start)) else { continue };
            let origin = self.positions[first[0] as usize];
            let mut volume = 0.0;
            for t in parts.iter().flat_map(|p| &self.triangles[p.clone()]) {
                let [a, b, c] = t.map(|v| sub(self.positions[v as usize], origin));
                volume += dot(a, cross(b, c));
            }
            if (volume > 0.0) == (i == 0) || volume == 0.0 {
                continue;
            }
            for part in parts {
                let triangles = &mut self.triangles[part];
                let (mut low, mut high) = (u32::MAX, 0);
                for t in triangles {
                    t.swap(1, 2);
                    low = t.iter().fold(low, |a, b| a.min(*b));
                    high = t.iter().fold(high, |a, b| a.max(*b));
                }
                if low <= high {
                    self.normals[low as usize..=high as usize].iter_mut().flatten().for_each(|c| *c = -*c);
                }
            }
        }
    }
}

/// Where the parts of a face are in the mesh.
struct Part {
    face: u32,
    vertices: Range<usize>,
    triangles: Range<usize>,
}

/// Meshes the bodies of one shape.
pub struct Mesher<'a> {
    shape: &'a Shape,
    samples: Samples,
    cdt: Cdt,
    /// Vertex of the mesh for each point of the triangulation.
    vertex: Vec<u32>,
    /// Edges of the last face that are long for its surface.
    long: Vec<u32>,
}

impl<'a> Mesher<'a> {
    pub fn new(shape: &'a Shape) -> Self {
        Self { shape, samples: Samples::new(shape.edges.len()), cdt: Cdt::default(), vertex: Vec::new(), long: Vec::new() }
    }

    pub fn body(&mut self, body: u32, limits: Limits) -> Mesh {
        let mut mesh = Mesh::default();
        let mut parts: Vec<Part> = Vec::new();
        let mut todo: Vec<u32> = self.shape.faces_of(body).collect();
        // Each round may make the edges of the faces around finer; a limit
        // keeps a long chain of them from going on and on.
        let mut rounds = 0;
        // Faces as they were before their edges became finer.
        let mut earlier: Vec<(u32, Mesh)> = Vec::new();
        let mut asked = vec![0u8; self.shape.faces.len()];
        while !todo.is_empty() {
            let mut finer: Vec<u32> = Vec::new();
            rounds += 1;
            for face in std::mem::take(&mut todo) {
                let (vertices, triangles) = (mesh.positions.len(), mesh.triangles.len());
                let result = self.face(face, limits, &mut mesh);
                // Lines that cross are often arcs too coarse for the gap between
                // them. Where twice finer did not help, more will not either.
                // Edges that are long for the surface leave room for a fold.
                let asked = asked.get_mut(face as usize);
                if rounds < MOST_ROUNDS && asked.as_ref().is_some_and(|a| **a < 2) {
                    if !matches!(result, Ok(true)) {
                        self.long.clear();
                        self.long.extend(self.shape.loops_of(face).flatten().map(|c| c.edge));
                    }
                    if !self.long.is_empty() {
                        asked.into_iter().for_each(|a| *a += 1);
                    }
                    for edge in self.long.drain(..) {
                        if self.samples.refine(self.shape, edge) {
                            finer.push(edge);
                        }
                    }
                }
                self.long.clear();
                if let Err(refusal) = result {
                    mesh.positions.truncate(vertices);
                    mesh.normals.truncate(vertices);
                    mesh.colors.truncate(vertices);
                    mesh.triangles.truncate(triangles);
                    // Finer edges must not lose a face that was drawn: the old
                    // one is off them by less than a chord.
                    match earlier.iter().position(|e| e.0 == face) {
                        Some(i) => {
                            let old = earlier.swap_remove(i).1;
                            let base = vertices as u32;
                            mesh.positions.extend(old.positions);
                            mesh.normals.extend(old.normals);
                            mesh.colors.extend(old.colors);
                            mesh.triangles.extend(old.triangles.iter().map(|t| t.map(|v| v + base)));
                            parts.push(Part { face, vertices: vertices..mesh.positions.len(), triangles: triangles..mesh.triangles.len() });
                        }
                        None => mesh.refused.push((face, refusal)),
                    }
                } else {
                    parts.push(Part { face, vertices: vertices..mesh.positions.len(), triangles: triangles..mesh.triangles.len() });
                }
            }
            if !finer.is_empty() {
                finer.sort_unstable();
                let changed = |face: u32| self.shape.loops_of(face).flatten().any(|c| finer.binary_search(&c.edge).is_ok());
                todo = self.shape.faces_of(body).filter(|f| changed(*f)).collect();
                mesh.refused.retain(|r| !changed(r.0));
                earlier.clear();
                take_out(&mut mesh, &mut parts, changed, &mut earlier);
            }
        }
        mesh.faces = parts.iter().map(|p| (p.face, p.triangles.end as u32)).collect();
        self.edges(body, limits, &mut mesh);
        mesh
    }

    /// Every edge once, but none that a face has on both sides.
    fn edges(&mut self, body: u32, limits: Limits, mesh: &mut Mesh) {
        let mut seen: Vec<u32> = Vec::new();
        let mut of_face: Vec<u32> = Vec::new();
        for face in self.shape.faces_of(body) {
            of_face.clear();
            of_face.extend(self.shape.loops_of(face).flatten().map(|c| c.edge));
            of_face.sort_unstable();
            seen.extend(of_face.chunk_by(|a, b| a == b).filter(|same| same.len() == 1).map(|same| same[0]));
        }
        seen.extend(self.shape.wires_of(body));
        seen.sort_unstable();
        seen.dedup();
        for edge in seen {
            if (edge as usize) < self.shape.edges.len() {
                let line: Vec<Point> = self.samples.get(self.shape, edge, limits).iter().map(|s| s.point).collect();
                if line.len() > 2 || line[0] != line[1] {
                    mesh.edges.push(line);
                }
            }
        }
    }

    /// The points of a loop, with the face on its left as the surface sees it.
    fn dots(&mut self, coedges: &[Coedge], turned: bool, limits: Limits) -> Vec<Dot> {
        let shape = self.shape;
        let mut dots: Vec<Dot> = Vec::new();
        let count = coedges.len();
        let coedges: Vec<&Coedge> =
            (0..count).map(|i| &coedges[if turned { count - 1 - i } else { i }]).filter(|c| (c.edge as usize) < shape.edges.len()).collect();
        let ends = |c: &Coedge, reversed: bool| {
            let [a, b] = shape.edges[c.edge as usize].ends;
            if reversed { [b, a] } else { [a, b] }
        };
        for (i, coedge) in coedges.iter().enumerate() {
            let mut reversed = coedge.reversed != turned;
            // Some files give a wrong direction; the vertices tell.
            let [start, end] = ends(coedge, reversed);
            if coedges.len() > 1 && start != end {
                let before = coedges[(i + coedges.len() - 1) % coedges.len()];
                let after = coedges[(i + 1) % coedges.len()];
                let touches = |c: &Coedge, v: u32| shape.edges[c.edge as usize].ends.contains(&v);
                if !touches(before, start) && !touches(after, end) && touches(before, end) && touches(after, start) {
                    reversed = !reversed;
                }
            }
            let trace = shape.traces.get(coedge.trace as usize);
            let samples = self.samples.get(shape, coedge.edge, limits);
            let last = samples.len() - 1;
            dots.extend((0..last).map(|k| {
                let sample = &samples[if reversed { last - k } else { k }];
                let hint = trace.map(|t| {
                    let uv = t.curve.point(t.range[0] + (t.range[1] - t.range[0]) * sample.share);
                    [uv[0], uv[1]]
                });
                Dot { point: sample.point, hint, edge: coedge.edge }
            }));
        }
        dots.dedup_by(|b, a| a.point == b.point && a.hint == b.hint);
        dots
    }

    /// Adds a face. False if it would be better with finer edges.
    fn face(&mut self, number: u32, limits: Limits, mesh: &mut Mesh) -> Result<bool, Refusal> {
        let face = &self.shape.faces[number as usize];
        let surface = self.shape.surfaces.get(face.surface as usize).ok_or(Refusal::Broken)?;
        let loops: Vec<&[Coedge]> = self.shape.loops_of(number).collect();
        let loops: Vec<Vec<Dot>> = loops.into_iter().map(|l| self.dots(l, face.reversed, limits)).filter(|d| !d.is_empty()).collect();
        if loops.iter().flatten().any(|d| !d.point.iter().all(|c| c.is_finite())) {
            return Err(Refusal::Broken);
        }
        let mut finder = Finder::new(surface, limits.chord * 0.05);
        let paint = Paint { reversed: face.reversed, color: face.color, vertices: mesh.positions.len() };
        match finder.surface {
            Surface::Plane(frame) if !loops.is_empty() => {
                let normal = frame.z;
                let place = |p: Point| [dot(sub(p, frame.origin), frame.x), dot(sub(p, frame.origin), frame.y)];
                let corner = |d: &Dot| Corner { point: d.point, uv: place(d.point), next: Side::Edge(NONE) };
                let outlines: Vec<Outline> =
                    loops.iter().map(|l| Outline { corners: l.iter().map(corner).collect(), kind: OUTLINE }).collect();
                let points = outlines.iter().map(|o| o.corners.len()).sum::<usize>();
                if outlines.len() == 1 && (points == 3 || points == 4 && is_convex(&outlines[0].corners)) {
                    for c in &outlines[0].corners {
                        paint.add(mesh, c.point, normal);
                    }
                    let base = paint.vertices as u32;
                    paint.triangle(mesh, [base, base + 1, base + 2]);
                    if points == 4 {
                        paint.triangle(mesh, [base, base + 2, base + 3]);
                    }
                    return paint.finish(mesh, true);
                }
                let unscaled = |uv: Uv| uv;
                let fine = self.outline(&outlines, &unscaled, f64::INFINITY, mesh, &paint, |_| normal)?;
                self.emit(mesh, &paint, &unscaled, |uv| (frame.at(uv[0], uv[1], 0.0), normal));
                paint.finish(mesh, fine)
            }
            // A part of a ball without loops ends where its parameters do.
            Surface::Sphere { frame, radius } if !loops.is_empty() || !matches!(**surface, Surface::Trimmed { .. }) => self.ball(frame.origin, *radius, &loops, limits, mesh, &paint),
            _ => {
                let outlines = outlines(&mut finder, &loops, limits)?;
                self.curved(&finder, outlines, limits, mesh, &paint)
            }
        }
    }

    /// Puts the outlines into the triangulation. `measure` goes from the
    /// parameters of the surface to a plane in which triangles look good; no
    /// side may be longer than `longest` there.
    fn outline(
        &mut self,
        outlines: &[Outline],
        measure: &dyn Fn(Uv) -> Uv,
        longest: f64,
        mesh: &mut Mesh,
        paint: &Paint,
        normal: impl Fn(Uv) -> Point,
    ) -> Result<bool, Refusal> {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for corner in outlines.iter().flat_map(|o| &o.corners) {
            let at = measure(corner.uv);
            for k in 0..2 {
                low[k] = low[k].min(at[k]);
                high[k] = high[k].max(at[k]);
            }
        }
        if !low.iter().chain(&high).all(|v| v.is_finite()) {
            return Err(Refusal::Broken);
        }
        let cdt = &mut self.cdt;
        cdt.reset(low, high);
        self.vertex.clear();
        self.vertex.resize(4, u32::MAX);
        // Every point first, and then the lines between them.
        let mut points: Vec<(Uv, &Corner, &Corner, f64)> = Vec::new();
        let mut rings: Vec<(Range<usize>, u8)> = Vec::new();
        let mut open = false;
        for outline in outlines {
            let start = points.len();
            let count = outline.corners.len();
            for (i, corner) in outline.corners.iter().enumerate() {
                let after = &outline.corners[(i + 1) % count];
                let (from, to) = (measure(corner.uv), measure(after.uv));
                // A straight edge on a bent surface needs points in between.
                let parts = (from[0] - to[0]).hypot(from[1] - to[1]) / longest;
                let parts = if corner.next == Side::Open || parts.is_nan() { 1 } else { parts.ceil().clamp(1.0, 64.0) as usize };
                open |= corner.next == Side::Open;
                if let (Side::Edge(edge), 2..) = (corner.next, parts) {
                    self.long.push(edge);
                }
                for part in 0..parts {
                    let share = part as f64 / parts as f64;
                    let uv = if part == 0 { corner.uv } else { [0, 1].map(|k| corner.uv[k] + (after.uv[k] - corner.uv[k]) * share) };
                    points.push((uv, corner, after, share));
                }
            }
            rings.push((start..points.len(), outline.kind));
        }
        let mut numbers = vec![0u32; points.len()];
        // Points in a row along a curve, each next to the last, make every new
        // one turn the sides of all before it. Every 2^k-th first does not.
        let mut gap = 1;
        while gap * 2 < points.len() {
            gap *= 2;
        }
        let mut first = true;
        while gap > 0 {
            for i in (0..points.len()).step_by(gap) {
                if !first && i % (gap * 2) == 0 {
                    continue;
                }
                let (uv, corner, after, share) = points[i];
                let v = cdt.insert(measure(uv));
                if self.vertex.len() <= v as usize {
                    self.vertex.resize(v as usize + 1, u32::MAX);
                }
                if self.vertex[v as usize] == u32::MAX {
                    let at = if share == 0.0 { corner.point } else { along(corner.point, sub(after.point, corner.point), share) };
                    self.vertex[v as usize] = mesh.positions.len() as u32;
                    paint.add(mesh, at, normal(uv));
                }
                numbers[i] = v;
            }
            first = false;
            gap /= 2;
        }
        for (ring, kind) in rings {
            let around = &numbers[ring];
            for i in 0..around.len() {
                if !cdt.line(around[i], around[(i + 1) % around.len()], kind) {
                    return Err(Refusal::Tangled);
                }
            }
        }
        cdt.fill();
        let holes = outlines.iter().any(|o| o.kind == HOLE);
        // Where a hole lies across a cut the two do cross.
        Ok(cdt.cuts == 0 || open && holes)
    }

    /// Adds the triangles of the triangulation to the mesh.
    fn emit(
        &mut self,
        mesh: &mut Mesh,
        paint: &Paint,
        back: &dyn Fn(Uv) -> Uv,
        spot: impl Fn(Uv) -> (Point, Point),
    ) {
        self.vertex.resize(self.cdt.count(), u32::MAX);
        for corners in self.cdt.inside() {
            let corners = corners.map(|v| {
                let vertex = &mut self.vertex[v as usize];
                if *vertex == u32::MAX {
                    let uv = back(self.cdt.place(v));
                    *vertex = mesh.positions.len() as u32;
                    let (point, normal) = spot(uv);
                    paint.add(mesh, point, normal);
                }
                *vertex
            });
            paint.triangle(mesh, corners);
        }
    }

    fn curved(&mut self, finder: &Finder, outlines: Vec<Outline>, limits: Limits, mesh: &mut Mesh, paint: &Paint) -> Result<bool, Refusal> {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for outline in outlines.iter().filter(|o| o.kind == OUTLINE) {
            let (l, h) = bounds(&outline.corners);
            low = [low[0].min(l[0]), low[1].min(l[1])];
            high = [high[0].max(h[0]), high[1].max(h[1])];
        }
        let density = Density::new(finder, low, high, limits);
        let measure = |uv: Uv| density.measure(uv);
        let normal = |uv: Uv| finder.normal(uv, &finder.eval(uv));
        let fine = self.outline(&outlines, &measure, 1.5, mesh, paint, normal)?;
        // Points inside, in rows as far apart as the surface allows.
        let mut rows = density.steps.map(|s| (s - 0.05).ceil().max(1.0));
        let many = rows[0] * rows[1];
        if many > MOST_POINTS {
            rows = rows.map(|r| (r * (MOST_POINTS / many).sqrt()).ceil());
        }
        let [nu, nv] = rows.map(|r| r as usize);
        let [from, to] = [measure(low), measure(high)];
        // Coarse rows first: a point among long thin triangles of the outline
        // turns dozens of sides, one among triangles of its own size a few.
        let mut gap = 1;
        while gap * 2 < nu.max(nv) {
            gap *= 2;
        }
        while gap > 0 {
            for i in (gap..nu).step_by(gap) {
                let row = (gap..nv).step_by(gap);
                // Back and forth, so that the next point is always near.
                let row: Vec<usize> = if (i / gap) % 2 == 0 { row.collect() } else { row.rev().collect() };
                for j in row {
                    if gap < nu.max(nv) && i % (gap * 2) == 0 && j % (gap * 2) == 0 {
                        continue;
                    }
                    let at = [(i, nu, 0), (j, nv, 1)].map(|(i, n, k)| from[k] + (to[k] - from[k]) * i as f64 / n as f64);
                    self.cdt.insert_inside(at, 0.5);
                }
            }
            gap /= 2;
        }
        let spot = |uv: Uv| {
            let spot = finder.eval(uv);
            (spot.point, finder.normal(uv, &spot))
        };
        self.emit(mesh, paint, &|at| density.back(at), spot);
        paint.finish(mesh, fine)
    }

    /// A part of a ball, seen from a point outside that part. This has neither
    /// poles nor a seam, and circles stay circles, so triangles that look good
    /// there do so on the ball.
    fn ball(&mut self, center: Point, radius: f64, loops: &[Vec<Dot>], limits: Limits, mesh: &mut Mesh, paint: &Paint) -> Result<bool, Refusal> {
        let step = limits.step(radius);
        let on = |p: Point| unit(sub(p, center));
        let loops: Vec<Vec<(Point, Point)>> =
            loops.iter().map(|l| l.iter().filter_map(|d| Some((d.point, on(d.point)?))).collect()).collect();
        // The direction that each loop runs around; 0 for a line there and back.
        let turns: Vec<Point> = loops
            .iter()
            .map(|l| (0..l.len()).fold([0.0; 3], |sum, i| add(sum, cross(l[i].1, l[(i + 1) % l.len()].1))))
            .collect();
        // A loop that runs round no area has a turn far below its length
        // squared; a small one on a large ball has both small.
        let around = |l: &Vec<(Point, Point)>| (0..l.len()).map(|i| distance(l[i].1, l[(i + 1) % l.len()].1)).sum::<f64>();
        let loops: Vec<(&Vec<(Point, Point)>, Point)> = loops
            .iter()
            .zip(&turns)
            .filter_map(|(l, t)| Some((l, unit(*t).filter(|_| length(*t) > 1e-6 * around(l).powi(2))?)))
            .collect();
        // Only loops without area, such as a vertex or a seam there and back.
        if loops.is_empty() {
            full_ball(center, radius, step, mesh, paint);
            return paint.finish(mesh, true);
        }
        let flat = |view: &[Point; 3], q: Point| {
            let depth = (1.0 + dot(q, view[2])).max(1e-9);
            [dot(q, view[0]) / depth, dot(q, view[1]) / depth]
        };
        // What lies opposite the view must not be part of the face: then the
        // loops bound a finite area on their left.
        let mut best: Option<([Point; 3], f64)> = None;
        // The longest loops are the likely outline; each try looks at every
        // point, so there are few.
        let mut longest: Vec<&(&Vec<(Point, Point)>, Point)> = loops.iter().collect();
        longest.sort_by_key(|l| std::cmp::Reverse(l.0.len()));
        longest.truncate(4);
        let mut tries: Vec<Point> = longest.iter().map(|l| l.1).collect();
        for (l, _) in longest {
            for i in (0..l.len()).step_by(l.len().div_ceil(4)) {
                // Just right of a side of the loop.
                let (a, b) = (l[i].1, l[(i + 1) % l.len()].1);
                if let Some(right) = unit(cross(sub(b, a), add(a, b))) {
                    tries.extend([0.02, 0.2].map(|far| scale(along(scale(add(a, b), 0.5), right, far), -1.0)).into_iter().filter_map(unit));
                }
            }
        }
        for z in tries {
            let x = across(z);
            let view = [x, cross(z, x), z];
            let mut area = 0.0;
            let mut margin = f64::INFINITY;
            for (l, _) in &loops {
                let points: Vec<Uv> = l.iter().map(|p| flat(&view, p.1)).collect();
                area += (0..points.len())
                    .map(|i| (points[i], points[(i + 1) % points.len()]))
                    .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                    .sum::<f64>();
                margin = l.iter().map(|p| 1.0 + dot(p.1, z)).fold(margin, f64::min);
            }
            if area > 0.0 && best.is_none_or(|b| margin > b.1) {
                best = Some((view, margin));
            }
        }
        let view = best.ok_or(Refusal::Tangled)?.0;
        let up = |at: Uv| {
            let square = at[0] * at[0] + at[1] * at[1];
            let z = (1.0 - square) / (1.0 + square);
            let r = 2.0 / (1.0 + square);
            [0, 1, 2].map(|k| view[0][k] * at[0] * r + view[1][k] * at[1] * r + view[2][k] * z)
        };
        let corner = |p: &(Point, Point)| Corner { point: p.0, uv: flat(&view, p.1), next: Side::Edge(NONE) };
        let outlines: Vec<Outline> =
            loops.iter().map(|(l, _)| Outline { corners: l.iter().map(corner).collect(), kind: OUTLINE }).collect();
        let point = |at: Uv| along(center, up(at), radius);
        let same = |uv: Uv| uv;
        let fine = self.outline(&outlines, &same, f64::INFINITY, mesh, paint, up)?;
        let reach = outlines.iter().flat_map(|o| &o.corners).map(|c| c.uv[0].hypot(c.uv[1])).fold(0.0, f64::max);
        let far = 2.0 * reach.atan();
        let rings = (far / step).ceil().min(400.0) as usize;
        for ring in 0..=rings {
            let polar = far * ring as f64 / rings.max(1) as f64;
            let count = (std::f64::consts::TAU * polar.sin() / step).ceil().clamp(1.0, 800.0) as usize;
            let r = (polar / 2.0).tan();
            for i in 0..count {
                let (s, c) = (std::f64::consts::TAU * (i as f64 + 0.5 * (ring % 2) as f64) / count as f64).sin_cos();
                // How long a step is here in the view.
                let local = step * (1.0 + r * r) / 2.0;
                self.cdt.insert_inside([r * c, r * s], local * 0.5);
            }
        }
        self.emit(mesh, paint, &same, |uv| (point(uv), up(uv)));
        paint.finish(mesh, fine)
    }
}

/// How the vertices of a face look.
struct Paint {
    reversed: bool,
    color: [u8; 4],
    /// Number of its first vertex.
    vertices: usize,
}

impl Paint {
    fn add(&self, mesh: &mut Mesh, point: Point, normal: Point) {
        let way = if self.reversed { -1.0 } else { 1.0 };
        mesh.positions.push(point);
        mesh.normals.push(normal.map(|c| (c * way) as f32));
        mesh.colors.push(self.color);
    }

    fn triangle(&self, mesh: &mut Mesh, [a, b, c]: [u32; 3]) {
        // At a pole two corners may be the same point.
        let [p, q, r] = [a, b, c].map(|i| mesh.positions[i as usize]);
        if p != q && q != r && r != p {
            mesh.triangles.push(if self.reversed { [a, c, b] } else { [a, b, c] });
        }
    }

    /// Checks the triangles of the face.
    fn finish(&self, mesh: &mut Mesh, fine: bool) -> Result<bool, Refusal> {
        let start = mesh.triangles.iter().rposition(|t| (t[0] as usize) < self.vertices).map_or(0, |i| i + 1);
        // At a pole the surface has no front of its own, and the one found
        // next to it may be on the far side, as past the tip of a cone. The
        // triangles around tell which side the face is on.
        let count = mesh.positions.len() - self.vertices;
        let mut against = vec![(0u32, 0u32); count];
        for t in &mesh.triangles[start..] {
            let [p, q, r] = t.map(|i| mesh.positions[i as usize]);
            let front = cross(sub(q, p), sub(r, p));
            for v in t {
                let seen = &mut against[*v as usize - self.vertices];
                seen.0 += 1;
                seen.1 += u32::from(dot(front, mesh.normals[*v as usize].map(f64::from)) < 0.0);
            }
        }
        for (i, (around, opposed)) in against.into_iter().enumerate() {
            if around > 0 && opposed == around {
                let normal = &mut mesh.normals[self.vertices + i];
                *normal = normal.map(|c| -c);
            }
        }
        let (mut all, mut turned) = (0.0, 0.0);
        for t in &mesh.triangles[start..] {
            let [p, q, r] = t.map(|i| mesh.positions[i as usize]);
            let front = cross(sub(q, p), sub(r, p));
            let size = length(front);
            let way: f64 = t.iter().map(|i| dot(front, mesh.normals[*i as usize].map(f64::from))).sum();
            all += size;
            if way < 0.0 {
                turned += size;
            }
        }
        if turned > all * 0.3 {
            return Err(Refusal::OffSurface);
        }
        // Edges that are coarser than the face is wide fold it over.
        Ok(fine && turned <= all * 0.005)
    }
}

fn is_convex(corners: &[Corner]) -> bool {
    (0..corners.len()).all(|i| {
        let [a, b, c] = [0, 1, 2].map(|k| corners[(i + k) % corners.len()].uv);
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 0.0
    })
}

fn full_ball(center: Point, radius: f64, step: f64, mesh: &mut Mesh, paint: &Paint) {
    let rows = (std::f64::consts::PI / step).ceil().clamp(4.0, 400.0) as usize;
    let count = rows * 2;
    let base = paint.vertices as u32;
    for row in 0..=rows {
        let (s, z) = (std::f64::consts::PI * row as f64 / rows as f64).sin_cos();
        for i in 0..=count {
            let (y, x) = (std::f64::consts::TAU * (i % count) as f64 / count as f64).sin_cos();
            let out = [x * s, y * s, z];
            let out = if row == 0 || row == rows { [0.0, 0.0, z] } else { out };
            paint.add(mesh, along(center, out, radius), out);
        }
    }
    let at = |row: usize, i: usize| base + (row * (count + 1) + i) as u32;
    for row in 0..rows {
        for i in 0..count {
            paint.triangle(mesh, [at(row, i), at(row + 1, i), at(row + 1, i + 1)]);
            paint.triangle(mesh, [at(row, i), at(row + 1, i + 1), at(row, i + 1)]);
        }
    }
}

/// Removes the faces that will be made again.
fn take_out(mesh: &mut Mesh, parts: &mut Vec<Part>, again: impl Fn(u32) -> bool, taken: &mut Vec<(u32, Mesh)>) {
    let (mut vertices, mut triangles) = (0, 0);
    parts.retain_mut(|part| {
        let (v, t) = (part.vertices.clone(), part.triangles.clone());
        if again(part.face) {
            // Parts before this one only ever move to lower places.
            let base = v.start as u32;
            taken.push((
                part.face,
                Mesh {
                    positions: mesh.positions[v.clone()].to_vec(),
                    normals: mesh.normals[v.clone()].to_vec(),
                    colors: mesh.colors[v].to_vec(),
                    triangles: mesh.triangles[t].iter().map(|c| c.map(|i| i - base)).collect(),
                    ..Mesh::default()
                },
            ));
            return false;
        }
        let back = (v.start - vertices) as u32;
        mesh.positions.copy_within(v.clone(), vertices);
        mesh.normals.copy_within(v.clone(), vertices);
        mesh.colors.copy_within(v.clone(), vertices);
        for (to, from) in (triangles..).zip(t.clone()) {
            mesh.triangles[to] = mesh.triangles[from].map(|i| i - back);
        }
        part.vertices = vertices..vertices + v.len();
        part.triangles = triangles..triangles + t.len();
        (vertices, triangles) = (part.vertices.end, part.triangles.end);
        true
    });
    mesh.positions.truncate(vertices);
    mesh.normals.truncate(vertices);
    mesh.colors.truncate(vertices);
    mesh.triangles.truncate(triangles);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::Curve;
    use crate::math::Frame;
    use crate::shape::Edge;
    use crate::size::limits;
    use std::f64::consts::PI;

    fn at(z: f64) -> Frame {
        Frame::new([0.0, 0.0, z], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0])
    }

    fn ring(shape: &mut Shape, z: f64, radius: f64) -> u32 {
        let v = shape.vertex([radius, 0.0, z]);
        let c = shape.curve(Curve::circle(at(z), radius));
        shape.edge(Edge { curve: c, ends: [v, v], reversed: false, range: None })
    }

    fn mesh(shape: &Shape) -> Mesh {
        let size = shape.extent(0).size().max(1.0);
        let mesh = Mesher::new(shape).body(0, limits(size, size));
        assert!(mesh.refused.is_empty(), "{:?}", mesh.refused);
        mesh
    }

    fn area(mesh: &Mesh) -> f64 {
        mesh.triangles.iter().map(|t| t.map(|v| mesh.positions[v as usize])).map(|[a, b, c]| length(cross(sub(b, a), sub(c, a))) / 2.0).sum()
    }

    /// Share of the area whose triangles and normals face away from `inside`.
    fn outward(mesh: &Mesh, inside: impl Fn(Point) -> Point) -> f64 {
        let (mut all, mut out) = (0.0, 0.0);
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|v| mesh.positions[v as usize]);
            let front = cross(sub(b, a), sub(c, a));
            let middle = scale(add(add(a, b), c), 1.0 / 3.0);
            let away = sub(middle, inside(middle));
            all += length(front);
            let normals = t.iter().all(|v| dot(mesh.normals[*v as usize].map(f64::from), away) > 0.0);
            if dot(front, away) > 0.0 && normals {
                out += length(front);
            }
        }
        out / all
    }

    fn close(value: f64, exact: f64, share: f64) -> bool {
        (value - exact).abs() <= exact * share
    }

    fn axis(p: Point) -> Point {
        [0.0, 0.0, p[2]]
    }

    #[test]
    fn a_cylinder_with_or_without_its_seam() {
        for seam in [true, false] {
            let mut shape = Shape::default();
            let (bottom, top) = (ring(&mut shape, 0.0, 5.0), ring(&mut shape, 10.0, 5.0));
            let side = shape.surface(Surface::Cylinder { frame: at(0.0), radius: 5.0 });
            shape.body();
            shape.face(side, false, [0; 4]);
            if seam {
                let ends = [shape.edges[bottom as usize].ends[0], shape.edges[top as usize].ends[0]];
                let up = shape.edge(Edge { curve: NONE, ends, reversed: false, range: None });
                shape.add_loop([Coedge::new(bottom, false), Coedge::new(up, false), Coedge::new(top, true), Coedge::new(up, true)]);
            } else {
                shape.add_loop([Coedge::new(bottom, false)]);
                shape.add_loop([Coedge::new(top, true)]);
            }
            let mesh = mesh(&shape);
            assert!(close(area(&mesh), 2.0 * PI * 5.0 * 10.0, 0.01), "{seam} {}", area(&mesh));
            assert!(outward(&mesh, axis) > 0.999);
            // The seam is no feature line.
            assert_eq!(mesh.edges.len(), 2);
        }
    }

    #[test]
    fn a_thin_ring_round_a_cylinder() {
        let mut shape = Shape::default();
        let (bottom, top) = (ring(&mut shape, 0.0, 5.0), ring(&mut shape, 0.01, 5.0));
        let side = shape.surface(Surface::Cylinder { frame: at(0.0), radius: 5.0 });
        shape.face(side, false, [0; 4]);
        shape.add_loop([Coedge::new(bottom, false)]);
        shape.add_loop([Coedge::new(top, true)]);
        let mesh = mesh(&shape);
        assert!(close(area(&mesh), 2.0 * PI * 5.0 * 0.01, 0.01), "{}", area(&mesh));
        assert!(outward(&mesh, axis) > 0.999);
    }

    #[test]
    fn a_cone_up_to_its_tip() {
        let mut shape = Shape::default();
        let bottom = ring(&mut shape, 0.0, 5.0);
        let cone = shape.surface(Surface::Cone { frame: at(0.0), radius: 5.0, slope: -0.5 });
        shape.face(cone, false, [0; 4]);
        shape.add_loop([Coedge::new(bottom, false)]);
        let mesh = mesh(&shape);
        // The tip is 10 above the ground.
        assert!(close(area(&mesh), PI * 5.0 * 125f64.sqrt(), 0.01), "{}", area(&mesh));
        // Also the normals at the tip, which the surface does not have.
        assert!(outward(&mesh, axis) > 0.999);
    }

    #[test]
    fn a_tapered_wall_is_no_needle() {
        // Of a wall that leans by a degree, one of the two rings is missing.
        let mut shape = Shape::default();
        let bottom = ring(&mut shape, 0.0, 5.0);
        let top = ring(&mut shape, 10.0, 5.0 - 10.0 * 0.0175);
        let wall = shape.surface(Surface::Cone { frame: at(0.0), radius: 5.0, slope: -0.0175 });
        shape.face(wall, false, [0; 4]);
        shape.add_loop([Coedge::new(bottom, false)]);
        shape.face(wall, false, [0; 4]);
        shape.add_loop([Coedge::new(bottom, false)]);
        shape.add_loop([Coedge::new(top, true)]);
        let mesh = Mesher::new(&shape).body(0, limits(10.0, 10.0));
        assert_eq!(mesh.refused.len(), 1);
        assert!(mesh.positions.iter().all(|p| p[2] < 10.001));
        assert!(close(area(&mesh), 2.0 * PI * 4.9125 * 10.0, 0.01), "{}", area(&mesh));
    }

    #[test]
    fn whole_balls_and_rings() {
        let mut shape = Shape::default();
        let ball = shape.surface(Surface::Sphere { frame: at(0.0), radius: 3.0 });
        let torus = shape.surface(Surface::Torus { frame: at(0.0), major: 8.0, minor: 2.0 });
        shape.face(ball, false, [0; 4]);
        shape.face(torus, false, [0; 4]);
        let mesh = mesh(&shape);
        assert!(close(area(&mesh), 4.0 * PI * 9.0 + 4.0 * PI * PI * 16.0, 0.01), "{}", area(&mesh));
        let middle = |p: Point| if length(p) < 4.0 { [0.0; 3] } else { scale(unit([p[0], p[1], 0.0]).unwrap(), 8.0) };
        assert!(outward(&mesh, middle) > 0.999);
    }

    #[test]
    fn half_a_ball() {
        let mut shape = Shape::default();
        let equator = ring(&mut shape, 0.0, 4.0);
        let ball = shape.surface(Surface::Sphere { frame: at(0.0), radius: 4.0 });
        shape.face(ball, false, [0; 4]);
        shape.add_loop([Coedge::new(equator, false)]);
        let mesh = mesh(&shape);
        assert!(close(area(&mesh), 2.0 * PI * 16.0, 0.01), "{}", area(&mesh));
        assert!(mesh.positions.iter().all(|p| p[2] > -1e-9));
    }

    #[test]
    fn holes_and_loops_that_run_the_wrong_way() {
        let mut shape = Shape::default();
        let corners = [[-10.0, -10.0, 0.0], [-10.0, 10.0, 0.0], [10.0, 10.0, 0.0], [10.0, -10.0, 0.0]];
        let v: Vec<u32> = corners.iter().map(|p| shape.vertex(*p)).collect();
        // Clockwise seen from the front, and the holes anticlockwise.
        let sides: Vec<Coedge> =
            (0..4).map(|i| Coedge::new(shape.edge(Edge { curve: NONE, ends: [v[i], v[(i + 1) % 4]], reversed: false, range: None }), false)).collect();
        let holes: Vec<u32> = (0..3)
            .map(|i| {
                let centre = [-5.0 + 5.0 * f64::from(i), 0.0, 0.0];
                let start = shape.vertex([centre[0] + 1.0, 0.0, 0.0]);
                let c = shape.curve(Curve::circle(Frame::new(centre, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]), 1.0));
                shape.edge(Edge { curve: c, ends: [start, start], reversed: false, range: None })
            })
            .collect();
        let plane = shape.surface(Surface::Plane(Frame::WORLD));
        shape.face(plane, false, [0; 4]);
        for hole in holes {
            shape.add_loop([Coedge::new(hole, false)]);
        }
        shape.add_loop(sides);
        let mesh = mesh(&shape);
        assert!(close(area(&mesh), 400.0 - 3.0 * PI, 0.002), "{}", area(&mesh));
        assert!(outward(&mesh, |p| sub(p, [0.0, 0.0, 1.0])) > 0.999);
    }

    #[test]
    fn hollows_face_into_themselves() {
        let mut shape = Shape::default();
        let outer = shape.surface(Surface::Sphere { frame: at(0.0), radius: 10.0 });
        let inner = shape.surface(Surface::Sphere { frame: at(0.0), radius: 5.0 });
        // Both as the file has them: inside out, and the hollow outwards.
        shape.face(outer, true, [0; 4]);
        shape.face(inner, false, [0; 4]);
        let mut mesh = mesh(&shape);
        mesh.turn_shells(&[0..1, 1..2]);
        let split = mesh.faces[0].1 as usize;
        let part = |range: Range<usize>| Mesh { triangles: mesh.triangles[range].to_vec(), ..mesh.clone() };
        assert!(outward(&part(0..split), |_| [0.0; 3]) > 0.999);
        assert!(outward(&part(split..mesh.triangles.len()), |p| scale(p, 2.0)) > 0.999);
    }
}
