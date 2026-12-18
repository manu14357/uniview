//! Puts the components of an assembly together with what it keeps of its parts
//! for its own display. The viewer asks for the files of the other parts.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use uniview_model::{Node, Placement, Scene, IDENTITY};

use crate::container::Container;
use crate::display::{file_name, stream_names, Display, Use, OWN_STREAMS};
use crate::looks::Color;
use crate::tree::{self, Component};
use crate::{faces, mesh, new_scene, ReadError, NO_BODY};

/// The scene of an assembly, or `None` when the file is a part.
pub fn read(file: &Container, data: Option<&[u8]>, version: u32) -> Result<Option<Scene>, ReadError> {
    let tree = file.stream("swXmlContents", "COMPINSTANCETREE").and_then(|text| tree::read(&text));
    if tree.is_none() && !data.is_some_and(is_assembly) {
        return Ok(None);
    }
    let mut directory = Cow::default();
    let mut streams = Vec::new();
    if version >= OWN_STREAMS {
        const FOLDER: &str = "FaceTessellations";
        directory = file.stream(FOLDER, "Directory").unwrap_or_default();
        streams = stream_names(&directory).iter().filter_map(|name| file.stream(FOLDER, name)).collect();
    }
    let display = Display::read(data.unwrap_or_default(), version, &directory, &streams);
    let (name, components) = match tree {
        Some(tree) if !is_outdated(&tree.components, &display) => (tree.name, tree.components),
        Some(tree) => (tree.name, components(&display, true)),
        None => (String::new(), components(&display, false)),
    };
    if components.is_empty() && display.own.is_none_or(|own| display.parts[own].bodies.is_empty()) {
        return Err(NO_BODY);
    }
    let name = if name.is_empty() { "Assembly".into() } else { name };
    let mut scene = new_scene(version);
    scene.pack_early();
    let root = scene.add_node(Node::new(name, None));
    add(&mut scene, root, &components, &display);
    Ok(Some(scene))
}

fn is_assembly(data: &[u8]) -> bool {
    let end = faces::first_bodies(data).unwrap_or(data.len());
    crate::bytes::find(data, b"uoTempAssemblySHDData_c", 0, end).is_some()
}

fn add(scene: &mut Scene, root: u32, components: &[Component], display: &Display) {
    let uses: HashMap<&str, &Use> = display.uses.iter().rev().map(|one| (&*one.path, one)).collect();
    let files: HashMap<(&str, &str), usize> = display.uses.iter().filter_map(|one| Some(((&*one.file.0, &*one.file.1), one.part?))).collect();
    // The meshes of a part are made for its first use.
    let mut made: HashMap<usize, Option<Vec<Placed>>> = HashMap::new();
    let mut whole: Vec<Placement> = Vec::with_capacity(components.len());
    let mut lost = 0;
    for component in components {
        let one = uses.get(&*component.path);
        let outer = component.parent.map_or(IDENTITY, |parent| whole[parent]);
        let mut placement = component.placement;
        let mut place = compose(&outer, &placement);
        // The display is what the user saw last; the list can be older.
        if let Some(one) = one.filter(|one| !is_near(&one.placement, &place)) {
            place = one.placement;
            placement = compose(&inverse(&outer), &place);
        }
        whole.push(place);
        let parent = component.parent.map_or(root, |parent| parent as u32 + 1);
        let mut node = Node { placement, visible: component.is_visible, ..Node::new(&*component.name, Some(parent)) };
        if !component.is_group {
            let file = file_name(&component.file);
            let by_file = || files.get(&(&*file.to_lowercase(), &*component.configuration)).copied();
            let part = one.and_then(|one| one.part).or_else(by_file);
            let meshes = part.and_then(|part| made.entry(part).or_insert_with(|| meshes(scene, display, part)).as_ref());
            match meshes {
                Some(meshes) if !meshes.is_empty() => {
                    node.meshes = meshes.iter().map(|(mesh, _)| *mesh).collect();
                    node.color = one.and_then(|one| one.color).or(meshes.first().and_then(|(_, color)| *color));
                }
                // A part without bodies here can have them in its own file.
                _ if !file.is_empty() => node.missing = Some(file.to_owned()),
                None => lost += 1,
                Some(_) => {}
            }
        }
        scene.add_node(node);
        scene.look();
    }
    if let Some(own) = display.own {
        let meshes = meshes(scene, display, own).unwrap_or_default();
        scene.nodes[root as usize].meshes = meshes.into_iter().map(|(mesh, _)| mesh).collect();
    }
    match lost {
        0 => {}
        1 => scene.notes.push("The shape of 1 part cannot be read; the part is not shown.".into()),
        count => scene.notes.push(format!("The shapes of {count} parts cannot be read; the parts are not shown.")),
    }
}

/// A mesh in the scene, and its colour where it does not have that itself.
type Placed = (u32, Option<Color>);

/// The meshes of the bodies of a part. `None` when they cannot be read.
fn meshes(scene: &mut Scene, display: &Display, part: usize) -> Option<Vec<Placed>> {
    let part = &display.parts[part];
    let bodies = part.bodies.iter().zip(&part.looks).filter(|(faces, _)| !faces.is_empty());
    let mut bodies: Vec<_> = bodies.map(|(faces, looks)| mesh(faces, looks, part.color)).collect::<Option<_>>()?;
    let color = bodies.first().and_then(|(_, color)| *color);
    // A component has one colour; with others, the meshes have them.
    if bodies.iter().any(|(mesh, own)| !mesh.colors.is_empty() || *own != color) {
        for (mesh, own) in &mut bodies {
            if let Some(color) = own.take() {
                mesh.colors = vec![color; mesh.positions.len()];
            }
        }
    }
    Some(bodies.into_iter().map(|(mesh, color)| (scene.add_mesh(mesh), color)).collect())
}

/// Whether the display has the bodies of other components than the list, which
/// is then older.
fn is_outdated(components: &[Component], display: &Display) -> bool {
    let listed: HashSet<&str> = components.iter().map(|component| &*component.path).collect();
    let shown: HashSet<&str> = display.uses.iter().filter(|one| one.part.is_some()).map(|one| &*one.path).collect();
    display.uses.iter().any(|one| display.has_bodies(one) && !listed.contains(&*one.path))
        && components.iter().any(|component| !component.is_group && component.is_visible && !shown.contains(&*component.path))
}

/// The components that the display has, from their paths. Those without anything
/// to show can be from configurations that were open before.
fn components(display: &Display, only_shown: bool) -> Vec<Component> {
    let groups: HashSet<&str> = display.uses.iter().filter_map(|one| Some(one.path.rsplit_once('/')?.0)).collect();
    let mut components: Vec<Component> = Vec::with_capacity(display.uses.len());
    let mut known: HashMap<&str, usize> = HashMap::new();
    let mut whole = Vec::with_capacity(display.uses.len());
    // Features, such as a pattern of components, are there like a component.
    for one in display.uses.iter().filter(|one| !one.file.0.is_empty()) {
        let is_group = groups.contains(&*one.path);
        if known.contains_key(&*one.path) || only_shown && !is_group && one.part.is_none() {
            continue;
        }
        let (parent, name) = match one.path.rsplit_once('/') {
            Some((parent, name)) => (known.get(parent).copied(), name),
            None => (None, &*one.path),
        };
        known.insert(&one.path, components.len());
        whole.push(one.placement);
        components.push(Component {
            parent,
            name: name.to_owned(),
            path: one.path.clone(),
            file: one.file.0.clone(),
            configuration: one.file.1.clone(),
            placement: parent.map_or(one.placement, |parent| compose(&inverse(&whole[parent]), &one.placement)),
            is_visible: true,
            is_group,
        });
    }
    components
}

fn compose(outer: &Placement, inner: &Placement) -> Placement {
    let mut result = IDENTITY;
    for (row, target) in outer.iter().zip(&mut result) {
        for (column, value) in target.iter_mut().enumerate() {
            let turned = row[0] * inner[0][column] + row[1] * inner[1][column] + row[2] * inner[2][column];
            *value = if column == 3 { turned + row[3] } else { turned };
        }
    }
    result
}

/// Of a placement that only turns and moves.
fn inverse(placement: &Placement) -> Placement {
    let mut result = IDENTITY;
    for (i, row) in result.iter_mut().enumerate() {
        for (k, value) in row.iter_mut().take(3).enumerate() {
            *value = placement[k][i];
        }
        row[3] = -(0..3).map(|k| placement[k][i] * placement[k][3]).sum::<f64>();
    }
    result
}

fn is_near(a: &Placement, b: &Placement) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3)
}
