//! The scene a reader fills in.

use crate::pack::Packer;

/// Row-major 3x4 affine matrix in millimetres.
pub type Placement = [[f64; 4]; 3];

/// Leaves a mesh where it is.
pub const IDENTITY: Placement = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

/// Colour of a part whose file states none. The viewer follows its theme.
pub const DEFAULT_COLOR: [u8; 4] = [0, 0, 0, 0];

/// Triangles and edge lines that one or more parts show.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub positions: Vec<[f64; 3]>,
    /// One per position, or empty to have them computed from the triangles.
    pub normals: Vec<[f32; 3]>,
    /// One per position, or empty for [`DEFAULT_COLOR`] everywhere.
    pub colors: Vec<[u8; 4]>,
    pub triangles: Vec<[u32; 3]>,
    /// Edge polylines, or `None` to find the sharp edges of the triangles.
    pub edges: Option<Vec<Vec<[f64; 3]>>>,
}

impl Mesh {
    /// Adds the triangles of one face, all in one colour.
    pub fn add_face(&mut self, positions: &[[f64; 3]], normals: &[[f32; 3]], triangles: &[[u32; 3]], color: [u8; 4]) {
        let base = u32::try_from(self.positions.len()).expect("more than 4 billion vertices");
        self.positions.extend_from_slice(positions);
        self.normals.extend_from_slice(normals);
        self.colors.resize(self.positions.len(), color);
        self.triangles.extend(triangles.iter().map(|t| t.map(|i| i + base)));
    }

    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty() && self.edges.as_ref().is_none_or(Vec::is_empty)
    }
}

/// One line of the parts tree. A parent comes before its children.
#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub parent: Option<u32>,
    /// Placement relative to the parent.
    pub placement: Placement,
    /// Indices into [`Scene::meshes`].
    pub meshes: Vec<u32>,
    /// Colour that holds over what the meshes state.
    pub color: Option<[u8; 4]>,
    /// Whether the file shows the part.
    pub visible: bool,
    /// File this part is stored in, when that file was not given.
    pub missing: Option<String>,
}

impl Node {
    pub fn new(name: impl Into<String>, parent: Option<u32>) -> Self {
        Self {
            name: name.into(),
            parent,
            placement: IDENTITY,
            meshes: Vec::new(),
            color: None,
            visible: true,
            missing: None,
        }
    }
}

/// A whole model.
#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub meshes: Vec<Mesh>,
    pub nodes: Vec<Node>,
    /// Format and version, for example "STEP AP214".
    pub version: String,
    /// The model's up axis is Y and not Z.
    pub y_up: bool,
    /// Plain sentences about what could not be shown.
    pub notes: Vec<String>,
    /// The scene is one share of a model that several workers read: how many
    /// surfaces could not be drawn, and how many could.
    pub share: Option<[usize; 2]>,
    /// Takes the meshes as they come; see [`Scene::pack_early`].
    pub early: Option<Packer>,
    /// Set by [`Scene::drop_found_edges`].
    pub without_edges: bool,
    /// The nodes only stand in for others until all is read; see
    /// [`Scene::start_nodes_again`].
    pub is_draft: bool,
}

impl Scene {
    /// In the browser, from here on each mesh is packed when it is added and
    /// not kept in `meshes`. A large model then needs much less memory, and
    /// can be shown while it is read; see [`Scene::look`].
    pub fn pack_early(&mut self) {
        if cfg!(target_arch = "wasm32") && self.meshes.is_empty() {
            self.early.get_or_insert_default();
        }
    }

    pub fn add_mesh(&mut self, mut mesh: Mesh) -> u32 {
        if self.without_edges {
            mesh.edges.get_or_insert_default();
        }
        if let Some(packer) = &mut self.early {
            return packer.add(mesh);
        }
        self.meshes.push(mesh);
        (self.meshes.len() - 1) as u32
    }

    /// Lets the viewer show what there is, if it is time for that again. What it
    /// has of a node stays as it is: a reader may then only add nodes, add
    /// meshes to a node, and hide or show it. Nodes can have the numbers of
    /// meshes that are still to come.
    pub fn look(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if crate::look::is_due() && self.has_news() {
            self.look_now();
        }
    }

    /// Like [`Scene::look`], whatever the time.
    pub fn look_now(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(mut packer) = self.early.take_if(|_| crate::look::is_wanted()) {
            crate::look::send(self.part(&mut packer));
            self.early = Some(packer);
        }
    }

    /// Takes away the nodes of a draft. The meshes stay, for the final ones.
    pub fn start_nodes_again(&mut self) {
        self.nodes.clear();
        self.is_draft = false;
        self.early.iter_mut().for_each(Packer::start_nodes_again);
    }

    /// Gives meshes that are still to come other numbers: `order` has the old
    /// one of each, in the order in which they are going to be added.
    pub fn reorder_meshes(&mut self, order: &[usize]) {
        let mut numbers = vec![0; order.len()];
        for (new, old) in order.iter().enumerate() {
            numbers[*old] = new as u32;
        }
        for node in &mut self.nodes {
            node.meshes.iter_mut().for_each(|mesh| *mesh = numbers[*mesh as usize]);
            // A look shows those at the start that are made already.
            node.meshes.sort_unstable();
        }
    }

    pub fn mesh_count(&self) -> usize {
        self.early.as_ref().map_or(self.meshes.len(), Packer::len)
    }

    /// Whether there is anything in a mesh.
    pub fn shows(&self, mesh: u32) -> bool {
        self.early.as_ref().map_or_else(|| !self.meshes[mesh as usize].is_empty(), |packer| packer.shows(mesh))
    }

    pub fn has_colors(&self, mesh: u32) -> bool {
        self.early.as_ref().map_or_else(|| !self.meshes[mesh as usize].colors.is_empty(), |packer| packer.has_colors(mesh))
    }

    /// Gives a mesh this colour where it has none. The viewer must not have it yet.
    pub fn fill_colors(&mut self, mesh: u32, color: [u8; 4]) {
        if let Some(packer) = &mut self.early {
            return packer.fill_colors(mesh, color);
        }
        let mesh = &mut self.meshes[mesh as usize];
        mesh.colors.resize(mesh.positions.len(), DEFAULT_COLOR);
        mesh.colors.iter_mut().filter(|own| own[3] == 0).for_each(|own| *own = color);
    }

    /// Draws no edges but those that the file has, for a model with so many
    /// triangles that finding the sharp ones would take too long.
    pub fn drop_found_edges(&mut self) {
        self.without_edges = true;
        self.meshes.iter_mut().for_each(|mesh| _ = mesh.edges.get_or_insert_default());
        self.early.iter_mut().for_each(Packer::drop_found_edges);
    }

    pub fn triangles(&self, mesh: u32) -> usize {
        self.early.as_ref().map_or_else(|| self.meshes[mesh as usize].triangles.len(), |packer| packer.triangles(mesh))
    }

    pub fn add_node(&mut self, node: Node) -> u32 {
        self.nodes.push(node);
        (self.nodes.len() - 1) as u32
    }

    /// Shows all parts of a file that hides every one of them, rather than an
    /// empty view. `shows` tells whether there is anything in a mesh.
    pub fn show_hidden_model(&mut self, shows: impl Fn(u32) -> bool) {
        let mut shown: Vec<bool> = Vec::with_capacity(self.nodes.len());
        let (mut any, mut seen) = (false, false);
        for node in &self.nodes {
            let visible = node.visible && node.parent.is_none_or(|parent| shown[parent as usize]);
            shown.push(visible);
            let holds = node.missing.is_some() || node.meshes.iter().any(|mesh| shows(*mesh));
            any |= holds;
            seen |= holds && visible;
        }
        if any && !seen {
            self.nodes.iter_mut().for_each(|node| node.visible = true);
            self.notes.push("Every part of this file is hidden in it; all are shown here.".to_owned());
        }
    }

    /// Adds everything `other` holds next to what is here.
    pub fn append(&mut self, other: Self) {
        let (meshes, nodes) = (self.meshes.len() as u32, self.nodes.len() as u32);
        self.meshes.extend(other.meshes);
        self.nodes.extend(other.nodes.into_iter().map(|mut node| {
            node.parent = node.parent.map(|parent| parent + nodes);
            node.meshes.iter_mut().for_each(|mesh| *mesh += meshes);
            node
        }));
        self.notes.extend(other.notes);
    }
}

/// `outer` after `inner`.
pub(crate) fn compose(outer: &Placement, inner: &Placement) -> Placement {
    let mut result = [[0.0; 4]; 3];
    for (row, target) in outer.iter().zip(&mut result) {
        for (column, value) in target.iter_mut().enumerate() {
            *value = row[0] * inner[0][column] + row[1] * inner[1][column] + row[2] * inner[2][column];
        }
        target[3] += row[3];
    }
    result
}

pub(crate) fn apply(placement: &Placement, point: [f64; 3]) -> [f64; 3] {
    placement.map(|row| row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composes_in_order() {
        let mut shift = IDENTITY;
        shift[0][3] = 5.0;
        let turn = [[0.0, -1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
        let both = compose(&turn, &shift);
        assert_eq!(apply(&both, [1.0, 0.0, 0.0]), [0.0, 6.0, 0.0]);
        assert_eq!(apply(&turn, apply(&shift, [1.0, 0.0, 0.0])), [0.0, 6.0, 0.0]);
    }

    #[test]
    fn appends_with_the_right_numbers() {
        let mut first = Scene::default();
        let mesh = first.add_mesh(Mesh::default());
        let root = first.add_node(Node::new("A", None));
        let child = first.add_node(Node::new("B", Some(root)));
        first.nodes[child as usize].meshes.push(mesh);
        let mut both = first.clone();
        both.append(first);
        assert_eq!((both.meshes.len(), both.nodes.len()), (2, 4));
        assert_eq!((both.nodes[2].parent, both.nodes[3].parent), (None, Some(2)));
        assert_eq!(both.nodes[3].meshes, [1]);
    }

    #[test]
    fn meshes_can_come_in_another_order() {
        let mut scene = Scene::default();
        scene.add_node(Node { meshes: vec![0, 2], ..Node::new("A", None) });
        scene.add_node(Node { meshes: vec![1], ..Node::new("B", None) });
        scene.reorder_meshes(&[2, 1, 0]);
        assert_eq!((&scene.nodes[0].meshes[..], &scene.nodes[1].meshes[..]), (&[0, 2][..], &[1][..]));
        scene.reorder_meshes(&[1, 2, 0]);
        assert_eq!((&scene.nodes[0].meshes[..], &scene.nodes[1].meshes[..]), (&[1, 2][..], &[0][..]));
    }

    #[test]
    fn shows_a_model_that_hides_everything() {
        let edges = Some(vec![vec![[0.0; 3], [1.0; 3]]]);
        let mut scene = Scene { meshes: vec![Mesh { edges, ..Mesh::default() }], ..Scene::default() };
        let root = scene.add_node(Node { visible: false, ..Node::new("A", None) });
        scene.add_node(Node { meshes: vec![0], ..Node::new("B", Some(root)) });
        let mut partly = scene.clone();
        scene.show_hidden_model(|_| true);
        assert!(scene.nodes.iter().all(|node| node.visible) && scene.notes.len() == 1);
        partly.add_node(Node { meshes: vec![0], ..Node::new("C", None) });
        partly.show_hidden_model(|_| true);
        assert!(!partly.nodes[0].visible && partly.notes.is_empty());
    }
}
