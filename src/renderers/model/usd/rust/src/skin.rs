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
    moves: Vec<Placement>,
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

/// The prim a relationship of `prim`, or of one above it, leads to.
fn related(stage: &mut Stage, prim: u32, name: &str) -> Option<u32> {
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
        let skeleton = Self::read(stage, prim, unit).map(Rc::new);
        known.insert(prim, skeleton.clone());
        skeleton
    }

    fn read(stage: &mut Stage, prim: u32, unit: f64) -> Option<Self> {
        let names = words(stage, prim, "joints");
        let binds = matrices(stage, prim, "bindTransforms", unit);
        let mut local = matrices(stage, prim, "restTransforms", unit);
        if binds.len() != names.len() || names.is_empty() {
            return None;
        }
        let complete = local.len() == names.len();
        local.resize(names.len(), IDENTITY);
        let place: HashMap<String, usize> = names.iter().enumerate().map(|(i, name)| (name.clone(), i)).collect();
        let mut moved = complete;
        if let Some(animation) = related(stage, prim, "skel:animationSource") {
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
            return None; // without a pose the mesh is best left as it was made
        }
        let mut whole: Vec<Placement> = Vec::with_capacity(names.len());
        for (i, name) in names.iter().enumerate() {
            let above = name.rsplit_once('/').and_then(|(above, _)| place.get(above)).filter(|above| **above < i);
            whole.push(above.map_or(local[i], |above| compose(&whole[*above], &local[i])));
        }
        let moves = whole.iter().zip(&binds).map(|(now, bind)| Some(compose(now, &inverse(bind)?))).collect::<Option<_>>()?;
        Some(Self { place, moves, prim })
    }

    /// Moves the points of a mesh into the skeleton's place. `None` if the
    /// mesh does not say which joints move it.
    pub fn bend(&self, stage: &Stage, mesh: u32, points: &[[f64; 3]], unit: f64) -> Option<Bent> {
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
