//! Solid Edge parts, sheet metal and assemblies (`.par`, `.psm`, `.asm`) for the 3D viewer.
//!
//! What is shown of a part is the mesh Solid Edge keeps of every body for its
//! own display.

mod assembly;
mod bodies;
mod bytes;
mod container;
mod display;
mod edges;
mod shape;
mod styles;

use std::borrow::Cow;

use uniview_model::{Node, PackedModel, Scene, DEFAULT_COLOR};
use wasm_bindgen::prelude::*;

use bodies::{Body, Kind};
use container::Container;
use styles::Styles;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const NOT_SOLID_EDGE: ReadError = ReadError("This file is not a Solid Edge part or assembly, or it is damaged.");
const NO_BODY: ReadError = ReadError("This Solid Edge file has no bodies to show, only things like sketches or settings.");
const NO_PARTS: ReadError = ReadError("This Solid Edge assembly holds no parts.");
/// The viewer knows the mark at the front and gives what [`exact_part`] takes
/// out of the file to the reader of Parasolid files.
const NO_MESH: ReadError = ReadError("NEEDS_EXACT:This Solid Edge file has no bodies to show, only things like sketches or settings.");
/// The exact shape, or else the sketches, both as Parasolid files.
const EXACT: [&str; 3] = ["PARASOLID/STREAM0.P_B", "PARASOLID/STREAM0.X_B", "PARASOLID/SKETCH.P_B"];

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let file = Container::open(bytes).ok_or(NOT_SOLID_EDGE)?;
    if let Some(assembly) = assembly::read(&file) {
        return Ok(assembly);
    }
    let mut scene = Scene { version: "Solid Edge".into(), ..Scene::default() };
    scene.pack_early();
    if part(&file, "", &mut scene).is_some() {
        return Ok(scene);
    }
    Err(match exact(&file) {
        Some(_) => NO_MESH,
        None if file.stream("JAsmPhysicalPropertiesAttr").is_some() => NO_PARTS,
        None => NO_BODY,
    })
}

fn exact<'a>(file: &Container<'a>) -> Option<Cow<'a, [u8]>> {
    EXACT.iter().find_map(|name| file.stream(name).filter(|data| !data.is_empty()))
}

/// The number of the first body, which `Display/Cache0` and `Cache1` hold.
const FIRST_BODY: u32 = 1;

/// Adds the part whose streams are in `folder`, which is empty for a part file
/// and the storage of a part kept inside an assembly. `None` if there is
/// nothing in it.
fn part(file: &Container, folder: &str, scene: &mut Scene) -> Option<()> {
    let list = file.stream(&format!("{folder}PartsLiteData")).map(|list| bodies::read(&list)).unwrap_or_default();
    let caches_at = format!("{}DISPLAY/CACHE", folder.to_uppercase());
    let mut caches: Vec<(u32, _)> = file
        .folder(&caches_at)
        .filter_map(|(number, cache)| Some((number.parse::<u32>().ok()?.max(FIRST_BODY), cache)))
        .collect();
    caches.sort_by_key(|(number, _)| *number);
    // Other caches are the areas between the lines of sketches.
    let entry = |number: u32| list.iter().find(|body| body.number == number);
    let wanted = |pick: &dyn Fn(Option<&Body>, u32) -> bool| {
        let caches = caches.iter().filter(|(number, _)| pick(entry(*number), *number));
        let unpacked = caches.filter_map(|(number, cache)| Some((entry(*number), shape::unpacked(cache)?)));
        Some(unpacked.collect::<Vec<_>>()).filter(|found| !found.is_empty())
    };
    // Like Solid Edge, the part shows construction bodies that are switched on.
    let is_shown = |body: Option<&Body>, number: u32| match body {
        None => number == FIRST_BODY,
        Some(body) => body.kind == Kind::Design || (body.kind == Kind::Construction && body.is_visible),
    };
    let found = wanted(&is_shown).or_else(|| wanted(&|body, _| body.is_some())).or_else(|| wanted(&|_, _| true))?;

    let styles = Styles::read(file, folder);
    let before = scene.mesh_count();
    let root = scene.add_node(Node::new("Part", None));
    let is_single = found.len() == 1;
    for (i, (body, data)) in found.iter().enumerate() {
        let Some(faces) = shape::faces(data) else {
            scene.notes.push("A body could not be read and is not shown.".into());
            continue;
        };
        if faces.is_empty() || (body.is_none() && shape::is_flat(&faces)) {
            continue;
        }
        let mut mesh = shape::mesh(&faces);
        let colors = styles.colors(faces.iter().map(|face| face.styles));
        let index = if is_single {
            root
        } else {
            let name = body.and_then(|body| body.name.clone());
            scene.add_node(Node::new(name.unwrap_or_else(|| format!("Body {}", i + 1)), Some(root)))
        };
        if colors.iter().all(|color| *color == colors[0]) {
            scene.nodes[index as usize].color = colors[0];
        } else {
            mesh.colors.reserve_exact(mesh.positions.len());
            for (color, face) in colors.iter().zip(&faces) {
                mesh.colors.resize(mesh.colors.len() + face.count, color.unwrap_or(DEFAULT_COLOR));
            }
        }
        scene.nodes[index as usize].visible = is_single || body.is_none_or(|body| body.is_visible);
        let mesh = scene.add_mesh(mesh);
        scene.nodes[index as usize].meshes.push(mesh);
        scene.look();
    }
    (scene.mesh_count() > before).then_some(())
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(4).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// The Parasolid file inside a part without a display mesh. Empty if there is none.
#[wasm_bindgen(js_name = exactPart)]
pub fn exact_part(bytes: &[u8]) -> Vec<u8> {
    Container::open(bytes).and_then(|file| exact(&file).map(Cow::into_owned)).unwrap_or_default()
}

/// Reads a small built-in part. Browsers compile a function when it first
/// runs; after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.par")).map(Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::{exact_part, read, NO_BODY, NO_PARTS};
    use crate::container::tests::file;

    /// A cube of 10 mm as Solid Edge keeps it for display.
    pub(crate) fn cube() -> Vec<u8> {
        let mut faces = 0x0202_0004u32.to_le_bytes().to_vec();
        for side in 0..6 {
            let (axis, high) = (side / 2, side % 2 == 1);
            let normal = [0, 1, 2].map(|k| if k == axis { if high { 1.0f32 } else { -1.0 } } else { 0.0 });
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let corner = |a: f64, b: f64| {
                let mut p = [0.0; 3];
                p[axis] = if high { 0.01 } else { 0.0 };
                p[u] = a;
                p[v] = b;
                p
            };
            // A strip turns each other triangle, so its first one sets the front.
            let mut strip = [corner(0.0, 0.0), corner(0.01, 0.0), corner(0.0, 0.01), corner(0.01, 0.01)];
            if !high {
                strip.swap(1, 2);
            }
            let numbers: Vec<u8> = [70u32, side as u32 + 1, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
            faces.extend(0x0202_0003u32.to_le_bytes());
            faces.extend((numbers.len() as u32 + 49).to_le_bytes());
            faces.extend(&numbers);
            faces.extend([0u8; 48]);
            let mut record = Vec::new();
            record.extend(4u32.to_le_bytes());
            record.extend(0u32.to_le_bytes());
            record.extend(0x10u32.to_le_bytes());
            strip.iter().flatten().for_each(|c| record.extend(c.to_le_bytes()));
            (0..4).for_each(|_| normal.iter().for_each(|c| record.extend(c.to_le_bytes())));
            record.push(0xed);
            faces.extend(0x0203_0002u32.to_le_bytes());
            faces.extend((record.len() as u32).to_le_bytes());
            faces.extend(record);
            faces.push(0xed);
        }
        faces.push(0xed);
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&faces, 6);
        let mut level = Vec::new();
        level.extend((faces.len() as u32).to_le_bytes());
        level.extend((packed.len() as u32).to_le_bytes());
        level.extend(packed);
        level.extend([0; 8]);
        file(&[("Display/Cache0", file(&[("L0-T1", level)]))])
    }

    #[test]
    fn reads_a_cube() {
        let scene = read(&cube()).unwrap();
        let mesh = &scene.meshes[0];
        assert_eq!(mesh.triangles.len(), 12);
        let (mut area, mut volume) = (0.0, 0.0);
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let (u, w) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            area += (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0;
            volume += (a[0] * n[0] + a[1] * n[1] + a[2] * n[2]) / 6.0;
        }
        assert!((area - 600.0).abs() < 1e-6 && (volume - 1000.0).abs() < 1e-6, "{area} {volume}");
        assert_eq!(mesh.edges.as_ref().map(Vec::len), Some(12));
    }

    #[test]
    fn gives_the_exact_shape_of_a_part_without_a_mesh() {
        let part = |names: &[&str]| file(&names.iter().map(|name| (*name, name.as_bytes().to_vec())).collect::<Vec<_>>());
        let sketch = part(&["PARASOLID/SKETCH.P_B"]);
        assert!(read(&sketch).unwrap_err().to_string().starts_with("NEEDS_EXACT:"));
        assert_eq!(exact_part(&sketch), b"PARASOLID/SKETCH.P_B");
        assert_eq!(exact_part(&part(&["PARASOLID/SKETCH.P_B", "PARASOLID/STREAM0.X_B"])), b"PARASOLID/STREAM0.X_B");
        assert_eq!(read(&part(&["JAsmPhysicalPropertiesAttr"])).unwrap_err(), NO_PARTS);
        assert_eq!((read(&part(&["PSMcluster0"])).unwrap_err(), exact_part(b"no file").len()), (NO_BODY, 0));
    }

    #[test]
    fn cut_parts_do_no_harm() {
        let whole = cube();
        for end in (0..whole.len()).step_by(61) {
            let _ = read(&whole[..end]);
        }
    }

    #[test]
    fn the_warm_up_file_is_the_cube() {
        // To make it anew: UPDATE=1 cargo test
        if std::env::var_os("UPDATE").is_some() {
            std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.par"), cube()).unwrap();
        }
        assert_eq!(include_bytes!("../assets/warm-up.par").as_slice(), cube());
    }
}
