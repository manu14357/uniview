//! From the bodies of a file to triangles and edge lines in millimetres.

use uniview_brep::math::{dot, scale, unit, Point};
use uniview_brep::{limits, Extent, Mesher};
use uniview_model::{Mesh, Placement};

use crate::topology::Model;

/// What can be shown of the bodies of a file.
#[derive(Debug, Default)]
pub struct Meshes {
    /// One for each body.
    pub meshes: Vec<Mesh>,
    /// Faces in the file, and those that are not in the meshes.
    pub faces: usize,
    pub missing: usize,
}

fn moved(placement: Option<&Placement>, p: Point) -> Point {
    placement.map_or(p, |m| m.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]))
}

/// The box around a body where it is placed, in the unit of the file.
pub fn extent(model: &Model, number: usize) -> Extent {
    let own = model.shape.extent(number as u32);
    let body = &model.bodies[number];
    let mut placed = Extent::NONE;
    if own.size() > 0.0 {
        for corner in 0..8 {
            let p = [0, 1, 2].map(|k| if corner >> k & 1 == 0 { own.low[k] } else { own.high[k] });
            placed.add(moved(body.placement.as_ref(), p), 0.0);
        }
    }
    placed
}

/// Meshes all bodies. `unit` is the unit of the file in millimetres, `whole`
/// the size of the model they are part of if that is larger, in the same unit.
pub fn mesh(model: &Model, unit: f64, whole: f64) -> Meshes {
    let mut meshes = Vec::with_capacity(model.bodies.len());
    let [faces, missing] = mesh_each(model, unit, whole, |_| true, |_, mesh| meshes.push(mesh));
    Meshes { meshes, faces, missing }
}

/// Meshes only some bodies and gives each to `found` as soon as it is made.
/// Counts the faces in these bodies, and those that are not in the meshes.
pub fn mesh_each(model: &Model, unit: f64, whole: f64, wanted: impl Fn(usize) -> bool, mut found: impl FnMut(usize, Mesh)) -> [usize; 2] {
    let boxes: Vec<Extent> = (0..model.bodies.len()).map(|i| if wanted(i) { extent(model, i) } else { Extent::NONE }).collect();
    let mut all = Extent::NONE;
    boxes.iter().for_each(|one| all.join(one));
    let whole = whole.max(all.size());
    let mut mesher = Mesher::new(&model.shape);
    let (mut faces, mut missing) = (0, 0);
    for (i, body) in model.bodies.iter().enumerate().filter(|(i, _)| wanted(*i)) {
        let placement = body.placement.as_ref();
        // The shape is in its own size until it is placed.
        let grown = placement.map_or(1.0, |m| dot([m[0][0], m[1][0], m[2][0]], [m[0][0], m[1][0], m[2][0]]).sqrt());
        let mut fineness = limits(whole, boxes[i].size());
        fineness.chord /= grown;
        let mesh = mesher.body(i as u32, fineness);
        faces += body.faces as usize;
        missing += body.unread as usize + mesh.refused.len();
        found(i, finished(mesh, placement, unit));
    }
    [faces, missing]
}

fn finished(mesh: uniview_brep::Mesh, placement: Option<&Placement>, unit_length: f64) -> Mesh {
    let uniview_brep::Mesh { mut positions, mut normals, colors, mut triangles, mut edges, .. } = mesh;
    for p in positions.iter_mut().chain(edges.iter_mut().flatten()) {
        *p = scale(moved(placement, *p), unit_length);
    }
    if let Some(m) = placement {
        for normal in &mut normals {
            let n = normal.map(f64::from);
            let n = unit(m.map(|row| row[0] * n[0] + row[1] * n[1] + row[2] * n[2]));
            *normal = n.unwrap_or_default().map(|part| part as f32);
        }
        let [a, b, c] = *m;
        let volume = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
        if volume < 0.0 {
            // A mirror image turns the triangles around.
            triangles.iter_mut().for_each(|t| t.swap(1, 2));
        }
    }
    Mesh { positions, normals, colors, triangles, edges: Some(edges) }
}
