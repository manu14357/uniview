//! OpenUSD scenes (`.usd`, `.usda`, `.usdc`, `.usdz`) for the 3D viewer.

use cadmpeg_codec_usd::UsdCodec;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    uniview_model::read(&UsdCodec, bytes, "OpenUSD")
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
