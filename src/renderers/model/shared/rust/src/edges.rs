//! Normals and edge lines for meshes whose file stores none.

use std::collections::HashMap;

/// Faces that meet at more than this angle have an edge between them (30 deg).
const SHARP: f64 = 0.866;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = dot(v, v).sqrt();
    if length > 0.0 { v.map(|c| c / length) } else { [0.0; 3] }
}

/// One number per distinct position, so that vertices stored once per face
/// count as one point.
fn weld(positions: &[[f64; 3]]) -> Vec<u32> {
    let mut seen: HashMap<[u32; 3], u32> = HashMap::with_capacity(positions.len() / 2);
    positions
        .iter()
        .map(|p| {
            let next = seen.len() as u32;
            // `+ 0.0` turns -0.0 into 0.0.
            *seen.entry(p.map(|c| (c as f32 + 0.0).to_bits())).or_insert(next)
        })
        .collect()
}

fn face_normals(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<[f64; 3]> {
    triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| positions[i as usize]);
            cross(sub(b, a), sub(c, a)) // length is twice the area
        })
        .collect()
}

/// Splits the vertices at sharp edges and gives each a smooth normal: the
/// area-weighted mean of the triangles around it that are not across one.
pub(crate) fn smooth(
    positions: &mut Vec<[f64; 3]>,
    colors: &mut Vec<[u8; 4]>,
    triangles: &mut [[u32; 3]],
) -> Vec<[f32; 3]> {
    let points = weld(positions);
    let flat = face_normals(positions, triangles);
    let units: Vec<_> = flat.iter().map(|n| unit(*n)).collect();
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); points.iter().max().map_or(0, |m| *m as usize + 1)];
    for (i, t) in triangles.iter().enumerate() {
        for corner in t {
            around[points[*corner as usize] as usize].push(i as u32);
        }
    }
    let mut normals: Vec<Option<[f32; 3]>> = vec![None; positions.len()];
    let mut copies: HashMap<(u32, [u32; 3]), u32> = HashMap::new();
    for (i, t) in triangles.iter_mut().enumerate() {
        for corner in t {
            let mut sum = [0.0; 3];
            for other in &around[points[*corner as usize] as usize] {
                if dot(units[*other as usize], units[i]) >= SHARP {
                    let n = flat[*other as usize];
                    sum = [sum[0] + n[0], sum[1] + n[1], sum[2] + n[2]];
                }
            }
            let normal = unit(sum).map(|c| c as f32);
            let slot = &mut normals[*corner as usize];
            match slot {
                None => *slot = Some(normal),
                Some(taken) if *taken == normal => {}
                Some(_) => {
                    let original = *corner;
                    *corner = *copies.entry((original, normal.map(f32::to_bits))).or_insert_with(|| {
                        positions.push(positions[original as usize]);
                        if !colors.is_empty() {
                            colors.push(colors[original as usize]);
                        }
                        normals.push(Some(normal));
                        (positions.len() - 1) as u32
                    });
                }
            }
        }
    }
    normals.into_iter().map(|n| n.unwrap_or([0.0, 0.0, 1.0])).collect()
}

/// The sharp and open edges of a triangle mesh, as pairs of points.
pub(crate) fn sharp_edges(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<Vec<[f64; 3]>> {
    let points = weld(positions);
    let normals: Vec<_> = face_normals(positions, triangles).into_iter().map(unit).collect();
    struct Use {
        ends: [u32; 2],
        first: u32,
        count: u32,
        sharp: bool,
    }
    let mut uses: HashMap<(u32, u32), Use> = HashMap::with_capacity(triangles.len() * 3 / 2);
    for (i, t) in triangles.iter().enumerate() {
        if normals[i] == [0.0; 3] {
            continue; // a triangle without area has no direction to compare
        }
        for k in 0..3 {
            let ends = [t[k], t[(k + 1) % 3]];
            let [a, b] = ends.map(|e| points[e as usize]);
            if a == b {
                continue;
            }
            let entry = uses.entry((a.min(b), a.max(b))).or_insert(Use { ends, first: i as u32, count: 0, sharp: false });
            entry.count += 1;
            if entry.count > 1 {
                entry.sharp |= dot(normals[entry.first as usize], normals[i]) < SHARP;
            }
        }
    }
    let mut found: Vec<_> = uses.into_values().filter(|u| u.sharp || u.count == 1).collect();
    found.sort_unstable_by_key(|u| u.ends);
    found.iter().map(|u| u.ends.map(|e| positions[e as usize]).to_vec()).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn cube() -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
        let positions = (0..8).map(|i| [f64::from(i & 1), f64::from(i >> 1 & 1), f64::from(i >> 2 & 1)]).collect();
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let triangles = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        (positions, triangles)
    }

    #[test]
    fn a_cube_has_twelve_edges() {
        let (positions, triangles) = cube();
        assert_eq!(sharp_edges(&positions, &triangles).len(), 12);
    }

    #[test]
    fn a_cube_has_flat_faces() {
        let (mut positions, mut triangles) = cube();
        let normals = smooth(&mut positions, &mut Vec::new(), &mut triangles);
        assert_eq!(positions.len(), 24);
        for t in &triangles {
            let [a, b, c] = t.map(|i| normals[i as usize]);
            assert!(a == b && b == c);
            let center = t.iter().fold([0.0; 3], |s, i| {
                let p = positions[*i as usize];
                [s[0] + p[0] / 3.0, s[1] + p[1] / 3.0, s[2] + p[2] / 3.0]
            });
            let out = sub(center, [0.5; 3]);
            assert!(dot(out, a.map(f64::from)) > 0.4, "normals point outwards");
        }
    }

    #[test]
    fn an_open_square_has_its_outline() {
        let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        assert_eq!(sharp_edges(&positions, &[[0, 1, 2], [0, 2, 3]]).len(), 4);
    }
}
