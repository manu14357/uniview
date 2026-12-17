//! Rhino models (`.3dm`) for the 3D viewer.

use cadmpeg_codec_rhino::RhinoCodec;
use cadmpeg_ir::topology::Color;
use cadmpeg_ir::CadIr;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    uniview_model::read_with(&RhinoCodec, bytes, "Rhino", drop_black)
}

/// Black is Rhino's colour for lines on a layer nobody gave a colour. A solid
/// in it would be a dark blot without any shape.
fn drop_black(ir: &mut CadIr) {
    let geometry = &mut ir.geometry;
    let colors = geometry.bodies.iter_mut().map(|b| &mut b.color).chain(geometry.faces.iter_mut().map(|f| &mut f.color));
    for color in colors.chain(ir.model.appearances.iter_mut().map(|a| &mut a.base_color)) {
        if color.as_ref().is_some_and(is_black) {
            *color = None;
        }
    }
}

fn is_black(color: &Color) -> bool {
    [color.r, color.g, color.b].iter().all(|channel| channel.get() == 0.0)
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
