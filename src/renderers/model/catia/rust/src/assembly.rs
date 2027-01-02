//! The components of an assembly (`.CATProduct`): names, places and files.

use std::collections::HashMap;

use uniview_model::{Node, Placement, Scene, IDENTITY};

use crate::bytes::{find_all, to_text, Reader};
use crate::graph::{Graph, Object, Token};
use crate::inline::Objects;

/// Components stored in components, not in files of their own.
const MAX_DEPTH: usize = 32;
/// Far more than an honest file has, but a damaged one can repeat itself.
const MAX_NODES: usize = 200_000;

#[derive(Default)]
pub struct Files {
    /// By the identity of the document.
    by_document: HashMap<[u8; 16], String>,
    /// Those with a shape, also where the document is not stated.
    with_shape: Vec<String>,
}

impl Files {
    pub fn read(properties: &[u8]) -> Self {
        // The entries are written as runs of two fixed bytes and one of the entry.
        const STEP: &[u8] = &[0x3b, 0x01];
        const WITH_SHAPE: [&str; 3] = ["catpart", "catproduct", "cgr"];
        let mut files = Self::default();
        let mut end = 0;
        for start in find_all(properties, STEP) {
            if start < end {
                continue;
            }
            let steps = properties[start..].chunks_exact(STEP.len() + 1);
            let entry: Vec<u8> = steps.map_while(|step| step.strip_prefix(STEP)).map(|byte| byte[0]).collect();
            end = start + entry.len() * 3;
            let Some(name) = read_file(&entry) else { continue };
            if name.rsplit_once('.').is_some_and(|(_, ending)| WITH_SHAPE.iter().any(|one| ending.eq_ignore_ascii_case(one))) {
                files.with_shape.push(name.clone());
            }
            if let Some(document) = entry.strip_prefix(&[0x11, 0x03]).and_then(<[u8]>::first_chunk) {
                files.by_document.insert(*document, name);
            }
        }
        files
    }

    /// The file with this name, whatever its ending.
    fn named(&self, name: &str) -> Option<&String> {
        self.with_shape.iter().find(|file| stem(file).eq_ignore_ascii_case(name))
    }
}

fn read_file(entry: &[u8]) -> Option<String> {
    const FILE: &[u8] = b"\x04File";
    let mut reader = Reader::new(entry, find_all(entry, FILE).next()? + FILE.len());
    let kind = reader.byte()?;
    reader.take(usize::from(kind))?;
    let length = u16::from_le_bytes(reader.bytes()?);
    let path = reader.take(usize::from(length))?;
    // The folders are those of the computer that has saved the assembly.
    let name = path.rsplit(|byte| matches!(byte, b'\\' | b'/')).next()?;
    Some(to_text(name))
}

pub struct Assembly<'a> {
    graph: &'a Graph<'a>,
    files: Files,
    /// Components whose file is not known.
    pub unknown: usize,
    pub is_cut: bool,
}

impl<'a> Assembly<'a> {
    pub fn new(graph: &'a Graph<'a>, files: Files) -> Self {
        Self { graph, files, unknown: 0, is_cut: false }
    }

    /// The assembly itself; later objects of this kind are its components.
    pub fn root(&self) -> Option<&'a Object<'a>> {
        let mut objects = self.graph.objects().iter();
        let with_number = objects.clone().find(|object| self.graph.value(object, "_PartNumber").is_some());
        with_number.or_else(|| objects.find(|object| object.class == "ASMPRODUCT"))
    }

    pub fn name(&self, root: &Object<'a>) -> Option<&'a str> {
        self.graph.text(root, "_PartNumber").or(Some(root.name)).filter(|name| !name.is_empty())
    }

    /// The display file with the shape of the assembly itself, such as the
    /// stock that is left after machining.
    pub fn own_shape(&self, name: &str) -> Option<String> {
        let mut display_files = self.files.with_shape.iter().filter(|file| file.rsplit_once('.').is_some_and(|(_, ending)| ending.eq_ignore_ascii_case("cgr")));
        display_files.find(|file| stem(file).eq_ignore_ascii_case(name)).cloned()
    }

    pub fn add_components(&mut self, scene: &mut Scene, parent: u32, product: &Object, depth: usize) {
        for id in self.graph.related(product, "_Component") {
            if depth > MAX_DEPTH || scene.nodes.len() > MAX_NODES {
                self.is_cut = true;
                return;
            }
            if let Some(component) = self.graph.get(id) {
                self.add_component(scene, parent, component, depth);
            }
        }
    }

    fn add_component(&mut self, scene: &mut Scene, parent: u32, component: &Object<'a>, depth: usize) {
        let graph = self.graph;
        let shapes: Vec<_> = graph.related(component, "_BagRepsList").into_iter().filter_map(|id| graph.get(id)).collect();
        let original = component.document().is_none().then(|| graph.get(component.original()?)).flatten();

        // A component stored in this file can still take its shape from another.
        let mut documents = std::iter::once(component).chain(shapes.iter().copied()).filter_map(Object::document);
        let file = documents.find_map(|document| self.files.by_document.get(document));
        let name = graph.text(component, "_InstanceName").filter(|name| !name.is_empty());
        let mut node = Node::new(name.or(file.map(|file| stem(file))).unwrap_or("Component"), Some(parent));
        node.placement = shapes.iter().find_map(|shape| self.placement(shape)).unwrap_or(IDENTITY);
        node.visible = !component.is_hidden;
        node.missing = file.cloned();

        let parts = scene.nodes.len();
        let has_file = file.is_some();
        let node = scene.add_node(node);
        if let Some(original) = original {
            self.add_components(scene, node, original, depth + 1);
        }
        if !has_file && scene.nodes.len() == parts + 1 {
            self.unknown += 1;
        }
    }

    /// Where the x, y and z axis of the component point to, and then its origin.
    fn placement(&self, shape: &Object<'a>) -> Option<Placement> {
        let value = self.graph.value(shape, "_Position")?;
        let number = |token: &Token| match token {
            Token::Number(number) if number.is_finite() => Some(*number),
            _ => None,
        };
        let last = value.last_chunk::<12>()?;
        let numbers: Vec<f64> = last.iter().map(number).collect::<Option<_>>()?;
        Some([0, 1, 2].map(|row| [0, 3, 6, 9].map(|column| numbers[row + column])))
    }
}

/// Adds the components of an older assembly. Their files are known by name:
/// that of the product, or that of the component without its number. Returns
/// how many have none.
pub fn add_inline(scene: &mut Scene, objects: &Objects, files: &Files) -> usize {
    let name = if objects.name.is_empty() { "Assembly" } else { &objects.name };
    let root = scene.add_node(Node::new(name, None));
    let mut unknown = 0;
    for component in objects.components.iter().take(MAX_NODES) {
        let mut node = Node::new(component.name.clone(), Some(root));
        node.placement = component.placement;
        let names = [&*component.product, &*component.name, stem(&component.name)];
        node.missing = names.into_iter().find_map(|name| files.named(name)).cloned();
        unknown += usize::from(node.missing.is_none());
        scene.add_node(node);
    }
    unknown
}

/// The name of a file without its extension.
fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}
