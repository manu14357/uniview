//! Triangles, normals and outlines of one shell, which is one face of a body.

use std::collections::HashMap;
use std::f64::consts::PI;

use hsf_core::{HsfDocument, PointQuantization, Record, ShellLayout};
use uniview_model::{Mesh, Placement};

use crate::place::{apply, mirrors, turn};
use crate::tree::bytes;

/// Triangles and vertices a file may have in all, each counted once per
/// different body.
const LARGEST: usize = 60_000_000;

struct Face {
    positions: Vec<[f32; 3]>,
    /// As many as positions, or none.
    normals: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    /// The sides of the triangles that bound the face.
    outline: Vec<[u32; 2]>,
}

#[derive(Default)]
pub struct Decoder {
    /// Sines and cosines of the stored angles, by the bits per angle.
    angles: HashMap<u8, Angles>,
    size: usize,
    /// Faces that could not be read.
    pub unread: usize,
    pub has_holes: bool,
}

struct Angles {
    /// Around the Y axis, from -180 to 180 degrees.
    around: Vec<[f32; 2]>,
    /// From the Y axis, from 0 to 180 degrees.
    from_axis: Vec<[f32; 2]>,
}

impl Angles {
    fn new(bits: u8) -> Self {
        let last = f64::from((1u32 << bits) - 1);
        let table = |from: f64, to: f64| {
            (0..1u32 << bits).map(|i| (from + (to - from) * f64::from(i) / last).sin_cos()).map(|(s, c)| [s as f32, c as f32]).collect()
        };
        Self { around: table(-PI, PI), from_axis: table(0.0, PI) }
    }
}

impl Decoder {
    /// Adds the face in a record to a mesh, moved by `placement` and then
    /// scaled by `unit`. Returns its outline.
    pub fn add(&mut self, stream: &HsfDocument, record: u32, placement: Option<&Placement>, unit: f64, mesh: &mut Mesh) -> Vec<[u32; 2]> {
        let face = self.face(stream, &stream.records[record as usize]);
        let size = face.as_ref().map_or(0, |face| face.positions.len() + face.triangles.len());
        let Some(mut face) = face.filter(|_| self.size + size <= LARGEST) else {
            self.unread += 1;
            return Vec::new();
        };
        self.size += size;
        if face.normals.len() != face.positions.len() {
            face.normals = smooth(&face.positions, &face.triangles);
        }
        let base = mesh.positions.len() as u32;
        let points = face.positions.iter().map(|p| p.map(f64::from));
        match placement {
            Some(placement) => {
                mesh.positions.extend(points.map(|p| apply(placement, p).map(|c| c * unit)));
                mesh.normals.extend(face.normals.iter().map(|n| turn(placement, *n)));
                if mirrors(placement) {
                    face.triangles.iter_mut().for_each(|t| t.swap(1, 2));
                }
            }
            None => {
                mesh.positions.extend(points.map(|p| p.map(|c| c * unit)));
                mesh.normals.append(&mut face.normals);
            }
        }
        mesh.triangles.extend(face.triangles.iter().map(|t| t.map(|i| i + base)));
        face.outline.iter().map(|side| side.map(|i| i + base)).collect()
    }

    fn face(&mut self, stream: &HsfDocument, record: &Record) -> Option<Face> {
        if let Some(grid) = record.mesh() {
            let positions = positions(bytes(stream, Some(&grid.vertices)), grid.vertex_count, grid.point_quantization.as_ref(), stream)?;
            let (rows, columns) = (grid.rows, grid.columns);
            if u64::from(rows) * u64::from(columns) != positions.len() as u64 {
                return None;
            }
            let mut faces = Triangles::default();
            for row in 1..rows {
                for column in 1..columns {
                    let d = row * columns + column;
                    let [a, b, c] = [d - columns - 1, d - 1, d - columns];
                    faces.strip(&[a, b, c, d]);
                }
            }
            return Some(faces.finish(positions, Vec::new()));
        }
        // Connected shells are packed in a way no known eDrawings version uses.
        let shell = record.shell().filter(|shell| shell.connectivity.is_none())?;
        let positions = positions(bytes(stream, Some(&shell.vertices)), shell.vertex_count, shell.point_quantization.as_ref(), stream)?;
        let normals = self.normals(stream, shell).unwrap_or_default();
        let list = bytes(stream, Some(&shell.faces));
        // Values of 8 and 16 bits can be without a sign: there are then no fans.
        let signed = shell.extended_flags & 4 != 0 || shell.face_bits == 32;
        let list: Vec<i64> = match shell.face_bits {
            8 if signed => list.iter().map(|b| i64::from(*b as i8)).collect(),
            8 => list.iter().map(|b| i64::from(*b)).collect(),
            16 if signed => list.chunks_exact(2).map(|b| i64::from(i16::from_le_bytes([b[0], b[1]]))).collect(),
            16 => list.chunks_exact(2).map(|b| i64::from(u16::from_le_bytes([b[0], b[1]]))).collect(),
            _ => list.chunks_exact(4).map(|b| i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))).collect(),
        };
        let mut faces = Triangles::default();
        let mut rest = list.as_slice();
        let mut corners: Vec<u32> = Vec::new();
        while let Some((length, after)) = rest.split_first() {
            let part = after.get(..usize::try_from(length.unsigned_abs()).ok()?)?;
            rest = &after[part.len()..];
            if part.iter().any(|i| *i < 0 || *i >= positions.len() as i64) {
                return None;
            }
            corners.clear();
            corners.extend(part.iter().map(|i| *i as u32));
            match (shell.flags & 4 != 0, *length > 0) {
                (true, true) => faces.strip(&corners),
                (true, false) => faces.fan(&corners),
                (false, true) => faces.polygon(&corners, &positions),
                // A hole in the polygon before it.
                (false, false) => self.has_holes = true,
            }
        }
        Some(faces.finish(positions, normals))
    }

    /// The normals of a shell, one per vertex.
    fn normals(&mut self, stream: &HsfDocument, shell: &ShellLayout) -> Option<Vec<[f32; 3]>> {
        let attribute = shell.attributes.iter().find(|a| matches!(a.opcode, 1 | 17))?;
        let field = |name: &str| attribute.fields.iter().find(|f| f.name == name).map(|f| bytes(stream, Some(&f.source)));
        let values = field("normals")?;
        let count = shell.vertex_count as usize;
        if attribute.opcode == 17 {
            return Some(values.chunks_exact(12).map(point).collect());
        }
        let bits = *field("bits_per_sample")?.first()?;
        match field("compression")?.first()? {
            // Two angles.
            7 if (1..=14).contains(&bits) => {
                let samples = Samples { bytes: values, bits: u32::from(bits), whole_bytes: false };
                let angles = self.angles.entry(bits).or_insert_with(|| Angles::new(bits));
                (0..count)
                    .map(|i| {
                        let [sin, cos] = angles.around[samples.get(i * 2)? as usize];
                        let [out, up] = angles.from_axis[samples.get(i * 2 + 1)? as usize];
                        Some([out * cos, up, out * sin])
                    })
                    .collect()
            }
            // Three parts from -1 to 1.
            1 if (1..=31).contains(&bits) => {
                let samples = Samples { bytes: values, bits: u32::from(bits), whole_bytes: bits == 8 };
                (0..count)
                    .map(|i| {
                        let part = |k: usize| Some(samples.share(i * 3 + k)? as f32 * 2.0 - 1.0);
                        Some([part(0)?, part(1)?, part(2)?])
                    })
                    .collect()
            }
            _ => None,
        }
    }
}

/// Whole numbers of a few bits each, the first in the top bits of the first
/// little-endian 32-bit word.
struct Samples<'a> {
    bytes: &'a [u8],
    bits: u32,
    whole_bytes: bool,
}

impl Samples<'_> {
    fn get(&self, index: usize) -> Option<u32> {
        if self.whole_bytes {
            return self.bytes.get(index).map(|b| u32::from(*b));
        }
        let word = |i: usize| self.bytes.get(i * 4..i * 4 + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let bit = index as u64 * u64::from(self.bits);
        let (at, skip) = ((bit / 32) as usize, (bit % 32) as u32);
        let next = if skip + self.bits > 32 { word(at + 1)? } else { 0 };
        let both = u64::from(word(at)?) << 32 | u64::from(next);
        Some((both << skip >> (64 - self.bits)) as u32)
    }

    /// The number as a share of the largest.
    fn share(&self, index: usize) -> Option<f64> {
        Some(f64::from(self.get(index)?) / ((1u64 << self.bits) - 1) as f64)
    }
}

pub fn point(b: &[u8]) -> [f32; 3] {
    [0, 4, 8].map(|i| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]))
}

fn positions(data: &[u8], count: u32, quantization: Option<&PointQuantization>, stream: &HsfDocument) -> Option<Vec<[f32; 3]>> {
    let count = count as usize;
    let points: Vec<[f32; 3]> = match quantization {
        None => data.chunks_exact(12).map(point).collect(),
        Some(quantization) => {
            let bits = quantization.bits_per_sample;
            let bounds = bytes(stream, Some(&quantization.bounds));
            if !(1..=32).contains(&bits) || bounds.len() < 24 || count > data.len().saturating_mul(8) {
                return None;
            }
            let (low, high) = (point(bounds), point(&bounds[12..]));
            let samples = Samples { bytes: data, bits: u32::from(bits), whole_bytes: bits == 8 };
            let part = |i: usize, k: usize| {
                let (low, high) = (f64::from(low[k]), f64::from(high[k]));
                Some((low + (high - low) * samples.share(i * 3 + k)?) as f32)
            };
            (0..count).map(|i| Some([part(i, 0)?, part(i, 1)?, part(i, 2)?])).collect::<Option<_>>()?
        }
    };
    (points.len() == count && points.iter().flatten().all(|v| v.is_finite())).then_some(points)
}

#[derive(Default)]
struct Triangles {
    triangles: Vec<[u32; 3]>,
    /// Sides that bound a strip, fan or polygon, each as one sortable number.
    sides: Vec<u64>,
}

impl Triangles {
    fn add(&mut self, [a, b, c]: [u32; 3]) {
        if a != b && b != c && c != a {
            self.triangles.push([a, b, c]);
        }
    }

    fn side(&mut self, a: u32, b: u32) {
        if a != b {
            self.sides.push(u64::from(a.min(b)) << 32 | u64::from(a.max(b)));
        }
    }

    fn strip(&mut self, v: &[u32]) {
        for (i, t) in v.windows(3).enumerate() {
            self.add(if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] });
            self.side(t[0], t[2]);
        }
        if let [a, b, .., c, d] = v {
            self.side(*a, *b);
            self.side(*c, *d);
        } else if let [a, b, c] = v {
            self.side(*a, *b);
            self.side(*b, *c);
        }
    }

    fn fan(&mut self, v: &[u32]) {
        let Some((first, rest)) = v.split_first() else { return };
        rest.windows(2).for_each(|pair| self.add([*first, pair[0], pair[1]]));
        self.ring(v);
    }

    fn ring(&mut self, v: &[u32]) {
        if v.len() > 2 {
            (0..v.len()).for_each(|i| self.side(v[i], v[(i + 1) % v.len()]));
        }
    }

    /// Cuts off corners that have no other corner inside until none is left.
    fn polygon(&mut self, v: &[u32], positions: &[[f32; 3]]) {
        /// Larger ones would take too long; they are drawn as if convex.
        const LARGEST: usize = 256;
        if v.len() <= 3 || v.len() > LARGEST {
            return self.fan(v);
        }
        self.ring(v);
        let at = |i: u32| positions[i as usize].map(f64::from);
        let cross = |a: u32, b: u32, c: u32| {
            let (a, b, c) = (at(a), at(b), at(c));
            let (u, w) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]]
        };
        let normal = v.windows(2).skip(1).fold([0.0; 3], |sum, pair| {
            let part = cross(v[0], pair[0], pair[1]);
            [0, 1, 2].map(|k| sum[k] + part[k])
        });
        let area = |a: u32, b: u32, c: u32| {
            let part = cross(a, b, c);
            part[0] * normal[0] + part[1] * normal[1] + part[2] * normal[2]
        };
        let mut left = v.to_vec();
        while left.len() > 3 {
            let n = left.len();
            let ear = (0..n).find(|&i| {
                let [a, b, c] = [left[(i + n - 1) % n], left[i], left[(i + 1) % n]];
                let inside = |p: u32| ![a, b, c].contains(&p) && area(a, b, p) >= 0.0 && area(b, c, p) >= 0.0 && area(c, a, p) >= 0.0;
                area(a, b, c) > 0.0 && !left.iter().any(|p| inside(*p))
            });
            let i = ear.unwrap_or(0);
            self.add([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
            left.remove(i);
        }
        self.add([left[0], left[1], left[2]]);
    }

    /// A side that two strips share is inside the face, not on its outline.
    fn finish(mut self, positions: Vec<[f32; 3]>, normals: Vec<[f32; 3]>) -> Face {
        self.sides.sort_unstable();
        let outline = self
            .sides
            .chunk_by(|a, b| a == b)
            .filter(|same| same.len() % 2 == 1)
            .map(|same| [(same[0] >> 32) as u32, same[0] as u32])
            .collect();
        Face { positions, normals, triangles: self.triangles, outline }
    }
}

/// Normals for a face that states none. The face has no sharp edges inside.
fn smooth(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut sums = vec![[0.0f32; 3]; positions.len()];
    for t in triangles {
        let [a, b, c] = t.map(|i| positions[i as usize]);
        let (u, w) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let normal = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        for i in t {
            (0..3).for_each(|k| sums[*i as usize][k] += normal[k]);
        }
    }
    sums.into_iter().map(unit).collect()
}

pub fn unit(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length > 0.0 { v.map(|c| c / length) } else { [0.0, 0.0, 1.0] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_numbers_across_words() {
        // 12 bits each: 0xabc 0xdef 0x123, so the third crosses into the next word.
        let words = [0xabcd_ef12u32, 0x3000_0000];
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let samples = Samples { bytes: &bytes, bits: 12, whole_bytes: false };
        assert_eq!([0, 1, 2, 5].map(|i| samples.get(i)), [Some(0xabc), Some(0xdef), Some(0x123), None]);
        let samples = Samples { bytes: &[0, 255], bits: 8, whole_bytes: true };
        assert_eq!([0, 1, 2].map(|i| samples.share(i)), [Some(0.0), Some(1.0), None]);
    }

    #[test]
    fn strips_and_fans_have_no_lines_inside() {
        let mut faces = Triangles::default();
        faces.strip(&[0, 1, 2, 3, 4]);
        faces.fan(&[3, 5, 6, 4]);
        let face = faces.finish(vec![[0.0; 3]; 7], Vec::new());
        assert_eq!(face.triangles, [[0, 1, 2], [2, 1, 3], [2, 3, 4], [3, 5, 6], [3, 6, 4]]);
        assert_eq!(face.outline, [[0, 1], [0, 2], [1, 3], [2, 4], [3, 5], [4, 6], [5, 6]]);
    }

    #[test]
    fn cuts_a_polygon_that_is_not_convex() {
        // An L, whose inner corner a fan would cross.
        let corners = [[0.0, 2.0], [0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0]];
        let positions: Vec<[f32; 3]> = corners.iter().map(|[x, y]| [*x, *y, 0.0]).collect();
        let mut faces = Triangles::default();
        faces.polygon(&[0, 1, 2, 3, 4, 5], &positions);
        let area = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| positions[i as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        };
        let areas: Vec<f32> = faces.triangles.iter().map(area).collect();
        assert!(areas.iter().all(|area| *area > 0.0), "{areas:?}");
        assert_eq!((areas.len(), areas.iter().sum::<f32>()), (4, 3.0));
    }

    #[test]
    fn normals_point_away_from_the_triangles() {
        let normals = smooth(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], &[[0, 1, 2]]);
        assert_eq!(normals, [[0.0, 0.0, 1.0]; 3]);
    }
}
