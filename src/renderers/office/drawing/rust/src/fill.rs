//! What areas are filled with: colours, gradients, pictures and patterns.

use uniview_opc::{Node, Package, Relationships};

use crate::color::Color;
use crate::geometry::{point, Matrix, Path, Point, Rect};
use crate::list::{List, Rule};
use crate::media::{Media, PictureKind, PictureSource};
use crate::outline::EMU;
use crate::paint::{GradientStop, Paint, PictureEffect};
use crate::theme::{percent, Colors};

mod patterns;

pub use patterns::pattern_rows;

/// What an element may refer to: the part it is in, and the pictures of the
/// document.
#[derive(Clone, Copy)]
pub struct PartLinks<'a> {
    pub package: &'a Package,
    pub rels: &'a Relationships,
    pub media: &'a Media,
}

impl<'a> From<&PartLinks<'a>> for PictureSource<'a> {
    fn from(links: &PartLinks<'a>) -> Self {
        Self { media: links.media, package: Some(links.package) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    None,
    Solid(Color),
    Gradient(Gradient),
    Picture(PictureFill),
    Pattern { rows: [u8; 8], front: Color, back: Color },
    /// The fill of the group around the shape.
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientShape {
    /// Towards `angle` (degrees); `scaled`: in a square that is then stretched
    /// to the shape.
    Linear { angle: f32, scaled: bool },
    /// From the rectangle `focus` (shares of the shape) outwards, in circles.
    Circle { focus: Rect },
    /// The same in rectangles.
    Box { focus: Rect },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub stops: Vec<GradientStop>,
    pub shape: GradientShape,
    /// Whether it turns with the shape.
    pub turns: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Spread {
    /// Over the shape, leaving out these shares at left, top, right and
    /// bottom (negative: reaching over the edge).
    Stretch([f32; 4]),
    /// Repeated, in this size and moved by this much from where `anchor` (0 to
    /// 1 in both directions) of shape and tile meet.
    Tile { width: f32, height: f32, dx: f32, dy: f32, anchor: Point },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PictureFill {
    pub picture: u32,
    /// The part of the picture to use, as shares.
    pub part: Rect,
    pub spread: Spread,
    pub opacity: f32,
    pub effects: Vec<PictureEffect>,
    /// It is made of drawing commands, which the page cannot show as a picture.
    pub metafile: bool,
}

impl From<Color> for Fill {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

/// The elements that say how to fill something.
const FILLS: [&str; 6] = ["solidFill", "gradFill", "blipFill", "pattFill", "noFill", "grpFill"];

impl Fill {
    /// The fill among the children of `parent`, such as `p:spPr` or `a:ln`.
    pub fn inside(parent: Node, colors: &Colors, links: &PartLinks) -> Option<Self> {
        parent.children().find(|child| FILLS.contains(&child.name())).map(|node| Self::new(node, colors, links))
    }

    /// From an element such as `a:solidFill`.
    pub fn new(node: Node, colors: &Colors, links: &PartLinks) -> Self {
        match node.name() {
            "solidFill" => colors.inside(node).map_or(Self::None, Self::Solid),
            "gradFill" => Gradient::new(node, colors).map_or(Self::None, Self::Gradient),
            "blipFill" => PictureFill::new(node, colors, links).map_or(Self::None, Self::Picture),
            "pattFill" => {
                let color = |name, usual| node.child(name).and_then(|n| colors.inside(n)).unwrap_or(usual);
                let (front, back) = (color("fgClr", Color::BLACK), color("bgClr", Color::WHITE));
                Self::Pattern { rows: pattern_rows(node.attr("prst").unwrap_or("")), front, back }
            }
            "grpFill" => Self::Group,
            _ => Self::None,
        }
    }

    /// This with another fill on top (`a:fillOverlay`), which `blend` says how
    /// to mix. Over anything but one colour, the upper one covers the lower.
    pub(crate) fn overlaid(self, above: Self, blend: &str) -> Self {
        let Self::Solid(below) = self else { return if self.is_none() { self } else { above } };
        let mix = |above: u8, below: u8| {
            let (a, b) = (u16::from(above), u16::from(below));
            match blend {
                "mult" => a * b / 255,
                "screen" => a + b - a * b / 255,
                "darken" => a.min(b),
                "lighten" => a.max(b),
                _ => a,
            }
        };
        above.map_colors(|color| {
            let mixed = Color::rgb(mix(color.r, below.r) as u8, mix(color.g, below.g) as u8, mix(color.b, below.b) as u8);
            Color { a: below.a, ..below.mix(mixed, f32::from(color.a) / 255.0) }
        })
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// One colour that stands for the whole fill, for text and thin lines.
    pub fn main_color(&self) -> Option<Color> {
        match self {
            Self::Solid(color) => Some(*color),
            Self::Gradient(gradient) => gradient.stops.first().map(|stop| stop.color),
            Self::Pattern { front, .. } => Some(*front),
            _ => None,
        }
    }

    /// Change every colour, for the lighter and darker sides of a shape.
    pub fn map_colors(&self, change: impl Fn(Color) -> Color) -> Self {
        match self {
            Self::Solid(color) => Self::Solid(change(*color)),
            Self::Gradient(gradient) => {
                let stops = gradient.stops.iter().map(|stop| GradientStop { color: change(stop.color), ..*stop });
                Self::Gradient(Gradient { stops: stops.collect(), ..gradient.clone() })
            }
            Self::Pattern { rows, front, back } => {
                Self::Pattern { rows: *rows, front: change(*front), back: change(*back) }
            }
            other => other.clone(),
        }
    }

    /// As one paint for something that fills `rect`, where that is possible: a
    /// gradient of rectangles becomes one of circles.
    pub fn paint(&self, rect: Rect) -> Option<Paint> {
        match self {
            Self::None | Self::Group => None,
            Self::Solid(color) => Some(Paint::Solid(*color)),
            Self::Gradient(gradient) => Some(gradient.paint(rect)),
            Self::Picture(picture) => Some(picture.paint(rect)),
            Self::Pattern { rows, front, back } => Some(Paint::Pattern { rows: *rows, front: *front, back: *back }),
        }
    }

    /// Fill `path`, the outline of something in `rect`.
    pub fn draw(&self, list: &mut List, path: &Path, rect: Rect, rule: Rule) {
        if let Self::Gradient(Gradient { stops, shape: GradientShape::Box { focus }, .. }) = self {
            draw_box_gradient(list, path, rect, rule, stops, *focus);
        } else if let Some(paint) = self.paint(rect) {
            list.fill(path, &paint, rule);
        }
    }
}

impl Gradient {
    fn new(node: Node, colors: &Colors) -> Option<Self> {
        let mut stops: Vec<GradientStop> = node
            .child("gsLst")?
            .all("gs")
            .filter_map(|gs| {
                let offset = percent(gs, "pos").unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                Some(GradientStop { offset, color: colors.inside(gs)? })
            })
            .take(256)
            .collect();
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        if stops.is_empty() {
            return None;
        }
        let shape = match (node.child("path"), node.child("lin")) {
            (Some(path), _) => {
                let to = path.child("fillToRect");
                let side = |name| to.and_then(|to| percent(to, name)).unwrap_or(0.0) as f32;
                let focus = Rect::around(point(side("l"), side("t")), point(1.0 - side("r"), 1.0 - side("b")));
                match path.attr("path") {
                    Some("rect" | "shape") => GradientShape::Box { focus },
                    _ => GradientShape::Circle { focus },
                }
            }
            (None, Some(lin)) => GradientShape::Linear {
                angle: (lin.num("ang").unwrap_or(0.0) / 60_000.0) as f32,
                scaled: lin.flag("scaled").unwrap_or(false),
            },
            (None, None) => GradientShape::Linear { angle: 0.0, scaled: false },
        };
        Some(Self { stops, shape, turns: node.flag("rotWithShape").unwrap_or(true) })
    }

    pub fn paint(&self, rect: Rect) -> Paint {
        let (center, stops) = (rect.center(), self.stops.clone());
        match self.shape {
            GradientShape::Linear { angle, scaled } => {
                let (sin, cos) = angle.to_radians().sin_cos();
                let (x, y) = if scaled { (cos * rect.height, sin * rect.width) } else { (cos, sin) };
                let length = x.hypot(y);
                let (x, y) = if length > 0.0 { (x / length, y / length) } else { (1.0, 0.0) };
                // From corner to corner, seen in this direction.
                let reach = (x.abs() * rect.width + y.abs() * rect.height) / 2.0;
                let end = |sign: f32| point(center.x + sign * x * reach, center.y + sign * y * reach);
                Paint::Linear { from: end(-1.0), to: end(1.0), stops }
            }
            GradientShape::Circle { focus } | GradientShape::Box { focus } => {
                let middle = point(rect.x + rect.width * focus.center().x, rect.y + rect.height * focus.center().y);
                let reach = rect.corners().iter().map(|corner| corner.distance(middle)).fold(0.0, f32::max);
                let inner = (focus.width * rect.width).hypot(focus.height * rect.height) / 2.0;
                let inner = if inner < reach * 0.98 { inner } else { 0.0 };
                Paint::Radial { from: (middle, inner), to: (middle, reach), matrix: Matrix::IDENTITY, stops }
            }
        }
    }
}

/// A gradient whose steps are rectangles: four sides, each with a gradient of
/// its own, around the middle.
fn draw_box_gradient(list: &mut List, path: &Path, rect: Rect, rule: Rule, stops: &[GradientStop], focus: Rect) {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return };
    let inner = Rect::new(
        rect.x + rect.width * focus.x,
        rect.y + rect.height * focus.y,
        rect.width * focus.width,
        rect.height * focus.height,
    );
    list.scope(|list| {
        list.clip(path, rule);
        // A little larger, so that no background shows where the sides meet.
        list.fill(&Path::rect(rect.grown(1.0)), &last.color.into(), Rule::NonZero);
        let (outside, inside) = (rect.corners(), inner.corners());
        for side in 0..4 {
            let next = (side + 1) % 4;
            let (from, to) = if side % 2 == 0 {
                (point(0.0, inside[side].y), point(0.0, outside[side].y))
            } else {
                (point(inside[side].x, 0.0), point(outside[side].x, 0.0))
            };
            if from == to {
                continue;
            }
            let mut shape = Path::default();
            shape.polygon(&[outside[side], outside[next], inside[next], inside[side]], true);
            list.fill(&shape, &Paint::Linear { from, to, stops: stops.to_vec() }, Rule::NonZero);
        }
        list.fill(&Path::rect(inner.grown(0.3)), &first.color.into(), Rule::NonZero);
    });
}

/// `l t r b` of `a:srcRect` and the like, as shares.
fn sides(node: Option<Node>) -> [f32; 4] {
    let side = |name| node.and_then(|node| percent(node, name)).unwrap_or(0.0).clamp(-100.0, 100.0) as f32;
    ["l", "t", "r", "b"].map(side)
}

impl PictureFill {
    /// From `a:blipFill` or `p:blipFill`. `None` if the picture is missing or
    /// outside the file: those are never loaded.
    pub fn new(node: Node, colors: &Colors, links: &PartLinks) -> Option<Self> {
        let blip = node.child("blip")?;
        let vector = blip.descendants().find(|n| n.name() == "svgBlip").and_then(|svg| svg.rel("embed"));
        let found = |id: Option<&str>| links.rels.part(id?).filter(|part| links.package.contains(part));
        let name = found(vector).or_else(|| found(blip.rel("embed")))?;
        let info = links.media.info(links.package, name);
        let [left, top, right, bottom] = sides(node.child("srcRect"));
        let part = Rect::new(left, top, 1.0 - left - right, 1.0 - top - bottom);
        let part = if part.is_empty() { Rect::new(0.0, 0.0, 1.0, 1.0) } else { part };
        let spread = match node.child("tile") {
            Some(tile) if info.width > 0 && info.height > 0 => {
                let scale = |name| percent(tile, name).unwrap_or(1.0).abs().clamp(0.001, 100.0) as f32;
                let offset = |name| (tile.num(name).unwrap_or(0.0) / EMU) as f32;
                Spread::Tile {
                    width: info.width as f32 / info.density * scale("sx"),
                    height: info.height as f32 / info.density * scale("sy"),
                    dx: offset("tx"),
                    dy: offset("ty"),
                    anchor: anchor(tile.attr("algn").unwrap_or("tl")),
                }
            }
            _ => Spread::Stretch(sides(node.at("stretch/fillRect"))),
        };
        let (effects, opacity) = blip_effects(blip, colors);
        Some(Self { part, spread, opacity, effects, ..Self::plain(name, links)? })
    }

    /// The whole picture as it is. `None` if the file does not have it.
    pub(crate) fn plain(name: &str, links: &PartLinks) -> Option<Self> {
        if !links.package.contains(name) {
            return None;
        }
        let info = links.media.info(links.package, name);
        Some(Self {
            picture: links.media.part(name),
            part: Rect::new(0.0, 0.0, 1.0, 1.0),
            spread: Spread::Stretch([0.0; 4]),
            opacity: 1.0,
            effects: Vec::new(),
            metafile: matches!(info.kind, PictureKind::Emf | PictureKind::Wmf),
        })
    }

    /// Where the whole picture goes when its part fills `rect`.
    pub fn whole(&self, rect: Rect) -> Rect {
        let to = match self.spread {
            Spread::Stretch([left, top, right, bottom]) => Rect::new(
                rect.x + left * rect.width,
                rect.y + top * rect.height,
                rect.width * (1.0 - left - right),
                rect.height * (1.0 - top - bottom),
            ),
            Spread::Tile { width, height, dx, dy, anchor } => Rect::new(
                rect.x + (rect.width - width) * anchor.x + dx,
                rect.y + (rect.height - height) * anchor.y + dy,
                width,
                height,
            ),
        };
        let (width, height) = (to.width / self.part.width, to.height / self.part.height);
        Rect::new(to.x - self.part.x * width, to.y - self.part.y * height, width, height)
    }

    fn paint(&self, rect: Rect) -> Paint {
        let whole = self.whole(rect);
        Paint::Picture {
            picture: self.picture,
            matrix: Matrix::new(whole.width, 0.0, 0.0, whole.height, whole.x, whole.y),
            tile: matches!(self.spread, Spread::Tile { .. }),
            opacity: self.opacity,
            effects: self.effects.clone(),
        }
    }
}

/// `ctr`, `br` and so on as shares of the free room.
fn anchor(name: &str) -> Point {
    match name {
        "t" => point(0.5, 0.0),
        "tr" => point(1.0, 0.0),
        "l" => point(0.0, 0.5),
        "ctr" => point(0.5, 0.5),
        "r" => point(1.0, 0.5),
        "bl" => point(0.0, 1.0),
        "b" => point(0.5, 1.0),
        "br" => point(1.0, 1.0),
        _ => point(0.0, 0.0),
    }
}

/// The colour changes and the opacity of `a:blip`.
fn blip_effects(blip: Node, colors: &Colors) -> (Vec<PictureEffect>, f32) {
    let (mut effects, mut opacity) = (Vec::new(), 1.0);
    for change in blip.children().take(32) {
        let number = |name| percent(change, name).unwrap_or(0.0).clamp(-1.0, 1.0) as f32;
        match change.name() {
            "alphaModFix" => opacity *= percent(change, "amt").unwrap_or(1.0).clamp(0.0, 1.0) as f32,
            "grayscl" => effects.push(PictureEffect::Gray),
            "biLevel" => effects.push(PictureEffect::BlackWhite(number("thresh"))),
            "lum" => effects.push(PictureEffect::Brightness(number("bright"), number("contrast"))),
            "duotone" => {
                let mut both = change.children().filter_map(|child| colors.color(child));
                if let (Some(dark), Some(bright)) = (both.next(), both.next()) {
                    effects.push(PictureEffect::Duotone(dark, bright));
                }
            }
            "clrChange" => {
                let color = |name| change.child(name).and_then(|n| colors.inside(n));
                if let (Some(from), Some(to)) = (color("clrFrom"), color("clrTo")) {
                    effects.push(PictureEffect::Replace(from, to));
                }
            }
            _ => {}
        }
    }
    (effects, opacity)
}

#[cfg(test)]
mod tests;
