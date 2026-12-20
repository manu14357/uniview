//! Shapes, drawings of DrawingML, and the text in them.

use super::{color, Canvas, PX};
use crate::layout::para::Context;
use crate::layout::{Cursor, Region, Source};
use crate::model::{Drawing, Graphic, PathStep, Shape, ShapeKind, TextBox};
use crate::props::{CellAlign, Edges, Rgb, TextDirection};
use std::rc::Rc;
use uniview_drawing::list::Rule;
use uniview_drawing::paint::{Paint, Place, Stroke};
use uniview_drawing::{Color, ColorMap, Colors, Drawer, List, Look, Matrix, NoHost, Outline, PartLinks, Path, Placing, Point, Rect, TextLevels, TextRun, Theme, EMU};
use uniview_opc::{Node, Relationships, Tree};

/// Text boxes inside each other are drawn this deep.
const DEEPEST: u32 = 6;

impl Canvas<'_> {
    pub(super) fn drawing(&mut self, drawing: &Drawing, rect: Rect) {
        match &drawing.graphic {
            Graphic::Picture(picture) => self.picture(picture, rect),
            Graphic::Old(shape) => self.old_shape(shape, rect),
            Graphic::Shape(shape) => self.shape(shape, rect),
            Graphic::Group(members) => {
                let scale = |own: f32, whole: f32| if own > 0.01 { whole / own } else { 1.0 };
                let (x, y) = (scale(drawing.width, rect.width), scale(drawing.height, rect.height));
                for (frame, member) in members {
                    let at = Rect::new(rect.x + frame.x * x, rect.y + frame.y * y, member.width * x, member.height * y);
                    self.drawing(member, at);
                }
            }
            Graphic::Rule { color: ink, height } => {
                let ink = ink.unwrap_or(Rgb(160, 160, 160));
                self.list.fill_rect(Rect::new(rect.x, rect.y, rect.width, height.max(0.75)), color(ink));
            }
            Graphic::Xml { xml, part } => self.drawing_ml(xml, part, rect),
        }
    }

    /// A shape of an older file.
    fn shape(&mut self, shape: &Shape, rect: Rect) {
        let (width, height) = (rect.width, rect.height);
        let outline = match &shape.kind {
            ShapeKind::Preset(name) => Outline::preset(name, width, height, &[]).unwrap_or_else(|| Outline::rect(width, height)),
            ShapeKind::RoundRect(radius) => {
                Outline::preset("roundRect", width, height, &[("adj", f64::from(*radius) * 100_000.0)]).unwrap_or_default()
            }
            ShapeKind::Ellipse => Outline::preset("ellipse", width, height, &[]).unwrap_or_default(),
            ShapeKind::Line => {
                let mut path = Path::default();
                path.move_to(0.0, 0.0).line_to(width, height);
                Outline::of_path(path, Rect::new(0.0, 0.0, width, height))
            }
            ShapeKind::Path(steps) => Outline::of_path(own_path(steps, width, height), Rect::new(0.0, 0.0, width, height)),
            ShapeKind::Rect => Outline::rect(width, height),
            ShapeKind::None => Outline::default(),
        };
        self.list.save();
        self.list.transform(Matrix::translate(rect.x, rect.y));
        self.list.transform(Matrix::turned(Point { x: width / 2.0, y: height / 2.0 }, shape.rotation, shape.flip_h, shape.flip_v));
        let fill = shape.fill.filter(|_| shape.kind != ShapeKind::Line).map(|rgb| Paint::from(color(rgb).faded(shape.fill_opacity)));
        let stroke = shape.line.map(|(rgb, width)| {
            let dashes: Vec<f32> = shape.dashes.iter().map(|dash| dash * width.max(0.5)).collect();
            Stroke::new(color(rgb), width.max(0.25)).dashed(&dashes)
        });
        for part in &outline.parts {
            self.list.fill_and_stroke(&part.path, fill.as_ref(), stroke.as_ref().filter(|_| part.stroke));
        }
        if let Some(picture) = &shape.picture {
            self.picture(picture, Rect::new(0.0, 0.0, width, height));
        }
        if let Some((text, family, bold, italic)) = &shape.word_art {
            let ink = shape.fill.map_or(Color::BLACK, color).faded(shape.fill_opacity);
            self.word_art(text, family, (*bold, *italic), Rect::new(0.0, 0.0, width, height), ink);
        }
        if let Some(text) = &shape.text {
            if shape.flip_h || shape.flip_v {
                // Text is turned with its shape, but never mirrored.
                self.list.transform(Matrix::turned(Point { x: width / 2.0, y: height / 2.0 }, 0.0, shape.flip_h, shape.flip_v));
            }
            let area = if outline.text.is_empty() { Rect::new(0.0, 0.0, width, height) } else { outline.text };
            let context = Context { back: shape.fill, ..self.context.clone() };
            self.text_box(text, area, &context);
        }
        self.list.restore();
    }

    /// Text stretched over a shape, such as a watermark.
    fn word_art(&mut self, text: &str, family: &str, (bold, italic): (bool, bool), rect: Rect, ink: Color) {
        let id = self.layouter.fonts.font(family, bold, italic);
        let lines: Vec<&str> = text.split('\n').collect();
        let height = rect.height / lines.len() as f32;
        for (i, line) in lines.iter().enumerate() {
            let width = self.layouter.fonts.text_width(id, 100.0, line);
            if width <= 0.0 {
                continue;
            }
            let font = self.font(id).clone();
            self.list.save();
            // Capitals reach from the top to the bottom of the shape.
            let scale = Matrix::scale(rect.width / width, height / 92.0);
            self.list.transform(scale.then(Matrix::translate(rect.x, rect.y + height * i as f32)));
            let run = TextRun { text: line, font: &font, size: 100.0, x: 0.0, baseline: 76.0, width, rtl: false, place: Place::Fit };
            self.list.text(&run, &ink.into());
            self.list.restore();
        }
    }

    /// Lay out and draw the text of a box.
    pub(super) fn text_box(&mut self, text: &TextBox, area: Rect, context: &Context) {
        if self.depth >= DEEPEST {
            return;
        }
        self.depth += 1;
        let Edges { top, right, bottom, left } = text.margins;
        let inner = area.inset(left, top, right, bottom);
        let turned = text.direction != TextDirection::Horizontal;
        let (mut width, height) = if turned { (inner.height, inner.width) } else { (inner.width, inner.height) };
        if text.no_wrap {
            width = width.max(5000.0);
        }
        let context = Context { vertical: text.direction == TextDirection::Down, ..context.clone() };
        let mut region = Region { width: width.max(1.0), bottom: f32::MAX, ..Region::default() };
        region.frames.page = Rect::new(-5000.0, -5000.0, 20_000.0, 20_000.0);
        region.frames.margin = Rect::new(0.0, 0.0, width, height);
        region.frames.column = region.frames.margin;
        let filled = self.layouter.fill(&Source::List(text.blocks.clone()), Cursor::default(), &mut region, &context);
        let free = height - filled.y;
        let shift = match text.vertical {
            CellAlign::Top => 0.0,
            CellAlign::Center => free / 2.0,
            CellAlign::Bottom => free,
        };
        let matrix = match text.direction {
            TextDirection::Horizontal => Matrix::translate(inner.x, inner.y + shift),
            TextDirection::Down => Matrix::rotate(90.0).then(Matrix::translate(inner.right() - shift, inner.y)),
            TextDirection::Up => Matrix::rotate(-90.0).then(Matrix::translate(inner.x + shift, inner.bottom())),
        };
        self.list.save();
        // What does not fit into its box is cut off below, as in Word.
        if !text.fits && free < -1.0 && !turned {
            self.list.clip(&Path::rect(Rect::new(area.x - 2000.0, area.y, 4000.0 + area.width, area.height)), Rule::NonZero);
        }
        self.list.transform(matrix);
        self.layers(&filled.layers);
        self.list.restore();
        self.depth -= 1;
    }

    fn theme(&mut self) -> Rc<(Theme, Relationships)> {
        let document = &self.layouter.document;
        let theme = self.shared.theme.get_or_insert_with(|| {
            Rc::new(document.theme().map(|(tree, rels)| (Theme::new(tree), rels)).unwrap_or_default())
        });
        theme.clone()
    }

    fn drawing_ml(&mut self, xml: &str, part: &str, rect: Rect) {
        let tree = Tree::parse(xml);
        let Some(data) = tree.root().and_then(|root| root.at("uv/graphicData")) else { return };
        let shared = self.theme();
        let (theme, theme_rels) = &*shared;
        let map = ColorMap::default();
        let colors = Colors { theme, map: &map, placeholder: None };
        let mut own = List::new();
        let mut texts = Vec::new();
        {
            let Some(package) = self.layouter.document.package() else { return };
            let rels = package.rels(part);
            let media = &self.shared.pictures.media;
            let links = PartLinks { package, rels: &rels, media };
            let look = Look { colors, links, theme_links: PartLinks { package, rels: theme_rels, media }, host: &NoHost };
            let levels = Rc::new(TextLevels::plain(&theme.minor.latin, 10.0 * PX, Color::BLACK));
            let inherit = |_| None;
            let mut drawer = Drawer {
                look,
                fonts: &mut self.layouter.fonts,
                levels,
                inherit: &inherit,
                placeholders: true,
                table_styles: None,
                background: None,
            };
            let to = Rect::new(0.0, 0.0, rect.width * PX, rect.height * PX);
            let shapes = data.child("wpc").unwrap_or(data);
            let from = shapes.children().find_map(|shape| {
                let properties = shape.child("spPr").or_else(|| shape.child("grpSpPr"))?;
                Placing::new(properties.child("xfrm")?).map(|place| place.rect)
            });
            let from = from.filter(|from| shapes.name() != "wpc" && from.width > 0.0).unwrap_or(to);
            let from = Rect::new(from.x, from.y, from.width, if from.height > 0.0 { from.height } else { to.height.max(0.01) });
            drawer.draw_object(&mut own, data, to);
            drawer.draw_fitted(&mut own, shapes, from, to);
            let mut index = 0;
            find_texts(shapes, &Matrix::fit(from, to), (to.width / from.width, to.height / from.height.max(0.01)), &colors, &mut index, &mut texts, 0);
        }
        self.list.save();
        self.list.transform(Matrix::scale(1.0 / PX, 1.0 / PX).then(Matrix::translate(rect.x, rect.y)));
        self.list.append(&own);
        self.list.restore();
        if texts.is_empty() {
            return;
        }
        let contents = self.layouter.document.text_boxes(xml, part);
        for text in texts {
            let Some(blocks) = contents.get(text.index).cloned() else { continue };
            self.list.save();
            self.list.transform(text.matrix.then(Matrix::translate(rect.x, rect.y)));
            let context = Context { back: text.back, ink: text.color, ..self.context.clone() };
            self.text_box(&TextBox { blocks, ..text.text }, text.area, &context);
            self.list.restore();
        }
    }
}

fn own_path(steps: &[PathStep], width: f32, height: f32) -> Path {
    let mut path = Path::default();
    for step in steps {
        match *step {
            PathStep::Move(x, y) => path.move_to(x * width, y * height),
            PathStep::Line(x, y) => path.line_to(x * width, y * height),
            PathStep::Cubic([a, b, c, d, e, f]) => {
                path.cubic_to(a * width, b * height, c * width, d * height, e * width, f * height)
            }
            PathStep::Close => path.close(),
        };
    }
    path
}

/// The text of a shape in a drawing, and where it goes.
struct ShapeText {
    /// Which `w:txbxContent` of the drawing it is.
    index: usize,
    /// From the corner of the shape to that of the drawing, in points.
    matrix: Matrix,
    area: Rect,
    text: TextBox,
    back: Option<Rgb>,
    /// Colour of text that names none.
    color: Option<Rgb>,
}

/// Finds the shapes with text. `matrix` leads from the coordinates of `parent`
/// to the drawing, in pixels.
fn find_texts(parent: Node, matrix: &Matrix, scale: (f32, f32), colors: &Colors, index: &mut usize, out: &mut Vec<ShapeText>, depth: u32) {
    for node in parent.children() {
        match node.name() {
            "wgp" | "grpSp" | "wpg" | "lockedCanvas" if depth < 32 => {
                let xfrm = node.at("grpSpPr/xfrm");
                let place = xfrm.and_then(Placing::new);
                let (Some(xfrm), Some(place)) = (xfrm, place) else {
                    find_texts(node, matrix, scale, colors, index, out, depth + 1);
                    continue;
                };
                let number = |child: &str, name: &str, usual: f32| {
                    xfrm.child(child).and_then(|node| node.num(name)).map_or(usual, |n| (n / EMU) as f32)
                };
                let inner = Rect::new(
                    number("chOff", "x", place.rect.x),
                    number("chOff", "y", place.rect.y),
                    number("chExt", "cx", place.rect.width),
                    number("chExt", "cy", place.rect.height),
                );
                let own = Matrix::fit(inner, place.rect).then(Matrix::turned(place.rect.center(), place.turn, false, false));
                let part = |outer: f32, inner: f32| if inner > 0.0 { outer / inner } else { 1.0 };
                let scale = (scale.0 * part(place.rect.width, inner.width), scale.1 * part(place.rect.height, inner.height));
                find_texts(node, &own.then(*matrix), scale, colors, index, out, depth + 1);
            }
            "wsp" => {
                if node.child("txbx").and_then(|text| text.child("txbxContent")).is_none() {
                    continue;
                }
                let this = *index;
                *index += 1;
                let Some(place) = node.at("spPr/xfrm").and_then(Placing::new) else { continue };
                out.extend(shape_text(node, &place, matrix, scale, colors, this));
            }
            _ => {}
        }
    }
}

fn shape_text(node: Node, place: &Placing, matrix: &Matrix, scale: (f32, f32), colors: &Colors, index: usize) -> Option<ShapeText> {
    let (width, height) = (place.rect.width * scale.0 / PX, place.rect.height * scale.1 / PX);
    let middle = matrix.apply(place.rect.center());
    let corner = Matrix::translate(middle.x / PX - width / 2.0, middle.y / PX - height / 2.0);
    let turned = Matrix::turned(Point { x: width / 2.0, y: height / 2.0 }, place.turn, false, false);
    let geometry = node.at("spPr/prstGeom").and_then(|g| g.attr("prst")).unwrap_or("rect");
    let outline = Outline::preset(geometry, width, height, &[]).unwrap_or_else(|| Outline::rect(width, height));
    let body = node.child("bodyPr");
    let inset = |name: &str, usual: f32| body.and_then(|body| body.num(name)).map_or(usual, |n| (n / 12_700.0) as f32).clamp(0.0, 1000.0);
    let upright = body.and_then(|body| body.flag("upright")) == Some(true);
    let rgb = |color: Color| Rgb(color.r, color.g, color.b);
    let solid = |parent: Option<Node>| parent.and_then(|p| p.child("solidFill")).and_then(|fill| colors.inside(fill)).map(rgb);
    let properties = node.child("spPr");
    let has_fill = properties.is_some_and(|p| p.children().any(|c| c.name().ends_with("Fill")));
    let style = |name: &str| node.at(name).and_then(|reference| colors.inside(reference)).map(rgb);
    Some(ShapeText {
        index,
        matrix: if upright { corner } else { turned.then(corner) },
        area: if outline.text.is_empty() { Rect::new(0.0, 0.0, width, height) } else { outline.text },
        back: if has_fill { solid(properties) } else { style("style/fillRef") },
        color: style("style/fontRef"),
        text: TextBox {
            margins: Edges { top: inset("tIns", 3.6), right: inset("rIns", 7.2), bottom: inset("bIns", 3.6), left: inset("lIns", 7.2) },
            vertical: match body.and_then(|body| body.attr("anchor")) {
                Some("ctr") => CellAlign::Center,
                Some("b") => CellAlign::Bottom,
                _ => CellAlign::Top,
            },
            direction: match body.and_then(|body| body.attr("vert")) {
                Some("vert" | "eaVert" | "wordArtVert") => TextDirection::Down,
                Some("vert270") => TextDirection::Up,
                _ => TextDirection::Horizontal,
            },
            fits: body.is_some_and(|body| body.child("spAutoFit").is_some()),
            no_wrap: body.and_then(|body| body.attr("wrap")) == Some("none"),
            ..TextBox::default()
        },
    })
}
