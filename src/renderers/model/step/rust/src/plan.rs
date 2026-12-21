//! Turns the shapes of a file into triangles. That takes most of the time, so
//! the bodies of a large file can be shared out among several workers.

use std::cmp::Reverse;
use std::ops::Range;

use uniview_brep::{largest_first, limits, Extent, Limits, Mesher, Shape, Wire};
use uniview_model::{Mesh, Node, Placement, Scene};

use crate::tree::compose;

/// Shares with less work than this, counted as in [`work`], are not worth the way.
const LEAST_WORK: usize = 4_000;
/// So many shares for each helper, one after the other: the model then grows on
/// the screen. The largest bodies are in the first ones.
const ROUNDS: usize = 4;

/// Where the triangles of a mesh come from.
pub enum Source {
    Body(Solid),
    Stored(Mesh),
}

pub struct Solid {
    /// Number of the body.
    pub body: u32,
    /// It is made of flat facets only.
    pub faceted: bool,
    /// The faces of each shell, if these are closed.
    pub shells: Vec<Range<u32>>,
}

/// A scene whose meshes are still to be made: mesh `i` from source `i`.
pub struct Plan {
    shape: Shape,
    /// Surfaces that could not be read.
    lost: usize,
    sources: Vec<Source>,
    /// For each body of the shape.
    limits: Vec<Limits>,
    scene: Scene,
}

impl Plan {
    /// How exact a body has to be depends on the size of all.
    pub fn new(shape: Shape, lost: usize, sources: Vec<Source>, scene: Scene) -> Self {
        let extents: Vec<Extent> = (0..shape.body_count()).map(|b| shape.extent(b as u32)).collect();
        let mut whole = Extent::NONE;
        extents.iter().for_each(|extent| whole.join(extent));
        let limits = extents.iter().map(|extent| limits(whole.size(), extent.size())).collect();
        Self { shape, lost, sources, limits, scene }
    }

    pub fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn size(&self, source: &Source) -> f64 {
        match source {
            Source::Body(solid) => self.shape.extent(solid.body).size(),
            Source::Stored(_) => f64::INFINITY,
        }
    }

    /// Makes the meshes that were not given away.
    pub fn finish(mut self) -> Scene {
        // Those that are ready come first, then the largest bodies.
        let order = largest_first(&self.sources.iter().map(|source| self.size(source)).collect::<Vec<_>>());
        self.scene.reorder_meshes(&order);
        let mut sources: Vec<Option<Source>> = self.sources.into_iter().map(Some).collect();
        let mut mesher = Mesher::new(&self.shape);
        let (mut drawn, mut refused) = (0, self.lost);
        for source in order.into_iter().filter_map(|i| sources[i].take()) {
            let mesh = match source {
                Source::Stored(mesh) => mesh,
                Source::Body(Solid { body, faceted, shells }) => {
                    let mut mesh = mesher.body(body, self.limits[body as usize]);
                    mesh.turn_shells(&shells);
                    drawn += mesh.faces.len();
                    refused += mesh.refused.len();
                    Mesh {
                        positions: mesh.positions,
                        normals: mesh.normals,
                        colors: mesh.colors,
                        triangles: mesh.triangles,
                        // Of facets only the sharp sides are edges.
                        edges: if faceted { None } else { Some(mesh.edges) },
                    }
                }
            };
            self.scene.add_mesh(mesh);
            self.scene.look();
        }
        if self.scene.share.is_some() {
            self.scene.share = Some([refused, drawn]);
        } else if refused > 0 {
            self.scene.notes.insert(0, format!("{refused} of {} surfaces could not be drawn.", refused + drawn));
        }
        self.scene
    }

    /// Gives shares of the work away, each as bytes for [`open_share`], so that
    /// up to `helpers` others have as much to do as this one. This plan keeps
    /// what it needs to make the rest.
    pub fn share_out(&mut self, helpers: usize) -> Vec<Vec<u8>> {
        self.share_out_by(helpers, LEAST_WORK)
    }

    pub(crate) fn share_out_by(&mut self, helpers: usize, least: usize) -> Vec<Vec<u8>> {
        let work: Vec<usize> = self.sources.iter().map(|source| match source {
            Source::Body(solid) => work(&self.shape, solid.body),
            Source::Stored(_) => 0,
        }).collect();
        let most = work.iter().sum::<usize>() / least;
        let helpers = helpers.min(most);
        if helpers == 0 || !self.shape.can_split() {
            return Vec::new();
        }
        // The largest bodies in the first round.
        let sizes: Vec<f64> = self.sources.iter().map(|source| self.size(source)).collect();
        let order: Vec<usize> = largest_first(&sizes).into_iter().filter(|i| work[*i] > 0).collect();
        let rounds = (most / helpers).min(ROUNDS);
        let all: usize = work.iter().sum();
        // What the own share, and after it each helper, has to do in all rounds.
        let mut load = vec![0; helpers + 1];
        let mut owner = vec![0; work.len()];
        let (mut from, mut done) = (0, 0);
        for round in 0..rounds {
            let start = from;
            while from < order.len() && done * rounds < all * (round + 1) {
                done += work[order[from]];
                from += 1;
            }
            // Those with the most work first, each to the one that has the least to do.
            let mut bodies = order[start..from].to_vec();
            bodies.sort_by_key(|i| Reverse(work[*i]));
            for i in bodies {
                let least = (0..=helpers).min_by_key(|k| load[*k]).expect("there is at least one");
                load[least] += work[i];
                owner[i] = if least == 0 { 0 } else { round * helpers + least };
            }
        }
        // What is hidden and where things are is known only here.
        self.scene.show_hidden_model(|_| true);
        self.scene.share = Some([0; 2]);
        let placed = placed(&self.scene);
        // The viewer gets the parts before the shares, which only have numbers for them.
        self.scene.pack_early();
        self.scene.look_now();
        let shares = (1..=helpers * rounds).filter(|share| owner.contains(share)).map(|share| self.write(share, &owner, &placed)).collect();
        self.keep(&owner);
        shares
    }

    fn write(&self, share: usize, owner: &[usize], placed: &[(Placement, bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut numbers = vec![u32::MAX; owner.len()];
        let mut solids = Vec::new();
        for (i, source) in self.sources.iter().enumerate().filter(|(i, _)| owner[*i] == share) {
            let Source::Body(solid) = source else { continue };
            numbers[i] = solids.len() as u32;
            solids.push(solid);
        }
        (solids.len() as u32).put(&mut out);
        for solid in &solids {
            let first = self.shape.faces_of(solid.body).start;
            let shells: Vec<[u32; 2]> = solid.shells.iter().map(|shell| [shell.start - first, shell.end - first]).collect();
            let Limits { chord, angle } = self.limits[solid.body as usize];
            ((solid.faceted, shells), [chord, angle]).put(&mut out);
        }
        let mut nodes = Vec::new();
        for (i, node) in self.scene.nodes.iter().enumerate() {
            let meshes: Vec<u32> = node.meshes.iter().map(|mesh| numbers[*mesh as usize]).filter(|mesh| *mesh != u32::MAX).collect();
            if !meshes.is_empty() {
                let (placement, visible) = placed[i];
                nodes.push((i as u32, ((placement, visible), (node.color, meshes))));
            }
        }
        nodes.put(&mut out);
        self.shape.write(&solids.iter().map(|solid| solid.body).collect::<Vec<_>>(), &mut out);
        out
    }

    /// Forgets the meshes of others.
    fn keep(&mut self, owner: &[usize]) {
        let mut numbers = Vec::with_capacity(owner.len());
        let mut count = 0;
        for share in owner {
            numbers.push((*share == 0).then_some(count));
            count += u32::from(*share == 0);
        }
        let mut own = owner.iter().map(|share| *share == 0);
        self.sources.retain(|_| own.next().expect("one for each source"));
        for node in &mut self.scene.nodes {
            node.meshes = node.meshes.iter().filter_map(|mesh| numbers[*mesh as usize]).collect();
        }
    }
}

/// About how long it takes to mesh a body.
fn work(shape: &Shape, body: u32) -> usize {
    shape.faces_of(body).map(|face| 4 + shape.loops_of(face).map(<[_]>::len).sum::<usize>()).sum::<usize>() + shape.wires_of(body).len()
}

/// Where each node is in the whole model, and whether it can be seen.
fn placed(scene: &Scene) -> Vec<(Placement, bool)> {
    let mut placed: Vec<(Placement, bool)> = Vec::with_capacity(scene.nodes.len());
    for node in &scene.nodes {
        placed.push(match node.parent {
            Some(parent) => {
                let (placement, visible) = placed[parent as usize];
                (compose(&placement, &node.placement), visible && node.visible)
            }
            None => (node.placement, node.visible),
        });
    }
    placed
}

/// The scene of one share, and the numbers that its nodes have in the whole model.
pub fn open_share(mut data: &[u8]) -> Option<(Scene, Vec<u32>)> {
    let data = &mut data;
    let (mut sources, mut limits) = (Vec::new(), Vec::new());
    type Work = ((bool, Vec<[u32; 2]>), [f64; 2]);
    let solids: Vec<Work> = Wire::get(data)?;
    for (body, ((faceted, shells), [chord, angle])) in solids.into_iter().enumerate() {
        let shells = shells.into_iter().map(|[start, end]| start..end).collect();
        sources.push(Source::Body(Solid { body: body as u32, faceted, shells }));
        limits.push(Limits { chord, angle });
    }
    let mut scene = Scene { share: Some([0; 2]), ..Scene::default() };
    scene.pack_early();
    let mut numbers = Vec::new();
    type Placed = (u32, ((Placement, bool), (Option<[u8; 4]>, Vec<u32>)));
    for (number, ((placement, visible), (color, meshes))) in Vec::<Placed>::get(data)? {
        scene.add_node(Node { placement, visible, color, meshes, ..Node::new("", None) });
        numbers.push(number);
    }
    let shape = Shape::read(data)?;
    // The shells count faces from the first one of their body.
    for source in &mut sources {
        let Source::Body(solid) = source else { continue };
        let first = shape.faces_of(solid.body).start;
        solid.shells.iter_mut().for_each(|shell| *shell = shell.start + first..shell.end + first);
    }
    Some((Plan { shape, lost: 0, sources, limits, scene }.finish(), numbers))
}
