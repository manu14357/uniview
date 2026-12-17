//! From cadmpeg's document model to a [`Scene`].

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use cadmpeg_core::decode::{DecodeArena, DecodeContext, DecodeDemand, DecodeDepth, NativeDemand};
use cadmpeg_ir::appearance::{AppearancePrecedence, AppearanceTarget};
use cadmpeg_ir::codec::{Codec, ContentDigest, DecodeFailure, DecodeOptions, DecodeResult};
use cadmpeg_ir::design::selection::{OccurrencePath, StepRef};
use cadmpeg_ir::ids::{BodyId, FaceId};
use cadmpeg_ir::products::{ExternalDocument, Occurrence, ProductDefinition, Storage};
use cadmpeg_ir::tessellation::{ColorAddressing, Meshed, Tessellation};
use cadmpeg_ir::topology::{Body, Color};
use cadmpeg_ir::transform::Transform;
use cadmpeg_ir::up_axis::UpAxis;
use cadmpeg_ir::CadIr;
use cadmpeg_tessellate::{FaceMesh, Options, Refusal, Tessellator};

use crate::scene::{Mesh, Node, Scene, DEFAULT_COLOR, IDENTITY};
use crate::size::Chords;
use crate::smooth::smooth_edges;

/// Largest turn between two neighbouring triangles, in radians (17 degrees).
const ANGLE: f64 = 0.3;
/// Points a surface may take to keep both limits. At a crease or the tip of a
/// cone no number of triangles keeps the angle; such a surface is meshed again
/// for its distance alone, with the second limit.
const POINTS: [usize; 2] = [1_500, 30_000];
/// Placed parts beyond this are left out: the viewer could not show them.
const MAX_NODES: usize = 200_000;

/// What a reader reports when it left out shapes or parts that are in the
/// file. Its other reports are about things that are not shown anyway.
const INCOMPLETE: [&str; 7] = [
    "source.text-stream-stopped",
    "topology.primary-family-unread",
    "body.resolution-unread",
    "assembly.occurrence-record-unread",
    "assembly.instance-unplaced",
    "occurrence.expansion-depth-truncated",
    "occurrence.expansion-output-truncated",
];

#[derive(Debug)]
pub enum ReadError {
    /// The file could not be read.
    Broken(String),
    /// The file was read and holds nothing to show.
    Empty(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Broken(message) | Self::Empty(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReadError {}

/// Reads a file with one of cadmpeg's codecs. `label` is the format's name
/// for people.
pub fn read(codec: &dyn Codec, bytes: &[u8], label: &str) -> Result<Scene, ReadError> {
    read_with(codec, bytes, label, |_| {})
}

/// Like [`read`], for a format whose document `complete` has to finish first.
pub fn read_with(
    codec: &dyn Codec,
    bytes: &[u8],
    label: &str,
    complete: impl FnOnce(&mut CadIr),
) -> Result<Scene, ReadError> {
    // Shapes and structure only: design history and native records take time
    // and are not shown.
    let options = DecodeOptions {
        demand: DecodeDemand::at(DecodeDepth::Geometry).with_native(NativeDemand::None),
        ..DecodeOptions::default()
    };
    let result = decode(codec, bytes, &options)
        .map_err(|error| ReadError::Broken(format!("This {label} file could not be read: {error}")))?;
    let (mut ir, report, _) = result.into_parts();
    complete(&mut ir);
    smooth_edges(&mut ir);
    let mut scene = Builder::new(&ir).build();
    scene.version = label.to_owned();
    if report.losses.iter().any(|loss| INCOMPLETE.contains(&loss.code.local_code())) {
        scene.notes.insert(0, "Some shapes or parts of this file could not be read and are missing here.".to_owned());
    }
    let has_parts = scene.nodes.iter().any(|n| !n.meshes.is_empty() || n.missing.is_some());
    if !has_parts {
        return Err(ReadError::Empty(format!(
            "No 3D shape was found in this {label} file. It may hold only sketches, or a kind of shape that cannot be read yet."
        )));
    }
    Ok(scene)
}

/// `Codec::decode` without its digest of the content. Nothing here reads the
/// digest, and for a large file it is made on a thread, which a browser's
/// WebAssembly does not have.
fn decode(codec: &dyn Codec, bytes: &[u8], options: &DecodeOptions) -> Result<DecodeResult, DecodeFailure> {
    let arena = DecodeArena::new();
    let (ctx, root) = DecodeContext::read_root(&mut Cursor::new(bytes), &arena, &options.policy, options.demand)?;
    let result = codec.decode_with_context(&ctx, root, &options.strictness, ContentDigest::Omit);
    ctx.finish_session()?;
    result
}

fn bytes(color: &Color) -> [u8; 4] {
    let channel = |v: f64| (v * 255.0).round() as u8;
    // Alpha 0 means "no colour" to the viewer.
    [channel(color.r.get()), channel(color.g.get()), channel(color.b.get()), channel(color.a.get()).max(1)]
}

/// What a body shows: its mesh, and whether it lies in the body's own
/// coordinates or already in those of the definition.
#[derive(Clone, Copy)]
struct Shown {
    mesh: u32,
    placed: bool,
}

struct Builder<'a> {
    ir: &'a CadIr,
    scene: Scene,
    definitions: HashMap<&'a str, &'a ProductDefinition>,
    occurrences: HashMap<&'a str, &'a Occurrence>,
    bodies: HashMap<&'a str, &'a Body>,
    faces_of: HashMap<&'a str, Vec<&'a FaceId>>,
    face_colors: HashMap<&'a str, [u8; 4]>,
    body_colors: HashMap<&'a str, [u8; 4]>,
    definition_colors: HashMap<&'a str, [u8; 4]>,
    occurrence_colors: HashMap<&'a str, [u8; 4]>,
    mesh_colors: HashMap<&'a str, [u8; 4]>,
    /// Stored meshes per body, and those of a whole definition.
    body_meshes: HashMap<&'a str, Vec<&'a Tessellation>>,
    definition_meshes: HashMap<&'a str, Vec<&'a Tessellation>>,
    /// Definitions with a mesh of everything in them.
    displayed: HashSet<&'a str>,
    /// Meshes that show only some faces of a definition. Used when its bodies
    /// themselves cannot be drawn.
    spare: HashMap<&'a str, Vec<&'a Tessellation>>,
    /// Some of those show parts that are in other files.
    whole: bool,
    tessellator: Tessellator<'a>,
    chords: Chords<'a>,
    coedge_edges: HashMap<&'a str, &'a str>,
    built: HashMap<&'a str, Option<Shown>>,
    built_definitions: HashMap<&'a str, Option<u32>>,
    refused: usize,
    meshed: usize,
}

impl<'a> Builder<'a> {
    fn new(ir: &'a CadIr) -> Self {
        let model = &ir.model;
        let geometry = &ir.geometry;
        let regions: HashMap<&str, &str> = geometry.regions.iter().map(|r| (r.id.as_str(), r.body.as_str())).collect();
        let shells: HashMap<&str, &str> = geometry
            .shells
            .iter()
            .filter_map(|s| Some((s.id.as_str(), *regions.get(s.region.as_str())?)))
            .collect();
        let mut faces_of: HashMap<&str, Vec<&FaceId>> = HashMap::new();
        let mut face_colors = HashMap::new();
        for face in &geometry.faces {
            if let Some(body) = shells.get(face.shell.as_str()) {
                faces_of.entry(body).or_default().push(&face.id);
            }
            if let Some(color) = &face.color {
                face_colors.insert(face.id.as_str(), bytes(color));
            }
        }
        let mut body_colors: HashMap<_, _> =
            geometry.bodies.iter().filter_map(|b| Some((b.id.as_str(), bytes(b.color.as_ref()?)))).collect();
        let mut definition_colors = HashMap::new();
        let mut occurrence_colors = HashMap::new();
        let mut mesh_colors = HashMap::new();
        let appearances: HashMap<_, _> =
            model.appearances.iter().filter_map(|a| Some((&a.id, bytes(a.base_color.as_ref()?)))).collect();
        for binding in &model.appearance_bindings {
            let Some(color) = appearances.get(&binding.appearance).copied() else { continue };
            if binding.target.path.is_some() || binding.target.state.is_some() {
                continue;
            }
            match &binding.target.entity {
                AppearanceTarget::Face(id) => face_colors.insert(id.as_str(), color),
                AppearanceTarget::Body(id) => body_colors.insert(id.as_str(), color),
                AppearanceTarget::Definition(id) => definition_colors.insert(id.as_str(), color),
                AppearanceTarget::Tessellation(id) => mesh_colors.insert(id.as_str(), color),
                AppearanceTarget::Occurrence(id) if binding.precedence != Some(AppearancePrecedence::Nearest) => {
                    occurrence_colors.insert(id.as_str(), color)
                }
                _ => None,
            };
        }
        let mut body_meshes: HashMap<&str, Vec<&Tessellation>> = HashMap::new();
        let mut definition_meshes: HashMap<&str, Vec<&Tessellation>> = HashMap::new();
        let mut displays: HashMap<&str, Vec<&Tessellation>> = HashMap::new();
        for mesh in model.tessellations.iter().filter(|t| t.state.is_none() && t.triangle_count() > 0) {
            match &mesh.of {
                Meshed::Body { body, .. } => body_meshes.entry(body.as_str()).or_default().push(mesh),
                Meshed::Display { definition } => displays.entry(definition.as_str()).or_default().push(mesh),
                Meshed::Definition { definition, .. } => {
                    definition_meshes.entry(definition.as_str()).or_default().push(mesh);
                }
                Meshed::Presentation { .. } | Meshed::Unresolved => {}
            }
        }
        // A mesh a reader could not tie to a body counts as a display of the
        // definition. It may be all of it, or what was left over of a few faces.
        let mut displayed = HashSet::new();
        let mut spare = HashMap::new();
        let bodies: HashMap<&str, &[BodyId]> =
            model.product_definitions.iter().map(|d| (d.id.as_str(), &d.bodies[..])).collect();
        for (definition, meshes) in displays {
            let bodies = bodies.get(definition).copied().unwrap_or_default();
            let faces: usize = bodies.iter().filter_map(|b| faces_of.get(b.as_str())).map(Vec::len).sum();
            if meshes.len() >= faces && !bodies.iter().any(|b| body_meshes.contains_key(b.as_str())) {
                displayed.insert(definition);
                definition_meshes.entry(definition).or_default().extend(meshes);
            } else {
                spare.insert(definition, meshes);
            }
        }
        Self {
            ir,
            scene: Scene { y_up: ir.up_axis == Some(UpAxis::Y), ..Scene::default() },
            definitions: model.product_definitions.iter().map(|d| (d.id.as_str(), d)).collect(),
            occurrences: model.occurrences.iter().map(|o| (o.id.as_str(), o)).collect(),
            bodies: geometry.bodies.iter().map(|b| (b.id.as_str(), b)).collect(),
            faces_of,
            face_colors,
            body_colors,
            definition_colors,
            occurrence_colors,
            mesh_colors,
            body_meshes,
            definition_meshes,
            displayed,
            spare,
            whole: false,
            tessellator: Tessellator::new(ir, Options::default()),
            chords: Chords::new(ir),
            coedge_edges: geometry.coedges.iter().map(|c| (c.id.as_str(), c.edge.as_str())).collect(),
            built: HashMap::new(),
            built_definitions: HashMap::new(),
            refused: 0,
            meshed: 0,
        }
    }

    fn build(mut self) -> Scene {
        let model = &self.ir.model;
        for root in model.product_definitions.iter().filter(|d| d.is_root()) {
            let node = self.scene.add_node(Node::new(title(root).unwrap_or("Model"), None));
            self.fill(node, root, &root.bodies, None);
            self.place_children(node, root, root, &mut Vec::new());
        }
        // Bodies no definition owns, as in a plain part file.
        let mut owned: HashSet<&str> = HashSet::new();
        for definition in &model.product_definitions {
            owned.extend(definition.bodies.iter().map(BodyId::as_str));
            owned.extend(definition.instance_bodies.iter().flat_map(|i| &i.bodies).map(BodyId::as_str));
        }
        let free: Vec<_> = self.ir.geometry.bodies.iter().filter(|b| !owned.contains(b.id.as_str())).collect();
        if !free.is_empty() {
            let node = self.scene.add_node(Node::new("Model", None));
            for (i, body) in free.iter().enumerate() {
                self.add_body(node, body, i, None);
            }
        }
        // Meshes whose place the reader could not tell are better shown than lost.
        if !self.scene.nodes.iter().any(|n| !n.meshes.is_empty()) {
            let loose: Vec<_> = model
                .tessellations
                .iter()
                .filter(|t| matches!(t.of, Meshed::Unresolved) && t.triangle_count() > 0)
                .collect();
            for (i, tessellation) in loose.into_iter().enumerate() {
                let mut node = Node::new(format!("Mesh {}", i + 1), None);
                let mesh = self.stored(&[tessellation], DEFAULT_COLOR);
                node.meshes.push(self.scene.add_mesh(mesh));
                self.scene.add_node(node);
            }
        }
        if self.whole {
            self.scene.notes.push("Shown as saved in the assembly, as one shape.".to_owned());
        }
        if self.refused > 0 {
            let all = self.refused + self.meshed;
            self.scene.notes.push(format!("{} of {all} surfaces could not be drawn.", self.refused));
        }
        if self.scene.nodes.len() >= MAX_NODES {
            self.scene.notes.push(format!("Only the first {MAX_NODES} parts are shown."));
        }
        self.scene
    }

    /// Gives `node` what `definition` itself shows.
    fn fill(&mut self, node: u32, definition: &'a ProductDefinition, bodies: &'a [BodyId], color: Option<[u8; 4]>) {
        let id = definition.id.as_str();
        let base = self.definition_colors.get(id).copied();
        if !self.built_definitions.contains_key(id) {
            let mut stored = self.definition_meshes.remove(id).unwrap_or_default();
            stored.retain(|t| !matches!(t.of, Meshed::Definition { visible: Some(false), .. }));
            let mesh = self.stored(&stored, base.unwrap_or(DEFAULT_COLOR));
            let mesh = (!mesh.is_empty()).then(|| self.scene.add_mesh(mesh));
            self.built_definitions.insert(id, mesh);
        }
        let own = self.built_definitions[id];
        // A display mesh of the definition already shows its bodies.
        let displayed = self.displayed.contains(id);
        self.scene.nodes[node as usize].meshes.extend(own);
        self.scene.nodes[node as usize].color = color;
        if displayed {
            return;
        }
        let bodies: Vec<_> = bodies.iter().filter_map(|b| self.bodies.get(b.as_str()).copied()).collect();
        if let [body] = bodies[..] {
            if let Some(Shown { mesh, placed }) = self.shown(body, base) {
                if placed || body.transform.is_none() {
                    let node = &mut self.scene.nodes[node as usize];
                    node.meshes.push(mesh);
                    node.visible &= body.visible != Some(false);
                    return;
                }
            }
        }
        let mut any = false;
        for (i, body) in bodies.into_iter().enumerate() {
            if let Some(added) = self.add_body(node, body, i, base) {
                self.scene.nodes[added as usize].color = color;
                any = true;
            }
        }
        if any {
            return;
        }
        if let Some(stored) = self.spare.remove(id) {
            let mesh = self.stored(&stored, base.unwrap_or(DEFAULT_COLOR));
            let mesh = self.scene.add_mesh(mesh);
            self.built_definitions.insert(id, Some(mesh));
            self.scene.nodes[node as usize].meshes.push(mesh);
        }
    }

    fn add_body(&mut self, parent: u32, body: &'a Body, index: usize, base: Option<[u8; 4]>) -> Option<u32> {
        let Shown { mesh, placed } = self.shown(body, base)?;
        let name = body.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("Body {}", index + 1));
        let mut node = Node::new(name, Some(parent));
        node.visible = body.visible != Some(false);
        if !placed {
            node.placement = body.transform.map_or(IDENTITY, Transform::affine_rows);
        }
        node.meshes.push(mesh);
        Some(self.scene.add_node(node))
    }

    /// Adds the parts that `owner` places, and theirs.
    fn place_children(
        &mut self,
        parent: u32,
        root: &'a ProductDefinition,
        owner: &'a ProductDefinition,
        path: &mut Vec<&'a Occurrence>,
    ) {
        for id in &owner.occurrences {
            let Some(occurrence) = self.occurrences.get(id.as_str()).copied() else { continue };
            if path.iter().any(|above| above.id == occurrence.id) || self.scene.nodes.len() >= MAX_NODES {
                continue;
            }
            let Some(prototype) = self.definitions.get(occurrence.prototype.as_str()).copied() else { continue };
            if matches!(prototype.storage, Storage::External(_)) && self.displayed.contains(owner.id.as_str()) {
                self.whole = true;
                continue;
            }
            path.push(occurrence);
            if !resolve(path, |o| o.suppressed, |n| n.suppressed).unwrap_or(false) && prototype.active != Some(false) {
                // The name of a placement is often only a number or a stock phrase.
                let name = title(prototype).or(occurrence.name.as_deref().filter(|n| !n.trim().is_empty()));
                let mut node = Node::new(name.unwrap_or("Part"), Some(parent));
                node.placement =
                    resolve(path, |o| o.transform, |n| n.transform).map_or(IDENTITY, Transform::affine_rows);
                node.visible = resolve(path, |o| o.visible, |n| n.visible) != Some(false);
                if let Storage::External(document) = &prototype.storage {
                    node.missing = Some(file_name(document).or(title(prototype)).unwrap_or("unnamed file").to_owned());
                }
                let node = self.scene.add_node(node);
                let bodies = self.replaced_bodies(root, path).unwrap_or(&prototype.bodies);
                let color = path.iter().find_map(|o| self.occurrence_colors.get(o.id.as_str()).copied());
                self.fill(node, prototype, bodies, color);
                self.place_children(node, root, prototype, path);
            }
            path.pop();
        }
    }

    /// The bodies a definition above lists for this one instance.
    fn replaced_bodies(&self, root: &'a ProductDefinition, path: &[&'a Occurrence]) -> Option<&'a Vec<BodyId>> {
        let above = path[..path.len() - 1].iter().map(|o| self.definitions.get(o.prototype.as_str()).copied());
        std::iter::once(Some(root)).chain(above).enumerate().find_map(|(depth, owner)| {
            let instances = &owner?.instance_bodies;
            instances.iter().find(|i| names(&i.occurrence, &path[depth..])).map(|i| &i.bodies)
        })
    }

    /// The mesh of a body, made when first asked for.
    fn shown(&mut self, body: &'a Body, base: Option<[u8; 4]>) -> Option<Shown> {
        let id = body.id.as_str();
        if let Some(done) = self.built.get(id) {
            return *done;
        }
        let color = self.body_colors.get(id).copied().or(base).unwrap_or(DEFAULT_COLOR);
        let faces = self.faces_of.remove(id).unwrap_or_default();
        let stored = self.body_meshes.remove(id).unwrap_or_default();
        let covered: usize = stored.iter().map(|t| t.of.faces().len()).sum();
        // A stored mesh is ready to show, unless it leaves out some faces.
        let complete = !stored.is_empty() && (covered == 0 || covered >= faces.len());
        let (mesh, placed) =
            if complete { (self.stored(&stored, color), true) } else { (self.tessellate(id, &faces, color), false) };
        let shown = (!mesh.is_empty()).then(|| Shown { mesh: self.scene.add_mesh(mesh), placed });
        self.built.insert(id, shown);
        shown
    }

    fn tessellate(&mut self, body: &str, faces: &[&'a FaceId], color: [u8; 4]) -> Mesh {
        let mut mesh = Mesh { edges: Some(Vec::new()), ..Mesh::default() };
        let mut drawn = HashSet::new();
        for (face, result) in faces.iter().zip(self.face_meshes(self.chords.of(body), faces)) {
            let Ok(result) = result else {
                self.refused += 1;
                continue;
            };
            self.meshed += 1;
            let positions: Vec<_> = result.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
            let normals: Vec<_> = result.normals.iter().map(|n| [n.x as f32, n.y as f32, n.z as f32]).collect();
            let triangles: Vec<_> = result.triangles.iter().map(|t| t.map(|i| i as u32)).collect();
            mesh.add_face(&positions, &normals, &triangles, self.face_colors.get(face.as_str()).copied().unwrap_or(color));
            // An edge that one face uses twice is a seam, not a visible edge.
            let edges: Vec<_> =
                result.coedges.iter().map(|c| self.coedge_edges.get(c.coedge.as_str()).copied().unwrap_or("")).collect();
            for (trace, edge) in result.coedges.iter().zip(&edges) {
                let seam = edges.iter().filter(|e| *e == edge).count() > 1;
                if !seam && trace.points.len() > 1 && drawn.insert(*edge) {
                    let line = trace.points.iter().map(|p| [p.x, p.y, p.z]).collect();
                    mesh.edges.get_or_insert_default().push(line);
                }
            }
        }
        mesh
    }

    /// The triangles of each face. Faces meshed twice keep their first edges,
    /// so that they still meet their neighbours.
    fn face_meshes(&mut self, chord: f64, faces: &[&'a FaceId]) -> Vec<Result<FaceMesh, Refusal>> {
        let limits = Options { chord, angle: ANGLE, max_vertices: POINTS[0], ..Options::default() };
        self.tessellator.set_options(limits);
        let mut meshes = self.tessellator.faces(faces);
        for (face, mesh) in faces.iter().zip(&mut meshes) {
            let angle = match mesh {
                // A closed surface, such as a ball, is empty without the points
                // inside it, for which there was no room.
                Ok(m) if m.triangles.is_empty() => 2.0 * ANGLE,
                Ok(m) if m.refinement_exhausted && m.positions.len() >= POINTS[0] => std::f64::consts::PI,
                _ => continue,
            };
            self.tessellator.set_options(Options { angle, max_vertices: POINTS[1], ..limits });
            if let Ok(again) = self.tessellator.face(face) {
                *mesh = Ok(again);
            }
        }
        meshes
    }

    /// Meshes the file stores, as one.
    fn stored(&self, stored: &[&Tessellation], color: [u8; 4]) -> Mesh {
        let mut mesh = Mesh::default();
        let mut lines = Vec::new();
        for tessellation in stored {
            let own = match &tessellation.of {
                Meshed::Definition { color: Some(color), .. } => bytes(color),
                _ => color,
            };
            let color = self.mesh_colors.get(tessellation.id.as_str()).copied().unwrap_or(own);
            let positions: Vec<_> = tessellation
                .vertices()
                .iter()
                .map(|p| {
                    let p = p.get();
                    [p.x, p.y, p.z]
                })
                .collect();
            let mut triangles = tessellation.triangles();
            let unit = |n: &cadmpeg_ir::units::FiniteVector3| {
                let n = n.get();
                [n.x as f32, n.y as f32, n.z as f32]
            };
            let corner_normals: Vec<_> = tessellation.per_corner_normals().iter().map(unit).collect();
            let vertex_normals: Vec<_> = tessellation.vertex_normals().iter().map(unit).collect();
            let per_triangle = self.triangle_colors(tessellation);
            let colors = tessellation.colors();
            let per_vertex = colors.filter(|c| c.addressing == ColorAddressing::Vertex);
            let by_corner = !corner_normals.is_empty()
                || per_triangle.is_some()
                || colors.is_some_and(|c| c.addressing != ColorAddressing::Vertex);

            let base = mesh.positions.len();
            for edge in tessellation.feature_edges() {
                lines.push(edge.map(|i| positions[i as usize]).to_vec());
            }
            if by_corner {
                // Every corner a vertex of its own.
                let corners: Vec<u32> = triangles.iter().flatten().copied().collect();
                mesh.positions.extend(corners.iter().map(|i| positions[*i as usize]));
                if !corner_normals.is_empty() {
                    mesh.normals.extend(corner_normals);
                } else {
                    mesh.normals.extend(corners.iter().filter_map(|i| vertex_normals.get(*i as usize)));
                }
                mesh.colors.extend(corners.iter().enumerate().map(|(corner, vertex)| {
                    let stored = colors.and_then(|c| {
                        c.values.get(match c.addressing {
                            ColorAddressing::Vertex => *vertex as usize,
                            ColorAddressing::Corner => corner,
                            ColorAddressing::Triangle => corner / 3,
                        })
                    });
                    let group = per_triangle.as_ref().and_then(|t| t[corner / 3]);
                    stored.map(bytes).or(group).unwrap_or(color)
                }));
                triangles = (0..triangles.len() as u32).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect();
            } else {
                match per_vertex {
                    Some(colors) => mesh.colors.extend(colors.values.iter().map(bytes)),
                    None => mesh.colors.resize(base + positions.len(), color),
                }
                mesh.normals.extend(vertex_normals);
                mesh.positions.extend(positions);
            }
            mesh.triangles.extend(triangles.iter().map(|t| t.map(|i| i + base as u32)));
        }
        mesh.edges = (!lines.is_empty()).then_some(lines);
        mesh
    }

    /// Colours of the faces that a stored mesh's triangle groups belong to.
    fn triangle_colors(&self, tessellation: &Tessellation) -> Option<Vec<Option<[u8; 4]>>> {
        if self.face_colors.is_empty() {
            return None;
        }
        let mut colors = vec![None; tessellation.triangle_count()];
        let mut any = false;
        if let [face] = tessellation.of.faces() {
            if let Some(color) = self.face_colors.get(face.as_str()) {
                colors.fill(Some(*color));
                any = true;
            }
        }
        for group in tessellation.triangle_groups() {
            let color = group.face.as_ref().and_then(|f| self.face_colors.get(f.as_str()));
            if let Some(color) = color {
                any = true;
                for triangle in &group.triangles {
                    colors[*triangle as usize] = Some(*color);
                }
            }
        }
        any.then_some(colors)
    }
}

fn title(definition: &ProductDefinition) -> Option<&str> {
    [&definition.label, &definition.source_name, &definition.part_number, &definition.title]
        .into_iter()
        .filter_map(Option::as_deref)
        .find(|name| !name.trim().is_empty())
}

/// File name without its folders.
fn file_name(document: &ExternalDocument) -> Option<&str> {
    let path = document.path.as_ref()?.as_str();
    path.rsplit(['/', '\\']).next().filter(|name| !name.is_empty())
}

/// Whether `path` names the occurrences `members`, in order.
fn names(path: &OccurrencePath, members: &[&Occurrence]) -> bool {
    path.0.len() == members.len()
        && path.0.iter().zip(members).all(|(step, member)| matches!(&step.occurrence, StepRef::Occurrence(id) if *id == member.id))
}

/// A property of the last occurrence of `path`. An occurrence above it may
/// override it; the outermost one holds.
fn resolve<T>(
    path: &[&Occurrence],
    own: impl Fn(&Occurrence) -> Option<T>,
    nested: impl Fn(&cadmpeg_ir::products::NestedOverride) -> Option<T>,
) -> Option<T> {
    let last = path.len() - 1;
    (0..last)
        .find_map(|above| path[above].overrides.iter().find(|o| names(&o.path, &path[above + 1..])).and_then(&nested))
        .or_else(|| own(path[last]))
}
