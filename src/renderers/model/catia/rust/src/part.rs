//! Puts the bodies of a part under the names that its tree in CATIA has.

use std::collections::HashMap;

use uniview_model::{Node, Scene};

use crate::graph::Graph;
use crate::tree::{Group, Tree};

/// The names of features, and which of them hold others.
#[derive(Default)]
pub struct Names {
    pub part: Option<String>,
    by_id: HashMap<u32, Name>,
}

struct Name {
    text: Option<String>,
    holder: Option<&'static str>,
}

impl Names {
    /// `graph` is one that lists features; a part can have several.
    pub fn add(&mut self, graph: &Graph, ids: impl Iterator<Item = u32>) {
        for id in ids {
            let Some(object) = graph.get(id) else { continue };
            let holder = match object.class {
                crate::PART => {
                    self.part.get_or_insert_with(|| object.name.to_owned());
                    continue;
                }
                "MechanicalTool" | "HybridBody" => Some("Body"),
                "GSMTool" | "Open_body" => Some("Geometrical Set"),
                _ => None,
            };
            let is_own = !object.name.is_empty() && object.name != object.class && object.name != "Open_body";
            let text = graph.text(object, "MMAlias").filter(|text| !text.is_empty()).or(is_own.then_some(object.name));
            self.by_id.entry(id).or_insert_with(|| Name { text: text.map(str::to_owned), holder });
        }
    }
}

/// Adds the bodies to the scene. CATIA keeps no display data of hidden ones.
pub fn add_bodies(scene: &mut Scene, root: u32, tree: Tree, names: &Names) {
    let mut holders = Holders { groups: &tree.groups, names, nodes: HashMap::new(), counts: HashMap::new() };
    let mut bodies: Vec<_> = tree.bodies.into_iter().map(|body| (holders.find(body.group), body)).collect();
    let mut counts = HashMap::new();
    for (holder, _) in &bodies {
        *counts.entry(*holder).or_insert(0) += 1;
    }
    let is_single = bodies.len() == 1;
    let mut numbers = HashMap::new();
    scene.pack_early();
    for (holder, body) in &mut bodies {
        let parent = holder.map_or(root, |holder| holders.node(scene, root, holder));
        // A holder of one body stands for it.
        let is_alone = counts[holder] == 1 && (holder.is_some() || is_single);
        let node = if is_alone {
            parent
        } else {
            let number = numbers.entry(*holder).or_insert(0);
            *number += 1;
            let feature = body.group.filter(|group| Some(*group) != *holder);
            let own = feature.and_then(|group| names.by_id.get(&tree.groups[group].id)).and_then(|name| name.text.clone());
            scene.add_node(Node::new(own.unwrap_or_else(|| format!("Shape {number}")), Some(parent)))
        };
        let mesh = scene.add_mesh(std::mem::take(&mut body.mesh));
        scene.nodes[node as usize].meshes.push(mesh);
        scene.look();
    }
}

/// The groups that the tree in CATIA shows as bodies and sets.
struct Holders<'a> {
    groups: &'a [Group],
    names: &'a Names,
    nodes: HashMap<usize, u32>,
    counts: HashMap<&'static str, u32>,
}

impl Holders<'_> {
    fn kind(&self, group: usize) -> Option<&'static str> {
        self.names.by_id.get(&self.groups[group].id)?.holder
    }

    /// The innermost holder that `group` is, or is in.
    fn find(&self, group: Option<usize>) -> Option<usize> {
        std::iter::successors(group, |group| self.groups[*group].parent).find(|group| self.kind(*group).is_some())
    }

    fn node(&mut self, scene: &mut Scene, root: u32, holder: usize) -> u32 {
        // The holders around it that have no line in the tree yet.
        let mut chain = vec![holder];
        while let Some(outer) = self.find(self.groups[chain[chain.len() - 1]].parent) {
            chain.push(outer);
        }
        let mut parent = root;
        for group in chain.iter().rev() {
            parent = match self.nodes.get(group) {
                Some(node) => *node,
                None => {
                    let node = scene.add_node(Node::new(self.title(*group), Some(parent)));
                    self.nodes.insert(*group, node);
                    node
                }
            };
        }
        parent
    }

    fn title(&mut self, holder: usize) -> String {
        let name = &self.names.by_id[&self.groups[holder].id];
        let kind = name.holder.unwrap_or_default();
        let count = self.counts.entry(kind).or_insert(0);
        *count += 1;
        match &name.text {
            Some(text) => text.clone(),
            // CATIA gives the first body this name by itself.
            None if kind == "Body" && *count == 1 => "PartBody".to_owned(),
            None => format!("{kind}.{count}"),
        }
    }
}
