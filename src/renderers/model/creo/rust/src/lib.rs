//! Creo and Pro/ENGINEER parts (`.prt`) for the 3D viewer.

use std::collections::HashMap;

use cadmpeg_codec_creo::CreoCodec;
use cadmpeg_ir::CadIr;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

/// Much of Creo's format is not understood yet, and what is left out cannot
/// always be told from the file.
const PARTLY: &str = "Creo files can only be read in part so far, and some surfaces are missing here. \
    Export the part as STEP to see all of it.";

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let mut open = false;
    let mut scene = uniview_model::read_with(&CreoCodec, bytes, "Creo", |ir| open = has_open_edges(ir))?;
    if open {
        scene.notes.insert(0, PARTLY.to_owned());
    }
    Ok(scene)
}

/// Whether a body has a gap: in a closed one every edge joins two faces.
fn has_open_edges(ir: &CadIr) -> bool {
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for coedge in &ir.geometry.coedges {
        *uses.entry(coedge.edge.as_str()).or_default() += 1;
    }
    uses.into_values().any(|uses| uses == 1)
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
