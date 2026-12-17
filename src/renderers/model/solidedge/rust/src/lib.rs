//! Solid Edge parts, sheet metal and assemblies (`.par`, `.psm`, `.asm`) for the 3D viewer.

mod newer;

use cadmpeg_codec_solidedge::SolidEdgeCodec;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    match uniview_model::read(&SolidEdgeCodec, bytes, "Solid Edge") {
        Err(error) => newer::read(bytes).ok_or(error),
        scene => scene,
    }
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
