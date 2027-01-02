//! Autodesk Inventor parts and assemblies (`.ipt`, `.iam`) for the 3D viewer.
//!
//! What is shown is the mesh Inventor keeps of every face for its own display;
//! the exact shape is not read. An assembly names the files of its parts.

mod assembly;
mod bytes;
mod compound;
mod graph;
mod segment;

use std::collections::HashMap;

use uniview_model::{Node, PackedModel, Scene};
use wasm_bindgen::prelude::*;

use assembly::Document;
use compound::Compound;
use graph::{Body, BodyKind, Bounds, Graph, Placed};
use segment::{Kind, Segment};

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const NOT_INVENTOR: ReadError = ReadError("This file is not an Autodesk Inventor part or assembly, or it is damaged.");
const DRAWING: ReadError = ReadError("This is an Autodesk Inventor drawing. Rename it to .idw to open it.");
const PRESENTATION: ReadError =
    ReadError("This is an Autodesk Inventor presentation. Only parts, assemblies and drawings can be shown.");
const DAMAGED: ReadError = ReadError("This Inventor file is damaged: the data that it draws from cannot be read.");
const NO_BODY: ReadError = ReadError("This Inventor part has no bodies to show, only things like sketches or settings.");
const NO_PARTS: ReadError = ReadError("This Inventor assembly holds no parts.");
/// The viewer knows the mark at the front and opens the file with the slower
/// engine, which reads the exact shape.
const NO_MESH: ReadError =
    ReadError("NEEDS_EXACT:This Inventor part has no display mesh to show. Open it in Inventor and save it again.");

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let file = Compound::open(bytes).ok_or(NOT_INVENTOR)?;
    let (which, segment) = Segment::find(&file, &["PmGraphics", "AmGraphics"]).ok_or_else(|| {
        match Segment::find(&file, &["Dl", "Dt", "Dx", "Dm", "Fw", "Pn"]) {
            Some((0, _)) => DRAWING,
            Some(_) => PRESENTATION,
            None => NOT_INVENTOR,
        }
    })?;
    let is_assembly = which == 1;
    let segment = segment.ok_or(DAMAGED)?;
    let graph = Graph::new(&segment);
    let display = graph.display();

    let stream = segment::stream(&file, "UFRxDoc").unwrap_or_default();
    let document = Document::read(&stream);
    let mut scene = Scene { version: version(segment.version), ..Scene::default() };
    scene.pack_early();
    let name = document.as_ref().map(|document| stem(&document.file)).filter(|name| !name.is_empty());
    let root = scene.add_node(Node::new(name.unwrap_or(if is_assembly { "Assembly" } else { "Part" }), None));

    if display.missing_faces > 0 {
        scene.notes.push(match display.missing_faces {
            1 => "1 face has no display mesh and is not shown.".into(),
            count => format!("{count} faces have no display mesh and are not shown."),
        });
    }
    let mut bodies = display.bodies;
    if is_assembly {
        let (placed, lost) = graph.placed();
        match lost {
            0 => {}
            1 => scene.notes.push("The place of 1 part cannot be read; the part is not shown.".into()),
            count => scene.notes.push(format!("The places of {count} parts cannot be read; the parts are not shown.")),
        }
        let cut = take_cut(&mut bodies, &placed);
        if placed.is_empty() {
            add_bodies(&mut scene, root, bodies);
        } else if !bodies.is_empty() {
            // Those of parts of subassemblies, at places that are not known here.
            scene.notes.push(match bodies.len() {
                1 => "1 body of this assembly itself, such as a cut part or a weld, is not shown.".into(),
                count => format!("{count} bodies of this assembly itself, such as cut parts or welds, are not shown."),
            });
        }
        add_parts(&mut scene, root, &file, placed, cut, &stream, document.as_ref());
        if scene.nodes.len() == 1 && scene.mesh_count() == 0 && scene.notes.is_empty() {
            return Err(NO_PARTS);
        }
    } else if bodies.is_empty() {
        return Err(if has_shape(&file) { NO_MESH } else { NO_BODY });
    } else {
        add_bodies(&mut scene, root, bodies);
    }
    Ok(scene)
}

fn add_bodies(scene: &mut Scene, root: u32, bodies: Vec<Body>) {
    let is_single = bodies.len() == 1;
    let solids: Vec<Bounds> = bodies.iter().filter(|body| body.kind == BodyKind::Solid).map(bounds).collect();
    let mut counts = HashMap::new();
    for body in bodies {
        let index = if is_single {
            root
        } else {
            let title = match body.kind {
                BodyKind::Solid => "Solid",
                BodyKind::Surface => "Surface",
                BodyKind::Imported => "Mesh",
            };
            let count = counts.entry(title).or_insert(0);
            *count += 1;
            scene.add_node(Node::new(format!("{title} {count}"), Some(root)))
        };
        // A solid made from an imported mesh covers it.
        let is_covered = body.kind == BodyKind::Imported && {
            let own = bounds(&body);
            let distance = own.size().into_iter().fold(0.0, f64::max) * 0.01;
            solids.iter().any(|solid| solid.contains(&own, distance) && own.contains(solid, distance))
        };
        let mesh = scene.add_mesh(body.mesh);
        let node = &mut scene.nodes[index as usize];
        node.color = body.color;
        node.visible = !is_covered;
        node.meshes.push(mesh);
        scene.look();
    }
}

fn bounds(body: &Body) -> Bounds {
    Bounds::of(body.mesh.positions.iter().copied())
}

/// An assembly that cuts some of its parts has what is left of them as bodies
/// of its own, each in the place it has in the file of the part. This takes
/// them out, with the index of the part: the one that the body fills best.
fn take_cut(bodies: &mut Vec<Body>, placed: &[Placed]) -> HashMap<usize, Body> {
    /// A body that fills less of a part must come from another one.
    const LEAST: f64 = 0.5;
    let filled = |own: &Bounds, part: &Placed| {
        let whole = part.bounds?;
        let volume = |bounds: &Bounds| bounds.size().iter().product::<f64>();
        whole.contains(own, 0.1).then(|| volume(own) / volume(&whole)).filter(|share| *share >= LEAST)
    };
    let mut cut = HashMap::new();
    for body in std::mem::take(bodies) {
        let own = bounds(&body);
        let free = placed.iter().enumerate().filter(|(index, _)| !cut.contains_key(index));
        let best = free.filter_map(|(index, part)| Some((index, filled(&own, part)?))).max_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((index, _)) => _ = cut.insert(index, body),
            None => bodies.push(body),
        }
    }
    cut
}

fn add_parts(
    scene: &mut Scene,
    root: u32,
    file: &Compound,
    placed: Vec<Placed>,
    mut cut: HashMap<usize, Body>,
    stream: &[u8],
    document: Option<&Document>,
) {
    let uses = assembly::uses(stream, &placed.iter().map(|part| part.id).collect());
    let views = Segment::find(file, &["DesignView"]).and_then(|(_, segment)| segment);
    let (hidden, hidden_inside) = views.map(|views| assembly::hidden(&views, document)).unwrap_or_default();

    let mut unknown = 0;
    for (index, part) in placed.iter().enumerate() {
        let mut node = match uses.get(&part.id) {
            Some(part) => {
                let name = if part.title.is_empty() { stem(&part.path) } else { &part.title };
                let mut node = Node::new(numbered(name, part.instance), Some(root));
                node.missing = Some(part.path.clone());
                node.visible = !part.is_in(&hidden);
                node
            }
            None => {
                unknown += 1;
                Node::new("Part", Some(root))
            }
        };
        node.placement = part.placement;
        if let Some(body) = cut.remove(&index) {
            node.missing = None;
            node.color = body.color;
            node.meshes.push(scene.add_mesh(body.mesh));
        }
        scene.add_node(node);
        scene.look();
    }
    match unknown {
        0 => {}
        1 => scene.notes.push("The file of 1 part is not known; the part is not shown.".into()),
        count => scene.notes.push(format!("The files of {count} parts are not known; the parts are not shown.")),
    }
    match hidden_inside {
        0 => {}
        1 => scene.notes.push("1 part of a subassembly is shown here although this assembly hides it.".into()),
        count => scene.notes.push(format!("{count} parts of subassemblies are shown here although this assembly hides them.")),
    }
}

/// Whether the part has a shape in its model, even if nothing of it is drawn.
fn has_shape(file: &Compound) -> bool {
    const SHAPE: Kind = 0x5c5945f6d5113313;
    /// One without any body takes some 400 bytes.
    const EMPTY: usize = 1024;
    let model = Segment::find(file, &["PmBRep"]).and_then(|(_, segment)| segment);
    let has_shape = model.is_some_and(|model| model.records().any(|(kind, record)| kind == SHAPE && record.len() > EMPTY));
    has_shape
}

fn version(number: u8) -> String {
    match number {
        12.. => format!("Autodesk Inventor {}", 1996 + u32::from(number)),
        _ => format!("Autodesk Inventor {number}"),
    }
}

/// `Wheel:2`, unless the name already ends in a number like this.
fn numbered(name: &str, instance: u32) -> String {
    match name.rsplit_once(':') {
        Some((_, end)) if !end.is_empty() && end.bytes().all(|b| b.is_ascii_digit()) => name.into(),
        _ => format!("{name}:{instance}"),
    }
}

/// A file name without its folder and its ending. The name of a document
/// within a file comes after the name of that file and an asterisk.
fn stem(path: &str) -> &str {
    let path = path.split('*').next().unwrap_or(path);
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(16).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.ipt")).map(Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(include_bytes!("../assets/warm-up.ipt")).unwrap();
        assert!(scene.meshes.iter().any(|mesh| mesh.triangles.len() > 1000 && mesh.edges.is_some()));
    }
}
