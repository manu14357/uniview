//! Rhino models (`.3dm`) with solids that have no triangles, and those of
//! Rhino 1. The library for exact shapes is many times the size of the usual
//! reader and slower, so it gets only what that one cannot show.

mod first;
mod joined;
mod solids;

use cadmpeg_codec_rhino::RhinoCodec;
use cadmpeg_ir::geometry::SurfaceGeometry;
use cadmpeg_ir::topology::Color;
use cadmpeg_ir::CadIr;
use uniview_model::{PackedModel, Scene};
use uniview_rhino::document::Document;
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, String> {
    match Document::read(bytes) {
        Some(document) => uniview_rhino::build(&document, Some(solids::mesh)).map_err(|e| e.to_string()),
        None => uniview_model::read_with(&RhinoCodec, bytes, "Rhino", |ir| {
            prepare(ir);
            first::restore_points(ir);
        })
        .map_err(|e| e.to_string()),
    }
}

fn prepare(ir: &mut CadIr) {
    drop_black(ir);
    joined::join_rows(ir);
    use_splines(ir);
}

/// Turned surfaces come with how they were made and as a spline. The mesher
/// mixes the two, and their angles differ unless the turn is in radians.
fn use_splines(ir: &mut CadIr) {
    for surface in &mut ir.geometry.surfaces {
        if let SurfaceGeometry::Procedural { cache, .. } = &mut surface.geometry {
            if let Some(spline) = cache.take() {
                surface.geometry = SurfaceGeometry::Solved(spline);
            }
        }
    }
}

/// Black is no colour for a solid, see [`uniview_rhino::document::opaque`].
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
    Ok(read(bytes).map_err(|sentence| JsError::new(&sentence))?.pack())
}
