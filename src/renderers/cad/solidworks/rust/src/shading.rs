//! Views that were saved shaded. The drawing keeps the triangles of the model;
//! here they become filled areas, without what is behind others.

use std::f64::consts::PI;

use uniview_model::{Mesh, Node, Placement, Scene};

use crate::commands::{Command, Point};
use crate::curves::{self, Curve, P};
use crate::document::View;
use crate::png;

/// The colour of a part that has none, as in SolidWorks.
const USUAL: [u8; 4] = [202, 209, 238, 255];
/// How far a model can be from the lines of its view, in millimetres.
const NEAR: f64 = 1.0;
/// The box of a view is larger where dimensions are around it. A model that
/// fills less than this share of either side is another one.
const LEAST: f64 = 0.4;
/// Dots along the longer side of a view when looking for what is hidden.
const DOTS: f64 = 1000.0;
/// A model with more triangles becomes a picture: so many small areas would
/// keep the viewer busy at every movement.
const MANY: usize = 30_000;
/// Dots along the longer side of that picture.
const PICTURE_DOTS: f64 = 1600.0;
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
    /// Instead of triangles, if there are many.
    pub picture: Option<Painted>,
}

pub struct Painted {
    /// Left, bottom, right and top in millimetres on the sheet.
    pub corners: [f64; 4],
    /// A PNG file.
    pub file: Vec<u8>,
}

/// The part of a model that a detail shows, in millimetres on the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    pub centre: P,
    pub radius: f64,
}

impl Circle {
    fn has(&self, p: Point) -> bool {
        (p[0] - self.centre[0]).hypot(p[1] - self.centre[1]) <= self.radius
    }

    /// The part of a size that is in the box around the circle.
    fn cut(&self, size: [f64; 4]) -> [f64; 4] {
        let ([x, y], r) = (self.centre, self.radius);
        [size[0].max(x - r), size[1].max(y - r), size[2].min(x + r), size[3].min(y + r)]
    }

    /// The same place of the model in another view, if that shows the model
    /// from the same side.
    fn in_view(&self, from: &View, to: &View) -> Option<Self> {
        let is_same = (0..9).all(|i| (from.to_view.axes[i / 3][i % 3] - to.to_view.axes[i / 3][i % 3]).abs() < 1e-6);
        let scale = |view: &View| view.to_view.scale * view.to_sheet.scale;
        let offset = |view: &View, i: usize| 1000.0 * (view.to_view.offset[i] * view.to_sheet.scale + view.to_sheet.offset[i]);
        let larger = scale(to) / scale(from);
        let centre = [0, 1].map(|i| (self.centre[i] - offset(from, i)) * larger + offset(to, i));
        is_same.then_some(Self { centre, radius: self.radius * larger })
    }
}

/// The circles that other views draw around a detail, as they are in `view`.
pub fn circles(views: &[View], view: usize, display: &[u8]) -> Vec<Circle> {
    let others = views.iter().enumerate().filter(|(i, _)| *i != view).map(|(_, other)| other);
    let found = others.flat_map(|other| {
        let arcs = other.commands.into_iter().flat_map(|list| list.commands(display));
        arcs.filter_map(|command| {
            let Command::Arc(arc) = command else { return None };
            // The letter of the detail can be in a gap.
            let (points, Curve::Even(turn)) = curves::arc(&arc) else { return None };
            let is_round = turn.abs() * (points.len() - 1) as f64 > PI;
            let [x, y, _] = arc.centre.map(|v| v * 1000.0);
            let radius = (arc.start[0] - arc.centre[0]).hypot(arc.start[1] - arc.centre[1]) * 1000.0;
            Circle { centre: [x, y], radius }.in_view(other, &views[view]).filter(|_| is_round)
        })
    });
    found.collect()
}

/// The model that a detail shows, and the circle around it: of all circles the
/// one that is best in the middle of the view.
pub fn find_detail(models: &[Scene], view: &View, circles: &[Circle]) -> Option<(usize, Circle)> {
    let [x0, y0, x1, y1] = view.corners.map(|v| v * 1000.0);
    let sizes = models.iter().map(|model| size_of(model, view)).enumerate();
    let all = sizes.flat_map(|(i, size)| circles.iter().map(move |circle| (i, *circle, circle.cut(size))));
    let away = |size: &[f64; 4]| (size[0] + size[2] - x0 - x1).hypot(size[1] + size[3] - y0 - y1);
    let best = all.filter(|(.., size)| fills(size, view)).min_by(|a, b| away(&a.2).total_cmp(&away(&b.2)))?;
    Some((best.0, best.1))
}

/// Left, bottom, right and top of a model in a view.
fn size_of(model: &Scene, view: &View) -> [f64; 4] {
    let place = placing(view);
    meshes(model).fold(NOTHING, |size, (node, mesh)| mesh.positions.iter().fold(size, |size, p| with(size, place(&node.placement, p))))
}

/// Whether this can be all that is in the box of a view.
fn fills(size: &[f64; 4], view: &View) -> bool {
    let [x0, y0, x1, y1] = view.corners.map(|v| v * 1000.0);
    let is_inside = size[0] > x0 - NEAR && size[1] > y0 - NEAR && size[2] < x1 + NEAR && size[3] < y1 + NEAR;
    let is_some = size[2] > size[0] && size[3] > size[1];
    is_inside && is_some && (size[2] - size[0] > LEAST * (x1 - x0) || size[3] - size[1] > LEAST * (y1 - y0))
}

/// The model that is seen in a view, by its size there. `lines` is that of the
/// lines of the view, if it has any.
pub fn find(models: &[Scene], view: &View, lines: Option<[f64; 4]>) -> Option<usize> {
    let sizes = models.iter().enumerate().filter_map(|(i, model)| {
        let size = size_of(model, view);
        let fits = match lines {
            Some(lines) => size.iter().zip(lines).all(|(a, b)| (a - b).abs() < NEAR),
            None => fills(&size, view),
        };
        fits.then_some((i, (size[2] - size[0]) + (size[3] - size[1])))
    });
    sizes.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

/// A view of a model.
pub fn shade(model: &Scene, view: &View) -> Shaded {
    let (mut triangles, edges) = project(model, view);
    if let Some(circle) = view.clip {
        let is_in = |[x0, y0, x1, y1]: [f64; 4]| x0 <= x1 && y0 <= y1;
        triangles.retain(|triangle| is_in(circle.cut(triangle.iter().fold(NOTHING, |size, corner| with(size, corner.at)))));
    }
    let is_many = triangles.len() > MANY;
    let mut depths = Depths::new(&triangles, view.clip, if is_many { PICTURE_DOTS } else { DOTS });
    // Others can be seen through what is not opaque, so that comes last, the
    // nearest at the end.
    let place = |triangle: &[Corner; 3]| match triangle[0].is_opaque() {
        true => f64::MIN,
        false => triangle.iter().map(|corner| corner.at[2]).sum(),
    };
    triangles.sort_by(|a, b| place(a).total_cmp(&place(b)));
    triangles.iter().filter(|triangle| triangle[0].is_opaque()).for_each(|triangle| depths.add(triangle));
    let mut shaded = Shaded::default();
    if is_many {
        shaded.picture = Some(depths.paint(&triangles));
    } else {
        triangles.iter().for_each(|triangle| depths.add_visible(*triangle, &mut shaded.triangles));
    }
    // Lines are not finer than the picture they are on.
    let shortest = if is_many { depths.dot } else { 0.0 };
    edges.iter().for_each(|edge| depths.add_visible_line(edge, shortest, &mut shaded.lines));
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
    /// Nothing is seen around it.
    clip: Option<Circle>,
}

impl Depths {
    fn new(triangles: &[[Corner; 3]], clip: Option<Circle>, dots: f64) -> Self {
        let size = triangles.iter().flatten().fold(NOTHING, |size, corner| with(size, corner.at));
        let [x0, y0, x1, y1] = clip.map_or(size, |circle| circle.cut(size));
        let area: f64 = triangles.iter().map(|[a, b, c]| cross(minus(b.at, a.at), minus(c.at, a.at))[2].abs() / 2.0).sum();
        let dot = ((x1 - x0).max(y1 - y0) / dots).max(SMALLEST_DOT).max((area / MOST_DOTS).sqrt());
        let [width, height] = [x1 - x0, y1 - y0].map(|side| (side / dot) as usize + 3);
        // Not a whole dot: on the edge between two triangles, dots would be in both.
        let corner = [x0 - 1.0137 * dot, y0 - 1.0071 * dot];
        let is_seen = |i: usize| clip.is_none_or(|circle| circle.has([corner[0] + (i % width) as f64 * dot, corner[1] + (i / width) as f64 * dot, 0.0]));
        let depths = (0..width * height).map(|i| if is_seen(i) { f32::MIN } else { f32::MAX }).collect();
        Self { corner, dot, width, height, depths, clip }
    }

    fn on_grid(&self, p: Point) -> Point {
        [(p[0] - self.corner[0]) / self.dot, (p[1] - self.corner[1]) / self.dot, p[2]]
    }

    /// Calls `see` with every dot in a triangle, the depth there, and how much
    /// the second and the third corner count.
    fn each_dot(&self, triangle: &[Corner; 3], mut see: impl FnMut(usize, f32, [f64; 2])) {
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
                see(y * self.width + x, (a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2])) as f32, [v, w]);
            }
        }
    }

    fn add(&mut self, triangle: &[Corner; 3]) {
        let mut depths = std::mem::take(&mut self.depths);
        self.each_dot(triangle, |i, depth, _| depths[i] = depths[i].max(depth));
        self.depths = depths;
    }

    /// What can be seen of the triangles, which are in the order of `shade`.
    fn paint(&self, triangles: &[[Corner; 3]]) -> Painted {
        // The colours are multiplied with their opacity.
        let mut dots = vec![[0f32; 4]; self.depths.len()];
        for triangle in triangles {
            let [a, b, c] = triangle.map(|corner| corner.rgba.map(f32::from));
            let opacity = a[3] / 255.0;
            self.each_dot(triangle, |i, depth, [v, w]| {
                if depth >= self.depths[i] {
                    let (v, w) = (v as f32, w as f32);
                    let color = [0, 1, 2].map(|k| a[k] + v * (b[k] - a[k]) + w * (c[k] - a[k]));
                    let [r, g, b] = color.map(|v| v * opacity);
                    dots[i] = [0, 1, 2, 3].map(|k| [r, g, b, a[3]][k] + (1.0 - opacity) * dots[i][k]);
                }
            });
        }
        let pixels: Vec<u8> = dots.into_iter().flat_map(|[r, g, b, a]| [r, g, b].map(|v| (v * 255.0 / a.max(1.0)) as u8).into_iter().chain([a as u8])).collect();
        let [x, y] = self.corner.map(|v| v - self.dot / 2.0);
        let corners = [x, y, x + self.width as f64 * self.dot, y + self.height as f64 * self.dot];
        Painted { corners, file: png::file(self.width as u32, self.height as u32, pixels.chunks_exact(4 * self.width).rev()) }
    }

    fn is_cut(&self, p: Point) -> bool {
        self.clip.is_some_and(|circle| !circle.has(p))
    }

    /// The farthest that can be seen around a place.
    fn farthest_near(&self, p: Point) -> f32 {
        if self.is_cut(p) {
            return f32::MAX;
        }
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
            self.each_dot(&triangle, |i, depth, _| {
                all += 1;
                seen += usize::from(depth + near >= self.depths[i]);
            });
            if all == 0 {
                // It is between the dots.
                let middle = [0, 1, 2].map(|i| triangle.iter().map(|corner| corner.at[i]).sum::<f64>() / 3.0);
                (all, seen) = (1, usize::from(middle[2] as f32 + near >= self.farthest_near(middle)));
            }
            // Nothing is known of what is beside the grid.
            if seen == all && !triangle.iter().any(|corner| self.is_cut(corner.at)) {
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

    /// Adds the parts of a line on the surface that can be seen, without points
    /// that are nearer to each other than `shortest`.
    fn add_visible_line(&self, line: &[Point], shortest: f64, found: &mut Vec<Vec<P>>) {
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
                if open.last().is_none_or(|last| i == steps && curves::length(*last, p) >= shortest) {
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
    use uniview_solidworks::bytes::Reader;

    use super::*;
    use crate::commands::List;
    use crate::document::Transform;
    use crate::testing::Bytes;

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
        View { commands: None, sketches: None, to_view: transform.clone(), to_sheet: transform, sheet: 0, outlines: Vec::new(), is_shaded: true, corners, model: None, clip: None }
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
    fn paints_a_model_with_many_triangles() {
        // Red that can be seen through on the usual colour, both around the middle.
        let mut model = model(vec![square([0.0; 3], 100.0), square([25.0, 25.0, 10.0], 50.0)]);
        model.nodes[1].color = Some([255, 0, 0, 51]);
        let view = view([0.0, 0.0, 100.0, 100.0]);
        let (triangles, _) = project(&model, &view);
        let mut depths = Depths::new(&triangles, Some(Circle { centre: [50.0, 50.0], radius: 45.0 }), 100.0);
        triangles[..2].iter().for_each(|triangle| depths.add(triangle));
        let painted = depths.paint(&triangles);
        assert!(painted.corners.iter().zip([5.0, 5.0, 95.0, 95.0]).all(|(a, b)| (a - b).abs() < 2.0), "{:?}", painted.corners);
        // The rows come right after the first chunk and the heads of the others.
        let (side, start) = (depths.width, 8 + 25 + 8 + 2 + 5);
        assert_eq!((painted.file[start], side, depths.height), (0, 103, 103));
        let dot = |x: usize, y: usize| painted.file[start + y * (4 * side + 1) + 1 + 4 * x..].first_chunk::<4>().copied().unwrap();
        let light = brightness([0.0, 0.0, 1.0]);
        let usual = USUAL.map(|v| (f64::from(v) * light) as u8);
        assert_eq!((dot(1, 1)[3], dot(side / 2, 5)), (0, [usual[0], usual[1], usual[2], 255]));
        let mixed = dot(side / 2, side / 2);
        let wanted = (0.2 * 255.0 * light + 0.8 * f64::from(usual[0])) as i32;
        assert!((i32::from(mixed[0]) - wanted).abs() < 3 && mixed[1] < usual[1] && mixed[3] == 255, "{mixed:?}");
    }

    #[test]
    fn leaves_out_points_that_are_too_near() {
        let depths = Depths::new(&[], None, DOTS);
        let line: Vec<Point> = (0..=10).map(|i| [f64::from(i) / 10.0, 0.0, 0.0]).collect();
        let points = |shortest: f64| {
            let mut found = Vec::new();
            depths.add_visible_line(&line, shortest, &mut found);
            found.concat()
        };
        assert_eq!(points(0.0).len(), 11);
        assert_eq!(points(0.35), [[0.0, 0.0], [0.4, 0.0], [0.8, 0.0], [1.0, 0.0]]);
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
    fn finds_the_circles_around_details() {
        // A circle with a gap for its letter, and an arc that is no circle.
        let arc = |bytes: Bytes, end: [f64; 2]| {
            let bytes = bytes.u32s(&[64, 2]).f64s(&[0.03, 0.02, 0.0, 0.02 + 0.01 * end[0], 0.02 + 0.01 * end[1], 0.0]);
            bytes.f64s(&[0.02, 0.02, 0.0, 0.0, 0.0, 1.0]).zeros(4)
        };
        let data = arc(arc(Bytes::default().u16(2), [0.8, -0.6]), [0.0, 1.0]).0;
        let commands = List::read(&mut Reader::new(&data, 0), 11000);
        let views = [View { commands, ..view([0.0; 4]) }, view([0.0; 4])];
        let [circle] = circles(&views, 1, &data)[..] else { panic!("not one circle") };
        assert!((circle.radius - 10.0).abs() < 1e-9 && (circle.centre[0] - 20.0).abs() < 1e-9);
        assert!(circles(&views, 0, &data).is_empty());
    }

    #[test]
    fn cuts_a_detail_out_of_the_model() {
        // The parent shows the model at half its size, and the detail at twice.
        let model = model(vec![square([0.0; 3], 100.0), square([40.0, 40.0, 10.0], 100.0)]);
        let mut parent = view([0.0, 0.0, 70.0, 70.0]);
        parent.to_view.scale = 0.5;
        let mut detail = view([-65.0, -65.0, 65.0, 65.0]);
        (detail.to_view.scale, detail.to_sheet.offset) = (2.0, [-0.1, -0.1, 0.0]);
        let circle = Circle { centre: [25.0, 25.0], radius: 10.0 }.in_view(&parent, &detail).unwrap();
        assert!((circle.centre[0].abs() + circle.centre[1].abs() + circle.radius - 40.0).abs() < 1e-9);
        let small = Circle { radius: 5.0, ..circle };
        let beside = Circle { centre: [40.0, 0.0], radius: 40.0 };
        assert_eq!(find(&[model.clone()], &detail, None), None);
        assert_eq!(find_detail(&[model.clone()], &detail, &[small, beside, circle]), Some((0, circle)));
        assert_eq!(find_detail(&[model.clone()], &detail, &[small]), None);
        assert_eq!(find_detail(&[Scene::default()], &detail, &[circle]), None);
        // Seen from another side it is another circle.
        parent.to_view.axes = [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];
        assert_eq!(circle.in_view(&parent, &detail), None);

        detail.clip = Some(circle);
        let shaded = shade(&model, &detail);
        assert!((area(&shaded.triangles) - PI * 1600.0).abs() < 40.0, "{}", area(&shaded.triangles));
        assert!(shaded.triangles.iter().flatten().all(|corner| corner.at[0].hypot(corner.at[1]) < 40.2));
        // The upper square is over the right upper part, and only its edges are there.
        let ends: Vec<P> = shaded.lines.iter().flatten().copied().collect();
        assert!(!ends.is_empty() && ends.iter().all(|p| p[0].hypot(p[1]) < 40.2 && p[0] > -20.2 && p[1] > -20.2), "{ends:?}");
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
