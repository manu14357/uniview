//! The parts of a scene and where they are.

use std::collections::{HashMap, HashSet};

use uniview_model::{Node as Part, Placement, Scene, IDENTITY};

use crate::accessor::{entry, Data};
use crate::error::ReadError;
use crate::matrix::{compose, from_columns, from_parts, inverse};
use crate::mesh::{Pose, Reader, MOST_POINTS};
use crate::schema::{Document, Instancing, Node};

/// Finding the edges of more triangles than this takes longer than everything
/// else, and models of that size are scans and scenery whose edges say little.
const MOST_TRIANGLES_WITH_EDGES: usize = 1_000_000;

/// One node of the scene, after the one above it.
struct Visit {
    node: usize,
    parent: Option<usize>,
    placement: Placement,
    world: Placement,
    /// Whether it or a node below it has a shape.
    shown: bool,
}

pub fn build(document: &Document, data: &Data) -> Result<Scene, ReadError> {
    let mut visits = walk(document)?;
    for i in (0..visits.len()).rev() {
        visits[i].shown |= document.nodes[visits[i].node].mesh.is_some();
        if let (true, Some(parent)) = (visits[i].shown, visits[i].parent) {
            visits[parent].shown = true;
        }
    }
    let skinned = visits.iter().any(|v| document.nodes[v.node].skin.is_some());
    let worlds = if skinned { visits.iter().map(|v| (v.node, v.world)).collect() } else { HashMap::new() };
    let mut reader = Reader { document, data, lost: Default::default(), dots: MOST_POINTS };
    let mut scene = Scene { version: "glTF 2.0".into(), y_up: true, ..Scene::default() };
    scene.pack_early();
    let mut triangles = 0;
    let mut many = expected(document, &visits) > MOST_TRIANGLES_WITH_EDGES;
    if many {
        scene.drop_found_edges();
    }
    // Meshes are stored once, however many nodes show them.
    let mut shared: HashMap<usize, Vec<u32>> = HashMap::new();
    let mut part_of = vec![None; visits.len()];
    for (i, visit) in visits.iter().enumerate().filter(|(_, v)| v.shown) {
        let node = &document.nodes[visit.node];
        let mut part = Part::new(name(document, visit.node), visit.parent.and_then(|p| part_of[p]));
        part.placement = visit.placement;
        part.visible = node.extensions.visibility.as_ref().is_none_or(|v| v.visible);
        let part = scene.add_node(part);
        part_of[i] = Some(part);
        let Some(mesh) = node.mesh else {
            continue;
        };
        let instances = node.extensions.instancing.as_ref();
        let joints = node.skin.filter(|_| instances.is_none()).map(|s| skin(document, data, s, &worlds, &visit.world));
        let joints = joints.transpose()?.flatten();
        let usual = &entry(&document.meshes, mesh, "mesh")?.weights;
        let weights = if node.weights.is_empty() { usual } else { &node.weights };
        let pose = Pose { weights, joints: joints.as_deref() };
        let mut add = |pose| {
            let pieces = reader.mesh(mesh, pose)?;
            triangles += pieces.iter().map(|piece| piece.triangles.len()).sum::<usize>();
            if !many && triangles > MOST_TRIANGLES_WITH_EDGES {
                many = true;
                scene.drop_found_edges();
            }
            Ok(pieces.into_iter().map(|piece| scene.add_mesh(piece)).collect::<Vec<_>>())
        };
        let meshes = if joints.is_some() || weights != usual {
            add(pose)?
        } else if let Some(meshes) = shared.get(&mesh) {
            meshes.clone()
        } else {
            let meshes = add(pose)?;
            shared.insert(mesh, meshes.clone());
            meshes
        };
        match instances {
            None => scene.nodes[part as usize].meshes = meshes,
            Some(instances) => {
                let name = scene.nodes[part as usize].name.clone();
                for (n, placement) in placements(data, instances)?.into_iter().enumerate() {
                    let mut copy = Part::new(format!("{name} {}", n + 1), Some(part));
                    copy.placement = placement;
                    copy.meshes.clone_from(&meshes);
                    scene.add_node(copy);
                }
            }
        }
        scene.look();
    }
    let lost = reader.lost;
    if scene.nodes.iter().all(|n| n.meshes.is_empty()) {
        return Err(ReadError("This glTF file holds no 3D shape that can be shown.".into()));
    }
    let mut note = |applies: bool, text: &str| {
        if applies {
            scene.notes.push(text.into());
        }
    };
    note(document.scenes.len() > 1, "The file holds several scenes; its main scene is shown.");
    note(lost.textures, "Textures are not shown: the parts that have them are in a flat colour.");
    note(!document.animations.is_empty(), "The animation is not played: the model is shown at rest.");
    if let (1.., all) = lost.points {
        note(true, &format!("The file has {all} points; a part of them is shown."));
    }
    note(many, "Edges are not drawn: the model has too many faces for them.");
    note(lost.faces, "Some faces refer to missing points and are left out.");
    Ok(scene)
}

/// About how many triangles there will be, without reading them. Compressed
/// meshes may not say.
fn expected(document: &Document, visits: &[Visit]) -> usize {
    let meshes: HashSet<usize> = visits.iter().filter_map(|visit| document.nodes[visit.node].mesh).collect();
    let primitives = meshes.into_iter().filter_map(|mesh| document.meshes.get(mesh)).flat_map(|mesh| &mesh.primitives);
    primitives
        .map(|primitive| {
            let corners = primitive.indices.or(primitive.attributes.position).and_then(|index| document.accessors.get(index));
            let corners = corners.map_or(0, |accessor| accessor.count);
            match primitive.mode.unwrap_or(4) {
                4 => corners / 3,
                5 | 6 => corners.saturating_sub(2),
                _ => 0,
            }
        })
        .fold(0, usize::saturating_add)
}

/// The nodes of the scene, each after its parent.
fn walk(document: &Document) -> Result<Vec<Visit>, ReadError> {
    let nodes = &document.nodes;
    let roots: Vec<usize> = match document.scenes.get(document.scene.unwrap_or(0)).or(document.scenes.first()) {
        Some(scene) => scene.nodes.clone(),
        None => {
            let mut below = vec![false; nodes.len()];
            for child in nodes.iter().flat_map(|n| &n.children) {
                if let Some(below) = below.get_mut(*child) {
                    *below = true;
                }
            }
            (0..nodes.len()).filter(|n| !below[*n]).collect()
        }
    };
    let mut visits: Vec<Visit> = Vec::with_capacity(nodes.len());
    let mut seen = vec![false; nodes.len()];
    let mut open: Vec<(usize, Option<usize>)> = roots.into_iter().rev().map(|root| (root, None)).collect();
    while let Some((index, parent)) = open.pop() {
        let node = entry(nodes, index, "part")?;
        // The parts form a tree; this also ends on parts that hold each other.
        if std::mem::replace(&mut seen[index], true) {
            return Err(ReadError::damaged("a part is in its tree twice"));
        }
        let placement = placement(node);
        let world = parent.map_or(placement, |p| compose(&visits[p].world, &placement));
        open.extend(node.children.iter().rev().map(|child| (*child, Some(visits.len()))));
        visits.push(Visit { node: index, parent, placement, world, shown: false });
    }
    Ok(visits)
}

fn placement(node: &Node) -> Placement {
    match &node.matrix {
        Some(matrix) => from_columns(matrix),
        None => from_parts(
            node.translation.unwrap_or_default(),
            node.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
            node.scale.unwrap_or([1.0; 3]),
        ),
    }
}

fn name(document: &Document, index: usize) -> String {
    let node = &document.nodes[index];
    let mesh = node.mesh.and_then(|m| document.meshes.get(m)).and_then(|m| m.name.as_ref());
    let given = node.name.iter().chain(mesh).map(|n| n.0.trim()).find(|n| !n.is_empty());
    given.map_or_else(|| format!("Part {}", index + 1), str::to_owned)
}

/// Where each joint of a skin puts the mesh, relative to the node that shows
/// it. `None` when the scene does not place the joints.
fn skin(
    document: &Document,
    data: &Data,
    index: usize,
    worlds: &HashMap<usize, Placement>,
    node: &Placement,
) -> Result<Option<Vec<Placement>>, ReadError> {
    let skin = entry(&document.skins, index, "skin")?;
    let binds = match skin.inverse_bind_matrices {
        Some(accessor) => data.floats::<16>(accessor, 0..skin.joints.len())?.iter().map(|m| from_columns(&m.map(f64::from))).collect(),
        None => vec![IDENTITY; skin.joints.len()],
    };
    let Some(to_node) = inverse(node) else {
        return Ok(None);
    };
    let joint = |(joint, bind): (&usize, &Placement)| Some(compose(&to_node, &compose(worlds.get(joint)?, bind)));
    Ok(skin.joints.iter().zip(&binds).map(joint).collect())
}

/// EXT_mesh_gpu_instancing: many copies of a node's mesh.
fn placements(data: &Data, instancing: &Instancing) -> Result<Vec<Placement>, ReadError> {
    let of = &instancing.attributes;
    let Some(any) = of.translation.or(of.rotation).or(of.scale) else {
        return Ok(vec![IDENTITY]);
    };
    let count = data.accessor(any)?.count;
    // What a part takes in the tree.
    data.charge(count, 256)?;
    let translations = of.translation.map(|a| data.floats::<3>(a, 0..count)).transpose()?;
    let rotations = of.rotation.map(|a| data.floats::<4>(a, 0..count)).transpose()?;
    let scales = of.scale.map(|a| data.floats::<3>(a, 0..count)).transpose()?;
    let one = |i: usize| {
        from_parts(
            translations.as_ref().map_or([0.0; 3], |v| v[i].map(f64::from)),
            rotations.as_ref().map_or([0.0, 0.0, 0.0, 1.0], |v| v[i].map(f64::from)),
            scales.as_ref().map_or([1.0; 3], |v| v[i].map(f64::from)),
        )
    };
    Ok((0..count).map(one).collect())
}
