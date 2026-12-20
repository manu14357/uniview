//! What lies over the cells: pictures, and where charts and shapes go.

use uniview_opc::relationships::is_safe_link;
use uniview_opc::tree::Node;
use uniview_opc::Relationships;

use crate::drawing::{Anchor, Content, Corner, Drawing, Offset, Picture};
use crate::grid::{MAX_COLS, MAX_ROWS};
use crate::parts::Parts;

/// English metric units in a CSS pixel.
pub const EMU: f64 = 9525.0;

/// More than this in one sheet is left out.
const MOST: usize = 20_000;

pub fn read(parts: &Parts, part: &str, images: &mut Vec<String>, drawings: &mut Vec<Drawing>) {
    let Some(tree) = parts.tree(part) else { return };
    let rels = parts.rels(part);
    for node in tree.root().into_iter().flat_map(|root| root.children()) {
        if drawings.len() >= MOST {
            return;
        }
        let Some(anchor) = anchor(node) else { continue };
        for child in node.children() {
            let hidden = child.descendants().find(|n| n.name() == "cNvPr").and_then(|n| n.flag("hidden"));
            if hidden == Some(true) {
                continue;
            }
            let content = match child.name() {
                "pic" => picture(child, &rels, images).map(Content::Picture),
                "graphicFrame" => {
                    let chart = child.at("graphic/graphicData/chart").and_then(|n| n.rel("id"));
                    chart.and_then(|id| rels.part(id)).map(|part| Content::Chart(part.to_string()))
                }
                "sp" | "grpSp" | "cxnSp" => Some(Content::Shape { part: part.to_string(), node: child.id() }),
                _ => None,
            };
            drawings.extend(content.map(|content| Drawing { anchor, content }));
        }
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

fn picture(node: Node, rels: &Relationships, images: &mut Vec<String>) -> Option<Picture> {
    let fill = node.child("blipFill")?;
    let blip = fill.child("blip")?;
    // Pictures outside of the file are never loaded.
    let part = rels.part(blip.rel("embed")?)?;
    let image = images.iter().position(|known| known == part).unwrap_or_else(|| {
        images.push(part.to_string());
        images.len() - 1
    });
    let crop = fill.child("srcRect");
    let cut = |name: &str| crop.and_then(|n| n.num(name)).unwrap_or(0.0) / 100_000.0;
    let xfrm = node.at("spPr/xfrm");
    let about = node.at("nvPicPr/cNvPr");
    let link = about.and_then(|n| n.child("hlinkClick")).and_then(|n| n.rel("id")).and_then(|id| rels.get(id)?.external());
    let opacity = blip.child("alphaModFix").and_then(|n| n.num("amt")).unwrap_or(100_000.0) / 100_000.0;
    let flip = |name: &str| xfrm.and_then(|n| n.flag(name)).unwrap_or(false);
    Some(Picture {
        image: image as u32,
        crop: ["l", "t", "r", "b"].map(cut),
        rotation: xfrm.and_then(|n| n.num("rot")).unwrap_or(0.0) / 60_000.0,
        flip: (flip("flipH"), flip("flipV")),
        opacity: opacity.clamp(0.0, 1.0),
        alt: about.and_then(|n| n.attr("descr").or(n.attr("title"))).unwrap_or("").to_string(),
        link: link.filter(|link| is_safe_link(link)).map(str::to_string),
    })
}
