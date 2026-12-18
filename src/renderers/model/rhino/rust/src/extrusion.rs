//! Extrusions: a flat profile swept along a straight path.

use uniview_model::Mesh;

use crate::archive::Reader;
use crate::cap::triangulate;
use crate::curve::{profile, Point};

/// Ends of a curve this close to each other, as a share of its size, meet.
const CLOSE: f64 = 1e-6;
/// An end cut flatter than this (its normal along the path) is cut square.
const FLATTEST: f64 = 1.0 / 64.0;

type Vector = [f64; 3];

pub fn read_extrusion(mut data: Reader) -> Option<Mesh> {
    let (minor, mut data) = data.versioned()?;
    let curve = data.object()??;
    let path: [Vector; 2] = [data.numbers()?, data.numbers()?];
    let trim: [f64; 2] = data.numbers()?;
    let up = unit(data.numbers()?)?;
    let cut = [data.u8()? != 0, data.u8()? != 0];
    let normals = [data.bytes(24)?, data.bytes(24)?].map(|mut n| Reader::new(std::mem::take(&mut n), false).numbers());
    data.skip(16 + 1)?; // how the surface is numbered
    let count = if minor >= 1 { data.i32()? } else { 1 };
    let caps = if minor >= 2 { [data.u8()? != 0, data.u8()? != 0] } else { [true; 2] };

    let mut loops = profile(&curve, usize::try_from(count).ok()?)?;
    let closed = loops.iter_mut().all(close);
    if closed {
        // The outline runs against the clock and holes with it, so that all
        // walls face outwards.
        for (i, points) in loops.iter_mut().enumerate() {
            if (area(points) < 0.0) == (i == 0) {
                points.reverse();
            }
        }
    }

    let along = unit(sub(path[1], path[0]))?;
    let across = cross(up, along);
    let ends = [0, 1].map(|end| {
        let from = [0, 1, 2].map(|k| path[0][k] + trim[end] * (path[1][k] - path[0][k]));
        let normal = normals[end].filter(|_| cut[end]).and_then(unit).filter(|n| n[2] > FLATTEST);
        let [nx, ny, nz] = normal.unwrap_or([0.0, 0.0, 1.0]);
        move |p: &Point| {
            let z = -(p[0] * nx + p[1] * ny) / nz;
            [0, 1, 2].map(|k| from[k] + p[0] * across[k] + p[1] * up[k] + z * along[k])
        }
    });

    let mut mesh = Mesh::default();
    let total = loops.iter().map(Vec::len).sum::<usize>() as u32;
    for end in &ends {
        mesh.positions.extend(loops.iter().flatten().map(end));
    }
    let mut first = 0;
    for points in &loops {
        let count = points.len() as u32;
        for i in 0..if closed { count } else { count.saturating_sub(1) } {
            let (a, b) = (first + i, first + (i + 1) % count);
            mesh.triangles.extend([[a, b, b + total], [a, b + total, a + total]]);
        }
        first += count;
    }
    if closed && (caps[0] || caps[1]) {
        for [a, b, c] in triangulate(&loops) {
            if caps[0] {
                mesh.triangles.push([a, c, b]);
            }
            if caps[1] {
                mesh.triangles.push([a + total, b + total, c + total]);
            }
        }
    }
    (!mesh.triangles.is_empty()).then_some(mesh)
}

/// Whether the curve is closed; its last point is then taken away.
fn close(points: &mut Vec<Point>) -> bool {
    let size = points.iter().map(|p| (p[0] - points[0][0]).abs().max((p[1] - points[0][1]).abs())).fold(0.0, f64::max);
    let meets = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]) <= size * CLOSE;
    if points.len() < 4 || !meets(points[0], points[points.len() - 1]) {
        return false;
    }
    points.pop();
    true
}

/// Positive if the points run against the clock.
fn area(points: &[Point]) -> f64 {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(a, b)| (a[0] - points[0][0]) * (b[1] - points[0][1]) - (b[0] - points[0][0]) * (a[1] - points[0][1])).sum()
}

fn sub(a: Vector, b: Vector) -> Vector {
    [0, 1, 2].map(|k| a[k] - b[k])
}

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: Vector) -> Option<Vector> {
    let length = v.iter().map(|c| c * c).sum::<f64>().sqrt();
    (length > 0.0 && length.is_finite()).then(|| v.map(|c| c / length))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn volume(mesh: &Mesh) -> f64 {
        let corner = |i: u32| mesh.positions[i as usize];
        mesh.triangles
            .iter()
            .map(|t| {
                let (a, n) = (corner(t[0]), cross(corner(t[1]), corner(t[2])));
                (a[0] * n[0] + a[1] * n[1] + a[2] * n[2]) / 6.0
            })
            .sum()
    }

    fn square(size: f64) -> Vec<u8> {
        let corners = [[-size, -size], [size, -size], [size, size], [-size, size], [-size, -size]];
        joined(&corners.windows(2).map(|s| line(s[0], s[1])).collect::<Vec<_>>())
    }

    #[test]
    fn builds_walls_holes_and_caps() {
        let profile = joined(&[object(0x4ED7_D4E0, &square(2.0)), object(0x4ED7_D4E0, &square(1.0))]);
        let data = extrusion(&profile, 2, None);
        let mesh = read_extrusion(Reader::new(&data, true)).expect("a shape");
        assert!((volume(&mesh) - 12.0 * 10.0).abs() < 1e-9);
    }

    #[test]
    fn cuts_a_mitred_end_at_its_angle() {
        let data = extrusion(&square(1.0), 1, Some([-1.0, 0.0, 1.0]));
        let mesh = read_extrusion(Reader::new(&data, true)).expect("a shape");
        let top = mesh.positions.iter().map(|p| p[2]).fold(0.0, f64::max);
        assert!((top - 11.0).abs() < 1e-9);
        assert!((volume(&mesh) - 40.0).abs() < 1e-9);
    }

    #[test]
    fn survives_every_cut() {
        let data = extrusion(&square(1.0), 1, None);
        for length in 0..data.len() {
            let _ = read_extrusion(Reader::new(&data[..length], true));
        }
    }
}
