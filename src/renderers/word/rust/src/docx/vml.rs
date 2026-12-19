//! VML, the drawing language of older files: pictures of embedded objects,
//! watermarks, text boxes and lines.

use super::body::{ContentReader, Part};
use super::measure::{hex_color, length};
use super::props::{origin_x, origin_y};
use crate::model::*;
use crate::props::{CellAlign, Edges, Origin, Position, Rgb, TextDirection};
use crate::shapes::{kind_of_type, vml_path};
use std::collections::HashMap;
use std::rc::Rc;
use uniview_opc::xml::{parse_num, Reader, Start};

/// The drawings in a `w:pict` or `w:object`, given as text.
pub fn read(raw: &str, outer: &mut ContentReader) -> Vec<Content> {
    let source = format!("{}{raw}", outer.part.root);
    let mut xml = Reader::new(&source);
    xml.root();
    let Some(_) = xml.child(1) else { return Vec::new() };
    let mut content = ContentReader::new(outer.part, outer.links, &source);
    let mut vml = Vml { types: HashMap::new() };
    let mut found = Vec::new();
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        if let Some(shape) = vml.shape(&tag, &mut xml, &mut content, 0) {
            found.push(shape.into_content());
        }
    }
    found
}

struct Vml {
    /// `v:shapetype` by its id: path and size of its coordinates.
    types: HashMap<String, (String, (f32, f32))>,
}

/// A shape with its place, before it is known whether it stands in the text.
struct Placed {
    drawing: Drawing,
    style: Style,
    wrap: Wrap,
    side: WrapSide,
}

impl Placed {
    fn into_content(self) -> Content {
        let Placed { drawing, style, wrap, side } = self;
        if !style.is("position", "absolute") && !style.is("position", "relative") {
            return Content::Drawing(Rc::new(drawing));
        }
        let place = |align: &str, offset: [&str; 2]| match style.get(align) {
            Some("left" | "top") => Position::Start,
            Some("center") => Position::Center,
            Some("right" | "bottom") => Position::End,
            Some("inside") => Position::Inside,
            Some("outside") => Position::Outside,
            _ => Position::Offset(offset.iter().find_map(|name| style.length(name)).unwrap_or(0.0)),
        };
        let order = style.get("z-index").and_then(parse_num).unwrap_or(0.0) as i64;
        let distance = |name| style.length(name).unwrap_or(9.0).clamp(0.0, 1000.0);
        let part = |name: &str| style.get(name).and_then(parse_num).map(|n| n as f32 / 1000.0).filter(|n| *n > 0.0);
        Content::Anchor(Rc::new(Anchor {
            x: place("mso-position-horizontal", ["margin-left", "left"]),
            y: place("mso-position-vertical", ["margin-top", "top"]),
            from_x: origin_x(style.get("mso-position-horizontal-relative"), Origin::Column),
            from_y: origin_y(style.get("mso-position-vertical-relative"), Origin::Paragraph),
            relative_width: part("mso-width-percent")
                .map(|part| (origin_x(style.get("mso-width-relative"), Origin::Margin), part)),
            relative_height: part("mso-height-percent")
                .map(|part| (origin_y(style.get("mso-height-relative"), Origin::Margin), part)),
            wrap,
            side,
            distance: Edges {
                top: style.length("mso-wrap-distance-top").unwrap_or(0.0).clamp(0.0, 1000.0),
                right: distance("mso-wrap-distance-right"),
                bottom: style.length("mso-wrap-distance-bottom").unwrap_or(0.0).clamp(0.0, 1000.0),
                left: distance("mso-wrap-distance-left"),
            },
            behind: order < 0,
            order,
            in_cell: true,
            overlap: true,
            drawing,
            polygon: Vec::new(),
        }))
    }
}

/// The `style` of a shape: CSS with additions.
struct Style(Vec<(String, String)>);

impl Style {
    fn parse(text: &str) -> Style {
        let pairs = text.split(';').filter_map(|pair| pair.split_once(':'));
        Style(pairs.map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string())).collect())
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, value)| value.as_str())
    }

    fn is(&self, name: &str, value: &str) -> bool {
        self.get(name).is_some_and(|v| v.eq_ignore_ascii_case(value))
    }

    /// A bare number is in pixels.
    fn length(&self, name: &str) -> Option<f32> {
        length(self.get(name)?, 96.0 / 72.0)
    }
}

/// A pair such as `21600,21600`; what is missing is `usual`.
fn pair(text: Option<&str>, usual: (f32, f32)) -> (f32, f32) {
    let Some(text) = text else { return usual };
    let mut numbers = text.split([',', ' ']).map(|n| parse_num(n).map(|n| n as f32));
    let first = numbers.next().flatten().unwrap_or(usual.0);
    (first, numbers.next().flatten().unwrap_or(usual.1))
}

impl Vml {
    fn shape<'x>(
        &mut self,
        tag: &Start<'x>,
        xml: &mut Reader<'x>,
        content: &mut ContentReader<'x>,
        nesting: u32,
    ) -> Option<Placed> {
        let attr = |name: &str| tag.attr(name).map(|value| value.into_owned());
        if tag.name == "shapetype" {
            let size = pair(attr("coordsize").as_deref(), (21_600.0, 21_600.0));
            self.types.insert(attr("id")?, (attr("path").unwrap_or_default(), size));
            return None;
        }
        if !matches!(tag.name, "shape" | "rect" | "roundrect" | "oval" | "line" | "polyline" | "group" | "image" | "arc") {
            return None;
        }
        let style = Style::parse(&attr("style").unwrap_or_default());
        let mut width = style.length("width").unwrap_or(0.0).abs();
        let mut height = style.length("height").unwrap_or(0.0).abs();
        let is_rule = tag.attr_any("hr").is_some_and(|hr| hr == "t");
        let type_id = attr("type").map(|id| id.trim_start_matches('#').to_string());
        let mut shape = Shape { fill_opacity: 1.0, ..Shape::default() };
        let filled = attr("filled").is_none_or(|f| !matches!(&*f, "f" | "false" | "0"));
        let stroked = attr("stroked").is_none_or(|f| !matches!(&*f, "f" | "false" | "0"));
        shape.fill = filled.then(|| attr("fillcolor").and_then(|c| vml_color(&c)).unwrap_or(Rgb::WHITE));
        let line_color = attr("strokecolor").and_then(|c| vml_color(&c)).unwrap_or(Rgb::BLACK);
        let line_width = attr("strokeweight").and_then(|w| length(&w, 96.0 / 72.0)).unwrap_or(0.75);
        shape.line = stroked.then_some((line_color, line_width.clamp(0.0, 200.0)));
        shape.rotation = style.get("rotation").map_or(0.0, angle);
        let flip = style.get("flip").unwrap_or("");
        (shape.flip_h, shape.flip_v) = (flip.contains('x'), flip.contains('y'));

        let mut offset = None;
        if tag.name == "line" {
            let (from, to) = (attr("from").unwrap_or_default(), attr("to").unwrap_or_default());
            let point = |text: &str| {
                let mut parts = text.split(',').map(|n| length(n, 96.0 / 72.0).unwrap_or(0.0));
                (parts.next().unwrap_or(0.0), parts.next().unwrap_or(0.0))
            };
            let (a, b) = (point(&from), point(&to));
            (width, height) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
            shape.flip_v ^= (b.0 - a.0) * (b.1 - a.1) < 0.0;
            offset = Some((a.0.min(b.0), a.1.min(b.1)));
        }
        shape.kind = match tag.name {
            "roundrect" => {
                let size = attr("arcsize").map_or(0.2, |a| match a.strip_suffix('f') {
                    Some(fixed) => parse_num(fixed).unwrap_or(0.0) as f32 / 65_536.0,
                    None => parse_num(&a).unwrap_or(0.2) as f32,
                });
                ShapeKind::RoundRect(size.clamp(0.0, 0.5))
            }
            "oval" => ShapeKind::Ellipse,
            "line" => ShapeKind::Line,
            "shape" | "polyline" | "arc" => self.outline(attr("path"), type_id.as_deref(), attr("coordsize")),
            _ => ShapeKind::Rect,
        };
        let is_frame = type_id.as_deref().is_some_and(|id| id.ends_with("t75")) || tag.name == "image";
        if is_frame {
            // A picture frame has neither background nor outline unless it says so.
            shape.fill = None;
            shape.line = shape.line.filter(|_| attr("stroked").is_some_and(|s| s == "t"));
        }
        let alt = attr("alt").filter(|alt| !alt.trim().is_empty()).map(Rc::from);
        let link = attr("href").map_or(0, |address| content.links.add(Link::Address(address.into())));

        let (mut wrap, mut side) = (Wrap::None, WrapSide::Both);
        let mut members = Vec::new();
        let (origin, span) = (
            pair(attr("coordorigin").as_deref(), (0.0, 0.0)),
            pair(attr("coordsize").as_deref(), (1000.0, 1000.0)),
        );
        let depth = xml.depth();
        while let Some(tag) = xml.child(depth) {
            match tag.name {
                "imagedata" => shape.picture = image(&tag, content.part),
                "fill" => {
                    if let Some(opacity) = tag.attr("opacity") {
                        shape.fill_opacity = fraction(&opacity);
                    }
                    if tag.attr("on").as_deref() == Some("f") {
                        shape.fill = None;
                    }
                }
                "stroke" => shape.dashes = dashes(tag.attr("dashstyle").as_deref().unwrap_or("")),
                "textbox" => shape.text = text_box(&tag, &style, xml, content),
                "textpath" => {
                    let font = Style::parse(&tag.attr("style").unwrap_or_default());
                    let family = font.get("font-family").unwrap_or("Arial").trim_matches(['"', '\'']);
                    let (bold, italic) = (font.is("font-weight", "bold"), font.is("font-style", "italic"));
                    let text: Rc<str> = tag.attr("string").unwrap_or_default().into();
                    if !text.trim().is_empty() {
                        shape.word_art = Some((text, family.into(), bold, italic));
                    }
                }
                "wrap" => {
                    wrap = match tag.attr("type").as_deref() {
                        Some("square") => Wrap::Square,
                        Some("tight" | "through") => Wrap::Tight,
                        Some("topAndBottom") => Wrap::TopAndBottom,
                        _ => Wrap::None,
                    };
                    side = match tag.attr("side").as_deref() {
                        Some("left") => WrapSide::Left,
                        Some("right") => WrapSide::Right,
                        Some("largest") => WrapSide::Largest,
                        _ => WrapSide::Both,
                    };
                }
                _ if nesting < 8 && members.len() < 5000 => {
                    if let Some(member) = self.shape(&tag, xml, content, nesting + 1) {
                        members.push(member);
                    }
                }
                _ => {}
            }
        }
        if style.is("visibility", "hidden") {
            return None;
        }
        let graphic = if tag.name == "group" {
            // Members count in the coordinates of the group.
            let scale = (width / span.0.abs().max(1e-3), height / span.1.abs().max(1e-3));
            Graphic::Group(members.into_iter().map(|member| member.in_group(origin, scale)).collect())
        } else if is_rule {
            let color = shape.fill.filter(|_| attr("fillcolor").is_some());
            let height = height.max(0.75);
            return Some(Placed {
                drawing: Drawing { width, height, graphic: Graphic::Rule { color, height }, ..Drawing::default() },
                style,
                wrap,
                side,
            });
        } else {
            match (is_frame, shape.picture.take()) {
                (true, Some(mut picture)) if shape.line.is_none() => {
                    (picture.rotation, picture.flip_h, picture.flip_v) = (shape.rotation, shape.flip_h, shape.flip_v);
                    Graphic::Picture(picture)
                }
                (true, None) => return None,
                (_, picture) => {
                    shape.picture = picture;
                    Graphic::Shape(shape)
                }
            }
        };
        let mut style = style;
        if let Some((x, y)) = offset.filter(|_| style.get("margin-left").is_none() && style.get("left").is_none()) {
            style.0.push(("margin-left".into(), format!("{x}pt")));
            style.0.push(("margin-top".into(), format!("{y}pt")));
        }
        let drawing = Drawing { width, height, graphic, alt, link, ..Drawing::default() };
        Some(Placed { drawing, style, wrap, side })
    }

    fn outline(&self, path: Option<String>, type_id: Option<&str>, size: Option<String>) -> ShapeKind {
        if let Some(number) = type_id.and_then(|id| id.rsplit('t').next()).and_then(|n| n.parse::<u32>().ok()) {
            if let Some(kind) = kind_of_type(number) {
                return kind;
            }
        }
        let (path, size) = match (path, type_id.and_then(|id| self.types.get(id))) {
            (Some(path), _) => (path, pair(size.as_deref(), (1000.0, 1000.0))),
            (None, Some((path, size))) => (path.clone(), *size),
            _ => return ShapeKind::Rect,
        };
        vml_path(&path, size).map_or(ShapeKind::Rect, ShapeKind::Path)
    }
}

impl Placed {
    fn in_group(self, origin: (f32, f32), scale: (f32, f32)) -> (Frame, Drawing) {
        // Lengths in a group have no unit, and were read as pixels.
        let back = 96.0 / 72.0;
        let at = |name: &str, other: &str| self.style.length(name).or_else(|| self.style.length(other)).unwrap_or(0.0) * back;
        let frame = Frame {
            x: (at("left", "margin-left") - origin.0) * scale.0,
            y: (at("top", "margin-top") - origin.1) * scale.1,
        };
        let mut drawing = self.drawing;
        resize(&mut drawing, scale.0 * back, scale.1 * back);
        (frame, drawing)
    }
}

fn resize(drawing: &mut Drawing, x: f32, y: f32) {
    drawing.width *= x;
    drawing.height *= y;
    if let Graphic::Group(members) = &mut drawing.graphic {
        for (frame, member) in members {
            frame.x *= x;
            frame.y *= y;
            resize(member, x, y);
        }
    }
}

/// `red`, `#f00`, `#ff0000 [3204]`, `rgb(1,2,3)`.
fn vml_color(text: &str) -> Option<Rgb> {
    let text = text.split(['[', ' ']).next().unwrap_or("").trim();
    if let Some(short) = text.strip_prefix('#').filter(|s| s.len() == 3 && s.is_ascii()) {
        let wide: String = short.chars().flat_map(|c| [c, c]).collect();
        return hex_color(&wide);
    }
    if let Some(list) = text.strip_prefix("rgb(") {
        let mut parts = list.trim_end_matches(')').split(',').map(|n| n.trim().parse::<u8>().ok());
        return Some(Rgb(parts.next()??, parts.next()??, parts.next()??));
    }
    hex_color(text)
}

/// `.5`, `50%` or `32768f`.
fn fraction(text: &str) -> f32 {
    let number = |text: &str| parse_num(text).unwrap_or(1.0) as f32;
    let value = match (text.strip_suffix('f'), text.strip_suffix('%')) {
        (Some(fixed), _) => number(fixed) / 65_536.0,
        (_, Some(percent)) => number(percent) / 100.0,
        _ => number(text),
    };
    value.clamp(0.0, 1.0)
}

/// In degrees; `fd` marks parts of 65536.
fn angle(text: &str) -> f32 {
    match text.strip_suffix("fd") {
        Some(fixed) => parse_num(fixed).unwrap_or(0.0) as f32 / 65_536.0,
        None => parse_num(text.trim_end_matches("deg")).unwrap_or(0.0) as f32,
    }
}

fn dashes(name: &str) -> Vec<f32> {
    match name {
        "" | "solid" => Vec::new(),
        "shortdash" => vec![3.0, 1.0],
        "shortdot" | "1 1" => vec![1.0, 1.0],
        "dot" => vec![1.0, 3.0],
        "dash" => vec![4.0, 3.0],
        "longdash" => vec![8.0, 3.0],
        "dashdot" => vec![4.0, 3.0, 1.0, 3.0],
        "longdashdot" => vec![8.0, 3.0, 1.0, 3.0],
        "shortdashdot" => vec![3.0, 1.0, 1.0, 1.0],
        "shortdashdotdot" | "longdashdotdot" => vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        _ => name.split_ascii_whitespace().filter_map(|n| parse_num(n).map(|n| n as f32)).take(16).collect(),
    }
}

fn image(tag: &Start, part: &Part) -> Option<Picture> {
    let id = tag.rel("id").or_else(|| tag.attr_any("relid"))?;
    let crop = |name: &str| tag.attr(name).map_or(0.0, |text| match text.strip_suffix('f') {
        Some(fixed) => parse_num(fixed).unwrap_or(0.0) as f32 / 65_536.0,
        None => parse_num(&text).unwrap_or(0.0) as f32,
    });
    Some(Picture {
        source: part.rels.part(&id)?.into(),
        crop: Edges {
            top: crop("croptop"),
            right: crop("cropright"),
            bottom: crop("cropbottom"),
            left: crop("cropleft"),
        },
        gray: tag.attr("grayscale").as_deref() == Some("t"),
        ..Picture::default()
    })
}

fn text_box<'x>(
    tag: &Start<'x>,
    shape: &Style,
    xml: &mut Reader<'x>,
    content: &mut ContentReader<'x>,
) -> Option<TextBox> {
    let style = Style::parse(&tag.attr("style").unwrap_or_default());
    let inset = tag.attr("inset").unwrap_or_default();
    let mut sides = inset.split(',').map(|side| length(side, 96.0 / 72.0));
    let mut side = |usual: f32| sides.next().flatten().unwrap_or(usual).clamp(0.0, 1000.0);
    let (left, top, right, bottom) = (side(7.2), side(3.6), side(7.2), side(3.6));
    let mut text = TextBox {
        margins: Edges { top, right, bottom, left },
        fits: style.is("mso-fit-shape-to-text", "t"),
        no_wrap: shape.is("mso-wrap-style", "none"),
        vertical: match shape.get("v-text-anchor") {
            Some("middle" | "middle-center") => CellAlign::Center,
            Some("bottom" | "bottom-center") => CellAlign::Bottom,
            _ => CellAlign::Top,
        },
        direction: match (style.get("layout-flow"), style.get("mso-layout-flow-alt")) {
            (Some("vertical"), Some("bottom-to-top")) => TextDirection::Up,
            (Some("vertical" | "vertical-ideographic"), _) => TextDirection::Down,
            _ => TextDirection::Horizontal,
        },
        ..TextBox::default()
    };
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        if tag.name == "txbxContent" {
            text.blocks = content.blocks(xml);
        }
    }
    (!text.blocks.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::super::body::Links;
    use super::*;

    const ROOT: &str = "<w:document xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main' \
        xmlns:v='urn:schemas-microsoft-com:vml' xmlns:o='urn:schemas-microsoft-com:office:office' \
        xmlns:w10='urn:schemas-microsoft-com:office:word' \
        xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'>";

    fn parse(inner: &str) -> Vec<Content> {
        let rels = "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>\
            <Relationship Id='p1' Type='x/image' Target='media/a.emf'/></Relationships>";
        let part = Part {
            name: "word/document.xml".into(),
            rels: uniview_opc::Relationships::parse(rels, "word/document.xml"),
            root: ROOT.into(),
        };
        let mut links = Links::default();
        let mut content = ContentReader::new(&part, &mut links, "");
        read(&format!("<w:pict>{inner}</w:pict>"), &mut content)
    }

    #[test]
    fn the_picture_of_an_embedded_object() {
        let found = parse("<v:shape type='#_x0000_t75' style='width:1in;height:36pt'><v:imagedata r:id='p1' cropleft='6554f'/></v:shape>");
        let [Content::Drawing(drawing)] = &found[..] else { panic!("{found:?}") };
        assert_eq!((drawing.width, drawing.height), (72.0, 36.0));
        let Graphic::Picture(picture) = &drawing.graphic else { panic!() };
        assert_eq!(&*picture.source, "word/media/a.emf");
        assert!((picture.crop.left - 0.1).abs() < 0.001);
    }

    #[test]
    fn a_watermark() {
        let found = parse(
            "<v:shapetype id='_x0000_t136' path='m@7,l@8,e'/><v:shape type='#_x0000_t136' fillcolor='silver' stroked='f' \
             style='position:absolute;margin-left:0;margin-top:0;width:400pt;height:100pt;rotation:315;z-index:-25;\
             mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center'>\
             <v:fill opacity='.5'/><v:textpath style='font-family:&quot;Calibri&quot;' string='DRAFT'/></v:shape>",
        );
        let [Content::Anchor(anchor)] = &found[..] else { panic!("{found:?}") };
        assert!(anchor.behind && anchor.x == Position::Center && anchor.from_x == Origin::Margin);
        let Graphic::Shape(shape) = &anchor.drawing.graphic else { panic!() };
        assert_eq!((shape.rotation, shape.fill_opacity, shape.line), (315.0, 0.5, None));
        assert_eq!(shape.word_art.as_ref().unwrap().0.as_ref(), "DRAFT");
    }

    #[test]
    fn a_group_scales_its_members() {
        let found = parse(
            "<v:group style='position:absolute;width:100pt;height:50pt' coordorigin='1000,1000' coordsize='2000,1000'>\
             <v:rect style='position:absolute;left:1500;top:1500;width:1000;height:500' filled='f'/>\
             <v:shape style='left:1000;top:1000;width:100;height:100'><v:textbox><w:txbxContent><w:p/></w:txbxContent></v:textbox></v:shape></v:group>",
        );
        let [Content::Anchor(anchor)] = &found[..] else { panic!("{found:?}") };
        let Graphic::Group(members) = &anchor.drawing.graphic else { panic!() };
        assert_eq!(members[0].0, Frame { x: 25.0, y: 25.0 });
        assert!((members[0].1.width - 50.0).abs() < 0.01 && (members[0].1.height - 25.0).abs() < 0.01);
        assert!(matches!(&members[1].1.graphic, Graphic::Shape(Shape { text: Some(_), .. })));
    }

    #[test]
    fn colors_and_numbers() {
        assert_eq!(vml_color("#f00"), Some(Rgb(255, 0, 0)));
        assert_eq!(vml_color("#4f81bd [3204]"), Some(Rgb(0x4f, 0x81, 0xbd)));
        assert_eq!(vml_color("rgb(1, 2,3)"), None);
        assert_eq!(vml_color("rgb(1,2,3)"), Some(Rgb(1, 2, 3)));
        assert_eq!((fraction("32768f"), fraction("50%"), fraction("x")), (0.5, 0.5, 1.0));
        assert_eq!(angle("-5898240fd"), -90.0);
    }
}
