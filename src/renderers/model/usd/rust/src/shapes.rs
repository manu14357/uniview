//! Cubes, balls and the like, which a file states by their size.

use std::f64::consts::{FRAC_PI_2, TAU};

use uniview_model::Mesh;

use crate::stage::Stage;

type Point = [f64; 3];

/// Parts of a full turn, and of half a one from pole to pole.
const AROUND: usize = 48;
const RISE: usize = 24;

/// The size of a shape, in the order `build` takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Size {
    kind: &'static str,
    values: [f64; 3],
    axis: usize,
}

impl Size {
    /// `None` if the type is none of these shapes.
    pub fn read(stage: &Stage, prim: u32, kind: &str, unit: f64) -> Option<Self> {
        let length = |name: &str, usual: f64| {
            let value = stage.value(prim, name).and_then(|v| v.number()).filter(|v| v.is_finite());
            value.unwrap_or(usual).abs() * unit
        };
        let (kind, values) = match kind {
            "Cube" => ("Cube", [length("size", 2.0), 0.0, 0.0]),
            "Sphere" => ("Sphere", [length("radius", 1.0), 0.0, 0.0]),
            "Cylinder" => {
                let radius = length("radius", 1.0);
                ("Cone", [length("height", 2.0), radius, radius])
            }
            "Cylinder_1" => ("Cone", [length("height", 2.0), length("radiusBottom", 1.0), length("radiusTop", 1.0)]),
            "Cone" => ("Cone", [length("height", 2.0), length("radius", 1.0), 0.0]),
            "Capsule" => {
                let radius = length("radius", 0.5);
                ("Capsule", [length("height", 1.0), radius, radius])
            }
            "Capsule_1" => ("Capsule", [length("height", 1.0), length("radiusBottom", 0.5), length("radiusTop", 0.5)]),
            "Plane" => ("Plane", [length("width", 2.0), length("length", 2.0), 0.0]),
            _ => return None,
        };
        let axis = match stage.value(prim, "axis").and_then(|v| v.word()).as_deref() {
            Some("X") => 0,
            Some("Y") => 1,
            _ => 2,
        };
        Some(Self { kind, values, axis })
    }

    pub fn key(&self) -> Vec<u64> {
        let kind = self.kind.bytes().fold(0, |key, byte| key << 8 | u64::from(byte));
        let mut key = vec![kind, self.axis as u64];
        key.extend(self.values.map(f64::to_bits));
        key
    }

    pub fn build(&self) -> Mesh {
        let [a, b, c] = self.values;
        let mut mesh = match self.kind {
            "Cube" => return cube(a / 2.0),
            "Plane" => return self.plane(a / 2.0, b / 2.0),
            "Sphere" => {
                let mut mesh = Mesh { edges: Some(Vec::new()), ..Mesh::default() };
                ball(&mut mesh, a, 0.0, -FRAC_PI_2, FRAC_PI_2);
                mesh
            }
            "Capsule" => capsule(a / 2.0, b, c),
            _ => cone(a / 2.0, b, c),
        };
        // Built around Z; the other axes follow by changing the names of all three.
        let shift = self.axis + 1;
        let turn = |p: Point| std::array::from_fn(|k| p[(k + 3 - shift % 3) % 3]);
        mesh.positions.iter_mut().for_each(|p| *p = turn(*p));
        mesh.normals.iter_mut().for_each(|n| *n = turn(n.map(f64::from)).map(|c| c as f32));
        mesh.edges.iter_mut().flatten().flatten().for_each(|p| *p = turn(*p));
        mesh
    }

    fn plane(&self, x: f64, y: f64) -> Mesh {
        let corners = [[-x, -y], [x, -y], [x, y], [-x, y]];
        // With its axis along X the width runs along Z, along Y the length does.
        let place = |[u, v]: [f64; 2]| match self.axis {
            0 => [0.0, v, -u],
            1 => [u, 0.0, -v],
            _ => [u, v, 0.0],
        };
        Mesh { positions: corners.map(place).to_vec(), triangles: vec![[0, 1, 2], [0, 2, 3]], ..Mesh::default() }
    }
}

fn cube(half: f64) -> Mesh {
    let positions = (0..8).map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { -half } else { half })).collect();
    let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let triangles = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
    Mesh { positions, triangles, ..Mesh::default() }
}

/// Adds a ring of points and, with `join`, the faces down to the ring before.
fn ring(mesh: &mut Mesh, radius: f64, height: f64, normal: [f64; 2], join: bool) {
    let start = mesh.positions.len() as u32;
    for i in 0..=AROUND {
        let (sin, cos) = (TAU * i as f64 / AROUND as f64).sin_cos();
        mesh.positions.push([radius * cos, radius * sin, height]);
        mesh.normals.push([(normal[0] * cos) as f32, (normal[0] * sin) as f32, normal[1] as f32]);
    }
    if join {
        let width = AROUND as u32 + 1;
        for i in start..start + AROUND as u32 {
            mesh.triangles.push([i - width, i + 1 - width, i + 1]);
            mesh.triangles.push([i - width, i + 1, i]);
        }
    }
}

/// A flat end.
fn lid(mesh: &mut Mesh, radius: f64, height: f64, up: bool) {
    if radius == 0.0 {
        return;
    }
    let start = mesh.positions.len() as u32;
    ring(mesh, radius, height, [0.0, if up { 1.0 } else { -1.0 }], false);
    for i in start + 1..start + AROUND as u32 - 1 {
        mesh.triangles.push(if up { [start, i, i + 1] } else { [start, i + 1, i] });
    }
    let edge = mesh.positions[start as usize..].to_vec();
    mesh.edges.get_or_insert_default().push(edge);
}

fn cone(half: f64, bottom: f64, top: f64) -> Mesh {
    let mut mesh = Mesh { edges: Some(Vec::new()), ..Mesh::default() };
    let slope = (2.0 * half).hypot(bottom - top);
    let normal = if slope > 0.0 { [2.0 * half / slope, (bottom - top) / slope] } else { [1.0, 0.0] };
    ring(&mut mesh, bottom, -half, normal, false);
    ring(&mut mesh, top, half, normal, true);
    lid(&mut mesh, bottom, -half, false);
    lid(&mut mesh, top, half, true);
    mesh
}

/// Part of a ball between two angles above its middle.
fn ball(mesh: &mut Mesh, radius: f64, height: f64, from: f64, to: f64) {
    let steps = (RISE as f64 * (to - from) / std::f64::consts::PI).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let (sin, cos) = (from + (to - from) * i as f64 / steps as f64).sin_cos();
        ring(mesh, radius * cos, height + radius * sin, [cos, sin], i > 0);
    }
}

fn capsule(half: f64, bottom: f64, top: f64) -> Mesh {
    let mut mesh = Mesh { edges: Some(Vec::new()), ..Mesh::default() };
    // The balls meet the side between them where its slope is theirs.
    let angle = if half > 0.0 { ((bottom - top) / (2.0 * half)).clamp(-1.0, 1.0).asin() } else { 0.0 };
    ball(&mut mesh, bottom, -half, -FRAC_PI_2, angle);
    let (sin, cos) = angle.sin_cos();
    ring(&mut mesh, top * cos, half + top * sin, [cos, sin], true);
    ball(&mut mesh, top, half, angle, FRAC_PI_2);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Surface and volume; the latter is positive if all faces look outwards.
    fn measure(mesh: &Mesh) -> (f64, f64) {
        let (mut area, mut volume) = (0.0, 0.0);
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            area += n.iter().map(|c| c * c).sum::<f64>().sqrt() / 2.0;
            volume += (a[0] * n[0] + a[1] * n[1] + a[2] * n[2]) / 6.0;
            if !mesh.normals.is_empty() {
                let m = t.iter().fold([0.0; 3], |s, i| [0, 1, 2].map(|k| s[k] + f64::from(mesh.normals[*i as usize][k])));
                assert!(n[0] * m[0] + n[1] * m[1] + n[2] * m[2] >= 0.0, "normals follow the faces");
            }
        }
        (area, volume)
    }

    #[test]
    fn shapes_have_their_size() {
        let pi = std::f64::consts::PI;
        let exact = [
            ("Cube", [2.0, 0.0, 0.0], 24.0, 8.0),
            ("Sphere", [1.0, 0.0, 0.0], 4.0 * pi, 4.0 / 3.0 * pi),
            ("Cone", [2.0, 1.0, 1.0], 6.0 * pi, 2.0 * pi),
            ("Cone", [2.0, 1.0, 0.0], pi * (1.0 + 5f64.sqrt()), 2.0 / 3.0 * pi),
            ("Capsule", [1.0, 0.5, 0.5], 2.0 * pi, pi / 4.0 + pi / 6.0),
        ];
        for (kind, values, area, volume) in exact {
            for axis in 0..3 {
                let found = measure(&Size { kind, values, axis }.build());
                assert!((found.0 / area - 1.0).abs() < 0.01 && (found.1 / volume - 1.0).abs() < 0.015, "{kind} {axis} {found:?}");
            }
        }
    }

    #[test]
    fn shapes_follow_their_axis() {
        for axis in 0..3 {
            let mesh = Size { kind: "Cone", values: [10.0, 1.0, 0.0], axis }.build();
            let reach = mesh.positions.iter().fold([0.0; 3], |m: Point, p| [0, 1, 2].map(|k| if p[k].abs() > m[k].abs() { p[k] } else { m[k] }));
            assert_eq!(reach[axis].abs(), 5.0, "{axis} {reach:?}");
            assert!(mesh.positions.iter().all(|p| p[axis] < 5.0 || p[(axis + 1) % 3].abs() < 1e-9), "the tip is up");
            let plane = Size { kind: "Plane", values: [2.0, 2.0, 0.0], axis }.build();
            let [a, b, c] = plane.triangles[0].map(|i| plane.positions[i as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            assert!(u[(axis + 1) % 3] * v[(axis + 2) % 3] - u[(axis + 2) % 3] * v[(axis + 1) % 3] > 0.0);
        }
    }
}
