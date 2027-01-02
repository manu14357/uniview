//! Puts a design together: its parts, where they are, and their meshes.

use std::borrow::Cow;
use std::collections::HashMap;

use uniview_brep::largest_first;
use uniview_model::{Mesh, Node, Placement, Scene, IDENTITY};

use crate::document::{compose, inverse, Bodies, Document};
use crate::{links, zip};

/// Parts in parts; a file that goes deeper leads in circles.
const DEEPEST: usize = 48;
/// More lines than that no tree can show.
const MOST_NODES: usize = 200_000;

/// What a node shows: a body, by the numbers of its document and its record.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Body {
    document: usize,
    record: u64,
    is_mesh: bool,
}

/// A design file of an archive.
struct Member<'a> {
    name: String,
    data: Cow<'a, [u8]>,
}

/// A document on the way to a part.
struct Step {
    document: usize,
    /// Where the document is in the model.
    place: Placement,
    /// The occurrences that lead on from its root.
    chain: Vec<u64>,
}

struct Builder<'m> {
    members: &'m [Member<'m>],
    documents: Vec<Document<'m>>,
    /// For each member the number of its document, once that is open.
    open: HashMap<usize, Option<usize>>,
    scene: Scene,
    shown: Vec<(u32, Body)>,
    low: [f64; 3],
    high: [f64; 3],
    cut: bool,
}

const NOT_FUSION: &str = "This is not a Fusion design, or it is damaged.";

/// Opens a design, or an archive of designs that link to each other.
pub fn read(bytes: &[u8]) -> Result<Scene, &'static str> {
    let entries = zip::entries(bytes).ok_or(NOT_FUSION)?;
    let mut members = Vec::new();
    let mut root = 0;
    if entries.iter().any(|entry| entry.file() == "MetaStream.dat") {
        members.push(Member { name: String::new(), data: bytes.into() });
    } else {
        let manifest = entries.iter().find(|entry| entry.file() == "Manifest.json").and_then(zip::Entry::read);
        let wanted = manifest.and_then(|data| links::root(&data));
        for entry in entries.iter().filter(|entry| entry.has_extension("f3d")) {
            if wanted.as_deref() == Some(entry.file()) {
                root = members.len();
            }
            members.push(Member { name: entry.file().to_owned(), data: entry.read().ok_or(NOT_FUSION)? });
        }
    }
    let mut builder = Builder {
        members: &members,
        documents: Vec::new(),
        open: HashMap::new(),
        scene: Scene { version: "Fusion".to_owned(), ..Scene::default() },
        shown: Vec::new(),
        low: [f64::MAX; 3],
        high: [f64::MIN; 3],
        cut: false,
    };
    let first = builder.document(root).ok_or(NOT_FUSION)?;
    let document = &builder.documents[first];
    builder.scene.y_up = document.design.y_up;
    let (name, component) = (document.links.name.clone(), document.design.root);
    let mut path = vec![Step { document: first, place: IDENTITY, chain: Vec::new() }];
    builder.component(&mut path, component, None, name, None);
    builder.mesh()
}

impl<'m> Builder<'m> {
    fn document(&mut self, member: usize) -> Option<usize> {
        if let Some(known) = self.open.get(&member) {
            return *known;
        }
        let data: &'m [u8] = &self.members.get(member)?.data;
        let number = zip::entries(data).and_then(Document::open).map(|document| {
            self.documents.push(document);
            self.documents.len() - 1
        });
        self.open.insert(member, number);
        number
    }

    /// Asks each document on the way, from the outside in, about a part. The
    /// outer ones know it by the occurrences that lead through them.
    fn ask<T>(&self, path: &[Step], about: impl Fn(&Document, &[u64]) -> Option<T>) -> Option<(T, Placement)> {
        path.iter().enumerate().find_map(|(i, step)| {
            let chain: Vec<u64> = path[i..].iter().flat_map(|step| step.chain.iter().copied()).collect();
            about(&self.documents[step.document], &chain).map(|found| (found, step.place))
        })
    }

    /// Adds a component and what is in it. `above` is the node it is part of,
    /// where that is, and where the component is.
    /// `color` is one that an occurrence on the way gave to all in it.
    fn component(&mut self, path: &mut Vec<Step>, component: u64, above: Option<(u32, Placement, Placement)>, name: Option<String>, color: Option<[u8; 4]>) {
        let Some(number) = path.last().map(|step| step.document) else { return };
        let Some(found) = self.documents[number].design.components.get(&component).cloned() else { return };
        let place = above.map_or(IDENTITY, |above| above.2);
        let mut node = Node::new(name.unwrap_or(found.name), above.map(|above| above.0));
        if let Some((_, outer, _)) = above {
            node.placement = inverse(&outer).map_or(place, |back| compose(&back, &place));
            node.visible = self.ask(path, |document, chain| document.design.hidden.contains(chain).then_some(())).is_none();
        }
        let color = self.ask(path, |document, chain| document.color(document.design.looks.get(chain))).map(|found| found.0).or(color);
        let here = self.scene.add_node(node);
        let bodies = found.bodies.iter().map(|record| Body { document: number, record: *record, is_mesh: false });
        let meshes = found.meshes.iter().map(|record| Body { document: number, record: *record, is_mesh: true });
        let alone = found.bodies.len() + found.meshes.len() == 1 && found.occurrences.is_empty();
        for (i, body) in bodies.chain(meshes).enumerate() {
            let design = &self.documents[number].design;
            let (name, hidden, own) = if body.is_mesh {
                design.meshes.get(&body.record).map(|mesh| (mesh.name.clone(), false, mesh.look.as_ref()))
            } else {
                design.bodies.get(&body.record).map(|body| (body.name.clone(), body.hidden, body.look.as_ref().filter(|_| body.faces.is_empty())))
            }
            .unwrap_or_default();
            // A look of the body itself counts more than one of the occurrence.
            let color = color.filter(|_| own.is_none_or(|own| own.of_material()));
            self.grow(body, &place);
            let mut target = here;
            if !alone || hidden {
                let name = if name.is_empty() { format!("Body {}", i + 1) } else { name };
                target = self.scene.add_node(Node { visible: !hidden, ..Node::new(name, Some(here)) });
            }
            if color.is_some() {
                self.scene.nodes[target as usize].color = color;
            }
            self.shown.push((target, body));
        }
        for record in found.occurrences {
            self.occurrence(path, record, here, &place, color);
        }
    }

    fn occurrence(&mut self, path: &mut Vec<Step>, record: u64, above: u32, outer: &Placement, color: Option<[u8; 4]>) {
        if path.iter().map(|step| step.chain.len()).sum::<usize>() >= DEEPEST || self.scene.nodes.len() > MOST_NODES {
            self.cut = true;
            return;
        }
        let Some(number) = path.last().map(|step| step.document) else { return };
        let Some(found) = self.documents[number].design.occurrences.get(&record).cloned() else { return };
        path.last_mut().expect("just looked at").chain.push(record);
        // A part that was moved has its place in a record of its own.
        let pose = self.ask(path, |document, chain| document.design.poses.get(chain).copied());
        let place = pose.map_or_else(|| compose(outer, &found.placement), |(pose, start)| compose(&start, &pose));
        match &found.document {
            None => self.component(path, found.component, Some((above, *outer, place)), None, color),
            Some(link) => self.linked(path, link, Some((above, *outer, place)), color),
        }
        path.last_mut().expect("as many are taken off as put on").chain.pop();
    }

    /// Adds a part that is another design.
    fn linked(&mut self, path: &mut Vec<Step>, link: &str, above: Option<(u32, Placement, Placement)>, color: Option<[u8; 4]>) {
        let Some((node, outer, place)) = above else { return };
        let Some(number) = path.last().map(|step| step.document) else { return };
        let target = self.documents[number].links.links.iter().find(|one| one.0 == link).cloned();
        let (file, name) = target.map_or((None, None), |(_, file, name)| (Some(file), Some(name).filter(|name| !name.is_empty())));
        let member = self.members.iter().position(|member| file.as_ref() == Some(&member.name));
        if let Some(inner) = member.and_then(|member| self.document(member)) {
            let component = self.documents[inner].design.root;
            path.push(Step { document: inner, place, chain: Vec::new() });
            self.component(path, component, above, name, color);
            path.pop();
        } else {
            let name = name.unwrap_or_else(|| "Linked design".to_owned());
            let placement = inverse(&outer).map_or(place, |back| compose(&back, &place));
            self.scene.add_node(Node { placement, missing: Some(format!("{name}.f3d")), ..Node::new(name, Some(node)) });
        }
    }

    /// Makes the box around the model larger by a body.
    fn grow(&mut self, body: Body, place: &Placement) {
        let Some(ends) = self.documents[body.document].ends(body.record).filter(|_| !body.is_mesh) else { return };
        for corner in 0..8 {
            let p = [0, 1, 2].map(|k| ends[corner >> k & 1][k]);
            for (k, row) in place.iter().enumerate() {
                let at = row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3];
                self.low[k] = self.low[k].min(at);
                self.high[k] = self.high[k].max(at);
            }
        }
    }

    /// Meshes each body once and gives the meshes to the nodes.
    fn mesh(self) -> Result<Scene, &'static str> {
        let size = [0, 1, 2].map(|k| (self.high[k] - self.low[k]).max(0.0));
        let whole = (size[0] * size[0] + size[1] * size[1] + size[2] * size[2]).sqrt();
        let Self { mut documents, mut scene, shown, cut, .. } = self;
        let mut uses: HashMap<Body, Vec<u32>> = HashMap::new();
        for (node, body) in &shown {
            uses.entry(*body).or_default().push(*node);
        }
        scene.pack_early();
        let mut show = |body: Body, mesh: Mesh| {
            let nodes = uses.remove(&body).unwrap_or_default();
            if !nodes.is_empty() {
                let mesh = scene.add_mesh(mesh);
                nodes.iter().for_each(|node| scene.nodes[*node as usize].meshes.push(mesh));
                scene.look();
            }
        };
        documents.iter_mut().for_each(Document::paint);
        let mut files = Vec::new();
        for (number, document) in documents.iter().enumerate() {
            let mut records: Vec<u64> = shown.iter().filter(|(_, body)| body.document == number && !body.is_mesh).map(|(_, body)| body.record).collect();
            records.sort_unstable();
            records.dedup();
            files.extend(document.files(&records, whole).into_iter().map(|file| (number, file)));
        }
        // The largest bodies of all files first: the model soon looks like the whole.
        let bodies: Vec<_> = files.iter().enumerate().flat_map(|(file, (_, found))| (0..found.bodies.len()).map(move |body| (file, body))).collect();
        let sizes: Vec<f64> = bodies.iter().map(|(file, body)| files[*file].1.bodies[*body].1 * files[*file].1.unit).collect();
        for (file, body) in largest_first(&sizes).into_iter().map(|i| bodies[i]) {
            let (document, Bodies { meshing, bodies, .. }) = &mut files[file];
            let (number, size, records) = &bodies[body];
            let mesh = meshing.body(*number, *size);
            for record in records {
                show(Body { document: *document, record: *record, is_mesh: false }, mesh.clone());
            }
        }
        let faces: usize = files.iter().map(|(_, file)| file.meshing.faces).sum();
        let missing: usize = files.iter().map(|(_, file)| file.meshing.missing).sum();
        for (_, body) in shown.iter().filter(|(_, body)| body.is_mesh) {
            if let Some(mesh) = documents[body.document].mesh_body(body.record) {
                show(*body, mesh);
            }
        }
        let lost: usize = uses.values().map(Vec::len).sum();
        let mut notes = Vec::new();
        if missing > 0 {
            notes.push(format!("{missing} of {faces} surfaces could not be drawn."));
        }
        if lost == 1 {
            notes.push("The shape of one body could not be read.".to_owned());
        } else if lost > 1 {
            notes.push(format!("The shapes of {lost} bodies could not be read."));
        }
        if cut {
            notes.push("The design has more parts in parts than can be shown; some are left out.".to_owned());
        }
        scene.notes = notes;
        if !(0..scene.mesh_count() as u32).any(|mesh| scene.shows(mesh)) && scene.nodes.iter().all(|node| node.missing.is_none()) {
            return Err(if faces > 0 { "None of the surfaces in this Fusion design could be drawn." } else { "This Fusion design holds no bodies, only things like sketches." });
        }
        Ok(scene)
    }
}
