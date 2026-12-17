//! Normals and edge lines for meshes whose file stores none.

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
    const FREE: u32 = u32::MAX;
    // Open addressing with a cheap hash: this runs for every vertex.
    let mask = (positions.len() * 2).next_power_of_two() - 1;
    let mut slots = vec![FREE; mask + 1];
    let mut points: Vec<[u32; 3]> = Vec::new();
    positions
        .iter()
        .map(|p| {
            // `+ 0.0` turns -0.0 into 0.0.
            let key = p.map(|c| (c as f32 + 0.0).to_bits());
            let mut hash = 0u64;
            for part in key {
                hash = (hash ^ u64::from(part)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                hash ^= hash >> 32;
            }
            let mut slot = hash as usize & mask;
            loop {
                match slots[slot] {
                    FREE => {
                        slots[slot] = points.len() as u32;
                        points.push(key);
                        return points.len() as u32 - 1;
                    }
                    point if points[point as usize] == key => return point,
                    _ => slot = (slot + 1) & mask,
                }
            }
        })
        .collect()
}

/// Values in groups: group `i` is `values[starts[i]..starts[i + 1]]`.
struct Groups<T> {
    starts: Vec<u32>,
    values: Vec<T>,
}

impl<T: Copy + Default> Groups<T> {
    /// Sorts pairs of a group and a value by group; `each` must hand out the
    /// same pairs both times.
    fn new(count: usize, each: impl Fn(&mut dyn FnMut(u32, T))) -> Self {
        let mut starts = vec![0u32; count + 2];
        each(&mut |group, _| starts[group as usize + 2] += 1);
        for i in 2..starts.len() {
            starts[i] += starts[i - 1];
        }
        let mut values = vec![T::default(); starts[count + 1] as usize];
        each(&mut |group, value| {
            let next = &mut starts[group as usize + 1];
            values[*next as usize] = value;
            *next += 1;
        });
        Self { starts, values }
    }

    fn range(&self, group: usize) -> std::ops::Range<usize> {
        self.starts[group] as usize..self.starts[group + 1] as usize
    }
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
    /// Where more triangles meet, each keeps its own normal: comparing all of
    /// them with each other would take forever.
    const CROWD: usize = 512;
    const NONE: u32 = u32::MAX;
    let points = weld(positions);
    let flat = face_normals(positions, triangles);
    let units: Vec<_> = flat.iter().map(|n| unit(*n)).collect();
    let count = points.iter().max().map_or(0, |m| *m as usize + 1);
    let around = Groups::new(count, |put| {
        for (i, t) in triangles.iter().enumerate() {
            t.iter().for_each(|corner| put(points[*corner as usize], i as u32));
        }
    });
    let mut normals: Vec<Option<[f32; 3]>> = vec![None; positions.len()];
    // The copies of a vertex hang together in a list.
    let mut next_copy = vec![NONE; positions.len()];
    for (i, t) in triangles.iter_mut().enumerate() {
        for corner in t {
            let others = &around.values[around.range(points[*corner as usize] as usize)];
            let mut sum = flat[i];
            if others.len() <= CROWD {
                for other in others.iter().filter(|o| **o != i as u32) {
                    if dot(units[*other as usize], units[i]) >= SHARP {
                        let n = flat[*other as usize];
                        sum = [sum[0] + n[0], sum[1] + n[1], sum[2] + n[2]];
                    }
                }
            }
            let normal = unit(sum).map(|c| c as f32);
            let mut at = *corner;
            for _ in 0..CROWD {
                match normals[at as usize] {
                    Some(taken) if taken != normal && next_copy[at as usize] != NONE => at = next_copy[at as usize],
                    _ => break,
                }
            }
            match normals[at as usize] {
                None => normals[at as usize] = Some(normal),
                Some(taken) if taken == normal => {}
                Some(_) => {
                    positions.push(positions[at as usize]);
                    if !colors.is_empty() {
                        colors.push(colors[at as usize]);
                    }
                    normals.push(Some(normal));
                    let copy = positions.len() as u32 - 1;
                    next_copy.push(next_copy[at as usize]);
                    next_copy[at as usize] = copy;
                    at = copy;
                }
            }
            *corner = at;
        }
    }
    normals.into_iter().map(|n| n.unwrap_or([0.0, 0.0, 1.0])).collect()
}

/// The sharp and open edges of a triangle mesh, as pairs of points.
pub(crate) fn sharp_edges(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<Vec<[f64; 3]>> {
    let points = weld(positions);
    let normals: Vec<_> = face_normals(positions, triangles).into_iter().map(|n| unit(n).map(|c| c as f32)).collect();
    let count = points.iter().max().map_or(0, |m| *m as usize + 1);
    // Every side of every triangle, under the lower of its two points.
    let mut sides = Groups::new(count, |put| {
        for (i, t) in triangles.iter().enumerate() {
            if normals[i] == [0.0; 3] {
                continue; // a triangle without area has no direction to compare
            }
            for k in 0..3 {
                let [a, b] = [t[k], t[(k + 1) % 3]].map(|e| points[e as usize]);
                if a != b {
                    put(a.min(b), u64::from(a.max(b)) << 32 | (i * 3 + k) as u64);
                }
            }
        }
    });
    let mut found = Vec::new();
    for point in 0..count {
        let range = sides.range(point);
        let sides = &mut sides.values[range];
        sides.sort_unstable();
        for same in sides.chunk_by(|a, b| a >> 32 == b >> 32) {
            let side = |s: u64| ((s as u32 / 3) as usize, (s as u32 % 3) as usize);
            let (first, k) = side(same[0]);
            let n = normals[first];
            let sharp = |s: &u64| {
                let m = normals[side(*s).0];
                n[0] * m[0] + n[1] * m[1] + n[2] * m[2] < SHARP as f32
            };
            if same.len() == 1 || same[1..].iter().any(sharp) {
                let t = triangles[first];
                found.push([t[k], t[(k + 1) % 3]].map(|e| positions[e as usize]).to_vec());
            }
        }
    }
    found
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
