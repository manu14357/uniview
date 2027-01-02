//! Clouds of points, each drawn as a small solid.

use uniview_model::Mesh;

use crate::mesh::{point_colors, Paint};
use crate::stage::Stage;

type Point = [f64; 3];

/// Solids with eight faces look round enough at this size, and are quick to draw.
const CORNERS: [[f32; 3]; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
const FACES: [[u32; 3]; 8] = [[0, 2, 4], [2, 1, 4], [1, 3, 4], [3, 0, 4], [2, 0, 5], [1, 2, 5], [3, 1, 5], [0, 3, 5]];

/// How far the points reach from corner to corner.
fn reach(points: &[Point]) -> f64 {
    let mut ends = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for point in points {
        (0..3).for_each(|k| ends[0][k] = ends[0][k].min(point[k]));
        (0..3).for_each(|k| ends[1][k] = ends[1][k].max(point[k]));
    }
    (0..3).map(|k| (ends[1][k] - ends[0][k]).powi(2)).sum::<f64>().sqrt()
}

/// The points of a prim; `left` is how many may still be drawn. Gives the mesh
/// and how many points are left out.
pub fn cloud(stage: &Stage, prim: u32, points: &[Point], unit: f64, paint: &Paint, left: &mut usize) -> Option<(Mesh, usize)> {
    let step = points.len().div_ceil((*left).max(1));
    let count = points.len().div_ceil(step.max(1));
    if *left == 0 || count == 0 {
        return None;
    }
    *left -= count;
    let widths = ["widths", "primvars:widths"].iter().find_map(|name| stage.value(prim, name)?.reals::<f64, 1>());
    let widths = widths.filter(|w| w.len() == 1 || w.len() == points.len()).unwrap_or_default();
    let reach = reach(points);
    // Without a size they fill a part of the space between them, and none is
    // too small to be seen.
    let usual = if reach > 0.0 { (0.3 * reach / (count as f64).sqrt()).clamp(reach / 500.0, reach / 40.0) } else { unit / 2.0 };
    let radius = |i: usize| match widths.get(if widths.len() == 1 { 0 } else { i }) {
        Some([width]) if width.is_finite() => (width.abs() * unit / 2.0).max(reach / 2000.0),
        _ => usual,
    };
    let colors = point_colors(stage, prim, paint, points.len());
    let mut mesh = Mesh { edges: Some(Vec::new()), ..Mesh::default() };
    mesh.positions.reserve(count * CORNERS.len());
    mesh.normals.reserve(count * CORNERS.len());
    mesh.triangles.reserve(count * FACES.len());
    for (i, point) in points.iter().enumerate().step_by(step) {
        let base = mesh.positions.len() as u32;
        let radius = radius(i);
        mesh.positions.extend(CORNERS.map(|corner| [0, 1, 2].map(|k| point[k] + f64::from(corner[k]) * radius)));
        mesh.normals.extend(CORNERS);
        mesh.triangles.extend(FACES.map(|face| face.map(|corner| corner + base)));
        if let Some(colors) = &colors {
            mesh.colors.extend([colors[i]; CORNERS.len()]);
        }
    }
    Some((mesh, points.len() - count))
}
