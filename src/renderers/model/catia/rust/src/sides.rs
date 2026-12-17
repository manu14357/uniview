//! Which side of its loops a face lies on.
//!
//! A loop on a ball or a ring-shaped surface bounds two pieces of it, and the
//! direction in which the face looks says which one is meant. CATIA documents
//! state that direction without care, so it is found here instead.

use std::collections::HashMap;

use cadmpeg_ir::geometry::SolvedSurfaceGeometry;
use cadmpeg_ir::index::ModelIndex;
use cadmpeg_ir::topology::Sense;
use cadmpeg_ir::CadIr;

use crate::borders::{drawn, Borders};
use crate::choose::lies_left;
use crate::support::{along, cross, dot, sub, unit, Support, V3};

/// Points along each edge, as far as they are needed.
type Paths = HashMap<usize, Option<Vec<V3>>>;

pub fn set_sides(ir: &mut CadIr, borders: &Borders) {
    let closed = |face: usize| {
        let surface = borders.surfaces[face].and_then(|at| ir.geometry.surfaces[at].geometry.solved());
        match surface {
            Some(SolvedSurfaceGeometry::Nurbs(nurbs)) => Some(nurbs.normal_reversed()),
            Some(SolvedSurfaceGeometry::Sphere(_) | SolvedSurfaceGeometry::Torus(_)) => Some(false),
            _ => None,
        }
    };
    let faces: Vec<(usize, bool)> =
        (0..borders.loops.len()).filter_map(|face| Some((face, closed(face)?))).collect();
    if faces.is_empty() {
        return;
    }
    let mut found = Vec::new();
    {
        let index = ModelIndex::new_model_only(ir);
        let mut sides = Sides { ir, borders, index: &index, paths: HashMap::new(), left: HashMap::new() };
        for (face, turned) in faces {
            if let Some(left) = sides.left(face) {
                found.push((face, if left == turned { Sense::Reversed } else { Sense::Forward }));
            }
        }
    }
    for (face, sense) in found {
        ir.geometry.faces[face].sense = sense;
    }
}

struct Sides<'a> {
    ir: &'a CadIr,
    borders: &'a Borders,
    index: &'a ModelIndex<'a>,
    paths: Paths,
    /// What the loops of a face alone say.
    left: HashMap<usize, Option<bool>>,
}

impl Sides<'_> {
    /// Whether a face lies to the left of its loops.
    fn left(&mut self, face: usize) -> Option<bool> {
        let alone = self.alone(face);
        match self.surface(face)? {
            // Both pieces of a ball are equally likely by themselves.
            SolvedSurfaceGeometry::Sphere(_) => self.beside(face).or(alone),
            _ => alone.or_else(|| self.beside(face)),
        }
    }

    fn surface(&self, face: usize) -> Option<&SolvedSurfaceGeometry> {
        self.ir.geometry.surfaces[self.borders.surfaces[face]?].geometry.solved()
    }

    fn path(&mut self, edge: usize) -> Option<Vec<V3>> {
        let (ir, borders, index) = (self.ir, self.borders, self.index);
        self.paths.entry(edge).or_insert_with(|| drawn(index, &ir.geometry.edges[edge], borders.ends[edge], 6)).clone()
    }

    fn alone(&mut self, face: usize) -> Option<bool> {
        if let Some(known) = self.left.get(&face) {
            return *known;
        }
        let borders = self.borders;
        let loops: Option<Vec<Vec<(Vec<V3>, bool)>>> = borders.loops[face]
            .iter()
            .map(|ring| ring.iter().map(|(edge, reversed)| Some((self.path(*edge)?, *reversed))).collect())
            .collect();
        let left = loops.and_then(|loops| lies_left(self.surface(face)?, &loops));
        self.left.insert(face, left);
        left
    }

    /// Takes the piece that leads away from the neighbouring faces rather
    /// than the one that folds back over them.
    fn beside(&mut self, face: usize) -> Option<bool> {
        let borders = self.borders;
        let mut score = 0.0;
        let mut count = 0;
        for (edge, reversed) in borders.loops[face].iter().flatten() {
            let Some(other) = borders.faces[*edge].iter().copied().find(|other| *other != face) else { continue };
            if matches!(self.surface(other), Some(SolvedSurfaceGeometry::Sphere(_)) | None) {
                continue;
            }
            let Some(left) = self.alone(other) else { continue };
            let against = borders.loops[other].iter().flatten().any(|(at, reversed)| at == edge && *reversed);
            let Some(path) = self.path(*edge) else { continue };
            let Some((at, way)) = middle(&path) else { continue };
            // The way into a face, at right angles to the edge.
            let inwards = |face: usize, reversed: bool| {
                let id = &self.ir.geometry.faces[face].surface;
                let support = Support::new(self.index, id)?;
                let left = cross(support.touch(at)?.normal, way);
                Some(if reversed { left.map(|v| -v) } else { left })
            };
            let (Some(own), Some(theirs)) = (inwards(face, *reversed), inwards(other, against)) else { continue };
            score -= dot(own, theirs) * if left { 1.0 } else { -1.0 };
            count += 1;
        }
        (count > 0 && score.abs() > 0.1 * f64::from(count)).then_some(score > 0.0)
    }
}

/// A point halfway along a path and the direction there.
fn middle(path: &[V3]) -> Option<(V3, V3)> {
    let half = path.len() / 2;
    let (before, after) = (*path.get(half.checked_sub(1)?)?, *path.get(half + 1).or(path.last())?);
    let way = unit(sub(after, before))?;
    Some((if path.len() == 2 { along(before, sub(after, before), 0.5) } else { path[half] }, way))
}
