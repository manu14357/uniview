//! CATIA V5 parts (`.CATPart`) for the 3D viewer.

mod borders;
mod choose;
mod march;
mod revolve;
mod sides;
mod support;
#[cfg(test)]
mod tests;
mod trace;

use cadmpeg_codec_catia::CatiaCodec;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    uniview_model::read_with(&CatiaCodec, bytes, "CATIA", trace::complete)
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
