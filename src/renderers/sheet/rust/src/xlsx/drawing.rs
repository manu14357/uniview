//! What lies over the cells: where it goes, and where the file tells about it.

use std::rc::Rc;

use uniview_opc::relationships::is_safe_link;
use uniview_opc::tree::Node;

use crate::art::is_drawn;
use crate::drawing::{Anchor, Content, Corner, Drawing, Offset};
use crate::grid::{MAX_COLS, MAX_ROWS};
use crate::parts::Parts;

/// English metric units in a CSS pixel.
pub const EMU: f64 = 9525.0;

/// More than this in one sheet is left out.
const MOST: usize = 20_000;

pub fn read(parts: &Parts, part: &str, drawings: &mut Vec<Drawing>) {
    let Some(tree) = parts.tree(part) else { return };
    let (rels, part) = (parts.rels(part), Rc::<str>::from(part));
    for node in tree.root().into_iter().flat_map(|root| root.children()).take(MOST) {
        let Some(anchor) = anchor(node) else { continue };
        let Some(shape) = node.children().find(|child| is_drawn(child.name())) else { continue };
        let about = shape.children().find(|child| child.name().starts_with("nv")).and_then(|n| n.child("cNvPr"));
        if about.and_then(|n| n.flag("hidden")) == Some(true) {
            continue;
        }
        let link = about.and_then(|n| n.child("hlinkClick")).and_then(|n| rels.get(n.rel("id")?)?.external());
        let alt = about.and_then(|n| n.attr("descr").or(n.attr("title"))).unwrap_or("");
        drawings.push(Drawing {
            anchor,
            content: Content::Shapes { part: part.clone(), node: node.id() },
            alt: alt.to_string(),
            link: link.filter(|link| is_safe_link(link)).map(str::to_string),
        });
    }
}

fn anchor(node: Node) -> Option<Anchor> {
    let pixels = |node: Option<Node>, name: &str| node.and_then(|n| n.num(name)).unwrap_or(0.0) / EMU;
    let ext = node.child("ext");
    let size = || (pixels(ext, "cx"), pixels(ext, "cy"));
    match node.name() {
        "twoCellAnchor" => Some(Anchor::Between(corner(node.child("from")?), corner(node.child("to")?))),
        "oneCellAnchor" => {
            let (width, height) = size();
            Some(Anchor::Sized(corner(node.child("from")?), width, height))
        }
        "absoluteAnchor" => {
            let (pos, (width, height)) = (node.child("pos"), size());
            Some(Anchor::Fixed(pixels(pos, "x"), pixels(pos, "y"), width, height))
        }
        _ => None,
    }
}

fn corner(node: Node) -> Corner {
    let number = |name: &str| node.child(name).and_then(|n| uniview_opc::xml::parse_num(n.text())).unwrap_or(0.0);
    Corner {
        col: number("col").clamp(0.0, f64::from(MAX_COLS)) as u32,
        x: Offset::Pixels(number("colOff") / EMU),
        row: number("row").clamp(0.0, f64::from(MAX_ROWS)) as u32,
        y: Offset::Pixels(number("rowOff") / EMU),
    }
}
