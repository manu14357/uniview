//! The parts of a scene, where they are and what they look like.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use uniview_model::{Mesh, Node, Placement, Scene, IDENTITY};

use crate::curves::{lines, patch};
use crate::error::ReadError;
use crate::ground::{self, extent, Extent};
use crate::layer::{Field, Real};
use crate::material::{encoded, Binding, Look, Looks};
use crate::matrix::{compose, from_quaternion, inverse, scale, shift};
use crate::mesh::{build as build_mesh, key, points, Paint};
use crate::place::place;
use crate::points::cloud;
use crate::shapes::Size;
use crate::skin::{related, Skeleton};
use crate::stage::{Spec, Stage};

/// More parts than this would keep the list of parts busy for minutes.
const MOST_NODES: usize = 200_000;
/// Finding the edges of more triangles than this takes longer than everything
/// else, and models of that size are scans and scenery whose edges say little.
const MOST_TRIANGLES_WITH_EDGES: usize = 1_000_000;
/// How many corners all meshes together may get to make them smooth.
const REFINEMENT: usize = 250_000;

/// Points of clouds that are drawn in the whole scene, each as a small solid.
const MOST_POINTS: usize = 100_000;

/// Parts inside parts; instancers may go deeper than the prims do.
const DEEPEST: usize = 200;

/// What the file holds that is not shown as it should be.
#[derive(Debug, Default)]
struct Lost {
    textures: bool,
    /// Points that are not drawn, and all.
    points: (usize, usize),
    faces: bool,
    trims: bool,
    bodies: bool,
    volumes: bool,
    parts: bool,
    movement: bool,
    animation: bool,
    materials: bool,
    additions: bool,
}

/// Whether a node is a guide or a stand-in, which are not to be looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Aside {
    No,
    Yes,
    /// It is, and would not be seen otherwise either.
    Invisible,
    /// It is, but holds something that is to be seen: so what else is in it is
    /// hidden one by one.
    Open,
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
    /// What is here is a guide or a stand-in, and not to be looked at.
    aside: bool,
}

/// Where the insides of an instance come from, and what they have from outside.
#[derive(PartialEq, Eq, Hash)]
struct Insides {
    from: Vec<Spec>,
    material: Option<String>,
    color: Option<[u64; 3]>,
    opacity: Option<u64>,
    animation: Option<u32>,
}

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
    /// Points that may still be drawn.
    dots: usize,
    /// The prims that are being added, each inside the one before it.
    open: Vec<u32>,
    lost: Lost,
    triangles: usize,
    /// Of each mesh.
    extents: Vec<Extent>,
    /// Of each node whether it is a guide or a stand-in.
    aside: Vec<Aside>,
    /// Names of files that are in the list of parts.
    named: HashSet<String>,
}

pub struct Built {
    pub scene: Scene,
    /// The file shows nothing but names the layers it builds on.
    pub nothing: bool,
}

pub fn build(stage: Stage) -> Result<Built, ReadError> {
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
        dots: MOST_POINTS,
        open: Vec::new(),
        lost: Lost::default(),
        triangles: 0,
        extents: Vec::new(),
        aside: Vec::new(),
        named: HashSet::new(),
    };
    builder.scene.pack_early();
    let above = Above { node: None, world: IDENTITY, binding: Rc::default(), color: None, opacity: None, aside: false };
    for prim in builder.stage.children(0).iter() {
        builder.visit(*prim, &above);
    }
    let Builder { stage, mut scene, lost, triangles, named, extents, .. } = builder;
    let has_ground = ground::hide(&mut scene, &extents);
    let nothing = scene.nodes.is_empty();
    // The layers of the scene may hold all its parts.
    for file in stage.missing_layers().iter().filter(|file| !named.contains(*file)) {
        scene.nodes.push(Node { missing: Some(file.clone()), ..Node::new(base_name(file), None) });
    }
    // Others have materials, which are no parts but of use.
    let mut others: Vec<&String> = stage.all_missing().filter(|file| !named.contains(*file)).collect();
    others.sort_unstable();
    others.dedup();
    if !others.is_empty() {
        let list = others.iter().take(4).map(|file| file.as_str()).collect::<Vec<_>>().join(", ");
        scene.notes.push(format!("The file builds on others that are not part of it: {list}."));
    }
    if !nothing {
        let hidden = |file: &&String| Node { missing: Some((*file).clone()), visible: false, ..Node::new(base_name(file), None) };
        scene.nodes.extend(others.iter().map(hidden));
    }
    if scene.nodes.is_empty() {
        let only = if lost.bodies {
            "holds only exact solids (BrepArray), which UniView cannot show"
        } else if lost.volumes {
            "holds only volumes, which are not shown"
        } else if lost.animation {
            "holds only an animation, without the model that it moves"
        } else if lost.materials {
            "holds only materials and no 3D shape"
        } else if lost.additions {
            "only adds to a model in other files and has no 3D shape of its own"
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
    note(has_ground, "The ground is hidden: it is many times larger than the model. The list of parts shows it.");
    note(lost.movement, "The animation is not played: the model is shown as it is at its start.");
    if let (1.., all) = lost.points {
        note(true, &format!("The file has {all} points; a part of them is shown."));
    }
    note(lost.volumes, "Volumes are not shown.");
    note(lost.bodies, "Exact solids (BrepArray) are not shown.");
    note(lost.trims, "Trimmed surfaces are shown whole.");
    note(many, "Edges are not drawn: the model has too many faces for them.");
    note(lost.faces, "Some faces refer to missing points and are left out.");
    note(lost.parts, "The model has more than 200,000 parts; the rest is not shown.");
    note(stage.trouble.endless, "Parts of the file hold themselves without end and are cut off.");
    Ok(Built { scene, nothing })
}

/// A name without its folders.
fn base_name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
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

/// The colours of a mesh whose faces all have one look.
fn paint_of<'p, 'a>(look: Option<Look>) -> Paint<'p, 'a> {
    Paint { whole: look.and_then(|l| l.color.map(|c| encoded(c, l.opacity))), opacity: look.map_or(1.0, |l| l.opacity), parts: Vec::new() }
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
        } else {
            self.lost.additions |= self.stage.is_addition(prim);
        }
    }

    /// Adds a prim and everything below it, if there is something to see. A
    /// `copy` has a name and place of its own.
    fn add(&mut self, prim: u32, above: &Above, copy: Option<(&str, Placement)>) {
        let kind = self.stage.type_name(prim);
        if matches!(&*kind, "Material" | "Shader" | "NodeGraph" | "GeomSubset" | "SkelAnimation" | "Camera") || kind.ends_with("Light") {
            self.lost.animation |= kind == "SkelAnimation";
            self.lost.materials |= kind == "Material";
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
        let (node, here_aside) = self.node(prim, above, copy);
        // Files with nothing but materials are no parts.
        let only_looks = matches!(&*self.stage.name(prim).to_ascii_lowercase(), "looks" | "materials" | "material" | "mtl");
        let missing: Vec<String> = if only_looks { Vec::new() } else { self.stage.missing(prim).to_vec() };
        self.named.extend(missing.iter().cloned());
        let mut missing = missing.into_iter();
        if let Some(file) = missing.next() {
            self.scene.nodes[start].missing = Some(file);
            holds = true;
        }
        for file in missing {
            let part = Node { missing: Some(file.clone()), ..Node::new(base_name(&file), Some(node)) };
            self.scene.nodes.push(part);
            self.aside.push(if here_aside { Aside::Yes } else { Aside::No });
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
        let here = Above { node: Some(node), world, binding, color, opacity, aside: here_aside };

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
            self.aside.truncate(start);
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
        self.extents.push(extent(&mesh));
        self.scene.add_mesh(mesh)
    }

    /// Adds the part for a prim itself. Also tells whether it is a guide or a
    /// stand-in.
    fn node(&mut self, prim: u32, above: &Above, copy: Option<(&str, Placement)>) -> (u32, bool) {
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
        // Guides and stand-ins are there, but not to be looked at. A prim has
        // the purpose of the one above it, unless it states its own.
        let word = |name: &str| stage.value(prim, name).and_then(|v| v.word()).filter(|_| stage.is_thing(prim));
        let stated = word("purpose").map(|p| p == "guide" || p == "proxy");
        let aside = stated.unwrap_or(above.aside);
        let in_shown = above.node.is_some_and(|n| self.aside[n as usize] == Aside::Open);
        let visible = word("visibility").is_none_or(|v| v != "invisible");
        node.visible = visible && !(aside && (stated.is_some() || in_shown));
        if !self.lost.movement {
            let steps = stage.value(prim, "xformOpOrder").map(|v| v.words()).unwrap_or_default();
            let mut names = steps.iter().map(|step| step.trim_start_matches("!invert!")).chain(["points"]);
            self.lost.movement = names.any(|name| stage.moves(prim, name));
        }
        if !aside && above.aside {
            self.uncover(above.node);
        }
        self.aside.push(match (aside, visible) {
            (false, _) => Aside::No,
            (true, true) => Aside::Yes,
            (true, false) => Aside::Invisible,
        });
        (self.scene.add_node(node), aside)
    }

    /// Shows the guides and stand-ins above a part that is neither, and hides
    /// the others in them one by one.
    fn uncover(&mut self, mut node: Option<u32>) {
        let mut way = None;
        while let Some(at) = node.filter(|at| matches!(self.aside[*at as usize], Aside::Yes | Aside::Invisible)) {
            self.scene.nodes[at as usize].visible |= self.aside[at as usize] == Aside::Yes;
            self.aside[at as usize] = Aside::Open;
            for (i, below) in self.scene.nodes.iter_mut().enumerate().skip(at as usize + 1) {
                below.visible &= below.parent != Some(at) || way == Some(i) || self.aside[i] == Aside::No;
            }
            way = Some(at as usize);
            node = self.scene.nodes[at as usize].parent;
        }
    }

    /// Adds what is below a prim. The insides of instances are read once.
    fn inside(&mut self, prim: u32, here: &Above, node: u32) {
        // What can be seen in a guide depends on what is above it.
        let instance = (!here.aside && self.stage.is_instance(prim)).then(|| Insides {
            from: self.stage.insides(prim),
            material: here.binding.material().map(str::to_owned),
            color: here.color.map(|c| c.map(f64::to_bits)),
            opacity: here.opacity.map(f64::to_bits),
            animation: related(&mut self.stage, prim, "skel:animationSource"),
        });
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
            self.aside.push(self.aside[i]);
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
                self.aside.push(self.aside[from]);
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

    /// The skeleton that moves a prim.
    fn skeleton(&mut self, prim: u32) -> Option<Rc<Skeleton>> {
        let hangs = ["primvars:skel:jointIndices", "skel:blendShapes"].iter().any(|name| self.stage.has_property(prim, name));
        if hangs { Skeleton::of(&mut self.stage, prim, self.unit, &mut self.skeletons) } else { None }
    }

    /// Puts what bones have moved into the place of their skeleton, wherever
    /// its own part is.
    fn hang(&mut self, node: usize, skeleton: &Skeleton, above: &Above, by: Placement) {
        let world = compose(&self.world(skeleton.prim), &by);
        self.scene.nodes[node].placement = inverse(&above.world).map_or(world, |back| compose(&back, &world));
        self.lost.movement = true;
    }

    /// The points of a prim as its bones hold them.
    fn held_points(&mut self, prim: u32, above: &Above, node: usize) -> Option<Vec<[f64; 3]>> {
        let points = points(&self.stage, prim, self.unit)?;
        if let Some(skeleton) = self.skeleton(prim) {
            if let Some(bent) = skeleton.bend(&self.stage, prim, &points, self.unit) {
                self.hang(node, &skeleton, above, IDENTITY);
                return Some(bent.points);
            }
        }
        Some(points)
    }

    /// Adds what a prim itself shows to its part.
    fn shape(&mut self, prim: u32, kind: &str, here: &Above, above: &Above) {
        let node = here.node.unwrap_or_default() as usize;
        let mesh = if let Some(size) = Size::read(&self.stage, prim, kind, self.unit) {
            if let Some(skeleton) = self.skeleton(prim) {
                if let Some(by) = skeleton.carry(&self.stage, prim, self.unit) {
                    self.hang(node, &skeleton, above, by);
                }
            }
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
                "Points" => return self.cloud(prim, here, above),
                "BasisCurves" | "NurbsCurves" | "HermiteCurves" => {
                    let points = self.held_points(prim, above, node);
                    let lines = points.map(|points| lines(&self.stage, prim, kind, &points, self.unit));
                    let lines = lines.filter(|lines| !lines.is_empty());
                    lines.map(|lines| self.add_mesh(Mesh { edges: Some(lines), ..Mesh::default() }))
                }
                "NurbsPatch" => {
                    self.lost.trims |= !integers(&self.stage, prim, "trimCurve:counts").is_empty();
                    let points = self.held_points(prim, above, node);
                    let mesh = points.and_then(|points| patch(&self.stage, prim, &points));
                    mesh.map(|mesh| self.add_mesh(mesh))
                }
                _ => {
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

    fn cloud(&mut self, prim: u32, here: &Above, above: &Above) {
        let node = here.node.unwrap_or_default() as usize;
        let Some(points) = self.held_points(prim, above, node) else {
            return;
        };
        self.lost.points.1 += points.len();
        let look = self.look(&here.binding);
        let paint = paint_of(look);
        let Some((mesh, left_out)) = cloud(&self.stage, prim, &points, self.unit, &paint, &mut self.dots) else {
            self.lost.points.0 += points.len();
            return;
        };
        self.lost.points.0 += left_out;
        let has_colors = !mesh.colors.is_empty();
        let mesh = self.add_mesh(mesh);
        self.scene.nodes[node].meshes.push(mesh);
        if !has_colors {
            self.scene.nodes[node].color = color_of(look, here);
        }
    }

    fn mesh(&mut self, prim: u32, here: &Above, above: &Above) {
        let node = here.node.unwrap_or_default() as usize;
        let look = self.look(&here.binding);
        let mut paint = paint_of(look);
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
        let mut held = None;
        if let Some(skeleton) = self.skeleton(prim) {
            held = points(&self.stage, prim, unit).and_then(|mut points| {
                let blended = skeleton.blend(&mut self.stage, prim, &mut points, unit);
                match skeleton.bend(&self.stage, prim, &points, unit) {
                    Some(bent) => {
                        self.hang(node, &skeleton, above, IDENTITY);
                        Some((bent.points, bent.turns))
                    }
                    None => blended.then(|| (points, Vec::new())),
                }
            });
        }
        let mesh = if let Some((points, turns)) = held {
            let mesh = build_mesh(&self.stage, prim, points, &turns, &paint, &mut self.refine, &mut self.lost.faces);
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
