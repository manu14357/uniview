//! The parts of an assembly.

use uniview_model::{Node, Placement};

use crate::container::{find, Container};
use crate::values::Values;
use crate::vector::{cross, dot};

pub struct Component {
    pub node: Node,
    /// Made from a part that stands for a whole family of them.
    pub is_variant: bool,
}

/// `unit` is what the assembly measures in, in millimetres.
pub fn read(file: &Container, root: u32, unit: f64) -> Option<(Vec<Component>, usize)> {
    const MEMBERS: &[u8] = b"\xe0\0members\0";
    let data = file.section("NeuAsmSld")?;
    let mut values = Values::new(&data, find(&data, MEMBERS)? + MEMBERS.len());
    let count = values.count(0)?;
    let mut components = Vec::with_capacity(count.min(data.len() / 16));
    for _ in 0..count {
        match component(&mut values, root, unit) {
            Some(component) => components.push(component),
            None => break,
        }
    }
    let missing = count - components.len();
    Some((components, missing))
}

fn component(values: &mut Values, root: u32, unit: f64) -> Option<Component> {
    const ASSEMBLY: u8 = 1;
    values.skip()?;
    values.expect(0xe3)?;
    values.next_int()?; // number
    let kind = values.next_byte()?;
    let name = values.text()?;
    let family = values.text()?;
    let file = if family.is_empty() { &name } else { &family };
    // Before the placement may come more about where the part is from.
    const FAR: usize = 4096;
    let start = values.at;
    let placement = (start..data_end(values, start + FAR)).find_map(|at| {
        values.at = at;
        placement(values, unit)
    })?;
    let mut node = Node::new(name.clone(), Some(root));
    node.placement = placement;
    node.missing = Some(format!("{}.{}", file.to_lowercase(), if kind == ASSEMBLY { "asm" } else { "prt" }));
    Some(Component { node, is_variant: !family.is_empty() && family != name })
}

fn data_end(values: &Values, most: usize) -> usize {
    values.data.len().min(most)
}

fn placement(values: &mut Values, unit: f64) -> Option<Placement> {
    let [x, y, z, origin]: [[f64; 3]; 4] = [values.list()?, values.list()?, values.list()?, values.list()?];
    // A mirrored part has its last axis the other way.
    let off = dot(cross(x, y), z).abs() - 1.0;
    let is_turn = [dot(x, x) - 1.0, dot(y, y) - 1.0, dot(z, z) - 1.0, dot(x, y), off].iter().all(|off| off.abs() < 1e-6);
    is_turn.then(|| [0, 1, 2].map(|k| [x[k], y[k], z[k], origin[k] * unit]))
}
