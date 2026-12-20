//! Pictures and shapes of DrawingML: their place in the text. What they look
//! like is left as it is until a page is drawn.

use super::body::ContentReader;
use super::measure::{emu, twips};
use super::props::{origin_x, origin_y, position};
use crate::model::*;
use crate::props::{Edges, Origin, Position};
use std::rc::Rc;
use uniview_opc::xml::{parse_num, Reader, Start};

/// Reads `w:drawing`.
pub fn read<'a>(xml: &mut Reader<'a>, content: &mut ContentReader<'a>) -> Option<Content> {
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "inline" => {
                let found = inline(xml, content).map(|d| Content::Drawing(Rc::new(d)));
                return finish(xml, depth, found);
            }
            "anchor" => {
                let found = anchor(&tag, xml, content).map(|a| Content::Anchor(Rc::new(a)));
                return finish(xml, depth, found);
            }
            _ => {}
        }
    }
    None
}

fn finish(xml: &mut Reader, depth: usize, found: Option<Content>) -> Option<Content> {
    while xml.child(depth).is_some() {}
    found
}

/// The parts that both kinds share.
#[derive(Default)]
struct Common {
    size: Option<(f32, f32)>,
    extent: Edges<f32>,
    xml: Option<Rc<str>>,
    alt: Option<Rc<str>>,
    link: u32,
    hidden: bool,
}

impl Common {
    fn read<'a>(&mut self, tag: &Start<'a>, xml: &mut Reader<'a>, content: &mut ContentReader<'a>) {
        match tag.name {
            "extent" => {
                let side = |name| emu(tag, name).unwrap_or(0.0).max(0.0);
                self.size = Some((side("cx"), side("cy")));
            }
            "effectExtent" => {
                let side = |name| emu(tag, name).unwrap_or(0.0).clamp(0.0, 500.0);
                self.extent = Edges { top: side("t"), right: side("r"), bottom: side("b"), left: side("l") };
            }
            "docPr" => {
                self.hidden = tag.flag("hidden") == Some(true);
                self.alt = tag.attr("descr").filter(|d| !d.trim().is_empty()).map(Into::into);
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    if tag.name == "hlinkClick" {
                        let address = tag.rel("id").and_then(|id| content.part.rels.get(&id)?.external().map(Rc::from));
                        self.link = address.map_or(0, |address| content.links.add(Link::Address(address)));
                    }
                }
            }
            "graphic" => {
                let depth = xml.depth();
                let start = xml.position();
                while xml.child(depth).is_some() {}
                let inner = content.source.get(start..xml.position()).unwrap_or("");
                let end = inner.rfind("</").unwrap_or(inner.len());
                // The namespace of `a:` is often declared here and not at the root.
                let declared = declarations(content.source, start);
                let root = &content.part.root;
                self.xml = Some(format!("{root}<uv {declared}>{}</uv>", &inner[..end]).into());
            }
            _ => {}
        }
    }

    fn drawing(self, part: &Rc<str>) -> Option<Drawing> {
        let (width, height) = self.size?;
        let xml = self.xml.filter(|_| !self.hidden)?;
        Some(Drawing {
            width: width.min(5000.0),
            height: height.min(5000.0),
            extent: self.extent,
            graphic: Graphic::Xml { xml, part: part.clone() },
            alt: self.alt,
            link: self.link,
        })
    }
}

/// The namespaces that the tag which ends at `end` declares, as written.
fn declarations(source: &str, end: usize) -> String {
    let tag = source.get(..end).and_then(|before| before.rfind('<')).and_then(|at| source.get(at..end)).unwrap_or("");
    let mut found = String::new();
    for word in tag.split_ascii_whitespace() {
        let word = word.trim_end_matches(['>', '/']);
        if word.starts_with("xmlns") && word.matches(['"', '\'']).count() == 2 {
            found.push_str(word);
            found.push(' ');
        }
    }
    found
}

fn inline<'a>(xml: &mut Reader<'a>, content: &mut ContentReader<'a>) -> Option<Drawing> {
    let mut common = Common::default();
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        common.read(&tag, xml, content);
    }
    common.drawing(&content.part.name)
}

fn anchor<'a>(tag: &Start<'a>, xml: &mut Reader<'a>, content: &mut ContentReader<'a>) -> Option<Anchor> {
    let distance = |name| emu(tag, name).unwrap_or(0.0).clamp(0.0, 1000.0);
    let simple = tag.flag("simplePos") == Some(true);
    let mut common = Common::default();
    let mut a = Anchor {
        distance: Edges { top: distance("distT"), right: distance("distR"), bottom: distance("distB"), left: distance("distL") },
        behind: tag.flag("behindDoc") == Some(true),
        order: tag.int("relativeHeight").unwrap_or(0),
        in_cell: tag.flag("layoutInCell") != Some(false),
        overlap: tag.flag("allowOverlap") != Some(false),
        ..Anchor::default()
    };
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "simplePos" if simple => {
                (a.from_x, a.from_y) = (Origin::Page, Origin::Page);
                a.x = Position::Offset(emu(&tag, "x").unwrap_or(0.0));
                a.y = Position::Offset(emu(&tag, "y").unwrap_or(0.0));
            }
            "positionH" if !simple => {
                a.from_x = origin_x(tag.attr("relativeFrom").as_deref(), Origin::Column);
                a.x = place(xml);
            }
            "positionV" if !simple => {
                a.from_y = origin_y(tag.attr("relativeFrom").as_deref(), Origin::Paragraph);
                a.y = place(xml);
            }
            "sizeRelH" => {
                let from = origin_x(tag.attr("relativeFrom").as_deref(), Origin::Margin);
                a.relative_width = percent(xml).map(|part| (from, part));
            }
            "sizeRelV" => {
                let from = origin_y(tag.attr("relativeFrom").as_deref(), Origin::Margin);
                a.relative_height = percent(xml).map(|part| (from, part));
            }
            "wrapNone" => a.wrap = Wrap::None,
            "wrapTopAndBottom" => a.wrap = Wrap::TopAndBottom,
            "wrapSquare" | "wrapTight" | "wrapThrough" => {
                a.wrap = if tag.name == "wrapSquare" { Wrap::Square } else { Wrap::Tight };
                a.side = match tag.attr("wrapText").as_deref() {
                    Some("left") => WrapSide::Left,
                    Some("right") => WrapSide::Right,
                    Some("largest") => WrapSide::Largest,
                    _ => WrapSide::Both,
                };
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    if tag.name == "wrapPolygon" {
                        a.polygon = polygon(xml);
                    }
                }
            }
            _ => common.read(&tag, xml, content),
        }
    }
    a.drawing = common.drawing(&content.part.name)?;
    Some(a)
}

/// Reads `wp:positionH` and `wp:positionV`.
fn place(xml: &mut Reader) -> Position {
    let depth = xml.depth();
    let mut position = Position::default();
    while let Some(tag) = xml.child(depth) {
        let text = xml.text();
        match tag.name {
            "posOffset" => position = Position::Offset(parse_num(&text).unwrap_or(0.0) as f32 / 12_700.0),
            "pctPosHOffset" | "pctPosVOffset" => {
                position = Position::Part(parse_num(&text).unwrap_or(0.0) as f32 / 100_000.0);
            }
            "align" => {
                position = match text.trim() {
                    "center" => Position::Center,
                    "right" | "bottom" => Position::End,
                    "inside" => Position::Inside,
                    "outside" => Position::Outside,
                    _ => Position::Start,
                };
            }
            _ => {}
        }
    }
    position
}

/// Size as a part of the page; 0 means that the plain size counts.
fn percent(xml: &mut Reader) -> Option<f32> {
    let depth = xml.depth();
    let mut part = None;
    while let Some(tag) = xml.child(depth) {
        if tag.name.starts_with("pct") {
            part = parse_num(&xml.text()).map(|n| n as f32 / 100_000.0).filter(|part| *part > 0.0);
        }
    }
    part
}

fn polygon(xml: &mut Reader) -> Vec<(f32, f32)> {
    let depth = xml.depth();
    let mut points = Vec::new();
    while let Some(tag) = xml.child(depth) {
        // In parts of 21600 of the size.
        let at = |name| tag.num(name).unwrap_or(0.0) as f32 / 21_600.0;
        if points.len() < 2000 {
            points.push((at("x"), at("y")));
        }
    }
    points
}

/// Reads `w:tblpPr`.
pub fn table_float(tag: &Start) -> TableFloat {
    let distance = |name| twips(tag, name).unwrap_or(0.0).clamp(0.0, 1000.0);
    TableFloat {
        x: position(tag, "tblpXSpec", "tblpX"),
        y: position(tag, "tblpYSpec", "tblpY"),
        from_x: origin_x(tag.attr("horzAnchor").as_deref(), Origin::Column),
        from_y: origin_y(tag.attr("vertAnchor").as_deref(), Origin::Page),
        distance: Edges {
            top: distance("topFromText"),
            right: distance("rightFromText"),
            bottom: distance("bottomFromText"),
            left: distance("leftFromText"),
        },
    }
}
