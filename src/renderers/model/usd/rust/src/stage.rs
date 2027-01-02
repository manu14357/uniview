//! The scene as all its layers together state it.
//!
//! A prim of the scene is a list of sites, the strongest first. A site is a
//! prim of one layer stack: the scene's own, or one that a reference, payload,
//! class or variant brings in. The sites form a tree, stored with every site
//! before those it brings in.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use crate::layer::{steps, Field, Layer, ListOp, Numbers, Raw, Real, Reference, Specifier};
use crate::package::Package;

const NONE: u32 = u32::MAX;
/// Prims inside prims; a scene that holds itself would have no end.
const DEEPEST: u16 = 128;
/// References inside the references that lead to a prim.
const MOST_NESTED: u16 = 16;
/// Sites of one prim, and arcs of the whole scene.
const MOST_SITES: usize = 4096;
const MOST_ARCS: usize = 2_000_000;

/// How a site comes in; earlier ones are stronger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Arc {
    Own,
    Inherit,
    Variant,
    Reference,
    Payload,
    Specialize,
}

/// A prim of one layer.
pub type Spec = (u32, u32);

#[derive(Debug, Clone)]
struct Site {
    level: u16,
    arc: Arc,
    /// How deep in the scene the arc is stated.
    depth: u16,
    stack: u32,
    /// In [`Stage::maps`].
    map: u32,
    /// One per layer that has the prim, the strongest first. Most have one.
    first: Option<Spec>,
    more: Vec<Spec>,
    /// Whether what it brings in is there.
    done: bool,
    /// The variant sets that are dealt with.
    sets: Vec<String>,
}

impl Site {
    fn new(stack: u32) -> Self {
        Self { level: 0, arc: Arc::Own, depth: 0, stack, map: NONE, first: None, more: Vec::new(), done: false, sets: Vec::new() }
    }

    fn like(&self) -> Self {
        Self { sets: Vec::new(), more: Vec::new(), first: None, done: false, ..*self }
    }

    fn push(&mut self, spec: Spec) {
        if self.first.is_none() {
            self.first = Some(spec);
        } else {
            self.more.push(spec);
        }
    }

    fn specs(&self) -> impl DoubleEndedIterator<Item = Spec> + '_ {
        self.first.into_iter().chain(self.more.iter().copied())
    }
}

/// Where the paths of a site lead in the one that brought it in.
#[derive(Debug)]
struct Map {
    source: String,
    target: String,
    parent: u32,
    /// Paths outside the source mean the same there.
    open: bool,
}

struct Prim {
    /// The strongest site that has it, for its name.
    spec: Spec,
    parent: u32,
    depth: u16,
    sites: Vec<Site>,
    children: Option<Rc<[u32]>>,
    /// Files it refers to that are not there.
    missing: Vec<String>,
}

/// What stands in the way of showing everything.
#[derive(Debug, Default)]
pub struct Trouble {
    /// Materials are in files of another kind (MaterialX).
    pub material_files: bool,
    /// A variant set without a choice.
    pub no_choice: bool,
    pub endless: bool,
}

pub struct Stage<'p, 'a> {
    package: &'p Package<'a>,
    /// The layers of each stack, the strongest first.
    stacks: Vec<Vec<u32>>,
    /// The layers of each stack that are not there.
    gaps: Vec<Vec<String>>,
    stack_of: HashMap<usize, u32>,
    maps: Vec<Map>,
    prims: Vec<Prim>,
    pub time: f64,
    /// Shows what the scene leaves out: the first variant where none is chosen,
    /// and prims that only add to others.
    lenient: bool,
    arcs: usize,
    nested: u16,
    pub trouble: Trouble,
}

/// A value and the layer that has it.
#[derive(Clone, Copy)]
pub struct Value<'p, 'a> {
    layer: &'p Layer<'a>,
    entry: u32,
    raw: Raw,
    /// The next value in time, and how far it is already reached.
    next: Option<(Raw, f64)>,
}

/// A value between two others.
fn mixed<T: Real, const N: usize>(from: &mut [T; N], to: &[T; N], share: f64) {
    // Two quaternions can mean the same turn with opposite signs.
    let turned = N == 4 && from.iter().zip(to).map(|(a, b)| a.to_f64() * b.to_f64()).sum::<f64>() < 0.0;
    let sign = if turned { -1.0 } else { 1.0 };
    from.iter_mut().zip(to).for_each(|(a, b)| *a = T::from_f64(a.to_f64() * (1.0 - share) + sign * b.to_f64() * share));
}

impl<'p, 'a> Value<'p, 'a> {
    fn new(layer: &'p Layer<'a>, entry: u32, raw: Raw) -> Self {
        Self { layer, entry, raw, next: None }
    }

    /// The same for the same stored value.
    pub fn key(&self) -> (u32, u64) {
        (self.entry, self.raw.0)
    }

    pub fn word(&self) -> Option<Cow<'p, str>> {
        self.layer.word(self.raw)
    }

    pub fn words(&self) -> Vec<Cow<'p, str>> {
        self.layer.words(self.raw).unwrap_or_default()
    }

    pub fn truth(&self) -> Option<bool> {
        self.layer.truth(self.raw)
    }

    pub fn number(&self) -> Option<f64> {
        self.layer.number(self.raw)
    }

    pub fn numbers(&self) -> Option<Numbers> {
        let mut numbers = self.layer.numbers(self.raw)?;
        if let Some((next, share)) = self.next.and_then(|(raw, share)| Some((self.layer.numbers(raw)?, share))) {
            if numbers.count == 4 {
                let [mut from, to] = [numbers, next].map(|n| [n.values[0], n.values[1], n.values[2], n.values[3]]);
                mixed(&mut from, &to, share);
                numbers.values[..4].copy_from_slice(&from);
            } else if numbers.count == next.count {
                mixed(&mut numbers.values, &next.values, share);
            }
        }
        Some(numbers)
    }

    pub fn reals<T: Real, const N: usize>(&self) -> Option<Vec<[T; N]>> {
        let mut values = self.layer.reals(self.raw)?;
        if let Some((next, share)) = self.next.and_then(|(raw, share)| Some((self.layer.reals::<T, N>(raw)?, share))) {
            if next.len() == values.len() {
                values.iter_mut().zip(&next).for_each(|(from, to)| mixed(from, to, share));
            }
        }
        Some(values)
    }

    pub fn integers(&self) -> Option<Vec<i32>> {
        self.layer.integers(self.raw)
    }
}

/// Where an arc leads before its layers are read.
#[derive(Debug, Clone, PartialEq)]
enum Place {
    Here,
    File(usize),
    Missing(String),
}

/// Whether a path is another or below it.
fn within(path: &str, above: &str) -> bool {
    path.strip_prefix(above).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '.']) || above == "/")
}

impl<'p, 'a> Stage<'p, 'a> {
    pub fn open(package: &'p Package<'a>, lenient: bool) -> Self {
        let mut stage = Self {
            package,
            stacks: Vec::new(),
            gaps: Vec::new(),
            stack_of: HashMap::new(),
            maps: Vec::new(),
            prims: Vec::new(),
            time: f64::NEG_INFINITY,
            lenient,
            arcs: 0,
            nested: 0,
            trouble: Trouble::default(),
        };
        let stack = stage.stack(0);
        let root = stage.root_site(stack);
        let sites = vec![root];
        stage.prims.push(Prim { spec: (0, 0), parent: NONE, depth: 0, sites, children: None, missing: Vec::new() });
        if let Some(time) = stage.setting(Field::StartTimeCode).and_then(|v| v.number()) {
            stage.time = time;
        }
        stage
    }

    /// Something the scene's first layer states about the whole scene.
    pub fn setting(&self, field: Field) -> Option<Value<'p, 'a>> {
        let layer = self.package.layer(0)?;
        layer.field(0, field).map(|raw| Value::new(layer, 0, raw))
    }

    fn layer(&self, entry: u32) -> &'p Layer<'a> {
        self.package.layer(entry as usize).expect("only layers that could be read are in a stack")
    }

    /// The stack of a layer and the layers below it.
    fn stack(&mut self, entry: usize) -> u32 {
        if let Some(stack) = self.stack_of.get(&entry) {
            return *stack;
        }
        let (mut layers, mut gaps) = (Vec::new(), Vec::new());
        self.add_layers(entry, &mut layers, &mut gaps, 0);
        self.stacks.push(layers);
        self.gaps.push(gaps);
        let stack = self.stacks.len() as u32 - 1;
        self.stack_of.insert(entry, stack);
        stack
    }

    fn add_layers(&self, entry: usize, layers: &mut Vec<u32>, gaps: &mut Vec<String>, depth: u16) {
        let Some(layer) = self.package.layer(entry).filter(|_| depth < DEEPEST && !layers.contains(&(entry as u32))) else {
            return;
        };
        layers.push(entry as u32);
        for file in layer.field(0, Field::SubLayers).and_then(|raw| layer.words(raw)).unwrap_or_default() {
            match self.package.find(entry, &file) {
                Ok(below) => self.add_layers(below, layers, gaps, depth + 1),
                Err(name) if !name.is_empty() && !gaps.contains(&name) => gaps.push(name),
                Err(_) => {}
            }
        }
    }

    /// Layers of the scene itself that are not there.
    pub fn missing_layers(&self) -> &[String] {
        &self.gaps[0]
    }

    /// All files that prims refer to and that are not there.
    pub fn all_missing(&self) -> impl Iterator<Item = &String> {
        self.prims.iter().flat_map(|prim| &prim.missing)
    }

    fn root_site(&self, stack: u32) -> Site {
        let mut site = Site::new(stack);
        self.stacks[stack as usize].iter().for_each(|layer| site.push((*layer, 0)));
        site
    }

    pub fn name(&self, prim: u32) -> Cow<'p, str> {
        let (layer, spec) = self.prims[prim as usize].spec;
        let layer = self.layer(layer);
        String::from_utf8_lossy(layer.name(layer.prim(spec).name))
    }

    pub fn path(&self, prim: u32) -> String {
        let mut names = Vec::new();
        let mut at = prim;
        while at != 0 {
            names.push(self.name(at));
            at = self.prims[at as usize].parent;
        }
        names.iter().rev().fold(String::new(), |path, name| path + "/" + name)
    }

    pub fn parent(&self, prim: u32) -> Option<u32> {
        Some(self.prims[prim as usize].parent).filter(|p| *p != NONE)
    }

    pub fn missing(&self, prim: u32) -> &[String] {
        &self.prims[prim as usize].missing
    }

    /// The prims below one, in order.
    pub fn children(&mut self, prim: u32) -> Rc<[u32]> {
        let parent = &self.prims[prim as usize];
        if let Some(children) = &parent.children {
            return children.clone();
        }
        let depth = parent.depth + 1;
        let shared = self.is_instance(prim);
        let parent = &self.prims[prim as usize];
        let sites = &parent.sites;
        // Per child its name and where it is, weak to strong: the weakest
        // layer gives the order.
        let mut found: Vec<(&'p [u8], Vec<(usize, Spec)>)> = Vec::new();
        let mut place: HashMap<&'p [u8], usize> = HashMap::new();
        let alone = sites.len() == 1 && sites[0].more.is_empty();
        for (i, site) in sites.iter().enumerate().rev() {
            if shared && site.level == 0 {
                continue; // an instance has only what it brings in
            }
            for (entry, spec) in site.specs().rev() {
                let layer = self.layer(entry);
                for child in layer.children(spec).iter().filter(|c| layer.prim(**c).set.is_none()) {
                    let name = layer.name(layer.prim(*child).name);
                    let at = if alone { found.len() } else { *place.entry(name).or_insert(found.len()) };
                    if at == found.len() {
                        found.push((name, Vec::new()));
                    }
                    found[at].1.push((i, (entry, *child)));
                }
            }
        }
        if depth > DEEPEST {
            self.trouble.endless |= !found.is_empty();
            found.clear();
        }
        let empty: Vec<Site> = self.prims[prim as usize].sites.iter().map(Site::like).collect();
        let mut children = Vec::with_capacity(found.len());
        for (_, places) in found {
            let mut sites = empty.clone();
            for (site, spec) in places.iter().rev() {
                sites[*site].push(*spec);
            }
            prune(&mut sites);
            let Some((_, spec)) = places.last().copied() else {
                continue;
            };
            let mut missing = Vec::new();
            self.expand(&mut sites, depth, &mut missing);
            children.push(self.prims.len() as u32);
            self.prims.push(Prim { spec, parent: prim, depth, sites, children: None, missing });
        }
        let children: Rc<[u32]> = children.into();
        self.prims[prim as usize].children = Some(children.clone());
        children
    }

    /// Brings in everything the sites of a prim refer to.
    fn expand(&mut self, sites: &mut Vec<Site>, depth: u16, missing: &mut Vec<String>) {
        loop {
            while let Some(i) = sites.iter().position(|site| !site.done) {
                sites[i].done = true;
                if sites[i].specs().any(|(entry, spec)| self.layer(entry).has_arcs(spec)) {
                    self.add_arcs(sites, i, depth, missing);
                }
            }
            if !self.add_variant(sites, depth) {
                return;
            }
        }
    }

    /// The list that the layers of a site together state.
    fn listed<T: PartialEq>(&self, site: &Site, field: Field, read: impl Fn(&'p Layer<'a>, Spec, Raw) -> ListOp<T>) -> Vec<T> {
        let mut list = Vec::new();
        for (entry, spec) in site.specs().rev() {
            let layer = self.layer(entry);
            layer.statements(spec, field).for_each(|raw| read(layer, (entry, spec), raw).apply(&mut list));
        }
        list
    }

    fn add_arcs(&mut self, sites: &mut Vec<Site>, i: usize, depth: u16, missing: &mut Vec<String>) {
        let site = sites[i].clone();
        let package = self.package;
        let paths = |layer: &'p Layer<'a>, (_, spec): Spec, raw| layer.paths(spec, raw).map(|path| Some((Place::Here, path)));
        let files = |layer: &'p Layer<'a>, (entry, _): Spec, raw| {
            layer.references(raw).map(|Reference { file, prim }| {
                let place = match file.as_str() {
                    "" if prim.is_empty() => return None,
                    "" => Place::Here,
                    _ => package.find(entry as usize, &file).map_or_else(Place::Missing, Place::File),
                };
                Some((place, prim))
            })
        };
        let arcs = [
            (Arc::Inherit, self.listed(&site, Field::Inherits, paths)),
            (Arc::Reference, self.listed(&site, Field::References, files)),
            (Arc::Payload, self.listed(&site, Field::Payload, files)),
            (Arc::Specialize, self.listed(&site, Field::Specializes, paths)),
        ];
        let mut classes = Vec::new();
        for (arc, targets) in arcs {
            for (place, mut path) in targets {
                let stack = match place {
                    Place::Here => site.stack,
                    Place::File(entry) if self.package.layer(entry).is_some() => {
                        if path.is_empty() {
                            let layer = self.layer(entry as u32);
                            match layer.field(0, Field::DefaultPrim).and_then(|raw| layer.word(raw)) {
                                Some(name) => path = format!("/{}", name.trim_start_matches('/')),
                                None => continue,
                            }
                        }
                        let stack = self.stack(entry);
                        for file in &self.gaps[stack as usize] {
                            if !missing.contains(file) {
                                missing.push(file.clone());
                            }
                        }
                        stack
                    }
                    Place::File(_) => continue,
                    Place::Missing(file) => {
                        if file.ends_with(".mtlx") {
                            self.trouble.material_files = true;
                        } else if !file.is_empty() && !missing.contains(&file) {
                            missing.push(file);
                        }
                        continue;
                    }
                };
                if arc == Arc::Inherit {
                    classes.push(path.clone());
                }
                self.bring(sites, i, arc, stack, path, depth);
            }
        }
        // What the files above say about a class holds as well.
        for class in classes {
            let (mut at, mut path) = (i, class);
            while let Some(above) = parent_of(sites, at) {
                if let Some(map) = self.maps.get(sites[at].map as usize).filter(|_| sites[at].map != sites[above].map) {
                    path = move_path(&path, &map.source, &map.target).unwrap_or(path);
                }
                let stack = sites[above].stack;
                if stack != sites[at].stack {
                    self.bring(sites, above, Arc::Inherit, stack, path.clone(), depth);
                    // It came in behind `above` and so may have moved `at`, which is done with.
                }
                at = above;
            }
        }
    }

    fn site_path(&self, site: &Site) -> Option<String> {
        site.first.map(|(entry, spec)| self.layer(entry).path(spec))
    }

    /// Adds the prim at a path of a layer stack below site `i`.
    fn bring(&mut self, sites: &mut Vec<Site>, i: usize, arc: Arc, stack: u32, path: String, depth: u16) {
        self.arcs += 1;
        if self.arcs > MOST_ARCS || sites.len() > MOST_SITES {
            self.trouble.endless = true;
            return;
        }
        // A prim cannot bring in itself, nor what holds it or is in it.
        let own = self.site_path(&sites[i]);
        if stack == sites[i].stack && own.as_ref().is_some_and(|own| within(own, &path) || within(&path, own)) {
            return;
        }
        let known = |site: &Site| {
            site.stack == stack
                && (self.maps.get(site.map as usize).is_some_and(|map| map.source == path) || self.site_path(site).is_some_and(|p| p == path))
        };
        let mut at = Some(i);
        while let Some(site) = at {
            if known(&sites[site]) {
                return;
            }
            at = parent_of(sites, site);
        }
        if matches!(arc, Arc::Specialize | Arc::Inherit) && sites.iter().any(known) {
            return;
        }
        let first_map = self.maps.len();
        let mut found = self.locate(stack, &path);
        if found.is_empty() {
            return;
        }
        let map = self.maps.len() as u32;
        self.maps[first_map..].iter_mut().filter(|m| m.parent == NONE).for_each(|m| m.parent = map);
        // In the same file, paths outside what is brought in lead to the same prims.
        let open = stack == sites[i].stack;
        self.maps.push(Map { source: path, target: own.unwrap_or_default(), parent: sites[i].map, open });
        // What is specialized is weaker than everything else.
        let (level, at) = if arc == Arc::Specialize { (1, sites.len()) } else { (sites[i].level + 1, place_for(sites, i, arc, depth)) };
        for site in &mut found {
            site.level += level;
            if site.map == NONE {
                site.map = map;
            }
        }
        (found[0].arc, found[0].depth) = (arc, depth);
        sites.splice(at..at, found);
    }

    /// The sites of a prim of a layer stack, with what the prims above it bring in.
    fn locate(&mut self, stack: u32, path: &str) -> Vec<Site> {
        let mut site = Site::new(stack);
        let mut plain = true;
        for entry in &self.stacks[stack as usize] {
            let layer = self.layer(*entry);
            let mut at = 0;
            let found = steps(path).all(|name| {
                plain &= at == 0 || !(layer.has_arcs(at) || layer.children(at).iter().any(|c| layer.prim(*c).set.is_some()));
                layer.child(at, name.as_bytes()).map(|child| at = child).is_some()
            });
            // The way may end at a prim that has the rest from elsewhere.
            plain &= found || at == 0 || !(layer.has_arcs(at) || layer.children(at).iter().any(|c| layer.prim(*c).set.is_some()));
            if found && at != 0 {
                site.push((*entry, at));
            }
        }
        if plain || self.nested >= MOST_NESTED {
            return if site.first.is_some() { vec![site] } else { Vec::new() };
        }
        self.nested += 1;
        let mut sites = vec![self.root_site(stack)];
        let mut names = steps(path).zip(1u16..).peekable();
        while let Some((name, depth)) = names.next() {
            for site in &mut sites {
                let mut child = site.like();
                for (entry, spec) in site.specs() {
                    if let Some(found) = self.layer(entry).child(spec, name.as_bytes()) {
                        child.push((entry, found));
                    }
                }
                *site = child;
            }
            prune(&mut sites);
            if names.peek().is_some() {
                self.expand(&mut sites, depth, &mut Vec::new());
            }
        }
        self.nested -= 1;
        sites
    }

    /// Brings in the chosen variant of one set that is still open.
    fn add_variant(&mut self, sites: &mut Vec<Site>, depth: u16) -> bool {
        let open = sites.iter().enumerate().find_map(|(i, site)| {
            let set = site.specs().find_map(|(entry, spec)| {
                let layer = self.layer(entry);
                let sets = layer.children(spec).iter().filter_map(|c| layer.prim(*c).set);
                let mut sets = sets.map(|set| String::from_utf8_lossy(layer.name(set)));
                sets.find(|set| !site.sets.iter().any(|s| s == set))
            })?;
            Some((i, set.into_owned()))
        });
        let Some((i, set)) = open else {
            return false;
        };
        let chosen = sites.iter().flat_map(Site::specs).find_map(|(entry, spec)| {
            let layer = self.layer(entry);
            let all = layer.selections(layer.field(spec, Field::VariantSelection)?);
            all.into_iter().find(|(name, _)| *name == set).map(|(_, chosen)| chosen)
        });
        let chosen = chosen.filter(|c| !c.is_empty());
        self.trouble.no_choice |= chosen.is_none();
        let mut variant = sites[i].like();
        variant.level += 1;
        (variant.arc, variant.depth) = (Arc::Variant, depth);
        let mut name = chosen.map(|c| c.into_bytes());
        for (entry, spec) in sites[i].specs() {
            let layer = self.layer(entry);
            for child in layer.children(spec) {
                let prim = layer.prim(*child);
                if prim.set.is_some_and(|s| layer.name(s) == set.as_bytes()) {
                    if name.is_none() && self.lenient {
                        name = Some(layer.name(prim.name).to_vec());
                    }
                    if name.as_deref() == Some(layer.name(prim.name)) {
                        variant.push((entry, *child));
                    }
                }
            }
        }
        sites[i].sets.push(set);
        if variant.first.is_some() {
            let at = place_for(sites, i, Arc::Variant, depth);
            sites.insert(at, variant);
        }
        true
    }

    fn specs(&self, prim: u32) -> impl DoubleEndedIterator<Item = (u32, Spec)> + '_ {
        self.prims[prim as usize].sites.iter().flat_map(|site| site.specs().map(|spec| (site.map, spec)))
    }

    /// The strongest thing the layers state about a prim.
    pub fn field(&self, prim: u32, field: Field) -> Option<Value<'p, 'a>> {
        self.specs(prim).find_map(|(_, (entry, spec))| {
            let layer = self.layer(entry);
            layer.field(spec, field).map(|raw| Value::new(layer, entry, raw))
        })
    }

    pub fn type_name(&self, prim: u32) -> Cow<'p, str> {
        self.specs(prim)
            .find_map(|(_, (entry, spec))| {
                let layer = self.layer(entry);
                layer.word(layer.field(spec, Field::TypeName)?).filter(|name| !name.is_empty())
            })
            .unwrap_or_default()
    }

    /// Whether a prim is something in the scene, and not just a name. What is
    /// missing may tell its type.
    pub fn is_thing(&self, prim: u32) -> bool {
        let may_miss = || self.lenient || !self.missing_layers().is_empty() || !self.prims[prim as usize].missing.is_empty();
        !self.type_name(prim).is_empty() || may_miss()
    }

    /// Whether a prim can have a place of its own.
    pub fn can_move(&self, prim: u32) -> bool {
        self.type_name(prim) != "Scope" && self.is_thing(prim)
    }

    /// Whether a prim only adds to one that is not in the scene.
    pub fn is_addition(&self, prim: u32) -> bool {
        self.specs(prim).all(|(_, (entry, spec))| self.layer(entry).specifier(spec) == Specifier::Over)
    }

    /// Whether a prim is there for itself, and not just a model for others or
    /// an addition to something that does not exist.
    pub fn is_shown(&self, prim: u32) -> bool {
        let specifiers = self.specs(prim).map(|(_, (entry, spec))| self.layer(entry).specifier(spec));
        let defined = specifiers.into_iter().find(|s| *s != Specifier::Over) == Some(Specifier::Def);
        (defined || self.lenient) && self.is_active(prim)
    }

    pub fn is_active(&self, prim: u32) -> bool {
        self.field(prim, Field::Active).and_then(|v| v.truth()) != Some(false)
    }

    /// Whether a prim is one of many copies, whose insides are all the same.
    pub fn is_instance(&self, prim: u32) -> bool {
        self.prims[prim as usize].sites.len() > 1 && self.field(prim, Field::Instanceable).and_then(|v| v.truth()) == Some(true)
    }

    /// Where the insides of an instance come from.
    pub fn insides(&self, prim: u32) -> Vec<Spec> {
        self.prims[prim as usize].sites.iter().filter(|site| site.level > 0).flat_map(Site::specs).collect()
    }

    /// The value of an attribute at the scene's first moment.
    pub fn value(&self, prim: u32, name: &str) -> Option<Value<'p, 'a>> {
        for (_, (entry, spec)) in self.specs(prim) {
            let layer = self.layer(entry);
            if !layer.has_property(spec, name.as_bytes()) {
                continue;
            }
            let samples = layer.property(spec, name.as_bytes(), Field::TimeSamples).and_then(|s| layer.sample(s, self.time));
            let value = samples.or_else(|| layer.property(spec, name.as_bytes(), Field::Default).map(|raw| (raw, None)));
            // Changes to arrays are rare and not read.
            if let Some((raw, next)) = value.filter(|(raw, _)| !layer.is_edit(*raw)) {
                let next = next.filter(|(raw, _)| !layer.is_edit(*raw) && !layer.is_blocked(*raw));
                return (!layer.is_blocked(raw)).then_some(Value { next, ..Value::new(layer, entry, raw) });
            }
        }
        None
    }

    /// Whether an attribute changes over time.
    pub fn moves(&self, prim: u32, name: &str) -> bool {
        self.specs(prim).any(|(_, (entry, spec))| self.layer(entry).property(spec, name.as_bytes(), Field::TimeSamples).is_some())
    }

    /// Something stated about a property, such as how its values spread.
    pub fn about(&self, prim: u32, name: &str, field: Field) -> Option<Cow<'p, str>> {
        self.specs(prim).find_map(|(_, (entry, spec))| {
            let layer = self.layer(entry);
            layer.word(layer.property(spec, name.as_bytes(), field)?)
        })
    }

    /// Like [`Stage::about`], for a number.
    pub fn number_about(&self, prim: u32, name: &str, field: Field) -> Option<f64> {
        self.specs(prim).find_map(|(_, (entry, spec))| {
            let layer = self.layer(entry);
            layer.number(layer.property(spec, name.as_bytes(), field)?)
        })
    }

    /// The paths a relationship or connection leads to, in the whole scene.
    pub fn paths(&self, prim: u32, name: &str, field: Field) -> Vec<String> {
        let mut list = Vec::new();
        for (map, (entry, spec)) in self.specs(prim).rev() {
            for change in self.layer(entry).property_paths(spec, name.as_bytes(), field) {
                change.map(|path| self.in_scene(path, map)).apply(&mut list);
            }
        }
        list
    }

    /// Whether a relationship is stated at all.
    pub fn has_property(&self, prim: u32, name: &str) -> bool {
        self.specs(prim).any(|(_, (entry, spec))| self.layer(entry).has_property(spec, name.as_bytes()))
    }

    /// Whether a prim has a property whose name starts in some way.
    pub fn has_property_like(&self, prim: u32, start: &str) -> bool {
        self.specs(prim).any(|(_, (entry, spec))| {
            let layer = self.layer(entry);
            layer.properties(spec).iter().any(|p| layer.name(p.name).starts_with(start.as_bytes()))
        })
    }

    /// The copies a point instancer leaves out.
    pub fn inactive_ids(&self, prim: u32) -> Vec<i32> {
        let mut list = Vec::new();
        for (_, (entry, spec)) in self.specs(prim).rev() {
            let layer = self.layer(entry);
            layer.statements(spec, Field::InactiveIds).for_each(|raw| layer.numbered(raw).apply(&mut list));
        }
        list
    }

    /// The names of all properties that start in some way.
    pub fn property_names(&self, prim: u32, start: &str) -> Vec<String> {
        let mut names = Vec::new();
        for (_, (entry, spec)) in self.specs(prim) {
            let layer = self.layer(entry);
            for property in layer.properties(spec) {
                let name = layer.name(property.name);
                if name.starts_with(start.as_bytes()) && !names.iter().any(|n: &String| n.as_bytes() == name) {
                    names.push(String::from_utf8_lossy(name).into_owned());
                }
            }
        }
        names
    }

    /// A path of a site as the whole scene knows it. `None` if it leads out of
    /// what was brought in.
    fn in_scene(&self, mut path: String, mut map: u32) -> Option<String> {
        while let Some(step) = self.maps.get(map as usize) {
            path = match move_path(&path, &step.source, &step.target) {
                Some(path) => path,
                None if step.open => path,
                None => return None,
            };
            map = step.parent;
        }
        Some(path)
    }

    /// The prim at a path of the scene.
    pub fn prim_at(&mut self, path: &str) -> Option<u32> {
        let mut at = 0;
        for name in steps(path) {
            let children = self.children(at);
            at = children.iter().copied().find(|child| self.name(*child) == name)?;
        }
        Some(at)
    }
}

/// Moves a path from below one prim to below another.
fn move_path(path: &str, from: &str, to: &str) -> Option<String> {
    let rest = path.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with(['/', '.']))?;
    Some(format!("{to}{rest}"))
}

/// The site that brought one in.
fn parent_of(sites: &[Site], i: usize) -> Option<usize> {
    sites[..i].iter().rposition(|site| site.level < sites[i].level)
}

/// Where something that site `i` brings in belongs: by its kind, and what is
/// stated deeper in the scene first.
fn place_for(sites: &[Site], i: usize, arc: Arc, depth: u16) -> usize {
    let level = sites[i].level;
    let mut at = i + 1;
    while at < sites.len() && sites[at].level > level {
        let other = &sites[at];
        if other.level == level + 1 && (other.arc, u16::MAX - other.depth) > (arc, u16::MAX - depth) {
            break;
        }
        at += 1;
    }
    at
}

/// Removes sites that do not have the prim, unless they brought in one that has.
fn prune(sites: &mut Vec<Site>) {
    let mut below = 0;
    let mut keep: Vec<bool> = sites
        .iter()
        .rev()
        .map(|site| {
            let keep = site.first.is_some() || below > site.level;
            if keep {
                below = site.level;
            }
            keep
        })
        .collect();
    sites.retain(|_| keep.pop().unwrap_or(true));
}
