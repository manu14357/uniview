//! Shapes, pictures, lines and groups, as `p:spTree` and the drawings of
//! Excel and Word have them.

use std::rc::Rc;

use uniview_opc::{Node, Tree};
use uniview_text::Fonts;

use crate::effects::Effects;
use crate::fill::{Fill, Gradient, GradientShape, PictureFill, Spread};
use crate::geometry::{point, Matrix, Path, Point, Rect};
use crate::line::LineStyle;
use crate::list::{Image, List, Rule};
use crate::media::PictureSource;
use crate::outline::{Outline, Shade, EMU};
use crate::text::{body_bounds, draw_body, read_body, Look, TextLevels};
use crate::theme::StyleList;
use crate::Color;

/// What a shape is when it says nothing itself: a placeholder of a slide takes
/// the place and the looks of the one in its layout.
#[derive(Clone)]
pub struct Inherited<'a> {
    /// The shapes it stands for, the nearest first, with their surroundings.
    pub shapes: Vec<(Node<'a>, Look<'a>)>,
    pub levels: Rc<TextLevels>,
}

/// Where a shape is: an upright rectangle that is mirrored and then turned
/// around its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placing {
    pub rect: Rect,
    /// Clockwise, in degrees.
    pub turn: f32,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl Placing {
    pub fn upright(rect: Rect) -> Self {
        Self { rect, turn: 0.0, flip_x: false, flip_y: false }
    }

    /// From an `a:xfrm`, in pixels.
    pub fn new(xfrm: Node) -> Option<Self> {
        let pair = |name: &str, x: &str, y: &str| {
            let node = xfrm.child(name)?;
            let value = |name| node.num(name).map(|value| (value / EMU).clamp(-1e6, 1e6) as f32);
            Some((value(x)?, value(y)?))
        };
        let ((x, y), (width, height)) = (pair("off", "x", "y").unwrap_or((0.0, 0.0)), pair("ext", "cx", "cy")?);
        Some(Self {
            rect: Rect::new(x, y, width.max(0.0), height.max(0.0)),
            turn: (xfrm.num("rot").unwrap_or(0.0) / 60_000.0).rem_euclid(360.0) as f32,
            flip_x: xfrm.flag("flipH").unwrap_or(false),
            flip_y: xfrm.flag("flipV").unwrap_or(false),
        })
    }

    /// From the corner of the rectangle to the page.
    pub fn matrix(&self) -> Matrix {
        let Rect { x, y, .. } = self.rect;
        Matrix::translate(x, y).then(Matrix::turned(self.rect.center(), self.turn, self.flip_x, self.flip_y))
    }

    /// Whether width and height have changed places.
    fn is_on_side(&self) -> bool {
        let quarter = self.turn.rem_euclid(180.0);
        (45.0..135.0).contains(&quarter)
    }
}

/// The coordinates inside a group, and what its children take from it.
#[derive(Clone)]
pub(crate) struct Group {
    /// From the coordinates of its children to the page.
    matrix: Matrix,
    scale: Point,
    turn: f32,
    flip_x: bool,
    flip_y: bool,
    fill: Option<Fill>,
}

impl Default for Group {
    fn default() -> Self {
        Self {
            matrix: Matrix::IDENTITY,
            scale: point(1.0, 1.0),
            turn: 0.0,
            flip_x: false,
            flip_y: false,
            fill: None,
        }
    }
}

impl Group {
    /// Where a child is on the page. Only its place and size change with the
    /// group: lines and letters keep theirs.
    pub fn place(&self, child: Placing) -> Placing {
        let scale = if child.is_on_side() { point(self.scale.y, self.scale.x) } else { self.scale };
        let middle = self.matrix.apply(child.rect.center());
        let (width, height) = (child.rect.width * scale.x, child.rect.height * scale.y);
        let turn = if self.flip_x != self.flip_y { -child.turn } else { child.turn };
        Placing {
            rect: Rect::new(middle.x - width / 2.0, middle.y - height / 2.0, width, height),
            turn: (turn + self.turn).rem_euclid(360.0),
            flip_x: child.flip_x != self.flip_x,
            flip_y: child.flip_y != self.flip_y,
        }
    }

    fn inside(&self, xfrm: Node, fill: Option<Fill>) -> Option<Self> {
        let own = Placing::new(xfrm)?;
        let number = |node: Option<Node>, name: &str| node.and_then(|n| n.num(name)).map(|n| (n / EMU) as f32);
        let (offset, size) = (xfrm.child("chOff"), xfrm.child("chExt"));
        let inner = Rect::new(
            number(offset, "x").unwrap_or(own.rect.x),
            number(offset, "y").unwrap_or(own.rect.y),
            number(size, "cx").unwrap_or(own.rect.width),
            number(size, "cy").unwrap_or(own.rect.height),
        );
        Some(self.around(own, inner, fill))
    }

    /// The coordinates of a group at `own` whose children are placed in `inner`.
    pub fn around(&self, own: Placing, inner: Rect, fill: Option<Fill>) -> Self {
        let place = self.place(own);
        let scale = |outer: f32, inner: f32| if inner > 0.0 { outer / inner } else { 1.0 };
        Self {
            matrix: Matrix::fit(inner, place.rect)
                .then(Matrix::turned(place.rect.center(), place.turn, place.flip_x, place.flip_y)),
            scale: point(scale(place.rect.width, inner.width), scale(place.rect.height, inner.height)),
            turn: place.turn,
            flip_x: place.flip_x,
            flip_y: place.flip_y,
            fill,
        }
    }
}

/// Finds what a placeholder stands for; `None` for other shapes.
pub type Inherit<'a> = dyn Fn(Node<'a>) -> Option<Inherited<'a>> + 'a;

/// Draws the shapes of one part.
pub struct Drawer<'a, 'f> {
    pub look: Look<'a>,
    pub fonts: &'f mut Fonts,
    /// How text in shapes looks that are not placeholders.
    pub levels: Rc<TextLevels>,
    pub inherit: &'a Inherit<'a>,
    /// Whether to draw placeholders. Those of masters and layouts only show
    /// where a slide has something of its own for them.
    pub placeholders: bool,
    /// `ppt/tableStyles.xml`.
    pub table_styles: Option<&'a Tree>,
    /// What the page is filled with, and its size, for shapes that let it through.
    pub background: Option<(&'a Fill, Rect)>,
}

/// Groups inside groups are followed this far.
const DEEPEST: usize = 64;

/// How one shape looks.
pub(crate) struct Looks {
    pub fill: Fill,
    pub line: Option<LineStyle>,
    pub effects: Effects,
}

impl Looks {
    /// Call `draw` in the coordinates of a shape, with its effects around it.
    pub fn around(&self, list: &mut List, place: &Placing, bounds: Rect, draw: impl FnOnce(&mut List)) {
        let width = self.line.as_ref().map_or(0.0, |line| line.width);
        // Room for arrow heads and corners.
        let room = bounds.grown(width * 4.0 + 1.0);
        let effects = &self.effects;
        list.scope(|list| {
            let matrix = place.matrix();
            if effects.is_empty() {
                list.transform(matrix);
            } else if effects.shadow_stays || place.flip_x || place.flip_y {
                list.layer(matrix.apply_rect(room), 1.0, &effects.list);
                list.transform(matrix);
            } else {
                list.transform(matrix);
                list.layer(room, 1.0, &effects.list);
            }
            draw(list);
        });
    }

    /// Fill and stroke an outline in `bounds`.
    pub fn draw(&self, list: &mut List, outline: &Outline, bounds: Rect, from: PictureSource) {
        for part in &outline.parts {
            let toned = |to: Color, share| self.fill.map_colors(|color| color.mix(Color { a: color.a, ..to }, share));
            let fill = match part.shade {
                Shade::Same => self.fill.clone(),
                Shade::None => Fill::None,
                Shade::Lighten => toned(Color::WHITE, 0.4),
                Shade::LightenLess => toned(Color::WHITE, 0.2),
                Shade::Darken => toned(Color::BLACK, 0.4),
                Shade::DarkenLess => toned(Color::BLACK, 0.2),
            };
            draw_fill(list, &fill, &part.path, bounds, from);
            if let Some(line) = self.line.as_ref().filter(|_| part.stroke) {
                line.draw(list, &part.path, bounds);
            }
        }
    }
}

/// Fill `path` in `rect`, also with pictures made of drawing commands.
pub(crate) fn draw_fill(list: &mut List, fill: &Fill, path: &Path, rect: Rect, from: PictureSource) {
    match fill {
        Fill::Picture(picture) => draw_picture(list, picture, path, rect, from),
        fill => fill.draw(list, path, rect, Rule::EvenOdd),
    }
}

impl<'a> Drawer<'a, '_> {
    /// Draw everything in `p:spTree` or another element that has shapes.
    pub fn draw(&mut self, list: &mut List, shapes: Node<'a>) {
        self.children(list, shapes, &Group::default(), 0);
    }

    /// The same with the coordinates of `shapes` moved and scaled to `rect`,
    /// for the drawing inside a diagram or a chart.
    pub fn draw_fitted(&mut self, list: &mut List, shapes: Node<'a>, from: Rect, rect: Rect) {
        let group = Group {
            matrix: Matrix::fit(from, rect),
            scale: point(rect.width / from.width.max(1e-3), rect.height / from.height.max(1e-3)),
            ..Group::default()
        };
        self.children(list, shapes, &group, 0);
    }

    /// Draw the shapes in `anchor` at `place`, wherever they say they are: on
    /// a sheet or a chart, their anchor decides.
    pub fn draw_at(&mut self, list: &mut List, anchor: Node<'a>, rect: Rect) {
        for node in anchor.children() {
            let xfrm = ["spPr/xfrm", "grpSpPr/xfrm", "xfrm"].iter().find_map(|path| node.at(path));
            let Some(own) = xfrm.and_then(Placing::new) else { continue };
            let from = if own.rect.is_empty() { rect } else { own.rect };
            let scale = point(rect.width / from.width, rect.height / from.height);
            let group = Group { matrix: Matrix::fit(from, rect), scale, ..Group::default() };
            self.child(list, node, &group, 0);
        }
    }

    /// Draw the chart or diagram that `a:graphicData` names into `rect`. In a
    /// text document it stands there without a frame around it.
    pub fn draw_object(&mut self, list: &mut List, data: Node<'a>, rect: Rect) {
        for content in data.children() {
            match content.name() {
                "relIds" => self.diagram(list, content, &Placing::upright(rect)),
                "chart" => self.chart(list, content, &Placing::upright(rect)),
                _ => {}
            }
        }
    }

    fn children(&mut self, list: &mut List, parent: Node<'a>, group: &Group, depth: usize) {
        for node in parent.children() {
            self.child(list, node, group, depth);
        }
    }

    fn child(&mut self, list: &mut List, node: Node<'a>, group: &Group, depth: usize) {
        {
            if is_hidden(node) || (!self.placeholders && placeholder(node).is_some()) {
                return;
            }
            match node.name() {
                "sp" | "wsp" | "cxnSp" => self.shape(list, node, group),
                "pic" => self.picture(list, node, group),
                "grpSp" | "wgp" | "wpg" | "lockedCanvas" if depth < DEEPEST => {
                    let Some(properties) = node.child("grpSpPr") else {
                        self.children(list, node, group, depth + 1);
                        return;
                    };
                    let fill = match Fill::inside(properties, &self.look.colors, &self.look.links) {
                        None | Some(Fill::Group) => group.fill.clone(),
                        fill => fill,
                    };
                    let inner = properties.child("xfrm").and_then(|xfrm| group.inside(xfrm, fill.clone()));
                    let inner = inner.unwrap_or_else(|| Group { fill, ..group.clone() });
                    let effects = Effects::new(properties, &self.look.colors);
                    if effects.is_empty() {
                        self.children(list, node, &inner, depth + 1);
                    } else {
                        let own = properties.child("xfrm").and_then(Placing::new);
                        let bounds = own.map_or(Rect::default(), |own| {
                            let place = group.place(own);
                            place.matrix().apply_rect(Rect::new(0.0, 0.0, place.rect.width, place.rect.height))
                        });
                        list.layer(bounds.grown(bounds.width.max(bounds.height) * 0.1 + 4.0), 1.0, &effects.list);
                        self.children(list, node, &inner, depth + 1);
                        list.end_layer();
                    }
                }
                "graphicFrame" => self.frame(list, node, group),
                _ => {}
            }
        }
    }

    fn inherited(&self, node: Node<'a>) -> Inherited<'a> {
        (self.inherit)(node).unwrap_or_else(|| Inherited { shapes: Vec::new(), levels: self.levels.clone() })
    }

    fn shape(&mut self, list: &mut List, node: Node<'a>, group: &Group) {
        let inherited = self.inherited(node);
        let mut sources = vec![(node, self.look)];
        sources.extend(inherited.shapes.iter().copied());
        let Some(place) = sources.iter().find_map(|(shape, _)| Placing::new(shape.at("spPr/xfrm")?)) else { return };
        let place = group.place(place);
        let outline = outline(&sources, place.rect.width, place.rect.height);
        let mut looks = self.looks(&sources, group);
        looks.fill = steady(looks.fill, place.turn);
        let body = node.child("txBody").or_else(|| node.child("txbx"));
        let has_text = body.is_some_and(|body| body.all("p").any(|p| p.children().any(|c| c.name() != "endParaRPr")));
        // "Click to add text" is for the author only.
        if !has_text && placeholder(node).is_some() && node.child("spPr").is_none_or(|own| !has_looks(own)) {
            return;
        }
        // A shadow falls from the text if there is nothing else.
        let only_text = has_text && looks.fill.is_none() && looks.line.is_none();
        let bounds = Rect::new(0.0, 0.0, place.rect.width, place.rect.height);
        if !only_text {
            self.painted(list, &looks, &place, bounds, |drawer, list| looks.draw(list, &outline, bounds, (&drawer.look.links).into()));
        }
        if let Some(body) = body.filter(|_| has_text) {
            let mut levels = (*inherited.levels).clone();
            if let Some(font) = sources.iter().find_map(|(shape, _)| shape.at("style/fontRef")) {
                levels.apply_font_ref(font, &self.look);
            }
            if let Some(styles) = body.child("lstStyle") {
                levels.apply(styles, &self.look);
            }
            let boxes: Vec<Node> = inherited.shapes.iter().filter_map(|(shape, _)| shape.at("txBody/bodyPr")).collect();
            let text = read_body(body, &boxes, &levels, &self.look);
            let fonts = &mut *self.fonts;
            let own = node.child("txXfrm").and_then(Placing::new).map(|own| group.place(own));
            let (rect, matrix) = match own {
                Some(own) => (own.rect, Matrix::turned(own.rect.center(), own.turn + place.turn, false, false)),
                None => text_place(&place, outline.text, text.upright),
            };
            let has_shadow = only_text && !looks.effects.is_empty();
            if has_shadow {
                let covered = matrix.apply_rect(body_bounds(&text, fonts, rect));
                list.layer(covered.grown(8.0), 1.0, &looks.effects.list);
            }
            list.scope(|list| {
                list.transform(matrix);
                draw_body(&text, list, fonts, rect);
            });
            if has_shadow {
                list.end_layer();
            }
        }
        self.link(list, node, &place);
    }

    /// Make the whole shape a link if it is one.
    fn link(&self, list: &mut List, node: Node<'a>, place: &Placing) {
        let click = named(node).and_then(|named| named.child("hlinkClick"));
        if let Some(address) = click.and_then(|click| self.look.link(click)) {
            list.scope(|list| {
                list.transform(place.matrix());
                list.link(Rect::new(0.0, 0.0, place.rect.width, place.rect.height), &address);
            });
        }
    }

    /// Call `draw` in the coordinates of a shape, with its effects around it.
    fn painted(
        &mut self,
        list: &mut List,
        looks: &Looks,
        place: &Placing,
        bounds: Rect,
        draw: impl FnOnce(&mut Self, &mut List),
    ) {
        looks.around(list, place, bounds, |list| draw(self, list));
    }

    /// Fill `path` in `rect`, also with pictures made of drawing commands.
    pub fn fill(&mut self, list: &mut List, path: &Path, rect: Rect, fill: &Fill) {
        draw_fill(list, fill, path, rect, (&self.look.links).into());
    }

    fn picture(&mut self, list: &mut List, node: Node<'a>, group: &Group) {
        let inherited = self.inherited(node);
        let mut sources = vec![(node, self.look)];
        sources.extend(inherited.shapes.iter().copied());
        let Some(place) = sources.iter().find_map(|(shape, _)| Placing::new(shape.at("spPr/xfrm")?)) else { return };
        let place = group.place(place);
        let outline = outline(&sources, place.rect.width, place.rect.height);
        let looks = self.looks(&sources, group);
        let bounds = Rect::new(0.0, 0.0, place.rect.width, place.rect.height);
        let picture = node.child("blipFill").and_then(|fill| PictureFill::new(fill, &self.look.colors, &self.look.links));
        self.painted(list, &looks, &place, bounds, |drawer, list| {
            for part in &outline.parts {
                drawer.fill(list, &part.path, bounds, &looks.fill);
                if let Some(picture) = &picture {
                    draw_picture(list, picture, &part.path, bounds, &drawer.look.links);
                }
                if let Some(line) = looks.line.as_ref().filter(|_| part.stroke) {
                    line.draw(list, &part.path, bounds);
                }
            }
        });
        self.link(list, node, &place);
    }

    /// The fill, the line and the effects of a shape: its own, those of the
    /// placeholders, or the ones its style takes from the theme.
    fn looks(&self, sources: &[(Node<'a>, Look<'a>)], group: &Group) -> Looks {
        // What a shape takes from the theme is its own, before anything of the placeholder.
        let reference = |shape: Node<'a>, look: &Look<'a>, name: &str, list: StyleList| {
            let node = shape.child("style")?.child(name)?;
            let found = look.colors.theme.style(list, node.int("idx")?)?;
            Some((found, look.colors.with_placeholder(look.colors.inside(node))))
        };
        // A gradient without colours only says which way the one of the style runs.
        let without_colors = |own: &Node| own.child("gradFill").is_some_and(|gradient| gradient.child("gsLst").is_none());
        let shows_background = sources[0].0.flag("useBgFill").unwrap_or(false);
        let fill = sources.iter().find_map(|(shape, look)| {
            let own = shape.child("spPr").filter(|own| !without_colors(own));
            if let Some(own) = own.and_then(|own| Fill::inside(own, &look.colors, &look.links)) {
                return Some(own);
            }
            if shows_background {
                return self.background.map(|(fill, _)| fill.clone());
            }
            let (node, colors) = reference(*shape, look, "fillRef", StyleList::Fill)?;
            Some(Fill::new(node, &colors, &look.theme_links))
        });
        let fill = match fill {
            Some(Fill::Group) => group.fill.clone(),
            fill => fill,
        };
        let mut lines = Vec::new();
        for (shape, look) in sources {
            if let Some(own) = shape.at("spPr/ln") {
                lines.push((own, look.colors, look.links));
            }
            if let Some((node, colors)) = reference(*shape, look, "lnRef", StyleList::Line) {
                lines.push((node, colors, look.theme_links));
            }
        }
        let effects = sources.iter().find_map(|(shape, look)| {
            if let Some(own) = shape.child("spPr").and_then(|own| own.child("effectLst")) {
                return Some((own, look.colors, look.links));
            }
            let (node, colors) = reference(*shape, look, "effectRef", StyleList::Effect)?;
            Some((node.child("effectLst")?, colors, look.theme_links))
        });
        let mut fill = fill.unwrap_or(Fill::None);
        if let Some((node, colors, links)) = &effects {
            if let Some(above) = node.child("fillOverlay") {
                let blend = above.attr("blend").unwrap_or("over");
                fill = match Fill::inside(above, colors, links) {
                    Some(above) if !above.is_none() => fill.overlaid(above, blend),
                    _ => fill,
                };
            }
        }
        Looks {
            fill,
            line: LineStyle::cascade(&lines).filter(|line| !line.is_none()),
            effects: effects.map(|(node, colors, _)| Effects::new(node, &colors)).unwrap_or_default(),
        }
    }

    /// A table, a chart, a diagram or an object of another program.
    fn frame(&mut self, list: &mut List, node: Node<'a>, group: &Group) {
        let xfrm = node.child("xfrm").or_else(|| node.at("spPr/xfrm")).and_then(Placing::new);
        let inherited = || (self.inherit)(node)?.shapes.iter().find_map(|(shape, _)| Placing::new(shape.at("spPr/xfrm")?));
        let Some(place) = xfrm.or_else(inherited) else { return };
        let place = group.place(place);
        let Some(data) = node.at("graphic/graphicData") else { return };
        for content in data.children() {
            match content.name() {
                "tbl" => self.table(list, content, &place),
                "relIds" => self.diagram(list, content, &place),
                "chart" => self.chart(list, content, &place),
                "oleObj" => self.embedded(list, content, &place),
                "pic" | "lockedCanvas" | "wgp" => self.children(list, data, &Group::default(), 1),
                _ => {}
            }
        }
        self.link(list, node, &place);
    }

    /// The picture of an object of another program, such as a sheet or an equation.
    fn embedded(&mut self, list: &mut List, object: Node<'a>, place: &Placing) {
        if let Some(picture) = object.child("pic") {
            // Its frame says where it is, also in a group.
            let own = picture.at("spPr/xfrm").and_then(Placing::new).filter(|own| !own.rect.is_empty());
            if let Some(own) = own {
                self.picture(list, picture, &Group::default().around(*place, own.rect, None));
            }
            return;
        }
        // PowerPoint 2007 keeps it in a drawing next to the slide.
        let Some(id) = object.attr("spid") else { return };
        let links = self.look.links;
        for drawing in links.rels.iter().filter(|rel| rel.kind == "vmlDrawing").filter_map(|rel| rel.part()) {
            let tree = links.package.tree(drawing);
            let Some((picture, [left, top, right, bottom])) =
                tree.as_ref().and_then(|tree| vml_picture(tree.root()?, id))
            else {
                continue;
            };
            let rels = links.package.rels(drawing);
            let Some(mut picture) = rels.part(&picture).and_then(|name| PictureFill::plain(name, &links)) else { continue };
            let part = Rect::new(left, top, 1.0 - left - right, 1.0 - top - bottom);
            if !part.is_empty() {
                picture.part = part;
            }
            let bounds = Rect::new(0.0, 0.0, place.rect.width, place.rect.height);
            list.scope(|list| {
                list.transform(place.matrix());
                draw_picture(list, &picture, &Path::rect(bounds), bounds, &links);
            });
            return;
        }
    }
}

/// Which picture of an old drawing (VML) shows an embedded object, and the
/// shares of it that are cut off at left, top, right and bottom.
fn vml_picture(shapes: Node, id: &str) -> Option<(String, [f32; 4])> {
    let shape = shapes.descendants().find(|node| node.attr("id") == Some(id))?;
    let picture = shape.child("imagedata")?;
    let share = |name| {
        let text = picture.attr(name).unwrap_or("").trim();
        let (number, whole) = text.strip_suffix('f').map_or((text, 1.0), |number| (number, 65536.0));
        (number.parse::<f32>().unwrap_or(0.0) / whole).clamp(-10.0, 0.99)
    };
    Some((picture.attr_any("relid")?.to_string(), ["cropleft", "croptop", "cropright", "cropbottom"].map(share)))
}

/// `p:ph` of a shape that stands for a place in a layout.
pub fn placeholder(node: Node) -> Option<Node> {
    node.children().find(|child| child.name().starts_with("nv"))?.at("nvPr/ph")
}

/// `p:cNvPr` and the like: the name, links and whether it is hidden.
fn named(node: Node) -> Option<Node> {
    let outer = node.children().find(|child| child.name().starts_with("nv"));
    outer.and_then(|outer| outer.child("cNvPr")).or_else(|| node.child("cNvPr"))
}

/// Whether `p:spPr` has a fill or a line of its own.
fn has_looks(properties: Node) -> bool {
    properties.children().any(|child| matches!(child.name(), "solidFill" | "gradFill" | "blipFill" | "pattFill" | "ln"))
}

fn is_hidden(node: Node) -> bool {
    named(node).and_then(|named| named.flag("hidden")).unwrap_or(false)
}

/// The outline of a shape: its own or the one of the placeholder it stands for.
fn outline(sources: &[(Node, Look)], width: f32, height: f32) -> Outline {
    let found = sources.iter().find_map(|(shape, _)| {
        let properties = shape.child("spPr")?;
        properties.child("custGeom").or_else(|| properties.child("prstGeom"))
    });
    let Some(geometry) = found else { return Outline::rect(width, height) };
    if geometry.name() == "custGeom" {
        return Outline::custom(geometry, width, height);
    }
    let changes = geometry.child("avLst").into_iter().flat_map(|list| list.all("gd")).filter_map(|gd| {
        let value = gd.attr("fmla")?.trim().strip_prefix("val")?.trim().parse().ok()?;
        Some((gd.attr("name")?, value))
    });
    let changes: Vec<(&str, f64)> = changes.take(32).collect();
    let name = geometry.attr("prst").unwrap_or("rect");
    Outline::preset(name, width, height, &changes).unwrap_or_else(|| Outline::rect(width, height))
}

/// Where the text of a shape goes, and the transform it is painted with: it
/// turns with its shape but is never mirrored.
pub(crate) fn text_place(place: &Placing, text: Rect, upright: bool) -> (Rect, Matrix) {
    let Rect { x, y, width, height } = place.rect;
    let left = if place.flip_x { width - text.right() } else { text.x };
    let top = if place.flip_y { height - text.bottom() } else { text.y };
    let rect = Rect::new(x + left, y + top, text.width, text.height);
    if upright {
        if place.is_on_side() {
            let middle = rect.center();
            let turned = Rect::new(middle.x - height / 2.0, middle.y - width / 2.0, height, width);
            return (turned, Matrix::IDENTITY);
        }
        return (rect, Matrix::IDENTITY);
    }
    let turn = Matrix::turned(place.rect.center(), place.turn, false, false);
    if place.flip_y {
        return (rect, Matrix::turned(rect.center(), 180.0, false, false).then(turn));
    }
    (rect, turn)
}

/// Paint a picture into `path`, which is the outline of something in `rect`.
pub fn draw_picture<'a>(list: &mut List, picture: &PictureFill, path: &Path, rect: Rect, from: impl Into<PictureSource<'a>>) {
    if picture.metafile {
        let PictureSource { media, package } = from.into();
        let Some(drawing) = media.metafile_at(package, picture.picture) else { return };
        let whole = picture.whole(rect);
        list.scope(|list| {
            list.clip(path, Rule::EvenOdd);
            if picture.opacity < 1.0 {
                list.layer(rect, picture.opacity, &[]);
            }
            list.transform(Matrix::fit(Rect::new(0.0, 0.0, drawing.width, drawing.height), whole));
            list.append(&drawing.list);
        });
        return;
    }
    let straight = path.segments == Path::rect(rect).segments;
    if let (true, Spread::Stretch([left, top, right, bottom])) = (straight, &picture.spread) {
        let to = Rect::new(
            rect.x + left * rect.width,
            rect.y + top * rect.height,
            rect.width * (1.0 - left - right),
            rect.height * (1.0 - top - bottom),
        );
        let (picture, inside) = (picture.clone(), left.min(*top).min(*right).min(*bottom) >= 0.0);
        let image =
            Image { picture: picture.picture, part: picture.part, to, opacity: picture.opacity, effects: picture.effects };
        if inside {
            list.image(&image);
        } else {
            list.scope(|list| {
                list.clip(path, Rule::EvenOdd);
                list.image(&image);
            });
        }
        return;
    }
    Fill::Picture(picture.clone()).draw(list, path, rect, Rule::EvenOdd);
}

/// A gradient that keeps its direction when the shape is turned.
fn steady(fill: Fill, turn: f32) -> Fill {
    match fill {
        Fill::Gradient(Gradient { stops, shape: GradientShape::Linear { angle, scaled }, turns: false }) => {
            let shape = GradientShape::Linear { angle: angle - turn, scaled };
            Fill::Gradient(Gradient { stops, shape, turns: true })
        }
        other => other,
    }
}
