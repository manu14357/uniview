//! FreeCAD documents (`.FCStd`) for the 3D viewer.

use std::collections::HashMap;

use cadmpeg_codec_freecad::FcstdCodec;
use cadmpeg_ir::CadIr;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    uniview_model::read_with(&FcstdCodec, bytes, "FreeCAD", |ir| {
        drop_building_groups(ir);
        name_bodies(ir);
    })
}

/// A building or a storey stores the shapes of all that is in it once more,
/// as one. FreeCAD does not draw that copy either.
fn drop_building_groups(ir: &mut CadIr) {
    ir.geometry.bodies.retain(|body| !object(body.id.as_str()).is_some_and(is_building_group));
}

fn is_building_group(object: &str) -> bool {
    object.strip_prefix("BuildingPart").is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Calls each body what its object is called in the document's tree.
fn name_bodies(ir: &mut CadIr) {
    let labels: HashMap<&str, &str> = ir
        .model
        .product_definitions
        .iter()
        .filter_map(|d| Some((d.source_name.as_deref()?, d.label.as_deref().filter(|label| !label.trim().is_empty())?)))
        .collect();
    for body in ir.geometry.bodies.iter_mut().filter(|body| body.name.is_none()) {
        body.name = object(body.id.as_str()).and_then(|name| labels.get(name)).map(|label| (*label).to_owned());
    }
}

/// The object a body belongs to: the part of its id between `#` and `:`.
fn object(id: &str) -> Option<&str> {
    Some(id.split_once('#')?.1.split(':').next().unwrap_or_default())
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_object_of_a_body() {
        assert_eq!(object("fcstd:model:body#Wall001:Shape:Wall001.Shape.brp:4"), Some("Wall001"));
        assert_eq!(object("body"), None);
    }

    #[test]
    fn knows_building_groups_by_name() {
        assert!(is_building_group("BuildingPart") && is_building_group("BuildingPart012"));
        assert!(!is_building_group("BuildingPartCover") && !is_building_group("Wall001"));
    }
}
