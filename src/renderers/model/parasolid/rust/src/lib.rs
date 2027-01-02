//! Parasolid files (`.x_t`, `.x_b`) for the 3D viewer, and the same data
//! inside the files of other programs.

mod blend;
mod bodies;
pub mod bundle;
mod crossing;
mod curves;
mod facets;
mod layout;
mod looks;
mod near;
mod nodes;
mod source;
mod surfaces;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use uniview_brep::{largest_first, limits, Mesher};
#[cfg(feature = "engine")]
use uniview_model::PackedModel;
use uniview_model::{Mesh, Node, Placement, Scene};
#[cfg(feature = "engine")]
use wasm_bindgen::prelude::*;

use bodies::Bodies;
use bundle::Bundle;
use curves::METRE;
use facets::Facets;
use layout::Name;
use looks::Looks;
use nodes::{kind, Fault, Nodes};

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

/// What a file shows, and which faces made which triangles.
pub struct Model {
    pub scene: Scene,
    /// For each mesh of the scene the numbers of the face nodes it shows and
    /// where their triangles end, so that a reader that has more to say about
    /// faces, as their colour, can find them.
    pub faces: Vec<Vec<(u32, u32)>>,
}

/// Reads a Parasolid file, a Parasolid part stored in the file of another
/// program, or a [`bundle`].
pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    if let Some(bundle) = Bundle::read(bytes) {
        return bundle.draw();
    }
    let mut scene = Scene::default();
    scene.pack_early();
    add_to(bytes, &mut scene, None)?;
    Ok(scene)
}

pub fn read_model(bytes: &[u8]) -> Result<Model, ReadError> {
    let mut scene = Scene::default();
    let faces = add_to(bytes, &mut scene, None)?;
    Ok(Model { scene, faces })
}

/// A file that is read but not drawn yet, for when only some of its bodies are
/// wanted.
struct Exact(Nodes);

impl Exact {
    fn read(bytes: &[u8]) -> Result<Self, ReadError> {
        open_nodes(bytes).map(Self)
    }

    /// The nodes of the bodies with faces.
    fn bodies(&self) -> Vec<u32> {
        let mut bodies: Vec<u32> = bodies::faces(&self.0).map(|(body, _)| body).collect();
        bodies.sort_unstable();
        bodies.dedup();
        bodies
    }

    /// The whole numbers in the attributes of a kind, by the number of the node
    /// that has them.
    fn numbers(&self, kind: &str) -> HashMap<u32, u32> {
        looks::numbers(&self.0, kind)
    }

    /// Draws the bodies of these nodes, which are in order, and calls `add`
    /// with the node and the mesh of each and how many faces it lacks. `paint`
    /// gives the colour of a face of a body by the number that the program
    /// which wrote the file gave it.
    fn draw(&self, chosen: &[u32], paint: impl Fn(u32, u32) -> Option<[u8; 4]>, mut add: impl FnMut(u32, Mesh, usize)) {
        let color = |(body, face): (u32, nodes::Node)| Some((face.index, paint(body, face.link(Name::Number))?));
        let colors = bodies::faces(&self.0).filter_map(color).collect();
        let mut found = Bodies::read(&self.0, &Looks { colors, ..Looks::default() }, Some(chosen));
        let sizes = sizes(&found);
        let model = sizes.iter().copied().fold(0.0, f64::max);
        let mut mesher = Mesher::new(&found.shape);
        for (i, body) in found.bodies.iter().enumerate() {
            let made = mesher.body(i as u32, limits(model, sizes[i]));
            let lacks = made.refused.len() + found.lost.iter().filter(|lost| *lost == body).count();
            add(*body, mesh(made, std::mem::take(&mut found.facets[i])), lacks);
        }
    }
}

fn open_nodes(bytes: &[u8]) -> Result<Nodes, ReadError> {
    Nodes::read(bytes).map_err(|fault| match fault {
        Fault::NotParasolid => ReadError("This is not a Parasolid file that can be read."),
        Fault::Damaged => ReadError("This Parasolid file is damaged."),
    })
}

fn sizes(found: &Bodies) -> Vec<f64> {
    (0..found.bodies.len() as u32).map(|body| found.shape.extent(body).size()).collect()
}

/// A body as the viewer takes it, with its faces that are only triangles.
fn mesh(made: uniview_brep::Mesh, facets: Facets) -> Mesh {
    let mut mesh = Mesh {
        positions: made.positions,
        normals: made.normals,
        colors: made.colors,
        triangles: made.triangles,
        edges: Some(made.edges),
    };
    if !facets.positions.is_empty() {
        let start = mesh.positions.len() as u32;
        let count = facets.positions.len() as u32;
        mesh.triangles.extend((start..start + count).step_by(3).map(|at| [at, at + 1, at + 2]));
        mesh.positions.extend(facets.positions);
        mesh.normals.extend(facets.normals);
        mesh.colors.resize(mesh.positions.len(), [0; 4]);
    }
    if mesh.colors.iter().all(|color| *color == [0; 4]) {
        mesh.colors = Vec::new();
    }
    mesh
}

/// Adds what a file shows to a scene, below `parent`. Without one it gets a
/// root of its own. Gives the faces as in [`Model`].
pub fn add_to(bytes: &[u8], scene: &mut Scene, parent: Option<u32>) -> Result<Vec<Vec<(u32, u32)>>, ReadError> {
    let nodes = open_nodes(bytes)?;
    let looks = Looks::read(&nodes);
    let mut found = Bodies::read(&nodes, &looks, None);
    let sizes = sizes(&found);
    let model = sizes.iter().copied().fold(0.0, f64::max);
    let mut mesher = Mesher::new(&found.shape);
    let root = parent.unwrap_or_else(|| {
        scene.version = format!("Parasolid, schema {}", nodes.schema);
        scene.add_node(Node::new("Part", None))
    });
    let first = scene.mesh_count() as u32;
    let order = largest_first(&sizes);
    let meshes = order.iter().zip(first..).map(|(body, mesh)| (found.bodies[*body], mesh)).collect();
    Parts { nodes: &nodes, looks: &looks, meshes: &meshes }.add_to(scene, root);
    let is_single = found.bodies.len() == 1;
    let mut faces = Vec::new();
    let mut refused = found.lost.len();
    for i in order {
        let made = mesher.body(i as u32, limits(model, sizes[i]));
        refused += made.refused.len();
        faces.push(made.faces.iter().map(|(face, end)| (found.faces[*face as usize], *end)).collect());
        scene.add_mesh(mesh(made, std::mem::take(&mut found.facets[i])));
        // Of a single body there is nothing more to come.
        if !is_single {
            scene.look();
        }
    }
    let all = found.faces.len() + found.lost.len();
    if refused > 0 {
        scene.notes.push(format!("{refused} of {all} faces could not be drawn."));
    }
    if !nodes.is_whole {
        scene.notes.push("The file breaks off, so parts of the model may be missing.".into());
    }
    Ok(faces)
}

/// The tree of parts: assemblies place bodies and other assemblies.
struct Parts<'a> {
    nodes: &'a Nodes,
    looks: &'a Looks,
    /// The mesh of each body by the number of its node.
    meshes: &'a HashMap<u32, u32>,
}

/// Assemblies inside assemblies no deeper than this.
const DEEPEST: usize = 32;

impl Parts<'_> {
    fn add_to(&self, scene: &mut Scene, root: u32) {
        let instances: Vec<_> = self.nodes.of(kind::INSTANCE).collect();
        let used: std::collections::HashSet<u32> = instances.iter().map(|instance| instance.link(Name::Part)).collect();
        let mut by_assembly: HashMap<u32, Vec<_>> = HashMap::new();
        for instance in &instances {
            by_assembly.entry(instance.link(Name::Assembly)).or_default().push(*instance);
        }
        for assembly in self.nodes.of(kind::ASSEMBLY).filter(|assembly| !used.contains(&assembly.index)) {
            self.assembly(assembly.index, root, &by_assembly, scene, 0);
        }
        let mut bodies: Vec<u32> = self.meshes.keys().copied().filter(|body| !used.contains(body)).collect();
        bodies.sort_unstable();
        for (i, body) in bodies.into_iter().enumerate() {
            self.body(body, root, uniview_model::IDENTITY, i, scene);
        }
    }

    fn assembly(&self, assembly: u32, parent: u32, by_assembly: &HashMap<u32, Vec<nodes::Node>>, scene: &mut Scene, deep: usize) {
        let name = self.looks.names.get(&assembly).cloned().unwrap_or_else(|| "Assembly".into());
        let node = scene.add_node(Node { color: self.looks.colors.get(&assembly).copied(), ..Node::new(name, Some(parent)) });
        for (i, instance) in by_assembly.get(&assembly).into_iter().flatten().enumerate() {
            let place = instance.follow_to(Name::Transform, kind::TRANSFORM).map_or(uniview_model::IDENTITY, transform);
            let Some(part) = instance.follow(Name::Part) else { continue };
            match part.kind() {
                kind::BODY => self.body(part.index, node, place, i, scene),
                kind::ASSEMBLY if deep < DEEPEST => {
                    let holder = scene.add_node(Node { placement: place, ..Node::new(format!("Instance {}", i + 1), Some(node)) });
                    self.assembly(part.index, holder, by_assembly, scene, deep + 1);
                }
                _ => {}
            }
        }
    }

    fn body(&self, body: u32, parent: u32, placement: Placement, i: usize, scene: &mut Scene) {
        let Some(mesh) = self.meshes.get(&body) else { return };
        let name = self.looks.names.get(&body).cloned().unwrap_or_else(|| format!("Body {}", i + 1));
        let color = self.looks.colors.get(&body).copied();
        let node = scene.add_node(Node { color, placement, ..Node::new(name, Some(parent)) });
        scene.nodes[node as usize].meshes.push(*mesh);
    }
}

/// The placement of a transform node, in millimetres: `scale R p + t`.
pub(crate) fn transform(node: nodes::Node) -> Placement {
    let rotation = node.list(Name::Rotation);
    let shift = node.vector(Name::Translation);
    let scale = node.number(Name::Scale);
    let scale = if scale.is_finite() && scale != 0.0 { scale } else { 1.0 };
    let at = |row: usize, column: usize| rotation.get(row * 3 + column).copied().unwrap_or(f64::from(u8::from(row == column)));
    std::array::from_fn(|row| [at(row, 0) * scale, at(row, 1) * scale, at(row, 2) * scale, shift[row] * METRE])
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.x_t")).map(Scene::pack));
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
