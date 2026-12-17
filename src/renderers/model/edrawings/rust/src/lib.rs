//! eDrawings parts and assemblies (`.eprt`, `.easm`) for the 3D viewer.

use cadmpeg_codec_edrawings::EdrawingsCodec;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    uniview_model::read(&EdrawingsCodec, bytes, "eDrawings")
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
