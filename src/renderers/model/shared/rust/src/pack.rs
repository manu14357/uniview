//! Lays a scene out in the buffers the viewer uploads to the GPU.

#[cfg(target_arch = "wasm32")]
use js_sys::{Array, Uint8Array};
use js_sys::{Float32Array, Uint32Array};
use wasm_bindgen::prelude::*;

use crate::edges::{sharp_edges, smooth};
use crate::json;
use crate::scene::{apply, compose, Mesh, Placement, Scene, DEFAULT_COLOR};

/// Bytes per vertex: position (3 f32), normal (4 i8), colour (4 u8).
const VERTEX_STRIDE: usize = 20;
/// Numbers per placed mesh: a row-major 3x4 matrix.
const MATRIX_SIZE: usize = 12;
/// A block of geometry is closed before it grows beyond this many bytes.
const BLOCK: usize = 16 << 20;

#[derive(Debug, Clone, Copy)]
struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
}

impl Bounds {
    const EMPTY: Self = Self { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

    fn add(&mut self, p: [f64; 3]) {
        for k in 0..3 {
            self.min[k] = self.min[k].min(p[k]);
            self.max[k] = self.max[k].max(p[k]);
        }
    }

    fn is_empty(&self) -> bool {
        self.min[0] > self.max[0]
    }

    fn center(&self) -> [f64; 3] {
        if self.is_empty() { [0.0; 3] } else { [0, 1, 2].map(|k| (self.min[k] + self.max[k]) / 2.0) }
    }

    fn corners(&self) -> impl Iterator<Item = [f64; 3]> + '_ {
        (0..if self.is_empty() { 0 } else { 8 }).map(|i| {
            [0, 1, 2].map(|k| if i >> k & 1 == 0 { self.min[k] } else { self.max[k] })
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct Range {
    start: usize,
    count: usize,
}

#[derive(Debug, Clone)]
struct PackedMesh {
    block: usize,
    vertices: Range,
    indices: Range,
    edges: Range,
    bounds: Bounds,
    transparent: bool,
    has_colors: bool,
    /// Its edges are not from the file but the sharp ones of its triangles.
    has_found_edges: bool,
}

/// Geometry of one or more meshes. Indices count from the block's first vertex.
#[derive(Debug, Clone, Default)]
struct Block {
    vertices: Vec<u8>,
    indices: Vec<u32>,
    /// Edge lines: two points of three numbers each.
    edges: Vec<f32>,
}

impl Block {
    fn bytes(&self) -> usize {
        self.vertices.len() + (self.indices.len() + self.edges.len()) * 4
    }
}

/// In the browser a closed block leaves the engine's memory, which can only
/// grow and has an end.
#[cfg(target_arch = "wasm32")]
type Closed = [JsValue; 3];
#[cfg(not(target_arch = "wasm32"))]
type Closed = Block;

/// Meshes laid out for the viewer, in blocks of a size that is easy to handle.
#[derive(Debug, Clone, Default)]
pub struct Packer {
    meshes: Vec<PackedMesh>,
    closed: Vec<Closed>,
    open: Block,
    sent: Sent,
    /// Meshes that the viewer has with edges that are dropped since.
    bare: Vec<usize>,
}

/// What the viewer has of a scene that is still being read.
#[derive(Debug, Clone, Default)]
struct Sent {
    blocks: usize,
    meshes: usize,
    /// Of each node how many of its meshes, and whether it is visible.
    nodes: Vec<(usize, bool)>,
    /// The nodes it has are taken back.
    has_old_nodes: bool,
}

impl Packer {
    pub(crate) fn len(&self) -> usize {
        self.meshes.len()
    }

    pub(crate) fn triangles(&self, mesh: u32) -> usize {
        self.meshes[mesh as usize].indices.count / 3
    }

    pub(crate) fn has_colors(&self, mesh: u32) -> bool {
        self.meshes[mesh as usize].has_colors
    }

    pub(crate) fn shows(&self, mesh: u32) -> bool {
        let mesh = &self.meshes[mesh as usize];
        mesh.indices.count + mesh.edges.count > 0
    }

    pub(crate) fn drop_found_edges(&mut self) {
        for (i, mesh) in self.meshes.iter_mut().enumerate().filter(|(_, mesh)| mesh.has_found_edges && mesh.edges.count > 0) {
            mesh.edges.count = 0;
            if i < self.sent.meshes {
                self.bare.push(i);
            }
        }
    }

    pub(crate) fn add(&mut self, mesh: Mesh) -> u32 {
        // Edges are not known yet; most meshes have fewer of them.
        let bytes = mesh.positions.len() * VERTEX_STRIDE + mesh.triangles.len() * 12;
        if self.open.bytes() > 0 && self.open.bytes() + bytes > BLOCK {
            self.close();
        }
        let packed = pack_mesh(mesh, self.sent.blocks + self.closed.len(), &mut self.open);
        self.meshes.push(packed);
        (self.meshes.len() - 1) as u32
    }

    pub(crate) fn start_nodes_again(&mut self) {
        self.sent.has_old_nodes |= !self.sent.nodes.is_empty();
        self.sent.nodes.clear();
    }

    pub(crate) fn fill_colors(&mut self, mesh: u32, color: [u8; 4]) {
        let PackedMesh { block, vertices: Range { start, count }, transparent, has_colors, .. } = &mut self.meshes[mesh as usize];
        let range = *start * VERTEX_STRIDE..(*start + *count) * VERTEX_STRIDE;
        let fill = |vertices: &mut [u8]| {
            let colors = vertices.chunks_exact_mut(VERTEX_STRIDE).filter_map(|vertex| vertex.last_chunk_mut::<4>());
            colors.filter(|own| own[3] == 0).for_each(|own| *own = color);
        };
        *has_colors = true;
        *transparent |= color[3] > 0 && color[3] < 253;
        let Some(closed) = block.checked_sub(self.sent.blocks) else { return };
        match self.closed.get_mut(closed) {
            None => fill(&mut self.open.vertices[range]),
            #[cfg(not(target_arch = "wasm32"))]
            Some(block) => fill(&mut block.vertices[range]),
            #[cfg(target_arch = "wasm32")]
            Some([vertices, ..]) => {
                let vertices = vertices.unchecked_ref::<Uint8Array>().subarray(range.start as u32, range.end as u32);
                let mut own = vertices.to_vec();
                fill(&mut own);
                vertices.copy_from(&own);
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn close(&mut self) {
        let Block { vertices, indices, edges } = &mut self.open;
        self.closed.push([
            Uint8Array::from(vertices.as_slice()).into(),
            Uint32Array::from(indices.as_slice()).into(),
            Float32Array::from(edges.as_slice()).into(),
        ]);
        // The memory is used again for the next block.
        vertices.clear();
        indices.clear();
        edges.clear();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn close(&mut self) {
        self.closed.push(std::mem::take(&mut self.open));
    }
}

/// A model ready for the viewer. Each buffer can be taken once.
#[wasm_bindgen]
pub struct PackedModel {
    info: String,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    blocks: Vec<Closed>,
    matrices: Vec<f32>,
    links: Vec<u32>,
}

#[wasm_bindgen]
impl PackedModel {
    /// Parts, mesh ranges, bounds and notes as JSON; see `protocol.ts`.
    pub fn info(&self) -> String {
        self.info.clone()
    }

    /// Per placed mesh its 3x4 matrix, row by row.
    #[wasm_bindgen(js_name = takeMatrices)]
    pub fn take_matrices(&mut self) -> Float32Array {
        Float32Array::from(std::mem::take(&mut self.matrices).as_slice())
    }

    /// Per placed mesh: mesh, node, and the node's colour as RGBA bytes.
    #[wasm_bindgen(js_name = takeLinks)]
    pub fn take_links(&mut self) -> Uint32Array {
        Uint32Array::from(std::mem::take(&mut self.links).as_slice())
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl PackedModel {
    /// Of each block its vertices, indices and edge lines, one after the other.
    #[wasm_bindgen(js_name = takeBlocks)]
    pub fn take_blocks(&mut self) -> Array {
        std::mem::take(&mut self.blocks).into_iter().flatten().collect()
    }
}

impl PackedModel {
    /// Gives the nodes the numbers they have in the whole model, for a scene
    /// that is a share of it.
    pub fn renumber(&mut self, numbers: &[u32]) {
        for link in self.links.chunks_exact_mut(3) {
            link[1] = numbers[link[1] as usize];
        }
    }
}

fn byte(value: f32) -> u8 {
    (value.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8
}

impl Scene {
    /// Everything that was not sent by a look before.
    pub fn pack(mut self) -> PackedModel {
        let mut packer = self.early.take().unwrap_or_default();
        for mesh in std::mem::take(&mut self.meshes) {
            packer.add(mesh);
        }
        if self.share.is_none() {
            self.show_hidden_model(|mesh| packer.shows(mesh));
        }
        self.part(&mut packer)
    }

    /// Whether a look would have something new to show.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn has_news(&self) -> bool {
        let Some(Packer { meshes, sent, .. }) = &self.early else { return false };
        meshes.len() > sent.meshes || self.nodes.len() > sent.nodes.len()
    }

    /// What has come to the scene since the last part. `packer` has its meshes.
    pub(crate) fn part(&self, packer: &mut Packer) -> PackedModel {
        if packer.open.bytes() > 0 {
            packer.close();
        }
        let blocks = std::mem::take(&mut packer.closed);
        let Packer { meshes, sent, bare, .. } = packer;

        let mut world: Vec<Placement> = Vec::with_capacity(self.nodes.len());
        let mut shown = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let parent = node.parent.map(|p| p as usize);
            world.push(parent.map_or(node.placement, |p| compose(&world[p], &node.placement)));
            shown.push(node.visible && parent.is_none_or(|p| shown[p]));
        }
        // Of each node how many of its meshes are made already.
        let there: Vec<usize> =
            self.nodes.iter().map(|node| node.meshes.iter().take_while(|mesh| (**mesh as usize) < meshes.len()).count()).collect();
        let bounds_of = |all: bool| {
            let mut bounds = Bounds::EMPTY;
            for (i, node) in self.nodes.iter().enumerate().filter(|(i, _)| all || shown[*i]) {
                for mesh in &node.meshes[..there[i]] {
                    meshes[*mesh as usize].bounds.corners().for_each(|c| bounds.add(apply(&world[i], c)));
                }
            }
            bounds
        };
        let mut bounds = bounds_of(false);
        if bounds.is_empty() {
            bounds = bounds_of(true);
        }
        let origin = bounds.center();

        let mut matrices = Vec::new();
        let mut links = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            let known = sent.nodes.get(i).map_or(0, |(meshes, _)| *meshes);
            for mesh in &node.meshes[known..there[i]] {
                // Vertices are relative to their mesh's centre, and the scene to
                // its own: 32-bit numbers are then exact enough anywhere.
                let center = apply(&world[i], meshes[*mesh as usize].bounds.center());
                for (k, row) in world[i].iter().enumerate() {
                    matrices.extend([row[0], row[1], row[2], center[k] - origin[k]].map(|v| v as f32));
                }
                links.extend([*mesh, i as u32, u32::from_le_bytes(node.color.unwrap_or(DEFAULT_COLOR))]);
            }
        }
        debug_assert_eq!(matrices.len() / MATRIX_SIZE, links.len() / 3);

        let info = self.info(meshes, sent, &std::mem::take(bare), &world, &bounds);
        sent.blocks += blocks.len();
        sent.meshes = meshes.len();
        sent.has_old_nodes = false;
        sent.nodes = self.nodes.iter().zip(there).map(|(node, there)| (there, node.visible)).collect();
        PackedModel { info, blocks, matrices, links }
    }

    fn info(&self, meshes: &[PackedMesh], sent: &Sent, bare: &[usize], world: &[Placement], bounds: &Bounds) -> String {
        let mut out = String::with_capacity(self.nodes.len() * 64 + meshes.len() * 80 + 256);
        out.push_str("{\"version\":");
        json::string(&mut out, &self.version);
        out.push_str(",\"yUp\":");
        out.push_str(if self.y_up { "true" } else { "false" });
        let see_through = |c: [u8; 4]| c[3] > 0 && c[3] < 253;
        let transparent = meshes.iter().any(|m| m.transparent) || self.nodes.iter().any(|n| n.color.is_some_and(see_through));
        out.push_str(",\"transparent\":");
        out.push_str(if transparent { "true" } else { "false" });
        out.push_str(",\"bounds\":");
        let corners = if bounds.is_empty() { [0.0; 6] } else {
            let (a, b) = (bounds.min, bounds.max);
            [a[0], a[1], a[2], b[0], b[1], b[2]]
        };
        json::list(&mut out, corners, json::number);
        out.push_str(",\"notes\":");
        json::list(&mut out, &self.notes, |out, note| json::string(out, note));
        if let Some([refused, drawn]) = self.share {
            out.push_str(",\"surfaces\":");
            json::list(&mut out, [refused, drawn], |out, n| json::number(out, n as f64));
        }
        if self.is_draft {
            out.push_str(",\"draft\":true");
        }
        let known = sent.nodes.len();
        if known > 0 || sent.has_old_nodes {
            out.push_str(",\"after\":");
            json::number(&mut out, known as f64);
            let turned = self.nodes.iter().zip(&sent.nodes).enumerate().filter(|(_, (node, (_, visible)))| node.visible != *visible);
            out.push_str(",\"turned\":");
            json::list(&mut out, turned, |out, (index, _)| json::number(out, index as f64));
            if !bare.is_empty() {
                out.push_str(",\"bare\":");
                json::list(&mut out, bare, |out, mesh| json::number(out, *mesh as f64));
            }
        }
        // [first index, index count, first edge point, edge point count, half size x, y, z, block]
        out.push_str(",\"meshes\":");
        json::list(&mut out, &meshes[sent.meshes..], |out, mesh| {
            let half = if mesh.bounds.is_empty() { [0.0; 3] } else { [0, 1, 2].map(|k| (mesh.bounds.max[k] - mesh.bounds.min[k]) / 2.0) };
            let ranges = [mesh.indices.start, mesh.indices.count, mesh.edges.start, mesh.edges.count].map(|n| n as f64);
            json::list(out, ranges.into_iter().chain(half).chain([mesh.block as f64]), json::number);
        });
        out.push_str(",\"nodes\":");
        json::list(&mut out, self.nodes.iter().enumerate().skip(known), |out, (index, node)| {
            out.push_str("{\"name\":");
            json::string(out, &node.name);
            if let Some(parent) = node.parent {
                out.push_str(",\"parent\":");
                json::number(out, f64::from(parent));
            }
            if !node.visible {
                out.push_str(",\"hidden\":true");
            }
            if let Some(file) = &node.missing {
                out.push_str(",\"missing\":");
                json::string(out, file);
                out.push_str(",\"placement\":");
                json::list(out, world[index].iter().flatten(), |out, v| json::number(out, *v));
                if let Some(color) = node.color {
                    out.push_str(",\"color\":");
                    json::number(out, f64::from(u32::from_le_bytes(color)));
                }
            }
            out.push('}');
        });
        out.push('}');
        out
    }
}

fn pack_mesh(mut mesh: Mesh, block: usize, Block { vertices, indices, edges }: &mut Block) -> PackedMesh {
    // A reader passes on what the file says; an index past the end would
    // otherwise end the whole engine.
    let count = mesh.positions.len();
    mesh.triangles.retain(|t| t.iter().all(|i| (*i as usize) < count));
    if mesh.colors.len() != count {
        mesh.colors.clear();
    }
    let has_found_edges = mesh.edges.is_none();
    let lines = mesh.edges.take().unwrap_or_else(|| sharp_edges(&mesh.positions, &mesh.triangles));
    if mesh.normals.len() != count {
        mesh.normals = smooth(&mut mesh.positions, &mut mesh.colors, &mut mesh.triangles);
    }
    // Smoothing gives sharp corners more than one vertex.
    let count = mesh.positions.len();
    let mut bounds = Bounds::EMPTY;
    mesh.positions.iter().for_each(|p| bounds.add(*p));
    lines.iter().flatten().for_each(|p| bounds.add(*p));
    let center = bounds.center();
    let relative = |p: [f64; 3]| [0, 1, 2].map(|k| (p[k] - center[k]) as f32);

    let base = (vertices.len() / VERTEX_STRIDE) as u32;
    vertices.reserve(count * VERTEX_STRIDE);
    for (i, position) in mesh.positions.iter().enumerate() {
        for value in relative(*position) {
            vertices.extend_from_slice(&value.to_le_bytes());
        }
        let n = mesh.normals[i];
        vertices.extend_from_slice(&[byte(n[0]), byte(n[1]), byte(n[2]), 0]);
        vertices.extend_from_slice(mesh.colors.get(i).unwrap_or(&DEFAULT_COLOR));
    }
    let transparent = mesh.colors.iter().any(|c| c[3] > 0 && c[3] < 253);
    let first_index = indices.len();
    indices.extend(mesh.triangles.iter().flatten().map(|i| i + base));
    let first_edge = edges.len() / 3;
    edges.reserve(lines.iter().map(|line| line.len().saturating_sub(1) * 6).sum());
    for line in &lines {
        for pair in line.windows(2) {
            edges.extend(relative(pair[0]));
            edges.extend(relative(pair[1]));
        }
    }
    PackedMesh {
        block,
        vertices: Range { start: base as usize, count },
        indices: Range { start: first_index, count: indices.len() - first_index },
        edges: Range { start: first_edge, count: edges.len() / 3 - first_edge },
        bounds,
        transparent,
        has_colors: !mesh.colors.is_empty(),
        has_found_edges,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Node, IDENTITY};

    fn scene_at(x: f64) -> Scene {
        let (positions, triangles) = crate::edges::tests::cube();
        let mut scene = Scene { version: "Test".into(), ..Scene::default() };
        let mesh = scene.add_mesh(Mesh { positions, triangles, ..Mesh::default() });
        let mut root = Node::new("root", None);
        root.placement[0][3] = x;
        let root = scene.add_node(root);
        for shift in [0.0, 10.0] {
            let mut node = Node::new("cube", Some(root));
            node.placement[1][3] = shift;
            node.meshes.push(mesh);
            scene.add_node(node);
        }
        scene
    }

    #[test]
    fn places_one_mesh_twice_around_the_origin() {
        let model = scene_at(1e7).pack();
        assert_eq!(model.links, [0, 1, 0, 0, 2, 0]);
        assert_eq!(model.blocks[0].indices.len(), 36);
        assert_eq!(model.blocks[0].edges.len(), 12 * 2 * 3);
        let offset = |i: usize| [model.matrices[i * 12 + 3], model.matrices[i * 12 + 7], model.matrices[i * 12 + 11]];
        assert_eq!(offset(0), [0.0, -5.0, 0.0]);
        assert_eq!(offset(1), [0.0, 5.0, 0.0]);
        assert!(model.info.contains("\"bounds\":[10000000,0,0,10000001,11,1]"), "{}", model.info);
    }

    #[test]
    fn hidden_parts_do_not_count_for_the_size() {
        let mut scene = scene_at(0.0);
        scene.nodes[2].visible = false;
        assert!(scene.pack().info.contains("\"bounds\":[0,0,0,1,1,1]"));
    }

    #[test]
    fn names_the_colour_of_a_part_in_another_file() {
        let mut node = Node::new("bolt", None);
        node.missing = Some("bolt.prt".into());
        node.color = Some([1, 2, 0, 255]);
        let info = Scene { nodes: vec![node], ..Scene::default() }.pack().info;
        assert!(info.contains("\"color\":4278190593"), "{info}");
    }

    #[test]
    fn drops_triangles_with_bad_indices() {
        let mut scene = Scene::default();
        let mesh = Mesh { positions: vec![[0.0; 3]; 2], triangles: vec![[0, 1, 9]], ..Mesh::default() };
        let mesh = scene.add_mesh(mesh);
        let mut node = Node::new("x", None);
        node.placement = IDENTITY;
        node.meshes.push(mesh);
        scene.add_node(node);
        assert!(scene.pack().blocks[0].indices.is_empty());
    }

    #[test]
    fn a_growing_scene_sends_only_what_is_new() {
        let (positions, triangles) = crate::edges::tests::cube();
        let cube = Mesh { positions, triangles, ..Mesh::default() };
        let mut scene = Scene::default();
        let mut packer = Packer::default();
        let root = scene.add_node(Node::new("root", None));
        let mut first = Node::new("first", Some(root));
        first.meshes.push(packer.add(cube.clone()));
        scene.add_node(first);
        let part = scene.part(&mut packer);
        assert_eq!((part.blocks.len(), part.links.len()), (1, 3));
        assert!(!part.info.contains("after"), "{}", part.info);

        // A node that was there gets a mesh, another shows the first mesh again.
        scene.nodes[0].meshes.push(packer.add(cube));
        scene.nodes[1].visible = false;
        let mut again = Node::new("again", Some(root));
        again.placement[0][3] = 9.0;
        again.meshes.push(0);
        scene.add_node(again);
        let part = scene.part(&mut packer);
        assert_eq!(part.links, [1, 0, 0, 0, 2, 0]);
        assert_eq!(part.blocks.len(), 1);
        assert!(part.info.contains("\"after\":2,\"turned\":[1],\"meshes\":[[0,36,0,24,0.5,0.5,0.5,1]],\"nodes\":[{\"name\":\"again\""), "{}", part.info);
        // The bounds are those of everything that is shown.
        assert!(part.info.contains("\"bounds\":[0,0,0,10,1,1]"), "{}", part.info);

        let part = scene.part(&mut packer);
        assert!(part.links.is_empty() && part.blocks.is_empty() && part.info.contains("\"turned\":[],\"meshes\":[],\"nodes\":[]"));
    }

    #[test]
    fn the_nodes_of_a_draft_are_replaced() {
        let (positions, triangles) = crate::edges::tests::cube();
        let mut scene = Scene { early: Some(Packer::default()), is_draft: true, ..Scene::default() };
        let mesh = scene.add_mesh(Mesh { positions, triangles, ..Mesh::default() });
        let with_mesh = |name: &str| Node { meshes: vec![mesh], ..Node::new(name, None) };
        scene.add_node(with_mesh("for now"));
        let mut packer = scene.early.take().unwrap();
        let draft = scene.part(&mut packer);
        assert!(draft.info.contains("\"draft\":true") && !draft.info.contains("after"), "{}", draft.info);
        scene.early = Some(packer);
        scene.start_nodes_again();
        scene.add_node(Node::new("first", None));
        scene.add_node(with_mesh("second"));
        let whole = scene.pack();
        assert!(whole.info.contains("\"after\":0,\"turned\":[],\"meshes\":[],") && !whole.info.contains("draft"), "{}", whole.info);
        assert_eq!((whole.links, whole.blocks.len()), (vec![0, 1, 0], 0));
    }

    #[test]
    fn colors_can_be_filled_later() {
        let (positions, triangles) = crate::edges::tests::cube();
        let mut colors = vec![[0; 4]; positions.len()];
        colors[1] = [1, 2, 3, 255];
        let own = colors[1];
        let mut packer = Packer::default();
        packer.add(Mesh { positions: positions.clone(), triangles: triangles.clone(), ..Mesh::default() });
        let mesh = packer.add(Mesh { colors, positions, triangles, ..Mesh::default() });
        let before = packer.open.vertices.clone();
        packer.fill_colors(mesh, [9, 9, 9, 100]);
        let color = |vertices: &[u8], i: usize| vertices[(i + 1) * VERTEX_STRIDE - 4..][..4].to_vec();
        let start = packer.meshes[mesh as usize].vertices.start;
        assert!(start > 0 && packer.meshes[mesh as usize].transparent);
        assert_eq!(before[..start * VERTEX_STRIDE], packer.open.vertices[..start * VERTEX_STRIDE]);
        for i in start..packer.open.vertices.len() / VERTEX_STRIDE {
            let had = color(&before, i);
            assert_eq!(color(&packer.open.vertices, i), if had == own { own.to_vec() } else { vec![9, 9, 9, 100] });
        }
    }

    #[test]
    fn edges_can_be_dropped_later() {
        let (positions, triangles) = crate::edges::tests::cube();
        let cube = Mesh { positions, triangles, ..Mesh::default() };
        let line = Mesh { edges: Some(vec![vec![[0.0; 3], [1.0; 3]]]), ..Mesh::default() };
        let mut scene = Scene { early: Some(Packer::default()), ..Scene::default() };
        let mut node = Node::new("all", None);
        node.meshes = vec![scene.add_mesh(cube.clone()), scene.add_mesh(line)];
        scene.add_node(node);
        let mut packer = scene.early.take().unwrap();
        scene.part(&mut packer);
        scene.early = Some(packer);
        let more = scene.add_mesh(cube.clone());
        scene.drop_found_edges();
        let last = scene.add_mesh(cube);
        scene.nodes[0].meshes.extend([more, last]);
        let info = scene.pack().info;
        // Lines that are in the file stay.
        assert!(info.contains("\"bare\":[0],\"meshes\":[[0,36,0,0,"), "{info}");
        assert!(info.contains("[36,36,24,0,"), "{info}");
    }

    #[test]
    fn large_models_come_in_blocks() {
        let mut scene = Scene::default();
        let (positions, triangles) = crate::edges::tests::cube();
        let count = BLOCK / 2 / VERTEX_STRIDE / positions.len() + 1;
        // Two of these do not fit into one block.
        let big = Mesh {
            positions: positions.iter().copied().cycle().take(count * positions.len()).collect(),
            normals: vec![[0.0; 3]; count * positions.len()],
            edges: Some(Vec::new()),
            triangles: triangles.clone(),
            ..Mesh::default()
        };
        for mesh in [big.clone(), big, Mesh { positions, triangles, ..Mesh::default() }] {
            scene.add_mesh(mesh);
        }
        let model = scene.pack();
        assert_eq!(model.blocks.len(), 2);
        // The small one is in the block of the second, and counts from its start.
        let first = (count * 8) as u32;
        assert!(model.blocks[1].indices[36..].iter().all(|i| *i >= first));
        assert!(model.info.contains(",36,0,24,0.5,0.5,0.5,1]]"), "{}", &model.info);
    }
}
