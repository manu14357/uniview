//! Siemens NX parts and assemblies (`.prt`) for the 3D viewer.
//!
//! What is shown is the mesh NX keeps of every body for its own display. Older
//! parts can be without it, and then the reader of Parasolid files gets the
//! exact shapes. An assembly names the files of its parts.

mod assembly;
mod bodies;
mod bytes;
mod compound;
mod container;
mod corners;
mod display;

use std::borrow::Cow;

use uniview_model::{Node, PackedModel, Scene};
use uniview_parasolid::bundle::{self, Bundle, Part};
use wasm_bindgen::prelude::*;

use assembly::{References, Use};
use bodies::Body;
use container::Container;
use corners::Solids;
use display::{Display, Shape};

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const VERSION: &str = "Siemens NX";
const NOT_NX: ReadError = ReadError("This file is not a Siemens NX part, or it is damaged.");
const NO_BODY: ReadError = ReadError("This NX file has no bodies to show, only things like curves, sketches, a drawing or settings.");
/// The viewer knows the mark at the front and gives what [`exact_part`] takes
/// out of the file to the reader of Parasolid files.
const NO_MESH: ReadError =
    ReadError("NEEDS_EXACT:The shape in this NX part could not be read. Open the part in a newer NX, save it again and try that file.");

/// What is in a file besides meshes.
struct Contents<'a> {
    file: Container<'a>,
    /// The stream with the objects, and with the exact shapes behind them.
    objects: Cow<'a, [u8]>,
    references: Option<References>,
    /// Without a stream for the references.
    is_early: bool,
    bodies: Vec<Body>,
}

impl<'a> Contents<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self, ReadError> {
        let file = Container::open(bytes).ok_or(NOT_NX)?;
        let objects = file.stream("UG_PART/UG_PART").unwrap_or_default();
        let references = file.stream("UG_PART/ExternalReferences");
        let is_early = references.is_none();
        let references = references.map_or_else(|| References::from_objects(&objects), |stream| References::read(&stream));
        let bodies = match file.stream("FastLoad/RMFastLoad") {
            Some(list) => bodies::read(&list, &objects),
            None => bodies::read(&objects, &objects),
        };
        Ok(Self { file, objects, references, is_early, bodies })
    }

    fn name(&self) -> &str {
        let name = self.references.as_ref().map_or("", |references| stem(&references.own_name));
        if name.is_empty() { "Part" } else { name }
    }

    /// The uses of other files. `has_bodies` tells whether the file shows some
    /// of its own.
    fn parts(&self, has_bodies: bool) -> Vec<Part<'_>> {
        let Some(references) = self.references.as_ref().filter(|references| !references.parts.is_empty()) else { return Vec::new() };
        // The idealized part of a simulation holds the bodies of the part it is
        // for, as it needs them, in place of that part.
        if has_bodies && name_ends(&references.own_name, b"_i.prt") {
            return Vec::new();
        }
        let uses = if self.is_early { assembly::early_uses(&self.objects) } else { assembly::uses(&self.objects) };
        let files = assembly::files(&uses, references);
        let part = |(part, file): (&Use, Option<&str>)| {
            let (name, file) = (file.map_or("Part", stem).to_owned(), file.map(str::to_owned));
            Part { name: name.into(), file: file.map(Cow::from), placement: part.placement }
        };
        uses.iter().zip(files).map(part).collect()
    }
}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let contents = Contents::read(bytes)?;
    let mut scene = Scene { version: VERSION.into(), ..Scene::default() };
    scene.pack_early();
    let root = scene.add_node(Node::new(contents.name(), None));
    let bodies = &contents.bodies;
    let display = display::read(&contents.file, &contents.objects, bodies);
    let is_damaged = display.damaged > 0;
    add_bodies(&mut scene, root, display, bodies);
    if scene.mesh_count() == 0 && !bodies.is_empty() && Solids::new(&contents.objects).next().is_some() {
        return Err(NO_MESH);
    }
    for part in contents.parts(scene.mesh_count() > 0) {
        let mut node = Node::new(part.name, Some(root));
        node.placement = part.placement;
        node.missing = part.file.map(Cow::into_owned);
        scene.add_node(node);
    }
    if scene.mesh_count() == 0 && scene.nodes.len() == 1 {
        return Err(if bodies.is_empty() && !is_damaged { NO_BODY } else { NO_MESH });
    }
    Ok(scene)
}

/// The exact shapes of a part without a display mesh, for the reader of
/// Parasolid files. Empty if this is no NX file.
#[wasm_bindgen(js_name = exactPart)]
pub fn exact_part(bytes: &[u8]) -> Vec<u8> {
    let Ok(contents) = Contents::read(bytes) else { return Vec::new() };
    let bodies = contents.bodies.iter().map(|body| {
        let colors = body.faces.iter().map(|face| face.number).zip(body.face_colors());
        let has_many_colors = body.has_many_colors();
        bundle::Body {
            number: body.number,
            is_hidden: body.is_hidden,
            color: if has_many_colors { None } else { body.main_color() },
            faces: if has_many_colors { colors.collect() } else { Vec::new() },
        }
    });
    let bundle = Bundle {
        version: VERSION.into(),
        name: contents.name().into(),
        bodies: bodies.collect(),
        parts: contents.parts(!contents.bodies.is_empty()),
        files: Solids::new(&contents.objects).collect(),
    };
    bundle.write()
}

fn add_bodies(scene: &mut Scene, root: u32, display: Display, bodies: &[Body]) {
    let body = |shape: &Shape| shape.body.map(|body| &bodies[body]);
    let is_hidden = |shape: &Shape| body(shape).is_some_and(|body| body.is_hidden);
    // A part with all of them hidden would be an empty picture.
    let all_hidden = display.shapes.iter().all(is_hidden);
    let single = display.shapes.len() == 1;
    for (i, mut shape) in display.shapes.into_iter().enumerate() {
        let index = if single { root } else { scene.add_node(Node::new(format!("Body {}", i + 1), Some(root))) };
        let node = &mut scene.nodes[index as usize];
        node.color = body(&shape).and_then(|body| shape.paint(body));
        node.visible = all_hidden || !is_hidden(&shape);
        for mesh in shape.meshes {
            let mesh = scene.add_mesh(mesh);
            scene.nodes[index as usize].meshes.push(mesh);
        }
        scene.look();
    }
    match display.damaged {
        0 => {}
        1 => scene.notes.push("1 body could not be read and is not shown.".into()),
        n => scene.notes.push(format!("{n} bodies could not be read and are not shown.")),
    }
}

/// A file name without `.prt`.
fn stem(name: &str) -> &str {
    if name_ends(name, b".prt") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

fn name_ends(name: &str, end: &[u8]) -> bool {
    name.len().checked_sub(end.len()).is_some_and(|start| name.as_bytes()[start..].eq_ignore_ascii_case(end))
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(8).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.prt")).map(uniview_model::Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(include_bytes!("../assets/warm-up.prt")).unwrap();
        assert!(scene.meshes.iter().any(|mesh| mesh.triangles.len() > 50));
    }
}
