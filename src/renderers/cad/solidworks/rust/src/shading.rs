//! Views that were saved shaded. The drawing keeps the triangles of the model;
//! here they become filled areas, without what is behind others.

use uniview_model::{Mesh, Node, Placement, Scene};

use crate::commands::Point;
use crate::curves::P;
use crate::document::View;

/// The colour of a part that has none, as in SolidWorks.
const USUAL: [u8; 4] = [202, 209, 238, 255];
/// How far a model can be from the lines of its view, in millimetres.
const NEAR: f64 = 1.0;
/// The box of a view is larger where dimensions are around it. A model that
/// fills less than this share of either side is another one.
const LEAST: f64 = 0.4;
/// Dots along the longer side of a view when looking for what is hidden.
const DOTS: f64 = 1000.0;
/// Smaller dots than this only take time, in millimetres.
const SMALLEST_DOT: f64 = 0.05;
/// With more dots than this in all triangles together it would take too long.
const MOST_DOTS: f64 = 5e8;
/// Parts of triangles are not divided further than this, in dots.
const SMALLEST: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    /// In millimetres on the sheet; the third is towards the viewer.
    pub at: Point,
    /// The last one is the opacity.
    pub rgba: [u8; 4],
}

impl Corner {
    fn is_opaque(&self) -> bool {
        self.rgba[3] == u8::MAX
    }
}

#[derive(Default)]
pub struct Shaded {
    pub triangles: Vec<[Corner; 3]>,
    /// The edges of the model that can be seen.
    pub lines: Vec<Vec<P>>,
}

/// The model that is seen in a view, by its size there. `lines` is that of the
/// lines of the view, if it has any.
pub fn find(models: &[Scene], view: &View, lines: Option<[f64; 4]>) -> Option<usize> {
    let sizes = models.iter().enumerate().filter_map(|(i, model)| {
        let place = placing(view);
        let mut size = NOTHING;
        for (node, mesh) in meshes(model) {
            size = mesh.positions.iter().fold(size, |size, p| with(size, place(&node.placement, p)));
        }
        let fits = match lines {
            Some(lines) => size.iter().zip(lines).all(|(a, b)| (a - b).abs() < NEAR),
            None => {
                let [x0, y0, x1, y1] = view.corners.map(|v| v * 1000.0);
                let is_inside = size[0] > x0 - NEAR && size[1] > y0 - NEAR && size[2] < x1 + NEAR && size[3] < y1 + NEAR;
                is_inside && (size[2] - size[0] > LEAST * (x1 - x0) || size[3] - size[1] > LEAST * (y1 - y0))
            }
        };
        fits.then_some((i, (size[2] - size[0]) + (size[3] - size[1])))
    });
    sizes.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

/// A view of a model.
pub fn shade(model: &Scene, view: &View) -> Shaded {
    let (mut triangles, edges) = project(model, view);
    let mut depths = Depths::new(&triangles);
    // Others can be seen through what is not opaque, so that comes last, the
    // nearest at the end.
    let place = |triangle: &[Corner; 3]| match triangle[0].is_opaque() {
        true => f64::MIN,
        false => triangle.iter().map(|corner| corner.at[2]).sum(),
    };
    triangles.sort_by(|a, b| place(a).total_cmp(&place(b)));
    triangles.iter().filter(|triangle| triangle[0].is_opaque()).for_each(|triangle| depths.add(triangle));
    let mut shaded = Shaded::default();
    triangles.iter().for_each(|triangle| depths.add_visible(*triangle, &mut shaded.triangles));
    edges.iter().for_each(|edge| depths.add_visible_line(edge, &mut shaded.lines));
    shaded
}

fn meshes(model: &Scene) -> impl Iterator<Item = (&Node, &Mesh)> {
    model.nodes.iter().flat_map(move |node| node.meshes.iter().map(move |mesh| (node, &model.meshes[*mesh as usize])))
}

/// From a mesh to the sheet, both in millimetres.
fn placing(view: &View) -> impl Fn(&Placement, &Point) -> Point + '_ {
    |placement, p| {
        let p = placement.map(|row| (row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]) / 1000.0);
        view.to_sheet.apply(view.to_view.apply(p)).map(|v| v * 1000.0)
    }
}

/// Left, bottom, right and top of nothing.
pub const NOTHING: [f64; 4] = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];

/// The size with one more point.
pub fn with([x0, y0, x1, y1]: [f64; 4], [x, y, _]: Point) -> [f64; 4] {
    [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
}

type Projected = (Vec<[Corner; 3]>, Vec<Vec<Point>>);

fn project(model: &Scene, view: &View) -> Projected {
    let (mut triangles, mut edges) = (Vec::new(), Vec::new());
    let place = placing(view);
    for (node, mesh) in meshes(model) {
        let points: Vec<Point> = mesh.positions.iter().map(|p| place(&node.placement, p)).collect();
        let color = |i: usize| node.color.or(mesh.colors.get(i).copied()).filter(|color| color[3] > 0).unwrap_or(USUAL);
        let light = |i: usize| {
            let normal = mesh.normals.get(i)?.map(f64::from);
            let turned = node.placement.map(|row| row[0] * normal[0] + row[1] * normal[1] + row[2] * normal[2]);
            Some(brightness(view.to_view.turn(turned)))
        };
        for triangle in &mesh.triangles {
            let corners = triangle.map(|i| i as usize);
            let [a, b, c] = corners.map(|i| points[i]);
            let flat = brightness(cross(minus(b, a), minus(c, a)));
            triangles.push(corners.map(|i| {
                let light = light(i).unwrap_or(flat);
                let [r, g, b, opacity] = color(i);
                let [r, g, b] = [r, g, b].map(|v| (f64::from(v) * light) as u8);
                Corner { at: points[i], rgba: [r, g, b, opacity] }
            }));
        }
        edges.extend(mesh.edges.iter().flatten().map(|edge| edge.iter().map(|p| place(&node.placement, p)).collect()));
    }
    (triangles, edges)
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Of a surface with this normal, whichever of its sides is seen.
fn brightness(normal: Point) -> f64 {
    const LIGHT: Point = [-0.3, 0.5, 0.81];
    let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
    if length == 0.0 {
        return 1.0;
    }
    let towards = if normal[2] < 0.0 { -1.0 } else { 1.0 };
    let share = towards * (0..3).map(|i| normal[i] * LIGHT[i]).sum::<f64>() / length;
    0.45 + 0.55 * share.max(0.0)
}

/// How near the nearest triangle is at every dot of a view.
struct Depths {
    corner: P,
    dot: f64,
    width: usize,
    height: usize,
    depths: Vec<f32>,
}

impl Depths {
    fn new(triangles: &[[Corner; 3]]) -> Self {
        let [x0, y0, x1, y1] = triangles.iter().flatten().fold(NOTHING, |size, corner| with(size, corner.at));
        let area: f64 = triangles.iter().map(|[a, b, c]| cross(minus(b.at, a.at), minus(c.at, a.at))[2].abs() / 2.0).sum();
        let dot = ((x1 - x0).max(y1 - y0) / DOTS).max(SMALLEST_DOT).max((area / MOST_DOTS).sqrt());
        let [width, height] = [x1 - x0, y1 - y0].map(|side| (side / dot) as usize + 3);
        Self { corner: [x0 - dot, y0 - dot], dot, width, height, depths: vec![f32::MIN; width * height] }
    }

    fn on_grid(&self, p: Point) -> Point {
        [(p[0] - self.corner[0]) / self.dot, (p[1] - self.corner[1]) / self.dot, p[2]]
    }

    /// Calls `see` with every dot in a triangle and the depth there.
    fn each_dot(&self, triangle: &[Corner; 3], mut see: impl FnMut(usize, f32)) {
        let [a, b, c] = triangle.map(|corner| self.on_grid(corner.at));
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-9 {
            return;
        }
        let [x0, y0, x1, y1] = [a, b, c].into_iter().fold(NOTHING, with);
        // How the shares of the second and the third corner change along a row.
        let (dv, dw) = ((c[1] - a[1]) / area, (a[1] - b[1]) / area);
        for y in y0.ceil().max(0.0) as usize..=(y1.floor() as usize).min(self.height - 1) {
            let py = y as f64 - a[1];
            let (v, w) = (-(py * (c[0] - a[0]) + a[0] * (c[1] - a[1])) / area, ((b[0] - a[0]) * py + a[0] * (b[1] - a[1])) / area);
            // Where all three shares are above zero.
            let (mut from, mut to) = (x0.ceil().max(0.0), x1.floor().min(self.width as f64 - 1.0));
            for (share, change) in [(v, dv), (w, dw), (1.0 - v - w, -dv - dw)] {
                let at = -(share + 1e-9) / change;
                if change > 0.0 {
                    from = from.max(at.ceil());
                } else if change < 0.0 {
                    to = to.min(at.floor());
                } else if share < -1e-9 {
                    to = -1.0;
                }
            }
            for x in from as usize..(to + 1.0).max(from) as usize {
                let (v, w) = (v + x as f64 * dv, w + x as f64 * dw);
                see(y * self.width + x, (a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2])) as f32);
            }
        }
    }

    fn add(&mut self, triangle: &[Corner; 3]) {
        let mut depths = std::mem::take(&mut self.depths);
        self.each_dot(triangle, |i, depth| depths[i] = depths[i].max(depth));
        self.depths = depths;
    }

    /// The farthest that can be seen around a place.
    fn farthest_near(&self, p: Point) -> f32 {
        let [x, y, _] = self.on_grid(p).map(|v| v.round() as usize);
        let near = |i: usize, end: usize| i.saturating_sub(1)..(i + 2).min(end);
        near(y, self.height).flat_map(|y| near(x, self.width).map(move |x| self.depths[y * self.width + x])).fold(f32::MAX, f32::min)
    }

    /// Adds what can be seen of a triangle, in pieces where another one hides
    /// a part of it.
    fn add_visible(&self, triangle: [Corner; 3], found: &mut Vec<[Corner; 3]>) {
        let near = (0.25 * self.dot) as f32;
        let mut left = vec![triangle];
        while let Some(triangle) = left.pop() {
            let (mut all, mut seen) = (0, 0);
            self.each_dot(&triangle, |i, depth| {
                all += 1;
                seen += usize::from(depth + near >= self.depths[i]);
            });
            if all == 0 {
                // It is between the dots.
                let middle = [0, 1, 2].map(|i| triangle.iter().map(|corner| corner.at[i]).sum::<f64>() / 3.0);
                (all, seen) = (1, usize::from(middle[2] as f32 + near >= self.farthest_near(middle)));
            }
            if seen == all {
                found.push(triangle);
            } else if seen > 0 {
                let side = |i: usize| {
                    let [x, y, _] = minus(triangle[(i + 1) % 3].at, triangle[i].at);
                    x.hypot(y)
                };
                let longest = (0..3).max_by(|a, b| side(*a).total_cmp(&side(*b))).unwrap_or(0);
                if side(longest) > SMALLEST * self.dot {
                    let [a, b, c] = [0, 1, 2].map(|i| triangle[(longest + i) % 3]);
                    let middle = half_way(a, b);
                    left.extend([[a, middle, c], [middle, b, c]]);
                } else if 2 * seen >= all {
                    found.push(triangle);
                }
            }
        }
    }

    /// Adds the parts of a line on the surface that can be seen.
    fn add_visible_line(&self, line: &[Point], found: &mut Vec<Vec<P>>) {
        let near = self.dot as f32;
        let mut open: Vec<P> = Vec::new();
        let mut close = |open: &mut Vec<P>, last: Option<P>| {
            open.extend(last.filter(|last| open.last() != Some(last)));
            found.extend((open.len() > 1).then(|| std::mem::take(open)));
            open.clear();
        };
        let mut last = None;
        for pair in line.windows(2) {
            let [dx, dy, dz] = minus(pair[1], pair[0]);
            let steps = (dx.hypot(dy) / self.dot).ceil().clamp(1.0, 1e4) as usize;
            for i in 0..=steps {
                let share = i as f64 / steps as f64;
                let p = [pair[0][0] + share * dx, pair[0][1] + share * dy, pair[0][2] + share * dz];
                if (p[2] as f32 + near) < self.farthest_near(p) {
                    close(&mut open, last.take());
                    continue;
                }
                let p = [p[0], p[1]];
                // A straight run needs no more than its ends.
                if open.is_empty() || i == steps {
                    open.push(p);
                }
                last = Some(p);
            }
        }
        close(&mut open, last);
    }
}

fn half_way(a: Corner, b: Corner) -> Corner {
    let middle = |i: usize| ((u16::from(a.rgba[i]) + u16::from(b.rgba[i])) / 2) as u8;
    Corner { at: [0, 1, 2].map(|i| (a.at[i] + b.at[i]) / 2.0), rgba: [middle(0), middle(1), middle(2), middle(3)] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Transform;

    const RED: [u8; 4] = [255, 0, 0, 255];

    /// A square in millimetres, with its edges.
    fn square(corner: Point, side: f64) -> Mesh {
        let [x, y, z] = corner;
        let positions = vec![[x, y, z], [x + side, y, z], [x + side, y + side, z], [x, y + side, z]];
        let around = [0, 1, 2, 3, 0].map(|i| positions[i]).to_vec();
        Mesh { positions, triangles: vec![[0, 1, 2], [0, 2, 3]], edges: Some(vec![around]), ..Mesh::default() }
    }

    fn model(meshes: Vec<Mesh>) -> Scene {
        let nodes = (0..meshes.len()).map(|i| Node { meshes: vec![i as u32], color: (i == 1).then_some(RED), ..Node::new("", None) });
        Scene { nodes: nodes.collect(), meshes, ..Scene::default() }
    }

    fn view(corners: [f64; 4]) -> View {
        let transform = Transform { axes: Transform::UPRIGHT, offset: [0.0; 3], scale: 1.0 };
        let corners = corners.map(|v| v / 1000.0);
        View { commands: None, sketches: None, to_view: transform.clone(), to_sheet: transform, sheet: 0, outlines: Vec::new(), is_shaded: true, corners, model: None }
    }

    fn area(triangles: &[[Corner; 3]]) -> f64 {
        triangles.iter().map(|[a, b, c]| cross(minus(b.at, a.at), minus(c.at, a.at))[2].abs() / 2.0).sum()
    }

    #[test]
    fn leaves_out_what_is_behind() {
        // A square before the middle of a larger one, and one that is all behind.
        let model = model(vec![square([0.0; 3], 100.0), square([25.0, 25.0, 10.0], 50.0), square([10.0, 10.0, -5.0], 30.0)]);
        let shaded = shade(&model, &view([0.0, 0.0, 100.0, 100.0]));
        let (red, other): (Vec<_>, Vec<_>) = shaded.triangles.iter().partition(|triangle| triangle[0].rgba[1] == 0);
        assert!((area(&red) - 2500.0).abs() < 1.0 && (area(&other) - 7500.0).abs() < 30.0, "{} {}", area(&red), area(&other));
        assert!(shaded.triangles.iter().all(|triangle| triangle[0].at[2] >= 0.0));
        let length = |line: &Vec<P>| line.windows(2).map(|pair| crate::curves::length(pair[0], pair[1])).sum::<f64>();
        let lengths: Vec<f64> = shaded.lines.iter().map(length).collect();
        assert!(lengths.len() == 2 && (lengths[0] - 400.0).abs() < 1.0 && (lengths[1] - 200.0).abs() < 1.0, "{lengths:?}");
    }

    #[test]
    fn shows_what_is_behind_a_clear_part() {
        // The red square is before the other one, but can be seen through.
        let mut model = model(vec![square([0.0; 3], 100.0), square([25.0, 25.0, 10.0], 50.0)]);
        model.nodes[1].color = Some([255, 0, 0, 100]);
        let shaded = shade(&model, &view([0.0, 0.0, 100.0, 100.0]));
        let [.., first, second] = &shaded.triangles[..] else { panic!("too few") };
        assert_eq!([first, second].map(|triangle| triangle[0].rgba[3]), [100; 2]);
        let (red, other): (Vec<_>, Vec<_>) = shaded.triangles.iter().partition(|triangle| !triangle[0].is_opaque());
        assert!((area(&red) - 2500.0).abs() < 1.0 && (area(&other) - 10000.0).abs() < 1.0, "{} {}", area(&red), area(&other));
    }

    #[test]
    fn finds_the_model_of_a_view_by_its_size() {
        let models = [model(vec![square([0.0; 3], 5.0)]), model(vec![square([0.0; 3], 60.0)]), model(vec![square([0.0; 3], 200.0)])];
        // The box of a view has dimensions around it.
        let around = view([-20.0, -5.0, 90.0, 65.0]);
        assert_eq!(find(&models, &around, None), Some(1));
        assert_eq!(find(&models[..1], &around, None), None);
        assert_eq!(find(&models, &around, Some([0.0, 0.0, 200.0, 200.4])), Some(2));
        assert_eq!(find(&models, &around, Some([0.0, 0.0, 30.0, 60.0])), None);
        assert_eq!(find(&[Scene::default()], &around, None), None);
    }

    #[test]
    fn survives_places_that_are_no_numbers() {
        let mut broken = square([0.0; 3], 10.0);
        broken.positions[1] = [f64::NAN, f64::INFINITY, 1e300];
        broken.positions[2] = [1e30, -1e30, 0.0];
        shade(&model(vec![broken.clone()]), &view([0.0; 4]));
        assert_eq!(find(&[model(vec![broken])], &view([0.0, 0.0, 10.0, 10.0]), None), None);
    }
}
