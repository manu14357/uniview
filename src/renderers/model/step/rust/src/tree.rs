//! Products, what they look like, and where assemblies place them.

use uniview_brep::{QuickMap, QuickSet};
use uniview_model::{Node, Placement, Scene, IDENTITY};

use crate::elements;
use crate::file::{Entity, File};
use crate::geometry::{Geometry, Units};
use crate::kind::Kind;
use crate::plan::{Plan, Solid, Source};
use crate::style::{Color, Styles};
use crate::tessellated::Reader;

/// Placed parts beyond this are left out: the viewer could not show them.
const MOST_NODES: usize = 200_000;
/// How deep an assembly may be.
const MOST_DEPTH: usize = 64;

/// A product as a design of its own.
struct Definition {
    entity: Entity,
    name: Option<String>,
    /// The representations of its shape.
    shapes: Vec<Entity>,
    /// Where it has other products.
    usages: Vec<Usage>,
    /// The file that holds it, if the file tells.
    document: Option<String>,
    used: bool,
    looks: Option<Vec<Look>>,
}

struct Usage {
    child: usize,
    name: Option<String>,
    placement: Option<Placement>,
    /// How styles may name this placement.
    names: Vec<Entity>,
}

/// One shape of a definition.
#[derive(Clone)]
struct Look {
    mesh: u32,
    name: Option<String>,
    placement: Placement,
    color: Option<Color>,
    visible: bool,
    /// Only curves, such as sketches and axes.
    curves: bool,
}

/// Links between representations.
#[derive(Default)]
struct Links {
    /// Representations of the same shape.
    same: QuickMap<Entity, Vec<Entity>>,
    /// For a representation those that are placed in it.
    placed: QuickMap<Entity, Vec<(Entity, Entity)>>,
    /// The definition whose shape a representation is.
    owner: QuickMap<Entity, usize>,
}

pub struct Builder<'a> {
    file: &'a File<'a>,
    styles: &'a Styles,
    geometry: Geometry<'a>,
    definitions: Vec<Definition>,
    links: Links,
    sources: Vec<Source>,
    /// Mesh of each shape, or `None` for a shape without anything to show.
    meshes: QuickMap<Entity, Option<u32>>,
    units: QuickMap<Entity, Units>,
    /// The items of the representations that a placement was looked up in.
    items: QuickMap<Entity, QuickSet<Entity>>,
    /// Solids of kinds that are not read.
    unread: usize,
    scene: Scene,
}

fn text(name: Option<String>) -> Option<String> {
    name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty())
}

/// File name without its folders.
fn file_name(path: String) -> Option<String> {
    text(path.rsplit(['/', '\\']).next().map(str::to_owned))
}

impl<'a> Builder<'a> {
    pub fn new(file: &'a File<'a>, styles: &'a Styles) -> Self {
        Self {
            file,
            styles,
            geometry: Geometry::new(file, styles),
            definitions: Vec::new(),
            links: Links::default(),
            sources: Vec::new(),
            meshes: QuickMap::default(),
            units: QuickMap::default(),
            items: QuickMap::default(),
            unread: 0,
            scene: Scene::default(),
        }
    }

    /// The parts of the file, and what has to be done to draw them.
    pub fn build(mut self) -> Plan {
        self.read_products();
        for i in 0..self.definitions.len() {
            if !self.definitions[i].used {
                self.add_root(i);
            }
        }
        if self.scene.nodes.is_empty() && !self.definitions.is_empty() {
            // Every product is part of another: start anywhere.
            self.add_root(0);
        }
        self.add_rest();
        if self.scene.nodes.iter().all(|node| node.meshes.is_empty() && node.missing.is_none()) {
            self.add_elements();
        }
        self.tidy_roots();
        if self.unread > 0 {
            let solids = if self.unread == 1 { "solid" } else { "solids" };
            self.scene.notes.push(format!("{} {solids} made of simple solids or sweeps (CSG) cannot be drawn yet.", self.unread));
        }
        if self.scene.nodes.len() >= MOST_NODES {
            self.scene.notes.push(format!("Only the first {MOST_NODES} parts are shown."));
        }
        Plan::new(self.geometry.shape, self.geometry.lost, self.sources, self.scene)
    }

    fn read_products(&mut self) {
        let file = self.file;
        let mut number: QuickMap<Entity, usize> = QuickMap::default();
        let mut documents: QuickMap<Entity, String> = QuickMap::default();
        let (mut usages, mut shapes, mut contexts, mut relations, mut references) = (vec![], vec![], vec![], vec![], vec![]);
        for (entity, kind) in file.all() {
            match kind {
                Kind::ProductDefinition | Kind::DefinitionWithDocuments => {
                    number.insert(entity, self.definitions.len());
                    let name = self.product_name(entity);
                    self.definitions.push(Definition { entity, name, shapes: vec![], usages: vec![], document: None, used: false, looks: None });
                }
                Kind::Usage => usages.push(entity),
                Kind::ShapeDefinition => shapes.push(entity),
                Kind::ContextShape => contexts.push(entity),
                Kind::ShapeRelationship | Kind::Relationship | Kind::TransformedRelationship => relations.push(entity),
                Kind::Complex if matches!(file.first_kind(entity), Kind::Relationship | Kind::TransformedRelationship | Kind::ShapeRelationship) => {
                    relations.push(entity);
                }
                Kind::DocumentFile | Kind::ExternalId | Kind::DocumentReference => references.push((entity, kind)),
                _ => {}
            }
        }
        for shape in shapes {
            let mut args = file.args(shape);
            let (Some(property), Some(rep)) = (args.entity(), args.entity()) else { continue };
            if !matches!(file.kind(property), Kind::ProductShape | Kind::PropertyDefinition) {
                continue;
            }
            if let Some(i) = file.args(property).skip_many(2).entity().and_then(|e| number.get(&e)) {
                self.definitions[*i].shapes.push(rep);
                self.links.owner.entry(rep).or_insert(*i);
            }
        }
        // The relation and the two representations of each placement.
        let mut placed: QuickMap<Entity, (Entity, Entity)> = QuickMap::default();
        for context in contexts {
            let mut args = file.args(context);
            let (Some(relation), Some(shape)) = (args.entity(), args.entity()) else { continue };
            if let Some(usage) = file.args(shape).skip_many(2).entity() {
                placed.insert(usage, (relation, context));
            }
        }
        let used_by_usage: QuickSet<Entity> = placed.values().map(|p| p.0).collect();
        for relation in relations {
            let Some((a, b)) = self.ends(relation) else { continue };
            if file.part(relation, Kind::TransformedRelationship).is_none() {
                self.links.same.entry(a).or_default().push(b);
                self.links.same.entry(b).or_default().push(a);
            } else if !used_by_usage.contains(&relation) {
                self.links.placed.entry(b).or_default().push((a, relation));
            }
        }
        for usage in usages {
            let mut args = file.args(usage);
            let id = text(args.text());
            let name = text(args.text());
            let (Some(parent), Some(child)) = (args.skip_many(1).entity(), args.entity()) else { continue };
            let (Some(&parent), Some(&child)) = (number.get(&parent), number.get(&child)) else { continue };
            let mut names = vec![usage];
            let mut placement = None;
            if let Some((relation, context)) = placed.get(&usage) {
                names.extend([*context, *relation]);
                names.extend(file.args(*context).skip_many(1).entity());
                placement = self.placement(*relation, child);
            }
            self.definitions[child].used |= child != parent;
            self.definitions[parent].usages.push(Usage { child, name: name.or(id), placement, names });
        }
        for (entity, kind) in references {
            let mut args = file.args(entity);
            if kind == Kind::DocumentFile {
                let (id, name) = (text(args.text()), text(args.text()));
                if let Some(name) = name.filter(|n| n.contains('.')).or(id).and_then(file_name) {
                    documents.entry(entity).or_insert(name);
                }
            } else if kind == Kind::ExternalId {
                // This names the file itself, the document often only a number.
                if let Some(name) = text(args.text()).and_then(file_name) {
                    for item in args.skip_many(2).list() {
                        documents.insert(item, name.clone());
                    }
                }
            }
        }
        for (entity, _) in file.all().filter(|e| e.1 == Kind::DocumentReference) {
            let mut args = file.args(entity);
            let Some(name) = args.entity().and_then(|document| documents.get(&document)).cloned() else { continue };
            for item in args.skip_many(1).list() {
                if let Some(i) = number.get(&item) {
                    self.definitions[*i].document = Some(name.clone());
                }
            }
        }
        for definition in &mut self.definitions {
            if file.kind(definition.entity) == Kind::DefinitionWithDocuments {
                let list = file.args(definition.entity).skip_many(4).list();
                definition.document = list.iter().find_map(|d| documents.get(d)).cloned().or(definition.document.take());
            }
        }
    }

    /// The name of the product behind a definition.
    fn product_name(&self, definition: Entity) -> Option<String> {
        let formation = self.file.args(definition).skip_many(2).entity()?;
        let product = self.file.args(formation).skip_many(2).entity()?;
        let mut args = self.file.args(product);
        let (id, name) = (text(args.text()), text(args.text()));
        name.or(id)
    }

    /// The two representations of a relation.
    fn ends(&self, relation: Entity) -> Option<(Entity, Entity)> {
        let mut args = match self.file.kind(relation) {
            Kind::Complex => self.file.part(relation, Kind::Relationship)?,
            _ => self.file.args(relation),
        };
        args.skip_many(2);
        Some((args.entity()?, args.entity()?))
    }

    fn units_of(&mut self, rep: Entity) -> Units {
        if let Some(units) = self.units.get(&rep) {
            return *units;
        }
        let units = match self.file.args(rep).skip_many(2).entity() {
            Some(context) => Units::of(self.file, context, Units::DEFAULT),
            None => Units::DEFAULT,
        };
        self.units.insert(rep, units);
        units
    }

    /// Where a relation puts the first of its representations in the second.
    fn relative(&mut self, relation: Entity) -> Option<Placement> {
        let (a, b) = self.ends(relation)?;
        let mut args = self.file.part(relation, Kind::TransformedRelationship)?;
        if self.file.kind(relation) != Kind::Complex {
            args.skip_many(4);
        }
        let transformation = args.entity()?;
        if self.file.kind(transformation) == Kind::Operator || self.file.part(transformation, Kind::Operator).is_some() {
            self.geometry.units = self.units_of(b);
            return self.geometry.transform(transformation);
        }
        let mut args = self.file.args(transformation);
        args.skip_many(2);
        let (mut from, mut to) = (args.entity()?, args.entity()?);
        // The first is to be an item of the first representation. Some
        // programs write the two the other way round.
        if !self.has_item(a, from) && self.has_item(b, from) && self.has_item(a, to) {
            (from, to) = (to, from);
        }
        self.geometry.units = self.units_of(a);
        let from = self.geometry.transform(from)?;
        self.geometry.units = self.units_of(b);
        let to = self.geometry.transform(to)?;
        Some(compose(&to, &inverse(&from)))
    }

    fn has_item(&mut self, rep: Entity, item: Entity) -> bool {
        let file = self.file;
        self.items.entry(rep).or_insert_with(|| file.args(rep).skip_many(1).list().into_iter().collect()).contains(&item)
    }

    /// Where a usage places its child. Most files name the child's
    /// representation first, some the other way round.
    fn placement(&mut self, relation: Entity, child: usize) -> Option<Placement> {
        let (a, b) = self.ends(relation)?;
        let placement = self.relative(relation)?;
        let shapes = self.all_shapes(child);
        Some(if !shapes.contains(&a) && shapes.contains(&b) { inverse(&placement) } else { placement })
    }

    /// The representations of a definition and those that show the same.
    fn all_shapes(&self, definition: usize) -> Vec<Entity> {
        let mut found: Vec<Entity> = Vec::new();
        let mut seen = QuickSet::default();
        for shape in &self.definitions[definition].shapes {
            self.same_shapes(*shape, Some(definition), &mut seen, &mut found);
        }
        found
    }

    fn same_shapes(&self, rep: Entity, owner: Option<usize>, seen: &mut QuickSet<Entity>, found: &mut Vec<Entity>) {
        let mut todo = vec![rep];
        while let Some(rep) = todo.pop() {
            // The shape of another product is not part of this one.
            let foreign = self.links.owner.get(&rep).is_some_and(|o| owner.is_some() && Some(*o) != owner);
            if !foreign && seen.insert(rep) {
                found.push(rep);
                todo.extend(self.links.same.get(&rep).into_iter().flatten().rev());
            }
        }
    }

    /// What a definition itself shows.
    fn looks(&mut self, definition: usize) -> Vec<Look> {
        if let Some(looks) = &self.definitions[definition].looks {
            return looks.clone();
        }
        // Known from here on, also to itself.
        self.definitions[definition].looks = Some(Vec::new());
        let mut looks = Vec::new();
        for rep in self.all_shapes(definition) {
            self.representation(rep, &IDENTITY, Some(definition), 0, &mut looks);
        }
        let shown = looks.iter().any(|l| matches!(self.sources[l.mesh as usize], Source::Body(..)));
        if shown {
            // Stored triangles show the same shapes again.
            looks.retain(|l| matches!(self.sources[l.mesh as usize], Source::Body(..)));
        }
        self.definitions[definition].looks = Some(looks.clone());
        looks
    }

    /// Adds the items of a representation.
    fn representation(&mut self, rep: Entity, at: &Placement, owner: Option<usize>, depth: usize, looks: &mut Vec<Look>) {
        if depth > 16 || looks.len() > MOST_NODES {
            return;
        }
        let visible = !self.styles.is_hidden(rep);
        let base = self.styles.color(rep);
        let first = looks.len();
        for item in self.file.args(rep).skip_many(1).list() {
            if self.file.kind(item) == Kind::MappedItem {
                self.mapped(item, at, owner, depth, looks);
                continue;
            }
            let units = self.units_of(rep);
            if let Some(mesh) = self.shape(item, units, base) {
                let name = text(self.file.args(item).text()).filter(|n| !n.eq_ignore_ascii_case("none"));
                let visible = !self.styles.is_hidden(item);
                looks.push(Look { mesh, name, placement: *at, color: None, visible, curves: self.is_curves(mesh) });
            }
        }
        for (other, relation) in self.links.placed.get(&rep).cloned().unwrap_or_default() {
            if let Some(placement) = self.relative(relation) {
                let mut seen = QuickSet::default();
                let mut shapes = Vec::new();
                self.same_shapes(other, None, &mut seen, &mut shapes);
                for shape in shapes.into_iter().filter(|s| *s != rep) {
                    self.representation(shape, &compose(at, &placement), None, depth + 1, looks);
                }
            }
        }
        looks[first..].iter_mut().for_each(|l| l.visible &= visible);
    }

    /// Adds a representation that another one shows somewhere.
    fn mapped(&mut self, item: Entity, at: &Placement, owner: Option<usize>, depth: usize, looks: &mut Vec<Look>) {
        let Some((placement, rep)) = self.mapping(item) else { return };
        // A part that the assembly places as well is shown there.
        if let (Some(owner), Some(child)) = (owner, self.links.owner.get(&rep)) {
            if self.definitions[owner].usages.iter().any(|u| u.child == *child) {
                return;
            }
        }
        let first = looks.len();
        let mut shapes = Vec::new();
        self.same_shapes(rep, None, &mut QuickSet::default(), &mut shapes);
        for shape in shapes {
            self.representation(shape, &compose(at, &placement), None, depth + 1, looks);
        }
        let (color, visible) = (self.styles.color(item), !self.styles.is_hidden(item));
        for look in &mut looks[first..] {
            look.color = color.or(look.color);
            look.visible &= visible;
        }
    }

    fn mapping(&mut self, item: Entity) -> Option<(Placement, Entity)> {
        let mut args = self.file.args(item);
        let (map, target) = (args.skip_many(1).entity()?, args.entity()?);
        let mut args = self.file.args(map);
        let (origin, rep) = (args.entity()?, args.entity()?);
        self.geometry.units = self.units_of(rep);
        let from = self.geometry.transform(origin)?;
        let to = self.geometry.transform(target)?;
        Some((compose(&to, &inverse(&from)), rep))
    }

    /// The mesh of a shape, which is made later.
    fn shape(&mut self, item: Entity, units: Units, color: Option<Color>) -> Option<u32> {
        if let Some(known) = self.meshes.get(&item) {
            return *known;
        }
        let source = match self.file.kind(item) {
            Kind::CsgSolid | Kind::BooleanResult | Kind::ExtrudedSolid | Kind::RevolvedSolid | Kind::SweptDiskSolid => {
                self.unread += 1;
                None
            }
            Kind::TessellatedSolid | Kind::TessellatedShell | Kind::TessellatedSet | Kind::TriangulatedFace | Kind::ComplexTriangulatedFace | Kind::TriangulatedSet | Kind::ComplexTriangulatedSet => {
                let mut reader = Reader::new(self.file, self.styles, units.length);
                reader.read(item, color, 0);
                (!reader.mesh.is_empty()).then_some(Source::Stored(reader.mesh))
            }
            _ => {
                self.geometry.units = units;
                let body = self.geometry.body(item, color);
                body.map(|body| {
                    Source::Body(Solid { body, faceted: self.geometry.faceted, shells: std::mem::take(&mut self.geometry.shells) })
                })
            }
        };
        let mesh = source.map(|source| {
            self.sources.push(source);
            self.sources.len() as u32 - 1
        });
        self.meshes.insert(item, mesh);
        mesh
    }

    fn is_curves(&self, mesh: u32) -> bool {
        matches!(self.sources[mesh as usize], Source::Body(Solid { body, .. }) if self.geometry.shape.faces_of(body).is_empty())
    }

    /// Several products on the top level: those of curves only, which explain
    /// the others, are not in the way, and none is called after the whole.
    fn tidy_roots(&mut self) {
        let mut root = 0;
        let roots: Vec<usize> = self.scene.nodes.iter().enumerate().map(|(i, node)| {
            root = if node.parent.is_none() { i } else { root };
            root
        }).collect();
        let mut solid = vec![false; roots.len()];
        for (node, root) in self.scene.nodes.iter().zip(&roots) {
            solid[*root] |= node.missing.is_some() || node.meshes.iter().any(|m| !self.is_curves(*m));
        }
        let several = roots.iter().any(|r| *r > 0);
        let any = solid.contains(&true);
        for (i, node) in self.scene.nodes.iter_mut().enumerate().filter(|(_, node)| node.parent.is_none()) {
            node.visible &= solid[i] || !any;
            if several && node.name == "Model" {
                "Part".clone_into(&mut node.name);
            }
        }
    }

    fn add_root(&mut self, definition: usize) {
        let start = self.scene.nodes.len();
        self.add_definition(definition, None, None, &mut Vec::new());
        // Products without a shape, such as a document, are no parts.
        let shows = |node: &Node| !node.meshes.is_empty() || node.missing.is_some();
        if !self.scene.nodes[start..].iter().any(shows) {
            self.scene.nodes.truncate(start);
        }
    }

    /// Adds the node of a product and of all that is in it.
    fn add_definition(&mut self, number: usize, parent: Option<u32>, usage: Option<(usize, usize)>, path: &mut Vec<usize>) {
        let mut node = Node::new("", parent);
        let mut color = None;
        if let Some((owner, i)) = usage {
            let usage = &self.definitions[owner].usages[i];
            node.placement = usage.placement.unwrap_or(IDENTITY);
            node.name = usage.name.clone().unwrap_or_default();
            node.visible = !self.styles.is_placement_hidden(&usage.names);
            color = self.styles.color_of_placement(&usage.names);
        }
        if let Some(name) = &self.definitions[number].name {
            node.name.clone_from(name);
        }
        if node.name.is_empty() {
            node.name = if parent.is_none() { "Model" } else { "Part" }.to_owned();
        }
        let looks = self.looks(number);
        let children = self.definitions[number].usages.len();
        if looks.is_empty() && children == 0 {
            node.missing.clone_from(&self.definitions[number].document);
        }
        let at = self.scene.add_node(node);
        self.add_looks(at, &looks, color);
        path.push(number);
        for i in 0..children {
            let child = self.definitions[number].usages[i].child;
            if !path.contains(&child) && path.len() < MOST_DEPTH && self.scene.nodes.len() < MOST_NODES {
                self.add_definition(child, Some(at), Some((number, i)), path);
            }
        }
        path.pop();
    }

    /// Puts the shapes of a product into its node, each in a node of its own
    /// if there are several.
    fn add_looks(&mut self, at: u32, looks: &[Look], color: Option<Color>) {
        // Next to a solid, the sketches and axes it was made with would be in
        // the way.
        let aside = looks.iter().any(|l| !l.curves);
        if !aside && looks.len() > 1 && looks.iter().all(|l| l.name.is_none() && l.placement == IDENTITY) {
            self.scene.nodes[at as usize].meshes.extend(looks.iter().filter(|l| l.visible).map(|l| l.mesh));
            return;
        }
        let (curves, looks): (Vec<&Look>, Vec<&Look>) = looks.iter().partition(|l| aside && l.curves);
        if !curves.is_empty() {
            let mut node = Node::new("Curves", Some(at));
            node.visible = false;
            let group = self.scene.add_node(node);
            for look in curves {
                if look.placement == IDENTITY {
                    self.scene.nodes[group as usize].meshes.push(look.mesh);
                    continue;
                }
                let mut node = Node::new(look.name.as_deref().unwrap_or("Curves"), Some(group));
                node.placement = look.placement;
                node.meshes.push(look.mesh);
                self.scene.add_node(node);
            }
        }
        if let [look] = looks[..] {
            if look.placement == IDENTITY {
                let node = &mut self.scene.nodes[at as usize];
                node.meshes.push(look.mesh);
                node.color = color.or(look.color);
                node.visible &= look.visible;
                return;
            }
        }
        for (i, look) in looks.iter().enumerate() {
            let name = look.name.clone().unwrap_or_else(|| format!("Body {}", i + 1));
            let mut node = Node::new(name, Some(at));
            node.placement = look.placement;
            node.meshes.push(look.mesh);
            node.color = color.or(look.color);
            node.visible = look.visible;
            self.scene.add_node(node);
        }
    }

    /// The units of any context, for shapes that no representation names.
    fn any_units(&self) -> Units {
        let file = self.file;
        let context = file.all().find(|e| e.1 == Kind::Complex && file.part(e.0, Kind::UnitContext).is_some());
        context.map_or(Units::DEFAULT, |(entity, _)| Units::of(file, entity, Units::DEFAULT))
    }

    /// The mesh of a calculation, for a file without another shape.
    fn add_elements(&mut self) {
        let mesh = elements::read(self.file, self.any_units().length);
        if mesh.is_empty() {
            return;
        }
        self.sources.push(Source::Stored(mesh));
        let look = Look { mesh: self.sources.len() as u32 - 1, name: None, placement: IDENTITY, color: None, visible: true, curves: false };
        let at = self.scene.add_node(Node::new("Elements", None));
        self.add_looks(at, &[look], None);
    }

    /// Shapes that belong to no product, as in a file without any.
    fn add_rest(&mut self) {
        let file = self.file;
        let solid = |kind| {
            matches!(kind, Kind::ManifoldSolid | Kind::BrepWithVoids | Kind::FacetedBrep | Kind::ShellBasedModel)
        };
        let is_empty = self.scene.nodes.is_empty();
        let loose = |kind| {
            let shell = Kind::ClosedShell == kind || Kind::OpenShell == kind;
            shell || matches!(kind, Kind::GeometricSet | Kind::GeometricCurveSet | Kind::TessellatedSolid | Kind::TessellatedShell | Kind::TriangulatedFace)
        };
        let find = |wanted: &dyn Fn(Kind) -> bool| file.all().filter(|e| wanted(e.1)).map(|e| e.0).collect::<Vec<_>>();
        let mut items = find(&solid);
        if items.is_empty() && is_empty {
            items = find(&loose);
        }
        items.retain(|e| !self.meshes.contains_key(e));
        if items.is_empty() {
            return;
        }
        // Planes of sections and the like, which are not part of the shape.
        let helpers: QuickSet<Entity> = find(&|kind| kind == Kind::ConstructiveGeometry).into_iter().flat_map(|e| file.args(e).skip_many(1).list()).collect();
        let (helpers, items): (Vec<_>, Vec<_>) = items.into_iter().partition(|e| !is_empty && helpers.contains(e));
        self.add_loose(items, "Model", true);
        self.add_loose(helpers, "Construction geometry", false);
    }

    fn add_loose(&mut self, items: Vec<Entity>, name: &str, shown: bool) {
        if items.is_empty() {
            return;
        }
        let file = self.file;
        let units = self.any_units();
        let mut looks = Vec::new();
        for item in items {
            if let Some(mesh) = self.shape(item, units, None) {
                let name = text(file.args(item).text()).filter(|n| !n.eq_ignore_ascii_case("none"));
                let visible = !self.styles.is_hidden(item);
                looks.push(Look { mesh, name, placement: IDENTITY, color: None, visible, curves: self.is_curves(mesh) });
            }
        }
        let mut node = Node::new(name, None);
        node.visible = shown;
        let at = self.scene.add_node(node);
        self.add_looks(at, &looks, None);
    }
}

/// `outer` after `inner`.
pub fn compose(outer: &Placement, inner: &Placement) -> Placement {
    outer.map(|row| {
        let part = |k: usize| row[0] * inner[0][k] + row[1] * inner[1][k] + row[2] * inner[2][k];
        [part(0), part(1), part(2), part(3) + row[3]]
    })
}

/// The way back, for placements that turn, move and scale evenly.
fn inverse(of: &Placement) -> Placement {
    let square = (0..3).map(|k| of[k][0] * of[k][0]).sum::<f64>();
    let scale = if square > 0.0 { 1.0 / square } else { 0.0 };
    [0, 1, 2].map(|i| {
        let turn = [0, 1, 2].map(|k| of[k][i] * scale);
        [turn[0], turn[1], turn[2], -(turn[0] * of[0][3] + turn[1] * of[1][3] + turn[2] * of[2][3])]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back_again() {
        let turn = [[0.0, -2.0, 0.0, 5.0], [2.0, 0.0, 0.0, -1.0], [0.0, 0.0, 2.0, 7.0]];
        let same = compose(&turn, &inverse(&turn));
        for (row, wanted) in same.iter().zip(IDENTITY) {
            assert!(row.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-12));
        }
    }
}
