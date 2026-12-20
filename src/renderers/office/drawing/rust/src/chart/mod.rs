//! Charts, drawn from what Office saved about them.
//!
//! [`draw_chart`] paints a chart part into a box of any size, for slides,
//! sheets and text documents alike.

use std::rc::Rc;

use uniview_opc::Node;
use uniview_text::Fonts;

use crate::color::Color;
use crate::effects::Effects;
use crate::fill::{Fill, PartLinks};
use crate::geometry::{point, Matrix, Path, Point, Rect};
use crate::line::LineStyle;
use crate::list::{List, Rule};
use crate::outline::EMU;
use crate::shape::{draw_picture, Drawer, Placing};
use crate::text::{read_body, Anchor, CharStyle, Laid, Look, TextAlign, TextBody, TextLevels};
use crate::theme::ColorMap;

mod axes;
mod flat;
mod labels;
mod legend;
pub mod numbers;
mod read;
mod round;
mod scale;
mod trend;

use axes::Frame;
pub use numbers::{CommonFormats, NumberFormat};
use read::{cell_text, flag, number, value, Axis, Plot, PlotKind, Series};

/// Lines, marks and letters that a chart has when its file says nothing.
const GRAY: Color = Color::hex(0x868686);

/// What draws a chart: the surroundings of its part, and how its text looks.
pub struct Chart<'a, 'f> {
    pub look: Look<'a>,
    pub fonts: &'f mut Fonts,
    pub formats: &'a dyn NumberFormat,
    /// Looks of all text, from which titles and labels start.
    text: Rc<CharStyle>,
    /// How much larger than the rest of the text the title is.
    title_scale: f32,
    /// `c:style`, which chooses the automatic colours.
    style: i64,
    series: usize,
}

/// Fill, line and effects of a part of a chart.
#[derive(Clone)]
struct Looks {
    fill: Fill,
    line: Option<LineStyle>,
    effects: Effects,
}

/// Draw `c:chartSpace` into a box from 0, 0 to `size`. A chart on a sheet has a
/// white box when its file says nothing about it (`boxed`).
pub fn draw_chart(
    list: &mut List,
    root: Node,
    look: Look,
    (fonts, formats): (&mut Fonts, &dyn NumberFormat),
    levels: &TextLevels,
    size: (f32, f32),
    boxed: bool,
) {
    let own_map = root.child("clrMapOvr").filter(|map| map.attr("bg1").is_some()).map(ColorMap::new);
    let mut look = look;
    if let Some(map) = &own_map {
        look.colors.map = map;
    }
    let Some(chart) = root.child("chart") else { return };
    let mut text = (*levels.0[0].1).clone();
    text.size = 10.0;
    // Newer files write 101 to 148 for the same 48 styles.
    let style = number(root, "style").unwrap_or(2.0) as i64 % 100;
    let mut drawing = Chart { look, fonts, formats, text: Rc::new(text), title_scale: 1.8, style, series: 1 };
    let (text, _) = drawing.text(root.child("txPr"), 1.0, None);
    if root.at("txPr/p/pPr/defRPr").is_some_and(|all| all.attr("sz").is_some()) {
        drawing.title_scale = 1.2;
    }
    drawing.text = text;
    list.scope(|list| drawing.draw(list, root, chart, size, boxed));
}

/// `c:manualLayout`: a place given in shares of the chart.
struct Manual {
    x: Option<f32>,
    y: Option<f32>,
    width: Option<f32>,
    height: Option<f32>,
    inner: bool,
}

impl Manual {
    fn new(node: Option<Node>) -> Option<Self> {
        let layout = node?.at("layout/manualLayout")?;
        let share = |name: &str| number(layout, name).filter(|n| n.is_finite()).map(|n| n.clamp(-2.0, 2.0) as f32);
        let size = |name: &str, mode: &str, from: Option<f32>| {
            let size = share(name)?;
            // Some files give the far edge instead.
            let size = if value(layout, mode) == Some("edge") { size - from.unwrap_or(0.0) } else { size };
            (size > 0.0).then_some(size)
        };
        let (x, y) = (share("x"), share("y"));
        Some(Self {
            width: size("w", "wMode", x),
            height: size("h", "hMode", y),
            inner: value(layout, "layoutTarget") == Some("inner"),
            x,
            y,
        })
    }

    fn rect(&self, (width, height): (f32, f32)) -> Option<Rect> {
        Some(Rect::new(self.x? * width, self.y? * height, self.width? * width, self.height? * height))
    }
}

impl<'a> Chart<'a, '_> {
    fn draw(&mut self, list: &mut List, root: Node<'a>, chart: Node<'a>, size: (f32, f32), boxed: bool) {
        let whole = Rect::new(0.0, 0.0, size.0, size.1);
        let (fill, line) = if boxed {
            (Fill::Solid(Color::WHITE), Some(LineStyle::solid(GRAY, 1.0)))
        } else {
            (Fill::None, None)
        };
        let looks = self.looks(root.child("spPr"), fill, line);
        let outline = if flag(root, "roundedCorners") == Some(true) { Path::round_rect(whole, 8.0) } else { Path::rect(whole) };
        self.paint(list, &outline, whole, &looks);

        let Some(area) = chart.child("plotArea") else { return };
        let plots: Vec<Plot> = area.children().filter_map(Plot::new).take(32).collect();
        let axes: Vec<Axis> = area.children().filter_map(Axis::new).take(32).collect();
        self.series = plots.iter().map(|plot| plot.series.len()).sum();

        let mut free = whole.inset(8.0, 8.0, 8.0, 8.0);
        self.title(list, chart, &plots, size, &mut free);
        let legend = self.legend(chart, &plots, size, &mut free);

        let manual = Manual::new(Some(area));
        let given = manual.as_ref().and_then(|manual| manual.rect(size));
        let inner = given.filter(|_| manual.as_ref().is_some_and(|manual| manual.inner));
        let outer = given.unwrap_or(free);
        if outer.width >= 4.0 && outer.height >= 4.0 {
            let shape = area.child("spPr");
            if plots.iter().any(Plot::is_round) {
                let looks = self.looks(shape, Fill::None, None);
                self.paint(list, &Path::rect(outer), outer, &looks);
                self.round_plots(list, &plots, inner.unwrap_or(outer));
            } else if plots.iter().any(|plot| matches!(plot.kind, PlotKind::Radar { .. })) {
                self.radar(list, &plots, &axes, inner.unwrap_or(outer));
            } else if !plots.is_empty() {
                let frame = Frame::new(self, &plots, &axes, outer, inner);
                let looks = self.looks(shape, Fill::None, None);
                self.paint(list, &Path::rect(frame.area), frame.area, &looks);
                self.flat_plots(list, chart, &plots, &frame);
            }
        }
        if let Some(legend) = legend {
            self.draw_legend(list, &legend);
        }
        self.user_shapes(list, root, whole);
    }

    /// Shapes that somebody drew on top of the chart.
    fn user_shapes(&mut self, list: &mut List, root: Node<'a>, whole: Rect) {
        let links = self.look.links;
        let part = root.child("userShapes").and_then(|shapes| shapes.rel("id")).and_then(|id| links.rels.part(id));
        let Some(part) = part else { return };
        let Some(tree) = links.package.tree(part) else { return };
        let rels = links.package.rels(part);
        let Some(root) = tree.root() else { return };
        let look = Look { links: PartLinks { rels: &rels, ..links }, ..self.look };
        let text = &self.text;
        let levels = Rc::new(TextLevels::plain(&text.latin, text.size, text.fill.main_color().unwrap_or(Color::BLACK)));
        let mut drawer = Drawer {
            look,
            fonts: &mut *self.fonts,
            levels,
            inherit: &|_| None,
            placeholders: true,
            table_styles: None,
            background: None,
        };
        for anchor in root.children().take(1000) {
            let corner = |name: &str| {
                let node = anchor.child(name)?;
                let share = |name: &str| node.child(name)?.text().trim().parse::<f32>().ok().filter(|n| n.is_finite());
                Some(point(share("x")? * whole.width, share("y")? * whole.height))
            };
            let Some(from) = corner("from") else { continue };
            let size = || {
                let size = anchor.child("ext")?;
                let side = |name| Some((size.num(name)? / EMU) as f32);
                Some(point(from.x + side("cx")?, from.y + side("cy")?))
            };
            let Some(to) = corner("to").or_else(size) else { continue };
            drawer.draw_at(list, anchor, Rect::around(from, to));
        }
    }

    /// The title, at the top unless the file says where.
    fn title(&mut self, list: &mut List, chart: Node<'a>, plots: &[Plot<'a>], size: (f32, f32), free: &mut Rect) {
        let node = chart.child("title");
        let only = match plots {
            [plot] if plot.series.len() == 1 || plot.is_round() && !plot.series.is_empty() => Some(&plot.series[0]),
            _ => None,
        };
        // A chart with one series is named after it unless told otherwise.
        let named = only.filter(|series| series.node.child("tx").is_some()).map(|series| series.name.as_str());
        if node.is_none() && (named.is_none() || flag(chart, "autoTitleDeleted") == Some(true)) {
            return;
        }
        let Some(body) = self.title_body(node, self.title_scale, named.unwrap_or("Chart Title")) else { return };
        let manual = Manual::new(node);
        let laid = Laid::new(&body, self.fonts, size.0 * 0.9, f32::INFINITY);
        let x = manual.as_ref().and_then(|m| m.x).map_or((size.0 - laid.width) / 2.0, |x| x * size.0);
        let y = manual.as_ref().and_then(|m| m.y).map_or(free.y, |y| y * size.1);
        let rect = Rect::new(x, y, laid.width + 1.0, laid.height);
        if let Some(shape) = node.and_then(|node| node.child("spPr")) {
            let looks = self.looks(Some(shape), Fill::None, None);
            self.paint(list, &Path::rect(rect.grown(3.0)), rect.grown(3.0), &looks);
        }
        Laid::new(&body, self.fonts, laid.width + 1.0, f32::INFINITY).draw(list, self.fonts, rect);
        if node.and_then(|node| flag(node, "overlay")) != Some(true) {
            let bottom = free.bottom();
            free.y = (rect.bottom() + 6.0).clamp(free.y, bottom);
            free.height = bottom - free.y;
        }
    }

    /// The text of `c:title`: written in it, from a cell, or `usual`.
    fn title_body(&self, title: Option<Node>, scale: f32, usual: &str) -> Option<TextBody> {
        let tx = title.and_then(|title| title.child("tx"));
        let rich = tx.and_then(|tx| tx.child("rich"));
        // In charts the text itself may say how it looks, for all of its runs.
        let told = rich.filter(|rich| rich.at("p/pPr/defRPr").is_some());
        let (style, _) = self.text(told.or_else(|| title?.child("txPr")), scale, Some(true));
        let mut body = match rich {
            Some(rich) => {
                let mut levels = TextLevels(std::array::from_fn(|_| (Rc::default(), style.clone())));
                levels.0.iter_mut().for_each(|(para, _)| Rc::make_mut(para).align = TextAlign::Center);
                read_body(rich, &[], &levels, &self.look)
            }
            None => TextBody::plain(&tx.and_then(cell_text).unwrap_or_else(|| usual.into()), style, TextAlign::Center),
        };
        body.insets = [0.0; 4];
        body.anchor = Anchor::Top;
        (!body.is_empty()).then_some(body)
    }

    /// The looks of text: those of the chart, then those of `properties`. Also
    /// returns its rotation in degrees, if that is given.
    fn text(&self, properties: Option<Node>, scale: f32, bold: Option<bool>) -> (Rc<CharStyle>, Option<f32>) {
        let mut style = self.text.clone();
        if scale != 1.0 || bold.is_some() {
            let style = Rc::make_mut(&mut style);
            style.size *= scale;
            style.bold = bold.unwrap_or(style.bold);
        }
        let Some(properties) = properties else { return (style, None) };
        if let Some(own) = properties.at("p/pPr/defRPr") {
            Rc::make_mut(&mut style).apply(own, &self.look);
        }
        let turn = properties.child("bodyPr").and_then(|body| body.num("rot")).map(|turn| (turn / 60_000.0) as f32);
        (style, turn.filter(|turn| turn.abs() <= 90.0))
    }

    /// The automatic colour of a series or a point.
    fn color(&self, index: usize) -> Color {
        let accent = |i: usize| {
            const NAMES: [&str; 6] = ["accent1", "accent2", "accent3", "accent4", "accent5", "accent6"];
            self.look.colors.named(NAMES[i % 6]).unwrap_or(GRAY)
        };
        let round = index / 6;
        match (self.style - 1).rem_euclid(8) {
            0 => Color::BLACK.mix(Color::WHITE, 0.25 + 0.5 * (index % 4) as f32 / 4.0),
            1 => {
                let color = accent(index);
                match round % 4 {
                    0 => color,
                    1 => color.mix(Color::BLACK, 0.4),
                    2 => color.mix(Color::WHITE, 0.4),
                    _ => color.mix(Color::BLACK, 0.2),
                }
            }
            // One accent from dark to light.
            one => {
                let count = self.series.max(2) as f32;
                let share = index as f32 / (count - 1.0).max(1.0);
                let color = accent(one as usize - 2);
                if share < 0.5 { color.mix(Color::BLACK, 0.45 - 0.9 * share) } else { color.mix(Color::WHITE, 0.9 * share - 0.45) }
            }
        }
    }

    /// What `c:spPr` says, or what there is without it.
    fn looks(&self, shape: Option<Node>, fill: Fill, line: Option<LineStyle>) -> Looks {
        let Look { colors, links, .. } = &self.look;
        let Some(shape) = shape else { return Looks { fill, line, effects: Effects::default() } };
        let own = shape.child("ln");
        let given = own.and_then(|own| LineStyle::cascade(&[(own, *colors, *links)]));
        let line = match (given, own, line) {
            (Some(given), ..) => Some(given),
            // A width or dashes alone change the automatic line.
            (None, Some(own), Some(mut line)) => {
                line.width = own.num("w").map_or(line.width, |width| (width / EMU).clamp(0.0, 2112.0) as f32);
                Some(line)
            }
            (None, _, line) => line,
        };
        Looks {
            fill: Fill::inside(shape, colors, links).unwrap_or(fill),
            line: line.filter(|line| !line.is_none()),
            effects: Effects::new(shape, colors),
        }
    }

    fn paint(&self, list: &mut List, path: &Path, rect: Rect, looks: &Looks) {
        let effects = &looks.effects.list;
        if !effects.is_empty() {
            list.layer(rect.grown(2.0), 1.0, effects);
        }
        match &looks.fill {
            Fill::Picture(picture) => draw_picture(list, picture, path, rect, &self.look.links),
            fill => fill.draw(list, path, rect, Rule::NonZero),
        }
        if let Some(line) = &looks.line {
            line.draw(list, path, rect);
        }
        if !effects.is_empty() {
            list.end_layer();
        }
    }

    /// Width and height of a text that is wrapped at `width`.
    fn measure(&mut self, text: &str, style: &Rc<CharStyle>, width: f32) -> (f32, f32) {
        let laid = Laid::new(&TextBody::plain(text, style.clone(), TextAlign::Left), self.fonts, width, f32::INFINITY);
        (laid.width, laid.height)
    }

    /// Write a text at `at`. `anchor` says which point of the text that is, in
    /// shares of its size; it is turned around this point.
    fn write(&mut self, list: &mut List, text: &str, style: &Rc<CharStyle>, at: Point, anchor: Point, limit: f32, turn: f32) {
        let align = match anchor.x {
            x if x < 0.25 => TextAlign::Left,
            x if x > 0.75 => TextAlign::Right,
            _ => TextAlign::Center,
        };
        let body = TextBody::plain(text, style.clone(), align);
        self.write_body(list, &body, at, anchor, limit, turn);
    }

    fn write_body(&mut self, list: &mut List, body: &TextBody, at: Point, anchor: Point, limit: f32, turn: f32) {
        let size = Laid::new(body, self.fonts, limit, f32::INFINITY);
        let (width, height) = (size.width + 0.5, size.height);
        let laid = Laid::new(body, self.fonts, width, f32::INFINITY);
        let rect = Rect::new(at.x - anchor.x * width, at.y - anchor.y * height, width, height);
        if turn == 0.0 {
            laid.draw(list, self.fonts, rect);
        } else {
            list.scope(|list| {
                list.transform(Matrix::turned(at, turn, false, false));
                laid.draw(list, self.fonts, rect);
            });
        }
    }

    /// Looks of a series or one of its points as an area.
    fn area_looks(&self, plot: &Plot<'a>, series: &Series<'a>, point: Option<usize>) -> Looks {
        let varied = plot.varied && plot.series.len() == 1 || plot.is_round();
        let color = self.color(point.filter(|_| varied).unwrap_or(series.index));
        let mut looks = self.looks(series.node.child("spPr"), Fill::Solid(color), None);
        if let (true, Some(_), Fill::Solid(_), None) = (varied, point, &looks.fill, fill_of(series.node)) {
            looks.fill = Fill::Solid(color);
        }
        if let Some(own) = point.and_then(|i| series.points.get(&i)) {
            looks = self.looks(own.child("spPr"), looks.fill, looks.line);
        }
        looks
    }

    /// Looks of a series that is a line; with `point`, of the piece that leads to it.
    fn line_looks(&self, series: &Series<'a>, point: Option<usize>, width: f32) -> Option<LineStyle> {
        let mut automatic = LineStyle::solid(self.color(series.index), width);
        automatic.cap = crate::Cap::Round;
        let line = self.looks(series.node.child("spPr"), Fill::None, Some(automatic)).line;
        let Some(own) = point.and_then(|i| series.points.get(&i)) else { return line };
        self.looks(own.child("spPr"), Fill::None, line).line
    }
}

/// Whether the series itself says how it is filled.
fn fill_of<'a>(series: Node<'a>) -> Option<Node<'a>> {
    let shape = series.child("spPr")?;
    shape.children().find(|child| matches!(child.name(), "solidFill" | "gradFill" | "blipFill" | "pattFill" | "noFill"))
}

impl<'a> Drawer<'a, '_> {
    /// Draw the chart that `c:chart` in a graphic frame names.
    pub(crate) fn chart(&mut self, list: &mut List, reference: Node<'a>, place: &Placing) {
        let links = self.look.links;
        let Some(name) = reference.rel("id").and_then(|id| links.rels.part(id)) else { return };
        let Some(tree) = links.package.tree(name) else { return };
        let rels = links.package.rels(name);
        let Some(root) = tree.root() else { return };
        let look = Look { links: PartLinks { rels: &rels, ..links }, ..self.look };
        let formats = CommonFormats { from_1904: flag(root, "date1904").unwrap_or(false) };
        let levels = self.levels.clone();
        list.scope(|list| {
            list.transform(place.matrix());
            let size = (place.rect.width, place.rect.height);
            draw_chart(list, root, look, (self.fonts, &formats), &levels, size, false);
        });
    }
}
