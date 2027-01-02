//! glTF 2.0 files (`.glb`, `.gltf`) for the 3D viewer.

mod accessor;
mod draco;
mod error;
mod file;
mod matrix;
mod mesh;
mod meshopt;
mod schema;
mod surface;
mod tree;

pub use error::ReadError;

use uniview_model::{Node, PackedModel, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let parts = file::split(bytes)?;
    let json = String::from_utf8_lossy(parts.json);
    let document = file::parse(&json)?;
    let data = accessor::Data::new(&document, parts.binary, parts.others);
    tree::build(&document, &data).or_else(|error| {
        let missing = data.missing();
        if missing.is_empty() { Err(error) } else { Ok(elsewhere(missing)) }
    })
}

/// What there is of a model whose geometry is in files that are not there:
/// their names.
fn elsewhere(files: Vec<String>) -> Scene {
    let note = "This glTF file keeps its geometry in other files. A .glb file holds everything in one.";
    let mut scene = Scene { version: "glTF 2.0".into(), y_up: true, notes: vec![note.into()], ..Scene::default() };
    for file in files {
        let name = file.rsplit('/').next().unwrap_or(&file).to_owned();
        scene.add_node(Node { missing: Some(file), ..Node::new(name, None) });
    }
    scene
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.glb")).map(uniview_model::Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(include_bytes!("../assets/warm-up.glb")).unwrap();
        assert!(scene.meshes.iter().any(|mesh| mesh.triangles.len() > 50));
    }
}
