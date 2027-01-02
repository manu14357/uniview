//! Where a prim is, relative to the one above it.

use uniview_model::{Placement, IDENTITY};

use crate::matrix::{compose, from_numbers, from_quaternion, inverse, scale, shift, turn};
use crate::stage::Stage;

pub struct Place {
    pub placement: Placement,
    /// The prim is placed in the scene and not in the prim above it.
    pub alone: bool,
}

/// The steps that place a prim, the last one of the list done first.
pub fn place(stage: &Stage, prim: u32, unit: f64) -> Place {
    let mut result = Place { placement: IDENTITY, alone: false };
    if !stage.can_move(prim) {
        return result;
    }
    for name in stage.value(prim, "xformOpOrder").map(|v| v.words()).unwrap_or_default() {
        if name == "!resetXformStack!" {
            result = Place { placement: IDENTITY, alone: true };
            continue;
        }
        let (name, undo) = match name.strip_prefix("!invert!") {
            Some(name) => (name, true),
            None => (&*name, false),
        };
        let Some(step) = step(stage, prim, name, unit) else {
            continue;
        };
        let step = if undo { inverse(&step) } else { Some(step) };
        result.placement = compose(&result.placement, &step.unwrap_or(IDENTITY));
    }
    if result.placement.iter().flatten().any(|v| !v.is_finite()) {
        result.placement = IDENTITY;
    }
    result
}

fn step(stage: &Stage, prim: u32, name: &str, unit: f64) -> Option<Placement> {
    let kind = name.strip_prefix("xformOp:")?.split(':').next()?;
    let numbers = stage.value(prim, name)?.numbers()?;
    let v = &numbers.values;
    let axis = |letter: u8| usize::from(letter - b'X');
    let count = match kind.as_bytes() {
        b"transform" => 16,
        b"orient" => 4,
        [.., b'X'..=b'Z'] if !matches!(kind.as_bytes(), [b'r', b'o', b't', b'a', b't', b'e', _, _, _]) => 1,
        _ => 3,
    };
    if numbers.count != count {
        return None;
    }
    Some(match kind.as_bytes() {
        b"transform" => from_numbers(v, unit),
        b"orient" => from_quaternion([v[0], v[1], v[2], v[3]]),
        b"translate" => shift([v[0] * unit, v[1] * unit, v[2] * unit]),
        b"scale" => scale([v[0], v[1], v[2]]),
        [b't', .., axis_letter @ b'X'..=b'Z'] => {
            let mut by = [0.0; 3];
            by[axis(*axis_letter)] = v[0] * unit;
            shift(by)
        }
        [b's', .., axis_letter @ b'X'..=b'Z'] => {
            let mut by = [1.0; 3];
            by[axis(*axis_letter)] = v[0];
            scale(by)
        }
        // The first letter names the turn that is done first.
        [b'r', b'o', b't', b'a', b't', b'e', order @ ..] if order.iter().all(|l| (b'X'..=b'Z').contains(l)) => match order {
            [one] => turn(axis(*one), v[0]),
            order => order.iter().fold(IDENTITY, |before, letter| compose(&turn(axis(*letter), v[axis(*letter)]), &before)),
        },
        _ => return None,
    })
}
