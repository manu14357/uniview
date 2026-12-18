//! Meshes, both those of the user and those Rhino keeps of its solids.

use uniview_model::{Mesh, DEFAULT_COLOR};

use crate::archive::Reader;

/// Rhino writes unset numbers as a value beyond this.
const FAR: f32 = 1e30;
/// A mesh this many times its own size away from the origin needs the exact
/// positions that newer files have next to the 32-bit ones.
const DISTANT: f64 = 1000.0;
/// First version that writes how a texture is laid on the mesh.
const WRITES_MAPPING: i64 = 200_606_010;

/// Adds the mesh in `data` to `to`. `writer` is the version of the program
/// library that wrote the file.
pub fn read_mesh(mut data: Reader, writer: i64, to: &mut Mesh) -> Option<()> {
    let version = data.u8()?;
    let (packed, minor) = (version >> 4 == 3, version & 15);
    if !packed && version >> 4 != 1 {
        return None;
    }
    let count = usize::try_from(data.i32()?).ok()?;
    let faces = usize::try_from(data.i32()?).ok()?;
    data.skip(4 * 16 + 2 * 8 + 16 * 4 + 4)?; // texture domains, bounds, whether it is closed
    for _ in 0..5 {
        // What it was meshed with, four statistics of its curvature.
        if data.u8()? != 0 {
            data.chunk()?;
        }
    }
    let width = match data.i32()? {
        w @ (1 | 2 | 4) => w as usize,
        _ => return None,
    };
    let corners = data.bytes(faces.checked_mul(4 * width)?)?;

    let mut array = |size: usize| -> Option<Vec<u8>> {
        if packed {
            return data.buffer(count.checked_mul(size)?).map(Option::unwrap_or_default);
        }
        let stored = data.count(size)?;
        let bytes = data.bytes(stored * size)?;
        Some(if stored == count { bytes.to_vec() } else { Vec::new() })
    };
    let positions: Vec<_> = triples(&array(12)?).map(|p| p.map(f64::from)).collect();
    if positions.len() != count || positions.iter().flatten().any(|v| v.is_nan() || v.abs() > f64::from(FAR)) {
        return None;
    }
    let normals = array(12).unwrap_or_default();
    array(8);
    array(16);
    let colors = array(4).unwrap_or_default();
    let exact = (packed && minor >= 7 && is_distant(&positions)).then(|| exact_positions(data, minor, writer, count));

    let base = to.positions.len();
    to.positions.extend(exact.flatten().unwrap_or(positions));
    // All vertices have normals, or none: `finish` sees to the rest.
    if to.normals.len() == base {
        to.normals.extend(triples(&normals));
    }
    if !colors.is_empty() {
        to.colors.resize(base, DEFAULT_COLOR);
        to.colors.extend(colors.chunks_exact(4).map(|c| [c[0], c[1], c[2], (255 - c[3]).max(1)]));
    }
    to.triangles.reserve(faces * 2);
    for face in corners.chunks_exact(4 * width) {
        let [a, b, c, d] = [0, 1, 2, 3].map(|k| {
            let mut index = [0; 4];
            index[..width].copy_from_slice(&face[k * width..][..width]);
            (u32::from_le_bytes(index) as usize).saturating_add(base)
        });
        if [a, b, c, d].iter().any(|i| *i >= to.positions.len()) {
            continue;
        }
        let mut add = |t: [usize; 3]| {
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                to.triangles.push(t.map(|i| i as u32));
            }
        };
        if c == d {
            add([a, b, c]);
        } else if distance(to.positions[a], to.positions[c]) <= distance(to.positions[b], to.positions[d]) {
            add([a, b, c]);
            add([a, c, d]);
        } else {
            add([a, b, d]);
            add([b, c, d]);
        }
    }
    Some(())
}

/// Makes a mesh that was put together from several fit to show.
pub fn finish(mut mesh: Mesh) -> Mesh {
    if mesh.normals.len() != mesh.positions.len() {
        mesh.normals.clear();
    }
    if !mesh.colors.is_empty() {
        mesh.colors.resize(mesh.positions.len(), DEFAULT_COLOR);
    }
    mesh
}

fn triples(bytes: &[u8]) -> impl Iterator<Item = [f32; 3]> + '_ {
    let number = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    bytes.chunks_exact(12).map(move |b| [number(b), number(&b[4..]), number(&b[8..])])
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

fn is_distant(positions: &[[f64; 3]]) -> bool {
    (0..3).any(|k| {
        let (min, max) = positions.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
        min.abs().max(max.abs()) > (max - min) * DISTANT
    }) && positions.iter().flatten().any(|v| v.abs() > DISTANT)
}

/// The 64-bit positions, which come after everything else.
fn exact_positions(mut data: Reader, minor: u8, writer: i64, count: usize) -> Option<Vec<[f64; 3]>> {
    data.skip(4 + 16)?; // texture turns, mapping
    data.buffer(count.checked_mul(16)?)?;
    if writer >= WRITES_MAPPING {
        data.chunk()?;
    }
    data.skip(3)?; // manifold, oriented, solid
    if data.u8()? != 0 {
        data.chunk()?; // polygons
    }
    if minor < 7 || data.u8()? == 0 {
        return None;
    }
    let (_, mut data) = data.versioned()?;
    if data.u32()? as usize != count {
        return None;
    }
    let bytes = data.buffer(count.checked_mul(24)?)??;
    let mut numbers = Reader::new(&bytes, false);
    (0..count).map(|_| numbers.numbers()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const SQUARE: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]];

    #[test]
    fn reads_packed_and_plain_meshes() {
        for (packed, wide) in [(true, true), (true, false), (false, false)] {
            let data = mesh(&SQUARE, &[[0, 1, 2, 3], [0, 1, 2, 2]], packed, wide);
            let mut to = Mesh::default();
            for _ in 0..2 {
                read_mesh(Reader::new(&data, wide), 0, &mut to).expect("a mesh");
            }
            let to = finish(to);
            assert_eq!((to.positions.len(), to.triangles.len()), (8, 6));
            assert_eq!(to.triangles[3..], [[4, 5, 6], [4, 6, 7], [4, 5, 6]]);
            assert!(to.normals.is_empty());
        }
    }

    #[test]
    fn leaves_out_faces_without_vertices() {
        let data = mesh(&SQUARE, &[[0, 1, 9, 9]], true, true);
        let mut to = Mesh::default();
        read_mesh(Reader::new(&data, true), 0, &mut to).expect("a mesh");
        assert!(to.triangles.is_empty());
    }

    #[test]
    fn survives_every_cut() {
        let data = mesh(&SQUARE, &[[0, 1, 2, 3]], true, true);
        for length in 0..data.len() {
            let _ = read_mesh(Reader::new(&data[..length], true), 0, &mut Mesh::default());
        }
    }
}
