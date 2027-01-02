//! Meshes: triangles and lines of all kinds, put into the viewer's form.

use std::ops::Range;

use uniview_model::{Mesh, Placement, DEFAULT_COLOR};

use crate::accessor::{entry, Data};
use crate::draco::Unpacked;
use crate::error::ReadError;
use crate::matrix::{apply, cofactors, MILLIMETRES};
use crate::schema::{Attributes, Document, Primitive};
use crate::surface::Surface;

/// What the file holds that is not shown as it should be.
#[derive(Debug, Default)]
pub struct Lost {
    pub textures: bool,
    /// Points that are not drawn, and all.
    pub points: (usize, usize),
    pub faces: bool,
}

/// How one node bends the mesh it shows.
#[derive(Clone, Copy)]
pub struct Pose<'a> {
    /// Share of each morph target.
    pub weights: &'a [f32],
    /// Per joint of the skin where it puts the mesh, in the node's coordinates.
    pub joints: Option<&'a [Placement]>,
}

pub struct Reader<'a> {
    pub document: &'a Document<'a>,
    pub data: &'a Data<'a>,
    pub lost: Lost,
    /// Points that may still be drawn.
    pub dots: usize,
}

/// Points of clouds that are drawn in the whole scene, each as a small solid.
pub const MOST_POINTS: usize = 100_000;

/// The vertices a primitive uses, from accessors or a Draco stream.
struct Vertices<'a> {
    data: &'a Data<'a>,
    attributes: &'a Attributes,
    draco: Option<(Unpacked, &'a Attributes)>,
    range: Range<usize>,
}

impl Vertices<'_> {
    fn floats<const N: usize>(&self, pick: fn(&Attributes) -> Option<usize>) -> Result<Option<Vec<[f32; N]>>, ReadError> {
        if let Some((stream, ids)) = &self.draco {
            if let Some(id) = pick(ids) {
                let described = pick(self.attributes).and_then(|i| self.data.accessor(i).ok());
                return stream.floats(self.data, id, described.is_some_and(|a| a.normalized)).map(Some);
            }
        }
        pick(self.attributes).map(|index| self.data.floats(index, self.range.clone())).transpose()
    }
}

impl Reader<'_> {
    /// A mesh in up to four pieces: faces with and without normals of their
    /// own, lines and points. The viewer completes each piece in its own way.
    pub fn mesh(&mut self, index: usize, pose: Pose) -> Result<Vec<Mesh>, ReadError> {
        let mut pieces: [Mesh; 4] = Default::default();
        pieces[2].edges = Some(Vec::new());
        pieces[3].edges = Some(Vec::new());
        for primitive in &entry(&self.document.meshes, index, "mesh")?.primitives {
            self.primitive(primitive, pose, &mut pieces)?;
        }
        for piece in &mut pieces {
            if piece.colors.iter().all(|c| *c == DEFAULT_COLOR) {
                piece.colors = Vec::new();
            }
        }
        Ok(pieces.into_iter().filter(|piece| !piece.is_empty()).collect())
    }

    fn primitive(&mut self, primitive: &Primitive, pose: Pose, pieces: &mut [Mesh; 4]) -> Result<(), ReadError> {
        let Some(position) = primitive.attributes.position else {
            return Ok(());
        };
        let mode = primitive.mode.unwrap_or(4);
        let draco = primitive.extensions.draco.as_ref();
        let draco = draco.map(|d| Ok((Unpacked::new(self.data, d.buffer_view)?, &d.attributes))).transpose()?;
        let count = match &draco {
            Some((stream, _)) => stream.points(),
            None => self.data.accessor(position)?.count,
        };
        let corners = || match primitive.indices {
            Some(indices) => self.data.indices(indices),
            None => {
                self.data.charge(count, 4)?;
                Ok((0..u32::try_from(count).unwrap_or(u32::MAX)).collect())
            }
        };
        let lines = draco.is_none() && matches!(mode, 1..=3);
        let dots = draco.is_none() && mode == 0;
        let mut links = Vec::new();
        let mut faces = Vec::new();
        let mut points = Vec::new();
        match &draco {
            Some((stream, _)) => faces = stream.triangles(),
            None if dots => points = corners()?,
            None if lines => links = segments(mode, &corners()?),
            None => faces = triangles(mode, &corners()?),
        }
        // Files often keep the vertices of many primitives in one place: only
        // the stretch this one uses is read.
        let (mut first, mut end) = (u32::MAX, 0);
        let mut lost = false;
        let mut check = |corners: &[u32]| {
            let inside = corners.iter().all(|i| (*i as usize) < count);
            lost |= !inside;
            if inside {
                for i in corners {
                    first = first.min(*i);
                    end = end.max(i.saturating_add(1));
                }
            }
            inside
        };
        faces.retain(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2] && check(t));
        links.retain(|l| check(l));
        points.retain(|p| check(&[*p]));
        self.lost.faces |= lost;
        if first >= end {
            return Ok(());
        }
        if draco.is_some() {
            (first, end) = (0, count as u32);
        }
        let vertices = Vertices {
            data: self.data,
            attributes: &primitive.attributes,
            draco,
            range: first as usize..end as usize,
        };
        let positions = vertices.floats::<3>(|a| a.position)?.unwrap_or_default();
        let normals = if lines || dots { None } else { vertices.floats::<3>(|a| a.normal)? };
        let (positions, normals) = bend(&vertices, primitive, pose, positions, normals)?;

        if lines {
            let at = |i: u32| positions[(i - first) as usize];
            pieces[2].edges.get_or_insert_default().extend(chains(&links).into_iter().map(|c| c.into_iter().map(at).collect()));
            return Ok(());
        }
        let surface = Surface::new(primitive.material.map(|m| entry(&self.document.materials, m, "material")).transpose()?);
        self.lost.textures |= surface.textured && !dots;
        if dots {
            let colors = vertices.floats::<4>(|a| a.color_0)?.map(|colors| surface.tint(&colors));
            let color = |i: usize| colors.as_ref().map_or_else(|| surface.flat(), |colors| colors[i]);
            points.iter_mut().for_each(|point| *point -= first);
            let drawn = cloud(&positions, &points, color, self.dots, &mut pieces[3]);
            self.dots -= drawn;
            self.lost.points.0 += points.len() - drawn;
            self.lost.points.1 += points.len();
            return Ok(());
        }
        let piece = &mut pieces[usize::from(normals.is_none())];
        let base = piece.positions.len() as u32;
        for i in faces.iter_mut().flatten() {
            *i = *i - first + base;
        }
        match vertices.floats::<4>(|a| a.color_0)? {
            Some(colors) => append(&mut piece.colors, surface.tint(&colors)),
            None => piece.colors.resize(piece.positions.len() + positions.len(), surface.flat()),
        }
        append(&mut piece.positions, positions);
        append(&mut piece.normals, normals.unwrap_or_default());
        append(&mut piece.triangles, faces);
        Ok(())
    }
}

/// Draws points as small solids, `left` at the most, and gives how many. They
/// have no size in the file: they fill a part of the space between them.
fn cloud(positions: &[[f64; 3]], points: &[u32], color: impl Fn(usize) -> [u8; 4], left: usize, mesh: &mut Mesh) -> usize {
    const CORNERS: [[f32; 3]; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
    const FACES: [[u32; 3]; 8] = [[0, 2, 4], [2, 1, 4], [1, 3, 4], [3, 0, 4], [2, 0, 5], [1, 2, 5], [3, 1, 5], [0, 3, 5]];
    if left == 0 || points.is_empty() {
        return 0;
    }
    let step = points.len().div_ceil(left);
    let count = points.len().div_ceil(step);
    let ends = points.iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], point| {
        let p = positions[*point as usize];
        [[0, 1, 2].map(|k| low[k].min(p[k])), [0, 1, 2].map(|k| high[k].max(p[k]))]
    });
    let reach = (0..3).map(|k| (ends[1][k] - ends[0][k]).powi(2)).sum::<f64>().sqrt();
    let radius = if reach > 0.0 { (0.3 * reach / (count as f64).sqrt()).clamp(reach / 500.0, reach / 40.0) } else { 1.0 };
    for point in points.iter().step_by(step) {
        let base = mesh.positions.len() as u32;
        let center = positions[*point as usize];
        mesh.positions.extend(CORNERS.map(|corner| [0, 1, 2].map(|k| center[k] + f64::from(corner[k]) * radius)));
        mesh.normals.extend(CORNERS);
        mesh.colors.extend([color(*point as usize); CORNERS.len()]);
        mesh.triangles.extend(FACES.map(|face| face.map(|corner| corner + base)));
    }
    count
}

/// Most meshes have one primitive: its list then is the mesh's.
fn append<T>(to: &mut Vec<T>, mut from: Vec<T>) {
    if to.is_empty() {
        *to = from;
    } else {
        to.append(&mut from);
    }
}

/// Of every vertex, when the file states them.
type Normals = Option<Vec<[f32; 3]>>;

/// Applies morph targets and the skin, and turns metres into millimetres.
fn bend(
    vertices: &Vertices,
    primitive: &Primitive,
    pose: Pose,
    mut positions: Vec<[f32; 3]>,
    mut normals: Normals,
) -> Result<(Vec<[f64; 3]>, Normals), ReadError> {
    for (target, weight) in primitive.targets.iter().zip(pose.weights).filter(|(_, w)| **w != 0.0) {
        let offsets = |index: Option<usize>| index.map(|i| vertices.data.floats::<3>(i, vertices.range.clone())).transpose();
        let add = |to: &mut Vec<[f32; 3]>, offsets: Option<Vec<[f32; 3]>>| {
            for (value, offset) in to.iter_mut().zip(offsets.into_iter().flatten()) {
                *value = [0, 1, 2].map(|k| value[k] + offset[k] * weight);
            }
        };
        add(&mut positions, offsets(target.position)?);
        if let Some(normals) = &mut normals {
            add(normals, offsets(target.normal)?);
        }
    }
    let mut placed: Vec<_> = positions.iter().map(|p| p.map(|c| f64::from(c) * MILLIMETRES)).collect();
    if let Some(joints) = pose.joints {
        let mut influences = Vec::new();
        let sets: [[fn(&Attributes) -> _; 2]; 2] = [[|a| a.joints_0, |a| a.weights_0], [|a| a.joints_1, |a| a.weights_1]];
        for [joint, weight] in sets {
            if let (Some(joint), Some(weight)) = (vertices.floats::<4>(joint)?, vertices.floats::<4>(weight)?) {
                influences.push((joint, weight));
            }
        }
        for (i, position) in placed.iter_mut().enumerate() {
            let Some(matrix) = blend(&influences, i, joints) else {
                continue;
            };
            *position = apply(&matrix, *position);
            if let Some(normal) = normals.as_mut().and_then(|n| n.get_mut(i)) {
                let n = normal.map(f64::from);
                let turned = cofactors(&matrix).map(|row| row[0] * n[0] + row[1] * n[1] + row[2] * n[2]);
                let length = turned.iter().map(|c| c * c).sum::<f64>().sqrt();
                *normal = turned.map(|c| (c / length) as f32);
            }
        }
    }
    if let Some(normals) = &mut normals {
        // A normal without length would leave its faces black.
        for n in normals {
            let length = n.iter().map(|c| c * c).sum::<f32>();
            if length < 1e-12 || length.is_nan() {
                *n = [0.0, 0.0, 1.0];
            }
        }
    }
    Ok((placed, normals))
}

type Influences = (Vec<[f32; 4]>, Vec<[f32; 4]>);

/// The mean of the joints that move vertex `i`.
fn blend(influences: &[Influences], i: usize, joints: &[Placement]) -> Option<Placement> {
    let mut sum = [[0.0; 4]; 3];
    let mut total = 0.0;
    for (joint, weight) in influences {
        for (j, w) in joint[i].iter().zip(weight[i]).filter(|(_, w)| *w > 0.0) {
            let matrix = joints.get(*j as usize)?;
            let w = f64::from(w);
            total += w;
            for (row, other) in sum.iter_mut().zip(matrix) {
                for (value, v) in row.iter_mut().zip(other) {
                    *value += v * w;
                }
            }
        }
    }
    (total > 0.0).then(|| sum.map(|row| row.map(|v| v / total)))
}

fn triangles(mode: u32, corners: &[u32]) -> Vec<[u32; 3]> {
    match mode {
        // Every other triangle of a strip runs the other way round.
        5 => corners.windows(3).enumerate().map(|(i, t)| if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[0], t[2], t[1]] }).collect(),
        6 => corners.get(1..).unwrap_or(&[]).windows(2).map(|t| [corners[0], t[0], t[1]]).collect(),
        _ => corners.as_chunks().0.to_vec(),
    }
}

fn segments(mode: u32, corners: &[u32]) -> Vec<[u32; 2]> {
    if mode == 1 {
        return corners.as_chunks().0.to_vec();
    }
    let mut lines: Vec<_> = corners.windows(2).map(|l| [l[0], l[1]]).collect();
    if let (2, [first, .., last]) = (mode, corners) {
        lines.push([*last, *first]);
    }
    lines
}

/// Joins segments that follow one another into longer lines.
fn chains(segments: &[[u32; 2]]) -> Vec<Vec<u32>> {
    let mut chains: Vec<Vec<u32>> = Vec::new();
    for [from, to] in segments {
        match chains.last_mut() {
            Some(chain) if chain.last() == Some(from) => chain.push(*to),
            _ => chains.push(vec![*from, *to]),
        }
    }
    chains
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_and_fans_keep_their_direction() {
        assert_eq!(triangles(5, &[0, 1, 2, 3]), [[0, 1, 2], [1, 3, 2]]);
        assert_eq!(triangles(6, &[0, 1, 2, 3]), [[0, 1, 2], [0, 2, 3]]);
        assert!(triangles(6, &[]).is_empty() && triangles(5, &[1]).is_empty());
    }

    #[test]
    fn joins_lines() {
        assert_eq!(chains(&segments(2, &[0, 1, 2])), [[0, 1, 2, 0]]);
        assert_eq!(chains(&segments(1, &[0, 1, 1, 2, 5, 6])), [vec![0, 1, 2], vec![5, 6]]);
    }
}
