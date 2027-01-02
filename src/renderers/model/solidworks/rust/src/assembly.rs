//! Puts the components of an assembly together with what it keeps of its parts
//! for its own display. The viewer asks for the files of the other parts.

use std::collections::{HashMap, HashSet};

use uniview_model::{Node, Placement, Scene, IDENTITY};

use crate::container::Container;
use crate::display::{file_name, Display, Use};
use crate::tree::{self, Component, Tree};
use crate::window::Window;
use crate::{faces, new_scene, ReadError, NO_PARTS};

/// The components of an assembly, where the file lists them.
pub fn tree(file: &Container) -> Option<Tree> {
    tree::read(&file.stream("swXmlContents", "COMPINSTANCETREE")?)
}

/// The scene of an assembly from its display data.
pub fn read(file: &Container, tree: Option<Tree>, data: Window, version: u32) -> Result<Scene, ReadError> {
    let mut scene = new_scene(version);
    scene.pack_early();
    let shown = tree.as_ref().map(|tree| visible(&tree.components));
    let display = Display::read(Some(file), data, version, &mut scene, shown.as_ref());
    let (name, components) = match tree {
        Some(tree) if !is_outdated(&tree.components, &display) => {
            let unlisted = unlisted(&tree, &display);
            (tree.name, components(tree.components, &display, |path| unlisted.contains(path)))
        }
        Some(tree) => (tree.name, shown_components(&display)),
        None => (String::new(), components(Vec::new(), &display, |_| true)),
    };
    // The list leaves out what is suppressed. If that is all there is, it is
    // shown as it was last on display.
    let components = if components.is_empty() { shown_components(&display) } else { components };
    if components.is_empty() && display.own.is_none_or(|own| !display.parts[own].has_bodies) {
        return Err(NO_PARTS);
    }
    let name = if name.is_empty() { "Assembly".into() } else { name };
    let root = scene.add_node(Node::new(name, None));
    add(&mut scene, root, &components, &display);
    Ok(scene)
}

pub fn is_assembly(data: &[u8]) -> bool {
    let end = faces::first_bodies(data).unwrap_or(data.len());
    crate::bytes::find(data, b"uoTempAssemblySHDData_c", 0, end).is_some()
}

fn add(scene: &mut Scene, root: u32, components: &[Component], display: &Display) {
    let uses: HashMap<&str, &Use> = display.uses.iter().rev().map(|one| (&*one.path, one)).collect();
    let files: HashMap<(&str, &str), usize> = display.uses.iter().filter_map(|one| Some(((&*one.file.0, &*one.file.1), one.part?))).collect();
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
            let meshes = part.and_then(|part| display.parts[part].meshes.as_ref());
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
    }
    if let Some(own) = display.own {
        let meshes = display.parts[own].meshes.iter().flatten();
        scene.nodes[root as usize].meshes = meshes.map(|(mesh, _)| *mesh).collect();
    }
    match lost {
        0 => {}
        1 => scene.notes.push("The shape of 1 part cannot be read; the part is not shown.".into()),
        count => scene.notes.push(format!("The shapes of {count} parts cannot be read; the parts are not shown.")),
    }
}

/// The paths of the components that are not hidden, nor in one that is.
fn visible(components: &[Component]) -> HashSet<&str> {
    let mut is_visible: Vec<bool> = Vec::with_capacity(components.len());
    for component in components {
        is_visible.push(component.is_visible && component.parent.is_none_or(|parent| is_visible[parent]));
    }
    components.iter().zip(is_visible).filter(|(_, is_visible)| *is_visible).map(|(component, _)| &*component.path).collect()
}

/// Whether the display has the bodies of other components than the list, which
/// is then older.
fn is_outdated(components: &[Component], display: &Display) -> bool {
    let listed: HashSet<&str> = components.iter().map(|component| &*component.path).collect();
    let shown: HashSet<&str> = display.uses.iter().filter(|one| one.part.is_some()).map(|one| &*one.path).collect();
    display.uses.iter().any(|one| display.has_bodies(one) && !listed.contains(&*one.path))
        && components.iter().any(|component| !component.is_group && component.is_visible && !shown.contains(&*component.path))
}

/// The paths of what is on display with bodies but not in the list, and of all
/// that it is in: the list can be a little older. What is suppressed is not
/// shown, even if its bodies are still there.
fn unlisted<'a>(tree: &Tree, display: &'a Display) -> HashSet<&'a str> {
    let listed: HashSet<&str> = tree.components.iter().map(|component| &*component.path).collect();
    let suppressed: HashSet<&str> = tree.suppressed.iter().map(|path| &**path).collect();
    let mut found = HashSet::new();
    for one in display.uses.iter().filter(|one| display.has_bodies(one) && !listed.contains(&*one.path)) {
        if !above(&one.path).any(|path| suppressed.contains(path)) {
            found.extend(above(&one.path));
        }
    }
    found
}

/// A path and those of all it is in.
fn above(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |path| Some(path.rsplit_once('/')?.0))
}

/// The components that are on display. Those without anything to show can be
/// from configurations that were open before.
fn shown_components(display: &Display) -> Vec<Component> {
    let shown: HashSet<&str> = display.uses.iter().filter(|one| one.part.is_some()).map(|one| &*one.path).collect();
    let groups = groups(display);
    components(Vec::new(), display, |path| shown.contains(path) || groups.contains(path))
}

/// The paths of all that other components are in.
fn groups(display: &Display) -> HashSet<&str> {
    display.uses.iter().filter_map(|one| Some(one.path.rsplit_once('/')?.0)).collect()
}

/// Adds the components of the display with these paths to those of the list.
fn components(mut components: Vec<Component>, display: &Display, is_wanted: impl Fn(&str) -> bool) -> Vec<Component> {
    let groups = groups(display);
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut whole: Vec<Placement> = Vec::with_capacity(components.len());
    for (i, component) in components.iter().enumerate() {
        known.insert(component.path.clone(), i);
        whole.push(component.parent.map_or(component.placement, |parent| compose(&whole[parent], &component.placement)));
    }
    // Features, such as a pattern of components, are there like a component.
    for one in display.uses.iter().filter(|one| !one.file.0.is_empty()) {
        if known.contains_key(&one.path) || !is_wanted(&one.path) {
            continue;
        }
        let (parent, name) = match one.path.rsplit_once('/') {
            Some((parent, name)) => (known.get(parent).copied(), name),
            None => (None, &*one.path),
        };
        known.insert(one.path.clone(), components.len());
        whole.push(one.placement);
        if let Some(parent) = parent {
            components[parent].is_group = true;
        }
        components.push(Component {
            parent,
            name: name.to_owned(),
            path: one.path.clone(),
            file: one.file.0.clone(),
            configuration: one.file.1.clone(),
            placement: parent.map_or(one.placement, |parent| compose(&inverse(&whole[parent]), &one.placement)),
            is_visible: true,
            is_group: groups.contains(&*one.path),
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
