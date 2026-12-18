//! The meshes NX keeps of the bodies: an index and then a JT document for each.

use std::collections::HashMap;

use uniview_jt::read_with_faces;
use uniview_model::{Mesh, DEFAULT_COLOR};

use crate::bodies::{Body, Color, Extent};
use crate::bytes::{u32_at, u64_at};
use crate::container::Container;
use crate::corners::{self, Solids};

/// NX keeps lengths in metres, and JT documents in NX files state no unit.
const METRE: f64 = 1000.0;
/// How far the size of a coarse mesh may be off, as a part of the size.
const TOLERANCE: f64 = 0.1;
const MANY_FACES: usize = 30;
/// How much of the area of a flat face points one way, at the least.
const FLAT: f64 = 0.9999;

/// Where the meshes are, the finest first. Not every stream has every body.
const STREAMS: [&str; 3] = ["UG_PART/DisplayJT", "UG_PART/JT", "FastLoad/JT"];
/// Streams with more bytes than this come last, the smallest first: the others
/// still show such a shape with many triangles, and in a part of the time.
const LARGE: usize = 1 << 19;

#[derive(Default)]
pub struct Display {
    pub shapes: Vec<Shape>,
    pub damaged: usize,
}

pub struct Shape {
    pub meshes: Vec<Mesh>,
    /// Per mesh the face of every triangle.
    faces: Vec<Vec<u32>>,
    /// How many there are, and how many of them have a triangle.
    face_count: usize,
    used_faces: usize,
    extent: Extent,
    /// Its place in the list of bodies, if known.
    pub body: Option<usize>,
    /// The colours of the faces, where they are not all the same.
    colors: Vec<Color>,
}

/// The meshes of the bodies in the list, or all there are when it is empty.
/// `objects` is the stream with the exact shapes.
pub fn read(file: &Container, objects: &[u8], bodies: &[Body]) -> Display {
    let mut display = Display::default();
    let mut waiting: Vec<usize> = (0..bodies.len()).collect();
    let mut unused = Vec::new();
    let mut streams: Vec<_> = STREAMS.iter().filter_map(|path| file.stream(path)).collect();
    streams.sort_by_key(|stream| if stream.len() > LARGE { stream.len() } else { 0 });
    for stream in streams {
        let (mut shapes, damaged) = shapes(&stream);
        display.damaged = display.damaged.max(damaged);
        if bodies.is_empty() {
            display.shapes = shapes;
        } else {
            display.take(&mut shapes, bodies, &mut waiting, true);
            unused.push(shapes);
        }
        if waiting.is_empty() && !display.shapes.is_empty() {
            break;
        }
    }
    // What is left only has the size in common, or not even that is known.
    for shapes in &mut unused {
        display.take(shapes, bodies, &mut waiting, false);
        display.take_rest(shapes, bodies, &mut waiting);
    }
    if display.shapes.is_empty() {
        display.shapes = unused.into_iter().find(|shapes| !shapes.is_empty()).unwrap_or_default();
    }
    display.color(objects, bodies);
    display
}

impl Display {
    /// Takes the shapes that belong to one of the waiting bodies.
    fn take(&mut self, shapes: &mut Vec<Shape>, bodies: &[Body], waiting: &mut Vec<usize>, same_faces: bool) {
        let mut pairs = Vec::new();
        for (i, shape) in shapes.iter().enumerate() {
            for body in waiting.iter() {
                let Body { extents, faces, .. } = &bodies[*body];
                // Some meshes have a face in two pieces.
                let more_faces = faces.len().abs_diff(shape.used_faces);
                if same_faces && more_faces * 10 > faces.len() {
                    continue;
                }
                let distances = extents.iter().map(|extent| distance(&shape.extent, extent));
                // The size in the list is that of the surfaces, and can be much
                // too large. The number of faces alone is enough if it is high.
                let is_clear = more_faces == 0 && faces.len() >= MANY_FACES;
                match distances.filter_map(|(distance, is_near)| (is_near || is_clear).then_some(distance)).min_by(f64::total_cmp) {
                    Some(distance) => pairs.push((more_faces, distance, i, *body)),
                    None if extents.is_empty() && more_faces == 0 => pairs.push((0, f64::MAX, i, *body)),
                    None => {}
                }
            }
        }
        pairs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for (.., shape, body) in pairs {
            if let (None, Some(place)) = (shapes[shape].body, waiting.iter().position(|b| *b == body)) {
                shapes[shape].body = Some(body);
                waiting.remove(place);
            }
        }
        let (found, rest) = std::mem::take(shapes).into_iter().partition(|shape| shape.body.is_some());
        self.shapes.extend::<Vec<_>>(found);
        *shapes = rest;
    }

    /// Takes the likeliest of the other shapes for the bodies still waiting.
    fn take_rest(&mut self, shapes: &mut Vec<Shape>, bodies: &[Body], waiting: &mut Vec<usize>) {
        shapes.retain(|shape| !self.shapes.iter().any(|other| distance(&shape.extent, &other.extent).1));
        // Where there are no more shapes than bodies, all of them are in use.
        let all_in_use = shapes.len() <= waiting.len();
        waiting.retain(|body| {
            let Body { extents, faces, .. } = &bodies[*body];
            let other_faces = |i: &usize| faces.len().abs_diff(shapes[*i].used_faces);
            let best = (0..shapes.len()).filter(|_| all_in_use || extents.is_empty()).min_by_key(other_faces);
            if let Some(i) = best {
                self.shapes.push(Shape { body: Some(*body), ..shapes.remove(i) });
            }
            best.is_none()
        });
    }

    /// Finds the colours of the faces, where a body has more than one.
    fn color(&mut self, objects: &[u8], bodies: &[Body]) {
        let mut solids = None;
        for shape in &mut self.shapes {
            let Some(body) = shape.body.map(|body| &bodies[body]).filter(|body| body.has_many_colors()) else { continue };
            let mesh = shape.compared();
            let places = if mesh.is_in_order(&body.faces) {
                (0..body.faces.len()).map(Some).collect()
            } else {
                solids.get_or_insert_with(|| Solids::new(objects)).places(&body.faces, mesh)
            };
            if places.iter().flatten().count() * 2 < shape.used_faces {
                continue;
            }
            let colors: Vec<Color> = body.face_colors().collect();
            let rest = body.main_color().unwrap_or(DEFAULT_COLOR);
            shape.colors = places.into_iter().map(|place| place.map_or(rest, |place| colors[place])).collect();
        }
    }
}

impl Shape {
    /// Gives the shape the colours of its body. If that is only one, it comes
    /// back instead.
    pub fn paint(&mut self, body: &Body) -> Option<Color> {
        if self.colors.is_empty() {
            return body.main_color();
        }
        for (mesh, faces) in self.meshes.iter_mut().zip(&self.faces) {
            paint(mesh, faces, &self.colors);
        }
        None
    }

    fn compared(&self) -> corners::Mesh {
        // Per face its area, and that as a direction.
        let mut areas = vec![(0.0, [0.0; 3]); self.face_count];
        let mut vertices = Vec::new();
        for (mesh, faces) in self.meshes.iter().zip(&self.faces) {
            let mut last = vec![u32::MAX; mesh.positions.len()];
            for (triangle, face) in mesh.triangles.iter().zip(faces) {
                let [a, b, c] = triangle.map(|vertex| mesh.positions[vertex as usize]);
                for vertex in triangle {
                    if std::mem::replace(&mut last[*vertex as usize], *face) != *face {
                        vertices.push((mesh.positions[*vertex as usize], *face));
                    }
                }
                let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
                let area = [(1, 2), (2, 0), (0, 1)].map(|(i, j)| u[i] * v[j] - u[j] * v[i]);
                let (size, direction) = &mut areas[*face as usize];
                *size += length(area);
                (0..3).for_each(|i| direction[i] += area[i]);
            }
        }
        let flat = areas.into_iter().map(|(size, direction)| length(direction) > size * FLAT).collect();
        corners::Mesh::new(vertices.into_iter(), flat)
    }
}

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|part| part * part).sum::<f64>().sqrt()
}

fn paint(mesh: &mut Mesh, faces: &[u32], colors: &[Color]) {
    let mut found: Vec<Option<Color>> = vec![None; mesh.positions.len()];
    // A vertex between faces of two colours is needed once for each.
    let mut copies: HashMap<(u32, Color), u32> = HashMap::new();
    for (triangle, face) in mesh.triangles.iter_mut().zip(faces) {
        let wanted = colors[*face as usize];
        for vertex in triangle {
            let v = *vertex as usize;
            if *found[v].get_or_insert(wanted) != wanted {
                *vertex = *copies.entry((*vertex, wanted)).or_insert_with(|| {
                    mesh.positions.push(mesh.positions[v]);
                    mesh.normals.extend(mesh.normals.get(v).copied());
                    found.push(Some(wanted));
                    found.len() as u32 - 1
                });
            }
        }
    }
    mesh.colors = found.into_iter().map(|color| color.unwrap_or(DEFAULT_COLOR)).collect();
}

/// How far two sizes differ, and whether they can be of the same body.
fn distance(a: &Extent, b: &Extent) -> (f64, bool) {
    let size = (0..3).map(|i| a[i + 3] - a[i]).fold(0.0, f64::max);
    let distance = a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    (distance, distance <= TOLERANCE * size)
}

/// The shapes of a stream, and how many of them could not be read in full.
fn shapes(stream: &[u8]) -> (Vec<Shape>, usize) {
    let mut shapes = Vec::new();
    let mut damaged = 0;
    let starts = documents(stream).unwrap_or_default();
    for (i, start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().filter(|end| end > start).unwrap_or(stream.len());
        let Some(document) = stream.get(*start..end).filter(|d| !d.is_empty()) else { continue };
        let (meshes, faces) = match read_with_faces(document, METRE) {
            Ok((scene, faces)) => {
                damaged += usize::from(!scene.notes.is_empty());
                (scene.meshes, faces)
            }
            Err(_) => {
                damaged += 1;
                continue;
            }
        };
        let mut extent = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
        for position in meshes.iter().flat_map(|mesh| &mesh.positions) {
            for (i, value) in position.iter().enumerate() {
                extent[i] = extent[i].min(*value);
                extent[i + 3] = extent[i + 3].max(*value);
            }
        }
        if meshes.iter().any(|mesh| !mesh.is_empty()) {
            let face_count = faces.iter().flatten().max().map_or(0, |last| *last as usize + 1);
            let mut is_used = vec![false; face_count];
            faces.iter().flatten().for_each(|face| is_used[*face as usize] = true);
            let used_faces = is_used.into_iter().filter(|used| *used).count();
            shapes.push(Shape { meshes, faces, face_count, used_faces, extent, body: None, colors: Vec::new() });
        }
    }
    (shapes, damaged)
}

/// Where the documents start. Each has the number of its body in front.
fn documents(stream: &[u8]) -> Option<Vec<usize>> {
    let version = u32_at(stream, 0)?;
    let count = u32_at(stream, 4)? as usize;
    let (first, size) = match version {
        0..=7 => (8, 8),
        8 => (12, 8),
        _ => (12, 16),
    };
    if count > stream.len() / size {
        return None;
    }
    (0..count)
        .map(|i| {
            let at = first + i * size + size / 2;
            if size == 8 {
                u32_at(stream, at).map(|v| v as usize)
            } else {
                usize::try_from(u64_at(stream, at)?).ok()
            }
        })
        .collect()
}
