//! Turns the scene graph and its shapes into the parts the viewer shows.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_model::{Mesh, Node, Placement, Scene, DEFAULT_COLOR, IDENTITY};

use crate::bytes::{Fault, Result};
use crate::file::Document;
use crate::graph::{Attribute, Graph, Kind, Material};
use crate::shape::{self, Shape};
use crate::{Options, METRE, UNNAMED_BODY};

pub const MAX_DEPTH: u32 = 200;
/// Visits to nodes of the graph. One that is used many times counts each time.
pub const MAX_VISITS: usize = 4_000_000;
pub const TOO_LARGE: Fault = "its scene graph has no end";

/// The colour of a surface as the materials above it add up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Look {
    color: Option<[u8; 4]>,
    over_vertices: bool,
    is_final: bool,
}

impl Look {
    fn add(&mut self, material: &Material) {
        if self.is_final && !material.force {
            return;
        }
        if let Some(color) = material.color {
            *self = Self { color: Some(color), over_vertices: material.over_vertices, is_final: self.is_final || material.is_final };
        }
    }
}

/// The looks of a shape: one for all of it, or a palette and a map from its
/// faces to the palette.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Style {
    base: Look,
    palette: Rc<Vec<(i32, Look)>>,
    /// Index of the attribute with the map.
    map: Option<u32>,
}

impl Style {
    fn add(&mut self, material: &Material) {
        if material.palette == -1 {
            self.base.add(material);
            if !self.palette.is_empty() {
                Rc::make_mut(&mut self.palette).iter_mut().for_each(|(_, look)| look.add(material));
            }
            return;
        }
        let palette = Rc::make_mut(&mut self.palette);
        match palette.iter_mut().find(|(entry, _)| *entry == material.palette) {
            Some((_, look)) => look.add(material),
            None => {
                let mut look = self.base;
                look.add(material);
                palette.push((material.palette, look));
            }
        }
    }
}

/// One appearance of a shape within a part.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Use {
    node: u32,
    /// The bits of its placement in the part.
    placement: [[u64; 4]; 3],
    style: u32,
}

/// What a node of the graph takes over from those above it.
#[derive(Clone)]
struct Context {
    parent: Option<u32>,
    placement: Placement,
    /// The node that names the next part, and the partition whose file does
    /// when there is none.
    name: Option<u32>,
    file: Option<u32>,
    hidden: bool,
    style: Style,
    depth: u32,
}

#[derive(Default)]
struct Lost {
    damaged: usize,
    exact: usize,
    points: usize,
}

struct Builder<'a> {
    document: &'a Document<'a>,
    graph: &'a Graph,
    /// Millimetres per unit. The placements already convert between parts
    /// with different units, so that one number holds for the whole model.
    unit: f64,
    scene: Scene,
    /// Per mesh the face of every triangle, when they are asked for.
    faces: Option<Vec<Vec<u32>>>,
    styles: Vec<Style>,
    style_index: HashMap<Style, u32>,
    /// The meshes of parts that were seen before.
    parts: HashMap<Vec<Use>, Vec<u32>>,
    visits: usize,
    lost: Lost,
    /// There is a part that is not only lines.
    has_solid: bool,
}

/// The names NX gives to the files of its bodies, which are none.
fn is_from_nx(file: &str) -> bool {
    matches!(file, "embedded in PRT file" | "Proxy.jt")
}

/// With the scene come the faces of the triangles, per mesh, or nothing if
/// they are not asked for.
pub fn build(document: &Document, graph: &Graph, options: Options) -> Result<(Scene, Vec<Vec<u32>>)> {
    let unit = if is_from_nx(&graph.nodes[graph.root as usize].file) { METRE } else { options.unit };
    let mut builder = Builder {
        document,
        graph,
        unit: first_unit(graph).unwrap_or(unit),
        scene: Scene::default(),
        faces: options.with_faces.then(Vec::new),
        styles: Vec::new(),
        style_index: HashMap::new(),
        parts: HashMap::new(),
        visits: 0,
        lost: Lost::default(),
        has_solid: false,
    };
    if options.early {
        builder.scene.pack_early();
    }
    let root = Context { parent: None, placement: IDENTITY, name: None, file: None, hidden: false, style: Style::default(), depth: 0 };
    builder.visit(graph.root, &root, &mut Vec::new())?;
    let mut scene = builder.scene;
    scene.version = format!("JT {}", document.version);
    let mut note = |count: usize, one: &str, many: &str| match count {
        0 => {}
        1 => scene.notes.push(format!("1 {one}")),
        _ => scene.notes.push(format!("{count} {many}")),
    };
    let Lost { damaged, exact, points } = builder.lost;
    note(exact, "part is stored as an exact shape only and is not shown.", "parts are stored as exact shapes only and are not shown.");
    note(damaged, "shape could not be read and is not shown.", "shapes could not be read and are not shown.");
    note(points, "set of points is not shown.", "sets of points are not shown.");
    Ok((scene, builder.faces.unwrap_or_default()))
}

/// The unit nearest to the root.
fn first_unit(graph: &Graph) -> Option<f64> {
    let mut seen = vec![false; graph.nodes.len()];
    let mut level = vec![graph.root];
    while !level.is_empty() {
        let mut next = Vec::new();
        for index in level {
            let node = &graph.nodes[index as usize];
            if node.unit.is_some() {
                return node.unit;
            }
            if !std::mem::replace(&mut seen[index as usize], true) {
                next.extend_from_slice(&node.children);
            }
        }
        level = next;
    }
    None
}

impl Builder<'_> {
    /// Adds the parts at and below a node. Shapes that belong to the part
    /// above go into `uses`.
    fn visit(&mut self, index: u32, above: &Context, uses: &mut Vec<Use>) -> Result<()> {
        let graph = self.graph;
        let node = &graph.nodes[index as usize];
        self.visits += 1;
        if above.depth > MAX_DEPTH || self.visits > MAX_VISITS {
            return Err(TOO_LARGE);
        }
        let mut context = above.clone();
        context.depth += 1;
        context.hidden |= node.hidden;
        if context.name.is_none() && node.name.is_some() {
            context.name = Some(index);
        }
        for attribute in &node.attributes {
            match &graph.attributes[*attribute as usize] {
                Attribute::Transform(placement) => context.placement = compose(&context.placement, placement),
                Attribute::Material(material) => context.style.add(material),
                Attribute::PaletteMap(_) => context.style.map = Some(*attribute),
                Attribute::Other => {}
            }
        }
        let children = &node.children;
        match node.kind {
            Kind::Shape if !context.hidden => {
                let style = self.style(context.style);
                uses.push(Use { node: index, placement: context.placement.map(|row| row.map(f64::to_bits)), style });
                Ok(())
            }
            Kind::Points if !context.hidden => {
                self.lost.points += 1;
                Ok(())
            }
            Kind::Shape | Kind::Points => Ok(()),
            Kind::Levels => {
                let first = uses.len();
                for child in children {
                    let before = (self.scene.nodes.len(), self.lost.points);
                    self.visit(*child, &context, uses)?;
                    let is_new = (self.scene.nodes.len(), self.lost.points) != before;
                    // A file made for a small picture has only the coarse levels.
                    let is_here = |item: &Use| graph.nodes[item.node as usize].shape.is_none_or(|id| self.document.entry(&id).is_some());
                    if is_new || uses[first..].iter().any(is_here) {
                        break;
                    }
                    uses.truncate(first);
                }
                Ok(())
            }
            Kind::Instance => self.visit_all(children, &context, uses),
            // A group is a part of its own only when something names it.
            Kind::Group if context.name.is_none() => self.visit_all(children, &context, uses),
            // The file itself and the one part or assembly in it are the same.
            Kind::Partition if children.len() == 1 && graph.nodes[children[0] as usize].kind == Kind::Part => {
                context.file = Some(index);
                self.visit_all(children, &context, uses)
            }
            Kind::Partition | Kind::Part | Kind::Group => self.part(index, context),
        }
    }

    fn visit_all(&mut self, children: &[u32], context: &Context, uses: &mut Vec<Use>) -> Result<()> {
        children.iter().try_for_each(|child| self.visit(*child, context, uses))
    }

    fn part(&mut self, index: u32, mut context: Context) -> Result<()> {
        let node = &self.graph.nodes[index as usize];
        let name = context.name.take().and_then(|named| self.graph.nodes[named as usize].name.clone());
        let file = &self.graph.nodes[context.file.take().unwrap_or(index) as usize].file;
        let file = file.rsplit(['/', '\\']).next().unwrap_or_default();
        let name = name.unwrap_or_else(|| match file.strip_suffix(".jt").or(file.strip_suffix(".JT")).unwrap_or(file) {
            _ if is_from_nx(file) => UNNAMED_BODY.to_owned(),
            "" => format!("Part {}", self.scene.nodes.len() + 1),
            stem => stem.to_owned(),
        });
        let mut part = Node::new(name, context.parent);
        part.placement = context.placement;
        part.placement.iter_mut().for_each(|row| row[3] *= self.unit);
        part.visible = !context.hidden;
        if node.kind == Kind::Partition && node.children.is_empty() && context.parent.is_some() && !file.is_empty() {
            part.missing = Some(file.to_owned());
        }
        let added = self.scene.add_node(part);

        let below = Context { parent: Some(added), placement: IDENTITY, hidden: false, ..context };
        let mut uses = Vec::new();
        self.visit_all(&node.children, &below, &mut uses)?;
        if uses.is_empty() {
            self.lost.exact += usize::from(node.exact);
            return Ok(());
        }
        let meshes = match self.parts.get(&uses) {
            Some(known) => known.clone(),
            None => {
                let meshes = self.meshes(&uses);
                self.parts.insert(uses, meshes.clone());
                meshes
            }
        };
        let is_solid = meshes.iter().any(|mesh| self.scene.triangles(*mesh) > 0);
        self.has_solid |= is_solid;
        let part = &mut self.scene.nodes[added as usize];
        part.meshes = meshes;
        if self.scene.early.is_some() {
            // As the whole scene will have it, so that no line comes and goes.
            part.visible &= is_solid || !self.has_solid;
            self.scene.look();
        }
        Ok(())
    }

    /// A number for a style; equal styles have the same one.
    fn style(&mut self, style: Style) -> u32 {
        if let Some(known) = self.style_index.get(&style) {
            return *known;
        }
        let index = self.styles.len() as u32;
        self.styles.push(style.clone());
        self.style_index.insert(style, index);
        index
    }

    /// The shapes of a part as few meshes: one for those with normals, one for
    /// those without, and one for lines.
    fn meshes(&mut self, uses: &[Use]) -> Vec<u32> {
        let [mut with, mut without] = [Mesh::default(), Mesh::default()];
        let mut faces: [Vec<u32>; 3] = Default::default();
        let mut lines = Vec::new();
        for item in uses {
            // A shape without data is an empty one.
            let Some(segment) = &self.graph.nodes[item.node as usize].shape else { continue };
            let shape = self.document.segment(segment).and_then(|data| shape::read(data, self.document.generation));
            let Ok(shape) = shape else {
                self.lost.damaged += 1;
                continue;
            };
            let placement = item.placement.map(|row| row.map(f64::from_bits));
            let place = |p: &[f32; 3]| apply(&placement, p.map(f64::from)).map(|c| c * self.unit);
            lines.extend(shape.lines.iter().map(|line| line.iter().map(|i| place(&shape.positions[*i as usize])).collect::<Vec<_>>()));
            if !shape.triangles.is_empty() {
                let style = &self.styles[item.style as usize];
                let map = style.map.and_then(|map| match &self.graph.attributes[map as usize] {
                    Attribute::PaletteMap(map) => Some(map.as_slice()),
                    _ => None,
                });
                let (mesh, faces) = if shape.normals.is_empty() { (&mut without, &mut faces[1]) } else { (&mut with, &mut faces[0]) };
                let own_faces = add_shape(mesh, shape, style, map, &placement, self.unit);
                if self.faces.is_some() {
                    let first = faces.iter().max().map_or(0, |last| last.saturating_add(1));
                    faces.extend(own_faces.iter().map(|face| first.saturating_add(*face)));
                }
            }
        }
        let lines = Mesh { edges: Some(lines), ..Mesh::default() };
        let mut meshes = Vec::new();
        for (mut mesh, faces) in [with, without, lines].into_iter().zip(faces) {
            if mesh.is_empty() {
                continue;
            }
            if mesh.colors.iter().all(|c| *c == DEFAULT_COLOR) {
                mesh.colors = Vec::new();
            }
            meshes.push(self.scene.add_mesh(mesh));
            if let Some(all) = &mut self.faces {
                all.push(faces);
            }
        }
        meshes
    }
}

/// Gives back the face of every triangle it has added, if they are known.
fn add_shape(mesh: &mut Mesh, mut shape: Shape, style: &Style, map: Option<&[i32]>, placement: &Placement, unit: f64) -> Vec<u32> {
    /// In a map: the face is not drawn.
    const NOT_DRAWN: i32 = -2;
    let color = |look: &Look| look.color.unwrap_or(DEFAULT_COLOR);
    let faces = shape.faces.iter().max().map_or(0, |last| *last as usize + 1);
    let map = map.filter(|map| map.len() >= faces && faces > 0);
    let mut colors = if shape.colors.is_empty() || (style.base.over_vertices && style.base.color.is_some()) {
        vec![color(&style.base); shape.positions.len()]
    } else {
        std::mem::take(&mut shape.colors)
    };
    if let Some(map) = map {
        let own_colors = colors.clone();
        let palette: HashMap<i32, [u8; 4]> = style.palette.iter().map(|(entry, look)| (*entry, color(look))).collect();
        let by_face: Vec<Option<[u8; 4]>> = map.iter().map(|entry| palette.get(entry).copied()).collect();
        // A vertex between faces of two colours is needed once for each.
        let mut used = vec![false; colors.len()];
        let mut copies: HashMap<(u32, [u8; 4]), u32> = HashMap::new();
        for (triangle, face) in shape.triangles.iter_mut().zip(&shape.faces) {
            for vertex in triangle {
                let v = *vertex as usize;
                let wanted = by_face[*face as usize].unwrap_or(own_colors[v]);
                if !used[v] {
                    used[v] = true;
                    colors[v] = wanted;
                } else if colors[v] != wanted {
                    *vertex = *copies.entry((*vertex, wanted)).or_insert_with(|| {
                        shape.positions.push(shape.positions[v]);
                        shape.normals.extend(shape.normals.get(v).copied());
                        colors.push(wanted);
                        colors.len() as u32 - 1
                    });
                }
            }
        }
        let mut faces = shape.faces.iter();
        shape.triangles.retain(|_| faces.next().is_none_or(|face| map[*face as usize] != NOT_DRAWN));
        shape.faces.retain(|face| map[*face as usize] != NOT_DRAWN);
    }

    let base = mesh.positions.len() as u32;
    mesh.colors.append(&mut colors);
    if *placement == IDENTITY {
        mesh.positions.extend(shape.positions.iter().map(|p| p.map(|c| f64::from(c) * unit)));
        mesh.normals.append(&mut shape.normals);
        mesh.triangles.extend(shape.triangles.iter().map(|t| t.map(|i| i + base)));
        return shape.faces;
    }
    mesh.positions.extend(shape.positions.iter().map(|p| apply(placement, p.map(f64::from)).map(|c| c * unit)));
    // Normals turn with the cofactors, which keeps them upright when the
    // placement stretches. A mirrored triangle runs the other way round.
    let [a, b, c] = placement.map(|[x, y, z, _]| [x, y, z]);
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let cofactors = [cross(b, c), cross(c, a), cross(a, b)];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mirrored = dot(a, cofactors[0]) < 0.0;
    mesh.normals.extend(shape.normals.iter().map(|n| {
        let turned = cofactors.map(|row| dot(row, n.map(f64::from)));
        let length = dot(turned, turned).sqrt() * if mirrored { -1.0 } else { 1.0 };
        if length == 0.0 { *n } else { turned.map(|c| (c / length) as f32) }
    }));
    mesh.triangles.extend(shape.triangles.iter().map(|[a, b, c]| {
        let triangle = if mirrored { [a, c, b] } else { [a, b, c] };
        triangle.map(|i| i + base)
    }));
    shape.faces
}

/// `outer` after `inner`.
pub fn compose(outer: &Placement, inner: &Placement) -> Placement {
    let mut result = [[0.0; 4]; 3];
    for (row, target) in outer.iter().zip(&mut result) {
        for (column, value) in target.iter_mut().enumerate() {
            *value = row[0] * inner[0][column] + row[1] * inner[1][column] + row[2] * inner[2][column];
        }
        target[3] += row[3];
    }
    result
}

pub fn apply(placement: &Placement, point: [f64; 3]) -> [f64; 3] {
    placement.map(|row| row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3])
}
