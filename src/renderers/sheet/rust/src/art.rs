//! Paints the pictures, shapes and charts of a package into display lists,
//! each in a box of its own that begins at 0, 0.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use uniview_drawing::chart::{draw_chart, NumberFormat};
use uniview_drawing::fill::{PictureFill, Spread};
use uniview_drawing::media::{PictureFile, PictureKind};
use uniview_drawing::shape::{draw_picture, Inherited};
use uniview_drawing::{Color, ColorMap, Colors, Drawer, List, Look, Media, NoHost, PartLinks, Path, Placing, Rect, TextLevels, Theme};
use uniview_opc::{Node, Package, Relationships, Tree};
use uniview_text::Fonts;

use crate::chart_cells::{filled, missing, Answers};
use crate::drawing::{Anchor, Content, Drawing};
use crate::numfmt::Format;
use crate::parts::Parts;

/// Points that the text of a shape has when the file says nothing.
pub const TEXT_SIZE: f32 = 11.0;

/// A part of the package, and what it refers to.
struct Part {
    tree: Tree,
    rels: Relationships,
}

/// Paints the drawings of a package, and remembers what several of them need.
#[derive(Default)]
pub struct Art {
    theme_part: String,
    theme: OnceCell<(Theme, Relationships)>,
    map: ColorMap,
    media: Media,
    parts: RefCell<HashMap<Rc<str>, Option<Rc<Part>>>>,
}

/// The formats of cells, for the numbers in a chart.
pub struct CellFormats {
    pub date1904: bool,
}

impl NumberFormat for CellFormats {
    fn format(&self, code: &str, value: f64) -> String {
        Format::new(code).number(value, self.date1904).copied()
    }
}

impl Art {
    /// `theme` is the name of the part with the theme of the workbook.
    pub fn new(theme: String) -> Art {
        Art { theme_part: theme, ..Art::default() }
    }

    pub fn picture<'a>(&self, parts: &'a Parts, number: u32) -> Option<PictureFile<'a>> {
        self.media.file(Some(parts.package()?), number)
    }

    /// The display list of a drawing in a box of `size`, in pixels at 100 %.
    pub fn draw(&self, parts: &Parts, drawing: &Drawing, size: (f32, f32), date1904: bool, fonts: &mut Fonts) -> List {
        let mut list = List::new();
        let Some(package) = parts.package() else { return list };
        let rect = Rect::new(0.0, 0.0, size.0, size.1);
        match &drawing.content {
            Content::Picture(name) => self.whole_picture(&mut list, package, name, rect),
            Content::Shapes { part, node } => {
                let Some(found) = self.part(package, part) else { return list };
                let Some(anchor) = found.tree.node(*node) else { return list };
                let look = self.look(package, &found.rels);
                let is_fixed = !matches!(drawing.anchor, Anchor::Between(..));
                self.shapes(&mut list, anchor, look, rect, is_fixed, date1904, fonts);
            }
            Content::Old(_) | Content::OldChart(_) => {}
        }
        list
    }

    /// The chart of a drawing: the name of its part and its text.
    fn chart_text<'a>(&self, package: &'a Package, drawing: &Drawing) -> Option<(Rc<str>, Cow<'a, str>)> {
        let Content::Shapes { part, node } = &drawing.content else { return None };
        let found = self.part(package, part)?;
        let chart = found.tree.node(*node)?.children().find_map(|node| node.at("graphic/graphicData/chart"))?;
        let name: Rc<str> = found.rels.part(chart.rel("id")?)?.into();
        // Only the first time: afterwards it has all that there is.
        let is_new = !self.parts.borrow().contains_key(&name);
        Some((name.clone(), package.xml(&name).filter(|_| is_new)?))
    }

    /// The cells whose values are missing in a chart.
    pub fn asks(&self, parts: &Parts, drawing: &Drawing) -> Vec<String> {
        let text = parts.package().and_then(|package| self.chart_text(package, drawing));
        text.map_or_else(Vec::new, |(_, text)| missing(&text))
    }

    pub fn tell(&self, parts: &Parts, drawing: &Drawing, answers: &Answers) {
        let Some(package) = parts.package() else { return };
        let Some((name, text)) = self.chart_text(package, drawing) else { return };
        let part = Part { tree: Tree::parse(filled(&text, answers)), rels: package.rels(&name) };
        self.parts.borrow_mut().insert(name, Some(Rc::new(part)));
    }

    fn part(&self, package: &Package, name: &Rc<str>) -> Option<Rc<Part>> {
        let read = || Some(Rc::new(Part { tree: package.tree(name)?, rels: package.rels(name) }));
        self.parts.borrow_mut().entry(name.clone()).or_insert_with(read).clone()
    }

    fn look<'a>(&'a self, package: &'a Package, rels: &'a Relationships) -> Look<'a> {
        let (theme, theme_rels) = self.theme.get_or_init(|| {
            let theme = package.tree(&self.theme_part).map(Theme::new).unwrap_or_default();
            (theme, package.rels(&self.theme_part))
        });
        let links = |rels| PartLinks { package, rels, media: &self.media };
        Look {
            colors: Colors { theme, map: &self.map, placeholder: None },
            links: links(rels),
            theme_links: links(theme_rels),
            host: &NoHost,
        }
    }

    /// A picture that fills its place, with nothing else said about it.
    fn whole_picture(&self, list: &mut List, package: &Package, name: &str, rect: Rect) {
        let picture = PictureFill {
            picture: self.media.part(name),
            part: Rect::new(0.0, 0.0, 1.0, 1.0),
            spread: Spread::Stretch([0.0; 4]),
            opacity: 1.0,
            effects: Vec::new(),
            metafile: matches!(self.media.info(package, name).kind, PictureKind::Emf | PictureKind::Wmf),
        };
        let rels = Relationships::default();
        draw_picture(list, &picture, &Path::rect(rect), rect, &PartLinks { package, rels: &rels, media: &self.media });
    }

    /// What is in one anchor. `is_fixed`: the file gives its size, not two cells.
    #[allow(clippy::too_many_arguments)]
    fn shapes(&self, list: &mut List, anchor: Node, look: Look, rect: Rect, is_fixed: bool, date1904: bool, fonts: &mut Fonts) {
        let theme = look.colors.theme;
        let levels = Rc::new(TextLevels::plain(&theme.minor.latin, TEXT_SIZE, look.colors.named("tx1").unwrap_or(Color::BLACK)));
        let Some(node) = anchor.children().find(|node| is_drawn(node.name())) else { return };
        if let Some(chart) = node.at("graphic/graphicData/chart") {
            return self.chart(list, chart, look, (rect.width, rect.height), date1904, &levels, fonts);
        }
        let own = ["spPr/xfrm", "grpSpPr/xfrm", "xfrm"].iter().find_map(|path| node.at(path)).and_then(Placing::new);
        let own = own.filter(|own| own.rect.width > 0.0 || own.rect.height > 0.0);
        // Shapes on their side: the two cells say where they are after turning.
        let on_side = own.is_some_and(|own| (45.0..135.0).contains(&own.turn.rem_euclid(180.0)));
        let to = if on_side && !is_fixed { lying(rect) } else { rect };
        let mut to = Rect::new(to.x, to.y, to.width.max(MIN), to.height.max(MIN));
        let mut from = own.map_or(to, |own| own.rect);
        // A line may have no height or no width, which cannot be scaled.
        if from.width <= MIN {
            (from.width, to.width) = (MIN, MIN);
        }
        if from.height <= MIN {
            (from.height, to.height) = (MIN, MIN);
        }
        // Other programs leave the place out, since the anchor says it.
        let place = format!(
            "<x><spPr><xfrm><off x='{}' y='{}'/><ext cx='{}' cy='{}'/></xfrm></spPr></x>",
            from.x * 9525.0,
            from.y * 9525.0,
            from.width * 9525.0,
            from.height * 9525.0
        );
        let place = Tree::parse(place);
        let Some(place) = place.root() else { return };
        let inherit = |_| Some(Inherited { shapes: vec![(place, look)], levels: levels.clone() });
        let mut drawer = Drawer {
            look,
            fonts,
            levels: levels.clone(),
            inherit: &inherit,
            placeholders: true,
            table_styles: None,
            background: None,
        };
        drawer.draw_fitted(list, anchor, from, to);
    }

    #[allow(clippy::too_many_arguments)]
    fn chart(&self, list: &mut List, reference: Node, look: Look, size: (f32, f32), date1904: bool, levels: &TextLevels, fonts: &mut Fonts) {
        let package = look.links.package;
        let Some(name) = reference.rel("id").and_then(|id| look.links.rels.part(id)) else { return };
        let Some(part) = self.part(package, &name.into()) else { return };
        let Some(root) = part.tree.root() else { return };
        let look = Look { links: PartLinks { rels: &part.rels, ..look.links }, ..look };
        draw_chart(list, root, look, (fonts, &CellFormats { date1904 }), levels, size, true);
    }
}

/// Sides shorter than this many pixels are taken for lines.
const MIN: f32 = 0.01;

/// The same middle with width and height changed.
fn lying(rect: Rect) -> Rect {
    let middle = rect.center();
    Rect::new(middle.x - rect.height / 2.0, middle.y - rect.width / 2.0, rect.height, rect.width)
}

/// Elements of an anchor that show something.
pub fn is_drawn(name: &str) -> bool {
    matches!(name, "sp" | "grpSp" | "cxnSp" | "pic" | "graphicFrame")
}
