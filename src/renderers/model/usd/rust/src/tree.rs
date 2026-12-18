//! The parts of a scene, where they are and what they look like.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use uniview_model::{Mesh, Node, Placement, Scene, IDENTITY};

use crate::curves::{lines, patch};
use crate::error::ReadError;
use crate::layer::{Field, Real};
use crate::material::{encoded, Binding, Look, Looks};
use crate::matrix::{compose, from_quaternion, inverse, scale, shift};
use crate::mesh::{build as build_mesh, key, points, Paint};
use crate::place::place;
use crate::shapes::Size;
use crate::skin::Skeleton;
use crate::stage::{Spec, Stage, Trouble};

/// More parts than this would keep the list of parts busy for minutes.
const MOST_NODES: usize = 200_000;
/// Finding the edges of more triangles than this takes longer than everything
/// else, and models of that size are scans and scenery whose edges say little.
const MOST_TRIANGLES_WITH_EDGES: usize = 1_000_000;
/// How many corners all meshes together may get to make them smooth.
const REFINEMENT: usize = 250_000;

/// Parts inside parts; instancers may go deeper than the prims do.
const DEEPEST: usize = 200;

/// What the file holds that is not shown as it should be.
#[derive(Debug, Default)]
struct Lost {
    textures: bool,
    points: bool,
    faces: bool,
    trims: bool,
    bodies: bool,
    volumes: bool,
    parts: bool,
    movement: bool,
}

/// What a prim has from those above it.
#[derive(Clone)]
struct Above {
    node: Option<u32>,
    world: Placement,
    binding: Rc<Binding>,
    /// A colour and opacity for everything below.
    color: Option<[f64; 3]>,
    opacity: Option<f64>,
}

/// Where the insides of an instance come from, and the material they have
/// from outside.
type Insides = (Vec<Spec>, Option<String>);

struct Builder<'p, 'a> {
    stage: Stage<'p, 'a>,
    scene: Scene,
    unit: f64,
    looks: Looks,
    /// Meshes are stored once, however many parts show them.
    meshes: HashMap<Vec<u64>, Option<u32>>,
    skeletons: HashMap<u32, Option<Rc<Skeleton>>>,
    /// The parts of each kind of instance: the first one, and the end of those
    /// inside it.
    instances: HashMap<Insides, (usize, usize)>,
    refine: usize,
    /// The prims that are being added, each inside the one before it.
    open: Vec<u32>,
    lost: Lost,
    triangles: usize,
}

pub fn build(stage: Stage) -> Result<(Scene, Trouble), ReadError> {
    let meters = stage.setting(Field::MetersPerUnit).and_then(|v| v.number()).filter(|m| m.is_normal() && *m > 0.0);
    let y_up = stage.setting(Field::UpAxis).and_then(|v| v.word()).is_none_or(|axis| axis != "Z");
    let mut builder = Builder {
        stage,
        scene: Scene { version: "OpenUSD".into(), y_up, ..Scene::default() },
        // A scene that does not say is in centimetres.
        unit: meters.unwrap_or(0.01) * 1000.0,
        looks: Looks::default(),
        meshes: HashMap::new(),
        skeletons: HashMap::new(),
        instances: HashMap::new(),
        refine: REFINEMENT,
        open: Vec::new(),
        lost: Lost::default(),
        triangles: 0,
    };
    builder.scene.pack_early();
    let above = Above { node: None, world: IDENTITY, binding: Rc::default(), color: None, opacity: None };
    for prim in builder.stage.children(0).iter() {
        builder.visit(*prim, &above);
    }
    let Builder { stage, mut scene, lost, triangles, .. } = builder;
    if scene.nodes.is_empty() {
        let only = if lost.points {
            "holds only points, which are not shown"
        } else if lost.bodies {
            "holds only exact solids (BrepArray), which UniView cannot show"
        } else if lost.volumes {
            "holds only volumes, which are not shown"
        } else {
            "holds no 3D shape that can be shown"
        };
        return Err(ReadError(format!("This USD file {only}.")));
    }
    let many = triangles > MOST_TRIANGLES_WITH_EDGES;
    let mut note = |applies: bool, text: &str| {
        if applies {
            scene.notes.push(text.into());
        }
    };
    note(lost.textures, "Textures are not shown: the parts that have them are in a flat colour.");
    note(stage.trouble.material_files, "Materials in MaterialX files are not read: the parts that have them are in a flat colour.");
    note(lost.movement, "The animation is not played: the model is shown as it is at its start.");
    note(lost.points, "Points are not shown.");
    note(lost.volumes, "Volumes are not shown.");
    note(lost.bodies, "Exact solids (BrepArray) are not shown.");
    note(lost.trims, "Trimmed surfaces are shown whole.");
    note(many, "Edges are not drawn: the model has too many faces for them.");
    note(lost.faces, "Some faces refer to missing points and are left out.");
    note(lost.parts, "The model has more than 200,000 parts; the rest is not shown.");
    note(stage.trouble.endless, "Parts of the file hold themselves without end and are cut off.");
    Ok((scene, stage.trouble))
}

/// The colour for a look, with that of the mesh where it leaves it open.
fn color_of(look: Option<Look>, here: &Above) -> Option<[u8; 4]> {
    match look {
        Some(Look { color: Some(color), opacity, .. }) => Some(encoded(color, opacity)),
        _ => {
            let opacity = here.opacity.unwrap_or(1.0) * look.map_or(1.0, |l| l.opacity);
            // Black behind a texture is no colour anybody is meant to see.
            let hidden = |color: &[f64; 3]| look.is_some_and(|l| l.textured) && color.iter().all(|c| *c < 0.01);
            here.color.filter(|color| !hidden(color)).map(|color| encoded(color, opacity))
        }
    }
}

/// The values of an attribute, or none.
fn reals<T: Real, const N: usize>(stage: &Stage, prim: u32, name: &str) -> Vec<[T; N]> {
    stage.value(prim, name).and_then(|v| v.reals()).unwrap_or_default()
}

fn integers(stage: &Stage, prim: u32, name: &str) -> Vec<i32> {
    stage.value(prim, name).and_then(|v| v.integers()).unwrap_or_default()
}

impl Builder<'_, '_> {
    fn visit(&mut self, prim: u32, above: &Above) {
        if self.stage.is_shown(prim) {
            self.add(prim, above, None);
        }
    }

    /// Adds a prim and everything below it, if there is something to see. A
    /// `copy` has a name and place of its own.
    fn add(&mut self, prim: u32, above: &Above, copy: Option<(&str, Placement)>) {
        let kind = self.stage.type_name(prim);
        if matches!(&*kind, "Material" | "Shader" | "NodeGraph" | "GeomSubset" | "SkelAnimation" | "Camera") || kind.ends_with("Light") {
            return;
        }
        if self.scene.nodes.len() >= MOST_NODES {
            self.lost.parts = true;
            return;
        }
        // An instancer may make copies of what it is in.
        if self.open.len() >= DEEPEST || self.open.contains(&prim) {
            self.stage.trouble.endless = true;
            return;
        }
        self.open.push(prim);
        let start = self.scene.nodes.len();
        let mut holds = false;
        let node = self.node(prim, above, copy);
        let missing = self.stage.missing(prim).iter().map(|file| file.rsplit(['/', '\\']).next().unwrap_or(file).to_owned());
        let mut missing: Vec<String> = missing.collect();
        // Files with nothing but materials are no parts.
        if matches!(&*self.stage.name(prim).to_ascii_lowercase(), "looks" | "materials" | "material" | "mtl") {
            missing.retain(|file| !self.stage.trouble.missing_layers.contains(file));
            self.stage.trouble.missing_layers.append(&mut missing);
        }
        let mut missing = missing.into_iter();
        if let Some(file) = missing.next() {
            self.scene.nodes[start].missing = Some(file);
            holds = true;
        }
        for file in missing {
            let part = Node { missing: Some(file.clone()), ..Node::new(file, Some(node)) };
            self.scene.nodes.push(part);
        }

        let one = |values: Vec<[f64; 3]>| (values.len() == 1).then(|| values[0]);
        let color = one(reals(&self.stage, prim, "primvars:displayColor")).or(above.color);
        let opacity = match reals::<f64, 1>(&self.stage, prim, "primvars:displayOpacity")[..] {
            [[opacity]] => Some(opacity),
            _ => above.opacity,
        };
        let binding = if self.stage.has_property_like(prim, "material:binding") {
            Rc::new(above.binding.below(&mut self.stage, prim))
        } else {
            above.binding.listed(&self.stage, prim).map_or_else(|| above.binding.clone(), Rc::new)
        };
        let world = compose(&above.world, &self.scene.nodes[start].placement);
        let here = Above { node: Some(node), world, binding, color, opacity };

        if kind == "PointInstancer" {
            self.copies(prim, &here);
        } else {
            self.shape(prim, &kind, &here, above);
            self.inside(prim, &here, node);
        }
        self.open.pop();
        // A part with nothing in it is of no use in the list.
        if !holds && self.scene.nodes[start].meshes.is_empty() && self.scene.nodes.len() == start + 1 {
            self.scene.nodes.truncate(start);
        } else if !self.scene.nodes[start].meshes.is_empty() {
            // Then every prim that is still open holds something, too.
            self.scene.look();
        }
    }

    fn add_mesh(&mut self, mesh: Mesh) -> u32 {
        let had_few = self.triangles <= MOST_TRIANGLES_WITH_EDGES;
        self.triangles += mesh.triangles.len();
        if had_few && self.triangles > MOST_TRIANGLES_WITH_EDGES {
            self.scene.drop_found_edges();
        }
        self.scene.add_mesh(mesh)
    }

    /// Adds the part for a prim itself.
    fn node(&mut self, prim: u32, above: &Above, copy: Option<(&str, Placement)>) -> u32 {
        let stage = &self.stage;
        let place = place(stage, prim, self.unit);
        let name = match copy {
            Some((name, _)) => name.to_owned(),
            None => {
                let given = stage.field(prim, Field::DisplayName).and_then(|v| v.word()).filter(|name| !name.is_empty());
                given.unwrap_or_else(|| stage.name(prim)).into_owned()
            }
        };
        let mut node = Node::new(name, above.node);
        node.placement = match copy {
            Some((_, at)) => compose(&at, &place.placement),
            // Parts are placed in the one above them.
            None if place.alone => inverse(&above.world).map_or(place.placement, |back| compose(&back, &place.placement)),
            None => place.placement,
        };
        // Guides and stand-ins are there, but not to be looked at.
        let word = |name: &str| stage.value(prim, name).and_then(|v| v.word());
        node.visible = word("visibility").is_none_or(|v| v != "invisible") && word("purpose").is_none_or(|p| p != "guide" && p != "proxy");
        if !self.lost.movement {
            let steps = stage.value(prim, "xformOpOrder").map(|v| v.words()).unwrap_or_default();
            let mut names = steps.iter().map(|step| step.trim_start_matches("!invert!")).chain(["points"]);
            self.lost.movement = names.any(|name| stage.moves(prim, name));
        }
        self.scene.add_node(node)
    }

    /// Adds what is below a prim. The insides of instances are read once.
    fn inside(&mut self, prim: u32, here: &Above, node: u32) {
        let instance = self.stage.is_instance(prim).then(|| (self.stage.insides(prim), here.binding.material().map(str::to_owned)));
        if let Some((from, end)) = instance.as_ref().and_then(|key| self.instances.get(key)).copied() {
            self.repeat(from, end, node);
            return;
        }
        for child in self.stage.children(prim).iter() {
            self.visit(*child, here);
        }
        if let Some(key) = instance {
            self.instances.insert(key, (node as usize, self.scene.nodes.len()));
        }
    }

    /// Adds the parts below `from` again below `to`.
    fn repeat(&mut self, from: usize, end: usize, to: u32) {
        if self.scene.nodes.len() + end - from > MOST_NODES {
            self.lost.parts = true;
            return;
        }
        let shift = (self.scene.nodes.len() - from - 1) as u32;
        for i in from + 1..end {
            let mut node = self.scene.nodes[i].clone();
            node.parent = node.parent.map(|p| if p as usize == from { to } else { p + shift });
            self.scene.nodes.push(node);
        }
    }

    /// The copies a point instancer makes of a few prims.
    fn copies(&mut self, prim: u32, here: &Above) {
        let targets = self.stage.paths(prim, "prototypes", Field::Targets);
        let prototypes: Vec<Option<u32>> = targets.iter().map(|path| self.stage.prim_at(path)).collect();
        let stage = &self.stage;
        let which = integers(stage, prim, "protoIndices");
        let positions = reals::<f64, 3>(stage, prim, "positions");
        let scales = reals::<f64, 3>(stage, prim, "scales");
        let mut turns = reals::<f64, 4>(stage, prim, "orientationsf");
        if turns.is_empty() {
            turns = reals(stage, prim, "orientations");
        }
        let ids = integers(stage, prim, "ids");
        let mut hidden: HashSet<i32> = integers(stage, prim, "invisibleIds").into_iter().collect();
        hidden.extend(stage.inactive_ids(prim));
        // Of each prototype its first copy: where its parts are, and its own placement.
        let mut first: Vec<Option<(usize, usize, Placement)>> = vec![None; prototypes.len()];
        for (i, (which, position)) in which.iter().zip(&positions).enumerate() {
            let known = usize::try_from(*which).ok().filter(|w| *w < prototypes.len());
            let Some((which, prototype)) = known.and_then(|w| Some((w, prototypes[w]?))) else {
                continue;
            };
            if hidden.contains(&ids.get(i).copied().unwrap_or(i as i32)) {
                continue;
            }
            let turn = turns.get(i).map_or(IDENTITY, |q| from_quaternion(*q));
            let size = scales.get(i).map_or(IDENTITY, |s| scale(*s));
            let at = compose(&shift(position.map(|c| c * self.unit)), &compose(&turn, &size));
            let name = format!("{} {}", self.stage.name(prototype), i + 1);
            let start = self.scene.nodes.len();
            if start >= MOST_NODES {
                self.lost.parts = true;
                return;
            }
            if let Some((from, end, own)) = first[which] {
                let mut node = self.scene.nodes[from].clone();
                (node.name, node.placement) = (name, compose(&at, &own));
                let node = self.scene.add_node(node);
                self.repeat(from, end, node);
            } else if self.stage.is_active(prototype) {
                self.add(prototype, here, Some((&name, at)));
                if self.scene.nodes.len() > start {
                    first[which] = Some((start, self.scene.nodes.len(), place(&self.stage, prototype, self.unit).placement));
                }
            }
        }
    }

    fn look(&mut self, binding: &Binding) -> Option<Look> {
        let look = self.looks.of(&mut self.stage, binding.material()?)?;
        self.lost.textures |= look.textured;
        Some(look)
    }

    /// Adds what a prim itself shows to its part.
    fn shape(&mut self, prim: u32, kind: &str, here: &Above, above: &Above) {
        let node = here.node.unwrap_or_default() as usize;
        let mesh = if let Some(size) = Size::read(&self.stage, prim, kind, self.unit) {
            match self.meshes.get(&size.key()) {
                Some(mesh) => *mesh,
                None => {
                    let mesh = Some(self.add_mesh(size.build()));
                    self.meshes.insert(size.key(), mesh);
                    mesh
                }
            }
        } else {
            match kind {
                "Mesh" | "TetMesh" => return self.mesh(prim, here, above),
                "BasisCurves" | "NurbsCurves" | "HermiteCurves" => {
                    let lines = points(&self.stage, prim, self.unit).map(|points| lines(&self.stage, prim, kind, &points));
                    let lines = lines.filter(|lines| !lines.is_empty());
                    lines.map(|lines| self.add_mesh(Mesh { edges: Some(lines), ..Mesh::default() }))
                }
                "NurbsPatch" => {
                    self.lost.trims |= !integers(&self.stage, prim, "trimCurve:counts").is_empty();
                    let mesh = points(&self.stage, prim, self.unit).and_then(|points| patch(&self.stage, prim, &points));
                    mesh.map(|mesh| self.add_mesh(mesh))
                }
                _ => {
                    self.lost.points |= kind == "Points";
                    self.lost.bodies |= kind == "BrepArray";
                    self.lost.volumes |= kind == "Volume";
                    None
                }
            }
        };
        if let Some(mesh) = mesh {
            let look = self.look(&here.binding);
            self.scene.nodes[node].meshes.push(mesh);
            self.scene.nodes[node].color = color_of(look, here);
        }
    }

    fn mesh(&mut self, prim: u32, here: &Above, above: &Above) {
        let node = here.node.unwrap_or_default() as usize;
        let look = self.look(&here.binding);
        let mut paint = Paint {
            whole: look.and_then(|l| l.color.map(|c| encoded(c, l.opacity))),
            opacity: look.map_or(1.0, |l| l.opacity),
            parts: Vec::new(),
        };
        // Parts of the mesh with materials of their own.
        for child in self.stage.children(prim).iter() {
            if self.stage.type_name(*child) != "GeomSubset" || !self.stage.is_shown(*child) {
                continue;
            }
            let word = |name: &str| self.stage.value(*child, name).and_then(|v| v.word());
            let faces = word("elementType").is_none_or(|e| e == "face") && word("familyName").is_none_or(|f| f.is_empty() || f == "materialBind");
            let binding = here.binding.below(&mut self.stage, *child);
            if !faces || binding.material() == here.binding.material() {
                continue;
            }
            if let (Some(look), Some(faces)) = (self.look(&binding), self.stage.value(*child, "indices")) {
                paint.parts.push((faces, color_of(Some(look), here)));
            }
        }
        if !paint.parts.is_empty() && paint.whole.is_none() {
            paint.whole = color_of(look, here);
        }
        let unit = self.unit;
        let bent = match self.stage.value(prim, "primvars:skel:jointIndices") {
            Some(_) => Skeleton::of(&mut self.stage, prim, unit, &mut self.skeletons).and_then(|skeleton| {
                let points = points(&self.stage, prim, unit)?;
                Some((skeleton.bend(&self.stage, prim, &points, unit)?, skeleton.prim))
            }),
            None => None,
        };
        let mesh = if let Some((bent, skeleton)) = bent {
            // The bones place the mesh, wherever it is itself.
            let world = self.world(skeleton);
            self.scene.nodes[node].placement = inverse(&above.world).map_or(world, |back| compose(&back, &world));
            self.lost.movement = true;
            let mesh = build_mesh(&self.stage, prim, bent.points, &bent.turns, &paint, &mut self.refine, &mut self.lost.faces);
            mesh.map(|mesh| self.add_mesh(mesh))
        } else {
            let key = key(&self.stage, prim, &paint);
            match self.meshes.get(&key) {
                Some(mesh) => *mesh,
                None => {
                    let mesh = points(&self.stage, prim, unit)
                        .and_then(|points| build_mesh(&self.stage, prim, points, &[], &paint, &mut self.refine, &mut self.lost.faces))
                        .map(|mesh| self.add_mesh(mesh));
                    self.meshes.insert(key, mesh);
                    mesh
                }
            }
        };
        if let Some(mesh) = mesh {
            let has_colors = self.scene.has_colors(mesh);
            let part = &mut self.scene.nodes[node];
            part.meshes.push(mesh);
            if !has_colors {
                part.color = color_of(look, here);
            }
        }
    }

    /// Where a prim is in the whole scene.
    fn world(&self, prim: u32) -> Placement {
        let mut world = IDENTITY;
        let mut at = Some(prim);
        while let Some(prim) = at.filter(|p| *p != 0) {
            let place = place(&self.stage, prim, self.unit);
            world = compose(&place.placement, &world);
            if place.alone {
                break;
            }
            at = self.stage.parent(prim);
        }
        world
    }
}
