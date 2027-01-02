//! Meshes that bones move. They are shown as the bones are at the first
//! moment of the scene.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_model::{Placement, IDENTITY};

use crate::layer::Field;
use crate::matrix::{apply, cofactors, compose, from_numbers, from_quaternion, inverse, scale, shift};
use crate::stage::Stage;

/// Where each joint of a skeleton moves what hangs on it.
pub struct Skeleton {
    /// Number of each joint.
    place: HashMap<String, usize>,
    /// Nothing without a pose: the mesh is then best left as it was made.
    moves: Vec<Placement>,
    /// How far each of the other shapes of a mesh is reached.
    shares: HashMap<String, f64>,
    /// The prim, which places the mesh.
    pub prim: u32,
}

fn words(stage: &Stage, prim: u32, name: &str) -> Vec<String> {
    stage.value(prim, name).map(|v| v.words().into_iter().map(|w| w.into_owned()).collect()).unwrap_or_default()
}

fn matrices(stage: &Stage, prim: u32, name: &str, unit: f64) -> Vec<Placement> {
    let all = stage.value(prim, name).and_then(|v| v.reals::<f64, 16>()).unwrap_or_default();
    all.iter().map(|m| from_numbers(m, unit)).collect()
}

/// The offsets of another shape that is reached as far as `share`: of the two
/// steps on the way to it that are next to that, and how much of each.
fn steps(stage: &Stage, shape: u32, share: f64) -> Vec<(Vec<[f64; 3]>, f64)> {
    let offsets = |name: &str| stage.value(shape, name).and_then(|v| v.reals::<f64, 3>()).unwrap_or_default();
    let between = stage.property_names(shape, "inbetweens:").into_iter();
    let mut steps: Vec<(f64, String)> = between.filter_map(|name| Some((stage.number_about(shape, &name, Field::Weight)?, name))).collect();
    steps.extend([(0.0, String::new()), (1.0, "offsets".to_owned())]);
    steps.retain(|(at, _)| at.is_finite());
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    steps.dedup_by(|a, b| a.0 == b.0);
    let next = steps.partition_point(|(at, _)| *at <= share).clamp(1, steps.len() - 1);
    let [(from, a), (to, b)] = [&steps[next - 1], &steps[next]];
    let part = (share - from) / (to - from);
    vec![(offsets(a), 1.0 - part), (offsets(b), part)]
}

/// The prim a relationship of `prim`, or of one above it, leads to.
pub fn related(stage: &mut Stage, prim: u32, name: &str) -> Option<u32> {
    let mut at = prim;
    loop {
        if stage.has_property(at, name) {
            let path = stage.paths(at, name, Field::Targets).into_iter().next()?;
            return stage.prim_at(&path);
        }
        at = stage.parent(at)?;
    }
}

impl Skeleton {
    /// The skeleton a mesh hangs on.
    pub fn of(stage: &mut Stage, mesh: u32, unit: f64, known: &mut HashMap<u32, Option<Rc<Self>>>) -> Option<Rc<Self>> {
        let prim = related(stage, mesh, "skel:skeleton")?;
        if let Some(skeleton) = known.get(&prim) {
            return skeleton.clone();
        }
        let skeleton = Self::read(stage, prim, unit);
        let skeleton = (!skeleton.moves.is_empty() || !skeleton.shares.is_empty()).then(|| Rc::new(skeleton));
        known.insert(prim, skeleton.clone());
        skeleton
    }

    fn read(stage: &mut Stage, prim: u32, unit: f64) -> Self {
        let names = words(stage, prim, "joints");
        let place = names.iter().enumerate().map(|(i, name)| (name.clone(), i)).collect();
        let animation = related(stage, prim, "skel:animationSource");
        let shares = animation.map(|animation| {
            let weights = stage.value(animation, "blendShapeWeights").and_then(|v| v.reals::<f64, 1>()).unwrap_or_default();
            let shares = words(stage, animation, "blendShapes").into_iter().zip(weights);
            shares.filter(|(_, [weight])| weight.is_finite() && *weight != 0.0).map(|(name, [weight])| (name, weight)).collect()
        });
        let mut skeleton = Self { place, moves: Vec::new(), shares: shares.unwrap_or_default(), prim };
        skeleton.moves = skeleton.pose(stage, animation, &names, unit).unwrap_or_default();
        skeleton
    }

    fn pose(&self, stage: &Stage, animation: Option<u32>, names: &[String], unit: f64) -> Option<Vec<Placement>> {
        let (prim, place) = (self.prim, &self.place);
        let binds = matrices(stage, prim, "bindTransforms", unit);
        let mut local = matrices(stage, prim, "restTransforms", unit);
        if binds.len() != names.len() || names.is_empty() {
            return None;
        }
        let complete = local.len() == names.len();
        local.resize(names.len(), IDENTITY);
        let mut moved = complete;
        if let Some(animation) = animation {
            let joints = words(stage, animation, "joints");
            let translations = stage.value(animation, "translations").and_then(|v| v.reals::<f64, 3>());
            let rotations = stage.value(animation, "rotations").and_then(|v| v.reals::<f64, 4>());
            let scales = stage.value(animation, "scales").and_then(|v| v.reals::<f64, 3>());
            if let (Some(translations), Some(rotations), Some(scales)) = (translations, rotations, scales) {
                let mut found = 0;
                for (((joint, t), r), s) in joints.iter().zip(&translations).zip(&rotations).zip(&scales) {
                    if let Some(i) = place.get(joint.as_str()) {
                        local[*i] = compose(&shift(t.map(|c| c * unit)), &compose(&from_quaternion(*r), &scale(*s)));
                        found += 1;
                    }
                }
                moved |= found == names.len();
            }
        }
        if !moved {
            return None;
        }
        let mut whole: Vec<Placement> = Vec::with_capacity(names.len());
        for (i, name) in names.iter().enumerate() {
            let above = name.rsplit_once('/').and_then(|(above, _)| place.get(above)).filter(|above| **above < i);
            whole.push(above.map_or(local[i], |above| compose(&whole[*above], &local[i])));
        }
        whole.iter().zip(&binds).map(|(now, bind)| Some(compose(now, &inverse(bind)?))).collect()
    }

    /// Moves points towards the other shapes of a mesh, as far as the
    /// animation says. Tells whether it did.
    pub fn blend(&self, stage: &mut Stage, mesh: u32, points: &mut [[f64; 3]], unit: f64) -> bool {
        if self.shares.is_empty() {
            return false;
        }
        let names = words(stage, mesh, "skel:blendShapes");
        let shapes = stage.paths(mesh, "skel:blendShapeTargets", Field::Targets);
        let mut done = false;
        for (name, shape) in names.iter().zip(shapes) {
            let (Some(share), Some(shape)) = (self.shares.get(name), stage.prim_at(&shape)) else {
                continue;
            };
            let which = stage.value(shape, "pointIndices").and_then(|v| v.integers()).filter(|i| !i.is_empty());
            for (offsets, share) in steps(stage, shape, *share) {
                for (i, offset) in offsets.iter().enumerate() {
                    let at = which.as_ref().map_or(Some(i), |which| which.get(i).and_then(|at| usize::try_from(*at).ok()));
                    if let Some(point) = at.and_then(|at| points.get_mut(at)).filter(|_| offset.iter().all(|c| c.is_finite())) {
                        (0..3).for_each(|k| point[k] += offset[k] * unit * share);
                        done = true;
                    }
                }
            }
        }
        done
    }

    /// Where a prim goes that hangs on its joints as a whole.
    pub fn carry(&self, stage: &Stage, prim: u32, unit: f64) -> Option<Placement> {
        stage.about(prim, "primvars:skel:jointIndices", Field::Interpolation).filter(|i| i == "constant")?;
        let Bent { points, .. } = self.bend(stage, prim, &[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], unit)?;
        Some([0, 1, 2].map(|k| [points[1][k] - points[0][k], points[2][k] - points[0][k], points[3][k] - points[0][k], points[0][k]]))
    }

    /// Moves the points of a mesh into the skeleton's place. `None` if the
    /// mesh does not say which joints move it.
    pub fn bend(&self, stage: &Stage, mesh: u32, points: &[[f64; 3]], unit: f64) -> Option<Bent> {
        if self.moves.is_empty() {
            return None;
        }
        let joints = stage.value(mesh, "primvars:skel:jointIndices")?.integers()?;
        let weights = stage.value(mesh, "primvars:skel:jointWeights")?.reals::<f64, 1>()?;
        let constant = stage.about(mesh, "primvars:skel:jointIndices", Field::Interpolation).is_some_and(|i| i == "constant");
        let each = if constant { joints.len() } else { joints.len() / points.len() };
        if each == 0 || weights.len() != joints.len() || (!constant && joints.len() != each * points.len()) {
            return None;
        }
        // The mesh may have its own list of joints.
        let own = stage.value(mesh, "skel:joints").map(|v| v.words()).unwrap_or_default();
        let moves: Vec<Placement> = if own.is_empty() {
            self.moves.clone()
        } else {
            own.iter().map(|name| self.place.get(&**name).map_or(IDENTITY, |i| self.moves[*i])).collect()
        };
        let bind = stage.value(mesh, "primvars:skel:geomBindTransform").and_then(|v| v.numbers());
        let bind = bind.filter(|b| b.count == 16).map_or(IDENTITY, |b| from_numbers(&b.values, unit));
        let moves: Vec<Placement> = moves.iter().map(|m| compose(m, &bind)).collect();
        let mut result = Bent { points: Vec::with_capacity(points.len()), turns: Vec::with_capacity(points.len()) };
        for (i, point) in points.iter().enumerate() {
            let at = if constant { 0 } else { i * each };
            let mut sum = [[0.0; 4]; 3];
            let mut total = 0.0;
            for (joint, [weight]) in joints[at..at + each].iter().zip(&weights[at..at + each]).filter(|(_, w)| w[0] > 0.0) {
                let matrix = moves.get(usize::try_from(*joint).ok()?)?;
                total += weight;
                for (value, v) in sum.iter_mut().flatten().zip(matrix.iter().flatten()) {
                    *value += v * weight;
                }
            }
            let matrix = if total > 0.0 { sum.map(|row| row.map(|v| v / total)) } else { bind };
            result.points.push(apply(&matrix, *point));
            result.turns.push(cofactors(&matrix).map(|row| row.map(|v| v as f32)));
        }
        Some(result)
    }
}

/// A mesh as its bones hold it.
pub struct Bent {
    pub points: Vec<[f64; 3]>,
    /// Per point the matrix that turns its normal.
    pub turns: Vec<Turn>,
}

pub type Turn = [[f32; 3]; 3];
