//! Faces that are only triangles, as newer versions keep scanned shapes.

use uniview_brep::math::{cross, sub, unit, Point};

use crate::curves::METRE;
use crate::layout::Name;
use crate::nodes::{kind, Node};

/// Triangles with a corner of their own each, for flat shading.
#[derive(Debug, Default)]
pub struct Facets {
    pub positions: Vec<Point>,
    pub normals: Vec<[f32; 3]>,
}

/// More numbers than this in one pool are not believed.
const MOST: usize = 1 << 26;

impl Facets {
    /// Adds the triangles of a mesh node; false if they cannot be read.
    pub fn add(&mut self, mesh: Node) -> bool {
        self.try_add(mesh).is_some()
    }

    fn try_add(&mut self, mesh: Node) -> Option<()> {
        let data = mesh.follow_to(Name::Mesh, kind::MESH_DATA)?;
        let places = pool(data.follow_to(Name::Places, kind::VECTOR_COMB)?, Name::VectorCount, 3, kind::VECTOR_TOOTH)?;
        let corners = pool(data.follow_to(Name::Corners, kind::INTEGER_COMB)?, Name::IntegerCount, 1, kind::INTEGER_TOOTH)?;
        let place = placement(mesh);
        let points: Vec<Point> = places.as_chunks::<3>().0.iter().map(|p| place(*p)).collect();
        // The numbers count from 1.
        let at = |i: f64| points.get((i as usize).checked_sub(1)?).copied();
        let start = self.positions.len();
        for triangle in corners.as_chunks::<3>().0 {
            let [Some(a), Some(b), Some(c)] = triangle.map(at) else {
                self.positions.truncate(start);
                self.normals.truncate(start);
                return None;
            };
            let normal = unit(cross(sub(b, a), sub(c, a))).unwrap_or([0.0; 3]).map(|v| v as f32);
            self.positions.extend([a, b, c]);
            self.normals.extend([normal; 3]);
        }
        Some(())
    }
}

/// The values a comb holds in its teeth.
fn pool(comb: Node, count: Name, size: usize, tooth: u16) -> Option<Vec<f64>> {
    let wanted = comb.whole(count).checked_mul(size).filter(|n| *n <= MOST)?;
    let mut values = Vec::with_capacity(wanted);
    for link in comb.list(Name::Teeth) {
        if values.len() >= wanted {
            break;
        }
        if let Some(part) = comb.other(*link as u32).filter(|node| node.kind() == tooth) {
            values.extend_from_slice(part.list(Name::Values));
        }
    }
    (values.len() >= wanted).then(|| {
        values.truncate(wanted);
        values
    })
}

/// From the place a mesh keeps its points to millimetres where they belong.
fn placement(mesh: Node) -> impl Fn([f64; 3]) -> Point {
    let transform = mesh.follow_to(Name::Transform, kind::TRANSFORM);
    let matrix = transform.map(|node| crate::transform(node)).unwrap_or(uniview_model::IDENTITY);
    move |p| {
        let p = p.map(|v| v * METRE);
        matrix.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3])
    }
}
