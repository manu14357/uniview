//! Floors that stand for the whole ground: next to one of them the model
//! itself would be a dot.

use uniview_model::{Mesh, Placement, Scene, IDENTITY};

use crate::matrix::compose;

/// Lowest and highest corner.
pub type Extent = [[f64; 3]; 2];

/// How much longer than the whole model a floor is that is left out.
const FAR: f64 = 20.0;
const MOST_FLOORS: usize = 4;

const EMPTY: Extent = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];

fn grow(extent: &mut Extent, point: &[f64; 3]) {
    for k in 0..3 {
        // Quicker than `min` and `max`, which care for numbers that are none.
        if point[k] < extent[0][k] {
            extent[0][k] = point[k];
        }
        if point[k] > extent[1][k] {
            extent[1][k] = point[k];
        }
    }
}

pub fn extent(mesh: &Mesh) -> Extent {
    let mut extent = EMPTY;
    let lines = mesh.edges.iter().flatten().flatten().filter(|_| mesh.triangles.is_empty());
    mesh.positions.iter().chain(lines).for_each(|point| grow(&mut extent, point));
    extent
}

/// An extent as it is seen from outside of its part.
fn placed(extent: &Extent, at: &Placement) -> Extent {
    let center = [0, 1, 2].map(|k| (extent[0][k] + extent[1][k]) / 2.0);
    let half = [0, 1, 2].map(|k| (extent[1][k] - extent[0][k]) / 2.0);
    let middle = at.map(|row| row[0] * center[0] + row[1] * center[1] + row[2] * center[2] + row[3]);
    let reach = at.map(|row| row[0].abs() * half[0] + row[1].abs() * half[1] + row[2].abs() * half[2]);
    [[0, 1, 2].map(|k| middle[k] - reach[k]), [0, 1, 2].map(|k| middle[k] + reach[k])]
}

/// Hides floors that are many times larger than everything else. `extents` has
/// one for each mesh. Tells whether there was one.
pub fn hide(scene: &mut Scene, extents: &[Extent]) -> bool {
    let mut above: Vec<(Placement, bool)> = Vec::with_capacity(scene.nodes.len());
    let mut shown: Vec<(usize, Extent)> = Vec::new();
    for (i, node) in scene.nodes.iter().enumerate() {
        let (outer, visible) = node.parent.map_or((IDENTITY, true), |parent| above[parent as usize]);
        let (world, visible) = (compose(&outer, &node.placement), visible && node.visible);
        above.push((world, visible));
        let extents = node.meshes.iter().map(|mesh| &extents[*mesh as usize]).filter(|e| visible && e[0][0] <= e[1][0]);
        shown.extend(extents.map(|extent| (i, placed(extent, &world))));
    }
    let size = |e: &Extent| [0, 1, 2].map(|k| e[1][k] - e[0][k]);
    let longest = |e: &Extent| size(e).into_iter().fold(0.0, f64::max);
    let up = if scene.y_up { 1 } else { 2 };
    let flat = |e: &Extent| size(e)[up] <= longest(e) * 1e-3;
    let mut found = false;
    for _ in 0..MOST_FLOORS {
        let Some(at) = (0..shown.len()).max_by(|a, b| longest(&shown[*a].1).total_cmp(&longest(&shown[*b].1))) else {
            break;
        };
        let (node, floor) = shown.swap_remove(at);
        let mut rest = EMPTY;
        shown.iter().flat_map(|(_, e)| e).for_each(|corner| grow(&mut rest, corner));
        let reach = size(&rest).iter().map(|c| c * c).sum::<f64>().sqrt();
        let holds_others = scene.nodes.get(node + 1).is_some_and(|next| next.parent == Some(node as u32));
        if shown.is_empty() || holds_others || !flat(&floor) || reach <= 0.0 || longest(&floor) < reach * FAR {
            break;
        }
        scene.nodes[node].visible = false;
        found = true;
    }
    found
}
