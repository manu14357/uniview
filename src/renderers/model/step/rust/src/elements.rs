//! The mesh of a strength calculation (AP209): points, and elements between
//! them. Such a file often has no other shape.

use uniview_brep::QuickMap;
use uniview_model::{Mesh, DEFAULT_COLOR};

use crate::file::{Entity, File};
use crate::kind::Kind;

/// The sides of solid elements by their corners. The points between the
/// corners, which some elements have, come after them.
const HEXAHEDRON: &[&[usize]] = &[&[0, 3, 2, 1], &[4, 5, 6, 7], &[0, 1, 5, 4], &[1, 2, 6, 5], &[2, 3, 7, 6], &[3, 0, 4, 7]];
const WEDGE: &[&[usize]] = &[&[0, 2, 1], &[3, 4, 5], &[0, 1, 4, 3], &[1, 2, 5, 4], &[2, 0, 3, 5]];
const TETRAHEDRON: &[&[usize]] = &[&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]];
const PYRAMID: &[&[usize]] = &[&[0, 3, 2, 1], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]];
const TRIANGLE: &[&[usize]] = &[&[0, 1, 2]];
const QUADRILATERAL: &[&[usize]] = &[&[0, 1, 2, 3]];

fn sides_of(shape: &[u8]) -> &'static [&'static [usize]] {
    match shape {
        b"HEXAHEDRON" => HEXAHEDRON,
        b"WEDGE" => WEDGE,
        b"TETRAHEDRON" => TETRAHEDRON,
        b"PYRAMID" => PYRAMID,
        b"TRIANGLE" => TRIANGLE,
        b"QUADRILATERAL" => QUADRILATERAL,
        _ => &[],
    }
}

/// All elements as one mesh: beams as lines, plates, and the skin of solids.
/// `unit` is the length of the file's unit in millimetres.
pub fn read(file: &File, unit: f64) -> Mesh {
    let place = |node: Entity| {
        let point = file.args(node).skip_many(1).list().into_iter().find(|e| file.kind(*e) == Kind::CartesianPoint)?;
        file.triple(point).map(|p| p.map(|c| c * unit))
    };
    let mut mesh = Mesh { edges: Some(Vec::new()), ..Mesh::default() };
    let mut lines: QuickMap<[Entity; 2], ()> = QuickMap::default();
    // A side that two solids share is inside, and one that is there once is seen.
    let mut skin: Vec<Option<Vec<Entity>>> = Vec::new();
    let mut known: QuickMap<Vec<Entity>, usize> = QuickMap::default();
    for (element, kind) in file.all() {
        if !matches!(kind, Kind::CurveElement | Kind::SurfaceElement | Kind::VolumeElement) {
            continue;
        }
        let mut args = file.args(element);
        let nodes = args.skip_many(3).list();
        if kind == Kind::CurveElement {
            // Its two ends come first.
            if let [a, b, ..] = nodes[..] {
                lines.insert([a.min(b), a.max(b)], ());
            }
            continue;
        }
        let Some(descriptor) = args.skip_many(1).entity() else { continue };
        for side in sides_of(file.args(descriptor).skip_many(3).word()) {
            let Some(corners) = side.iter().map(|i| nodes.get(*i).copied()).collect::<Option<Vec<_>>>() else { continue };
            if kind == Kind::VolumeElement {
                let mut key = corners.clone();
                key.sort_unstable();
                if let Some(at) = known.get(&key) {
                    skin[*at] = None;
                    continue;
                }
                known.insert(key, skin.len());
            }
            skin.push(Some(corners));
        }
    }
    for corners in skin.into_iter().flatten() {
        let Some(points) = corners.iter().map(|node| place(*node)).collect::<Option<Vec<_>>>() else { continue };
        let triangles: &[[u32; 3]] = if points.len() == 4 { &[[0, 1, 2], [0, 2, 3]] } else { &[[0, 1, 2]] };
        mesh.add_face(&points, &[], triangles, DEFAULT_COLOR);
        for (i, a) in corners.iter().enumerate() {
            let b = &corners[(i + 1) % corners.len()];
            lines.insert([*a.min(b), *a.max(b)], ());
        }
    }
    let mut lines: Vec<[Entity; 2]> = lines.into_keys().collect();
    lines.sort_unstable();
    mesh.edges = Some(lines.into_iter().filter_map(|[a, b]| Some(vec![place(a)?, place(b)?])).collect());
    mesh
}
