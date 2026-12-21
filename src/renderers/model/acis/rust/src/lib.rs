//! ACIS files (`.sat`, `.sab`) and those of Autodesk's branch of it (`.smt`,
//! `.smb`), for the 3D viewer and for readers of files that hold such data.
//!
//! ```no_run
//! # let bytes: &[u8] = &[];
//! use uniview_acis::{mesh, topology, Stream};
//!
//! // Inside a file of another format; 10 is for centimetres.
//! if let Some(stream) = Stream::open(bytes) {
//!     let mut model = topology::read(&stream);
//!     model.shape.faces.iter_mut().for_each(|face| face.color = [200, 0, 0, 255]);
//!     let meshes = mesh::mesh(&model, stream.unit.unwrap_or(10.0), 0.0);
//!     assert_eq!(meshes.meshes.len(), model.bodies.len());
//! }
//! ```

mod attributes;
mod custom;
mod geometry;
pub mod mesh;
mod spline;
mod stream;
pub mod topology;

pub use stream::Stream;

#[cfg(feature = "engine")]
use uniview_model::PackedModel;
use uniview_model::{Node, Scene};
#[cfg(feature = "engine")]
use wasm_bindgen::prelude::*;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let mut scene = Scene::default();
    let mut models = Vec::new();
    let (mut unit, mut damaged) = (None, false);
    let mut next = Stream::open(bytes);
    if next.is_none() {
        return Err(ReadError("This is not an ACIS file, or it is damaged.".to_owned()));
    }
    while let Some(stream) = next {
        if scene.version.is_empty() {
            let kind = if stream.asm && stream.version >= 10_000 { "ASM" } else { "ACIS" };
            scene.version = format!("{kind} {}.{}", stream.version / 100, stream.version % 100);
        }
        let model = topology::read(&stream);
        unit = unit.or(stream.unit);
        models.push((model, stream.unit.unwrap_or(1.0)));
        damaged |= stream.damaged;
        next = stream.following();
    }
    let holds = |model: &topology::Model, body: usize| {
        !model.shape.faces_of(body as u32).is_empty() || !model.shape.wires_of(body as u32).is_empty()
    };
    let names: Vec<Option<String>> = models
        .iter()
        .flat_map(|(model, _)| model.bodies.iter().enumerate().filter(|(body, _)| holds(model, *body)).map(|(_, body)| body.name.clone()))
        .collect();
    let root = (names.len() > 1).then(|| scene.add_node(Node::new("Model", None)));
    let mut unnamed = 0;
    for (i, name) in names.into_iter().enumerate() {
        let name = name.unwrap_or_else(|| {
            unnamed += 1;
            if root.is_some() { format!("Body {unnamed}") } else { "Model".to_owned() }
        });
        scene.add_node(Node { meshes: vec![i as u32], ..Node::new(name, root) });
    }
    let mut order = Vec::with_capacity(scene.nodes.len());
    for (model, _) in &models {
        let held: Vec<usize> = (0..model.bodies.len()).filter(|body| holds(model, *body)).collect();
        let first = order.len();
        order.extend(mesh::order_of(model, |body| holds(model, body)).iter().map(|body| first + held.partition_point(|other| other < body)));
    }
    scene.reorder_meshes(&order);
    scene.pack_early();
    let (mut faces, mut missing) = (0, 0);
    for (model, unit) in &models {
        let unread: usize = model.bodies.iter().enumerate().filter(|(body, _)| !holds(model, *body)).map(|(_, body)| body.faces as usize).sum();
        let found = mesh::mesh_each(model, *unit, 0.0, |body| holds(model, body), |_, mesh| {
            scene.add_mesh(mesh);
            scene.look();
        });
        faces += found[0] + unread;
        missing += found[1] + unread;
    }
    if missing > 0 {
        scene.notes.push(format!("{missing} of {faces} surfaces could not be drawn."));
    }
    if damaged {
        scene.notes.push("The file is damaged or cut off; what could be read is shown.".to_owned());
    }
    if unit.is_none() {
        scene.notes.push("The file does not say its unit; millimetres are assumed.".to_owned());
    }
    if !(0..scene.mesh_count() as u32).any(|mesh| scene.shows(mesh)) {
        let why = if faces > 0 { "None of the surfaces in this ACIS file could be drawn." } else { "This ACIS file holds no 3D shape." };
        return Err(ReadError(why.to_owned()));
    }
    Ok(scene)
}

// Only once in a program, and so not in the readers that use this one.
#[cfg(feature = "engine")]
#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(8).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads two small built-in files. Browsers compile a function when it first
/// runs; after this the first file opens as fast as later ones.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    for file in [&include_bytes!("../assets/warm-up.sat")[..], include_bytes!("../assets/warm-up.sab")] {
        drop(read(file).map(Scene::pack));
    }
}

#[cfg(test)]
mod tests {
    use uniview_model::Mesh;

    use super::read;

    const TEXT: &[u8] = include_bytes!("../assets/warm-up.sat");
    const BINARY: &[u8] = include_bytes!("../assets/warm-up.sab");

    fn size(meshes: &[Mesh]) -> ([f64; 3], [f64; 3]) {
        let mut range = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in meshes.iter().flat_map(|mesh| &mesh.positions) {
            for k in 0..3 {
                range.0[k] = range.0[k].min(p[k]);
                range.1[k] = range.1[k].max(p[k]);
            }
        }
        range
    }

    /// Positive when the triangles face outwards.
    fn volume(mesh: &Mesh) -> f64 {
        let p = |i: u32| mesh.positions[i as usize];
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        mesh.triangles.iter().map(|t| { let c = cross(p(t[1]), p(t[2])); (p(t[0])[0] * c[0] + p(t[0])[1] * c[1] + p(t[0])[2] * c[2]) / 6.0 }).sum()
    }

    #[test]
    fn reads_text_and_binary_alike() {
        let [text, binary] = [TEXT, BINARY].map(|file| read(file).unwrap());
        for scene in [&text, &binary] {
            assert_eq!(scene.meshes.len(), 1);
            let (low, high) = size(&scene.meshes);
            let size: Vec<f64> = (0..3).map(|k| ((high[k] - low[k]) * 1e6).round() / 1e6).collect();
            assert_eq!(size, [112.0, 68.0, 26.0]);
            assert!(volume(&scene.meshes[0]) > 18_000.0);
            assert!(scene.meshes[0].colors.contains(&[51, 128, 230, 255]));
        }
        assert_eq!(text.meshes[0].triangles.len(), binary.meshes[0].triangles.len());
    }

    #[test]
    fn reads_one_stream_after_another() {
        let both = [TEXT, TEXT].concat();
        let scene = read(&both).unwrap();
        assert_eq!(scene.meshes.len(), 2);
        assert_eq!(scene.nodes.iter().map(|node| node.name.as_str()).collect::<Vec<_>>(), ["Model", "Body 1", "Body 2"]);
    }

    #[test]
    fn places_and_mirrors_a_body() {
        let text = String::from_utf8_lossy(TEXT).replacen("body $-1 -1 $-1 $1 $-1 $-1 #", "body $-1 -1 $-1 $1 $-1 $185 #", 1);
        let moved = "transform $-1 -1 $-1 -1 0 0 0 1 0 0 0 1 100 0 0 2 rotate reflect no_shear #\nEnd-of-ACIS-data";
        let scene = read(text.replacen("End-of-ACIS-data", moved, 1).as_bytes()).unwrap();
        let (low, high) = size(&scene.meshes);
        let plain = size(&read(TEXT).unwrap().meshes);
        assert!((high[0] - (100.0 - 2.0 * plain.0[0])).abs() < 1e-6 && (low[0] - (100.0 - 2.0 * plain.1[0])).abs() < 1e-6);
        assert!((high[1] - low[1] - 2.0 * (plain.1[1] - plain.0[1])).abs() < 1e-6);
        assert!(volume(&scene.meshes[0]) > 8.0 * 18_000.0);
    }

    #[test]
    fn survives_damage() {
        assert!(read(b"").is_err() && read(b"ACIS BinaryFile").is_err());
        for file in [TEXT, BINARY] {
            for cut in (0..file.len()).step_by(11) {
                drop(read(&file[..cut]));
            }
            for at in (0..file.len()).step_by(23) {
                for change in [0x01, 0x20, 0xff] {
                    let mut broken = file.to_vec();
                    broken[at] ^= change;
                    drop(read(&broken));
                }
            }
        }
    }
}
