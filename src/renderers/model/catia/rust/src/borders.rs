//! Which edges bound which faces, by place in the document.

use std::collections::HashMap;

use cadmpeg_ir::eval::admission::EvaluationAdmission;
use cadmpeg_ir::eval::model_curve_point_by_id;
use cadmpeg_ir::geometry::SolvedCurveGeometry;
use cadmpeg_ir::index::{ModelIndex, StandardIndex};
use cadmpeg_ir::topology::{Edge, Sense};
use cadmpeg_ir::CadIr;

use crate::support::V3;

/// The edges of a loop, and whether the loop runs against them.
pub type Ring = Vec<(usize, bool)>;

pub struct Borders {
    /// The loops of each face.
    pub loops: Vec<Vec<Ring>>,
    /// The faces on each edge, a face twice if it has a seam there.
    pub faces: Vec<Vec<usize>>,
    /// The surface of each face.
    pub surfaces: Vec<Option<usize>>,
    /// The curve of each edge.
    pub curves: Vec<Option<usize>>,
    /// The points where each edge starts and ends.
    pub ends: Vec<Option<[V3; 2]>>,
}

impl Borders {
    pub fn new(ir: &CadIr) -> Self {
        let model = &ir.geometry;
        let faces: HashMap<&str, usize> = model.faces.iter().enumerate().map(|(i, f)| (f.id.as_str(), i)).collect();
        let edges: HashMap<&str, usize> = model.edges.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
        let surfaces: HashMap<&str, usize> =
            model.surfaces.iter().enumerate().map(|(i, s)| (s.id.as_str(), i)).collect();
        let curves: HashMap<&str, usize> = model.curves.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
        let coedges: HashMap<&str, (usize, bool)> = model
            .coedges
            .iter()
            .filter_map(|c| Some((c.id.as_str(), (*edges.get(c.edge.as_str())?, c.sense == Sense::Reversed))))
            .collect();
        let mut borders = Self {
            loops: vec![Vec::new(); model.faces.len()],
            faces: vec![Vec::new(); model.edges.len()],
            surfaces: model.faces.iter().map(|f| surfaces.get(f.surface.as_str()).copied()).collect(),
            curves: model.edges.iter().map(|e| curves.get(e.curve()?.as_str()).copied()).collect(),
            ends: Vec::new(),
        };
        for ring in &model.loops {
            let Some(&face) = faces.get(ring.face.as_str()) else { continue };
            let uses: Ring = ring.coedges().iter().filter_map(|c| coedges.get(c.as_str()).copied()).collect();
            for (edge, _) in &uses {
                borders.faces[*edge].push(face);
            }
            borders.loops[face].push(uses);
        }
        let points: HashMap<&str, V3> =
            model.points.iter().map(|p| (p.id.as_str(), p.position().get().into())).collect();
        let vertices: HashMap<&str, V3> =
            model.vertices.iter().filter_map(|v| Some((v.id.as_str(), *points.get(v.point.as_str())?))).collect();
        borders.ends = model
            .edges
            .iter()
            .map(|edge| {
                let ends = edge.ends.as_ref()?;
                Some([*vertices.get(ends.start.as_str())?, *vertices.get(ends.end.as_str())?])
            })
            .collect();
        borders
    }
}

/// Points along an edge whose curve is known, from its start to its end.
/// `count` is the number of steps if the edge is not straight.
pub fn drawn(index: &ModelIndex<'_>, edge: &Edge, ends: Option<[V3; 2]>, count: usize) -> Option<Vec<V3>> {
    let curve = edge.curve()?;
    match index.curves(curve.as_str(), StandardIndex)?.geometry.solved()? {
        SolvedCurveGeometry::Line(_) => Some(ends?.to_vec()),
        _ => points(count, edge.param_range()?.get(), |t| {
            model_curve_point_by_id(EvaluationAdmission::Standard, index, curve, t).ok().map(|p| p.get().into())
        }),
    }
}

/// `count` + 1 points between two parameters of a curve.
pub fn points(count: usize, [from, to]: [f64; 2], at: impl Fn(f64) -> Option<V3>) -> Option<Vec<V3>> {
    // Not a hair past the end, where the curve has no point.
    (0..=count).map(|k| at((from + (to - from) * (k as f64 / count as f64)).min(to))).collect()
}
