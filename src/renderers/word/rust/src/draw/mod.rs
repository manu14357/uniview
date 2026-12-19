//! Turns a laid out page into a display list.

mod lines;
mod picture;
mod shape;

pub use picture::Pictures;

use crate::layout::item::{Item, Layers, TextLine};
use crate::layout::math::{MathBox, Part};
use crate::layout::para::{Context, Look, Object, Para, Ruby};
use crate::layout::{Layouter, Page};
use crate::model::{Graphic, Link};
use crate::props::{Border, LineStyle, Rgb};
use lines::Pen;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_drawing::list::Break;
use uniview_drawing::paint::{Place, Stroke};
use uniview_drawing::{Color, Encoded, List, Matrix, Path, Point, Rect, TextRun, Theme};
use uniview_opc::Relationships;
use uniview_text::{FontId, LineEnd, Placed, PlacedRun, RunKind};

/// CSS pixels in a point.
const PX: f32 = 96.0 / 72.0;

pub fn color(rgb: Rgb) -> Color {
    Color::rgb(rgb.0, rgb.1, rgb.2)
}

/// Black, or white where black could not be read.
fn automatic(back: Option<Rgb>) -> Color {
    if back.is_some_and(Rgb::is_dark) { Color::WHITE } else { Color::BLACK }
}

/// What the pages of a document share when they are drawn.
#[derive(Default)]
pub struct Shared {
    pub pictures: Pictures,
    /// With the relationships of its part.
    pub theme: Option<Rc<(Theme, Relationships)>>,
    /// Fonts as the painter takes them, by their number in the layout.
    fonts: Vec<uniview_drawing::Font>,
    /// The page that every bookmark is on.
    pub bookmarks: HashMap<Rc<str>, usize>,
}

/// The display list of a page, and whether it has links to places that were
/// not laid out yet.
pub fn page(layouter: &mut Layouter, shared: &mut Shared, page: &Page) -> (Encoded, bool) {
    let background = layouter.document.settings.background;
    let mut list = List::new();
    list.transform(Matrix::scale(PX, PX));
    list.fill_rect(Rect::new(0.0, 0.0, page.width, page.height), background.map_or(Color::WHITE, color));
    let context = Context { numbers: page.numbers.clone(), back: background, ..Context::default() };
    let mut canvas = Canvas { layouter, shared, list, context, depth: 0, open_links: false, placed: Placed::default() };
    canvas.layers(&page.furniture);
    canvas.layers(&page.body);
    (canvas.list.finish(), canvas.open_links)
}

struct Canvas<'a> {
    layouter: &'a mut Layouter,
    shared: &'a mut Shared,
    list: List,
    /// For text boxes, which are laid out when they are drawn.
    context: Context,
    /// Text boxes inside text boxes.
    depth: u32,
    open_links: bool,
    placed: Placed,
}

impl Canvas<'_> {
    fn layers(&mut self, layers: &Layers) {
        layers.ordered().for_each(|item| self.item(item));
    }

    fn item(&mut self, item: &Item) {
        match item {
            Item::Text(line) => self.line(line),
            Item::Fill(rect, rgb) => self.list.fill_rect(*rect, color(*rgb)),
            Item::Border { from, to, border } => self.border(*from, *to, border),
            Item::Label { text, font, size, x, baseline, width } => {
                let run = Run { text, font: *font, size: *size, x: *x, baseline: *baseline, width: *width, rtl: false };
                self.run(&run, Place::Fit, Color::BLACK);
            }
            Item::Drawing { drawing, rect } => {
                let drawing = drawing.clone();
                self.drawing(drawing.get(), *rect);
                self.link(drawing.get().link, *rect);
            }
            Item::Group { matrix, clip, items } => {
                self.list.save();
                self.list.transform(*matrix);
                if let Some(clip) = clip {
                    self.list.clip(&Path::rect(*clip), Default::default());
                }
                items.iter().for_each(|item| self.item(item));
                self.list.restore();
            }
        }
    }

    fn line(&mut self, text: &TextLine) {
        let para = text.para.clone();
        let mut placed = std::mem::take(&mut self.placed);
        placed.clear();
        para.text.place(&text.line, text.width, &mut placed);
        let baseline = text.y + text.baseline;
        // Backgrounds first: letters may reach over those of their neighbours.
        for run in &placed.runs {
            let Some(back) = para.looks.get(run.tag as usize).and_then(|look| look.back) else { continue };
            if !matches!(run.kind, RunKind::Object(_)) && run.width > 0.0 {
                let line = self.layouter.fonts.get(run.font).line;
                let top = (baseline - line.ascent * run.size - run.raise).max(text.y);
                let bottom = (baseline + (line.descent + line.gap) * run.size - run.raise).min(text.y + text.line.height);
                self.list.fill_rect(Rect::new(text.x + run.x, top, run.width, (bottom - top).max(1.0)), color(back));
            }
        }
        for run in &placed.runs {
            if let RunKind::Object(id) = run.kind {
                self.object(&para, id, run, text, baseline);
                continue;
            }
            let usual = Look::default();
            let look = para.looks.get(run.tag as usize).unwrap_or(&usual);
            self.placed(&placed, run, look, text.x + run.x, baseline, look.back.or(text.back));
        }
        self.placed = placed;
        let end = if text.line.ends_with == LineEnd::Paragraph { Break::Paragraph } else { Break::Line };
        self.list.text_break(end);
    }

    /// A run with everything that belongs to it.
    fn placed(&mut self, placed: &Placed, run: &PlacedRun, look: &Look, x: f32, baseline: f32, back: Option<Rgb>) {
        let ink = look.color.map_or_else(|| automatic(back), color);
        let raised = baseline - run.raise;
        if run.kind != RunKind::Tab {
            let text = placed.text(run);
            let clusters = placed.clusters(run);
            let shown = Run { text, font: run.font, size: run.size, x, baseline: raised, width: run.width, rtl: run.rtl };
            let built_in = self.layouter.fonts.get(run.font).is_built_in();
            if run.upright {
                self.upright(text, clusters, &shown, ink);
            } else if look.hollow {
                self.hollow(&shown, ink);
            } else if run.spread {
                let mut places = Vec::with_capacity(text.len());
                let mut at = if run.rtl { run.width } else { 0.0 };
                for cluster in clusters {
                    if run.rtl {
                        at -= cluster.advance;
                    }
                    places.extend(std::iter::repeat_n(at, usize::from(cluster.len)));
                    if !run.rtl {
                        at += cluster.advance;
                    }
                }
                self.run(&shown, Place::Each(&places), ink);
            } else {
                let fits = built_in || (run.h_scale - 1.0).abs() > 0.001;
                self.run(&shown, if fits { Place::Fit } else { Place::Natural }, ink);
            }
            if let Some(mark) = look.emphasis {
                let mut at = x;
                for cluster in clusters {
                    let size = run.size * 0.5;
                    let width = size * 0.5;
                    let dot = mark.to_string();
                    let x = at + (cluster.advance - width) / 2.0;
                    let dot = Run { text: &dot, font: run.font, size, x, baseline: raised - run.size * 0.85, width, rtl: false };
                    self.run(&dot, Place::Natural, ink);
                    at += cluster.advance;
                }
            }
        }
        let rect = Rect::new(x, raised - run.size * 0.82, run.width, run.size * 1.1);
        if let Some(underline) = look.underline {
            let is_space = run.kind == RunKind::Tab || placed.text(run).trim().is_empty();
            if !(underline.words_only && is_space) {
                let ink = underline.color.map_or(ink, color);
                let width = run.size * if underline.thick { 0.1 } else { 0.05 };
                let y = baseline + run.size * 0.11 + if run.raise < 0.0 { -run.raise } else { 0.0 };
                Pen { style: underline.style, width: width.max(0.4), color: ink }.draw(&mut self.list, x, y, run.width);
            }
        }
        if let Some(strike) = look.strike {
            let pen = Pen { style: strike, width: (run.size * 0.05).max(0.4), color: ink };
            pen.draw(&mut self.list, x, raised - run.size * 0.26, run.width);
        }
        if let Some(border) = look.border {
            let (r, b) = (rect.right(), rect.bottom());
            for (from, to) in [((rect.x, rect.y), (r, rect.y)), ((rect.x, b), (r, b)), ((rect.x, rect.y), (rect.x, b)), ((r, rect.y), (r, b))] {
                self.border(Point { x: from.0, y: from.1 }, Point { x: to.0, y: to.1 }, &border);
            }
        }
        self.link(look.link, rect);
    }

    /// East Asian characters in lines that run down the page: each is turned back.
    fn upright(&mut self, text: &str, clusters: &[uniview_text::Cluster], run: &Run, ink: Color) {
        let mut x = run.x;
        let mut rest = text.chars();
        for cluster in clusters {
            let mut units = 0;
            let part: String = rest
                .by_ref()
                .take_while(|c| {
                    units += c.len_utf16();
                    units <= usize::from(cluster.len)
                })
                .collect();
            let middle = Point { x: x + cluster.advance / 2.0, y: run.baseline - run.size * 0.36 };
            self.list.save();
            self.list.transform(Matrix::turned(middle, -90.0, false, false));
            let one = Run { text: &part, x, width: cluster.advance, ..*run };
            self.run(&one, Place::Natural, ink);
            self.list.restore();
            x += cluster.advance;
        }
    }

    /// Letters of which only the outline shows.
    fn hollow(&mut self, run: &Run, ink: Color) {
        let font = self.font(run.font).clone();
        let stroke = Stroke::new(ink, run.size * 0.03);
        self.list.stroke_text(&run.text_run(&font, Place::Natural), &stroke);
    }

    fn run(&mut self, run: &Run, place: Place, ink: Color) {
        let font = self.font(run.font).clone();
        self.list.text(&run.text_run(&font, place), &ink.into());
    }

    fn font(&mut self, id: FontId) -> &uniview_drawing::Font {
        let fonts = &mut self.shared.fonts;
        for font in &self.layouter.fonts.all()[fonts.len()..] {
            fonts.push(uniview_drawing::Font {
                families: font.css.replace('"', ""),
                weight: if font.bold { 700 } else { 400 },
                italic: font.italic,
            });
        }
        &self.shared.fonts[usize::from(id.0).min(self.shared.fonts.len() - 1)]
    }

    fn border(&mut self, from: Point, to: Point, border: &Border) {
        let ink = border.color.map_or(Color::BLACK, color);
        lines::border(&mut self.list, from, to, border, ink);
    }

    fn link(&mut self, link: u32, rect: Rect) {
        if link == 0 {
            return;
        }
        match self.layouter.document.links.all.get(link as usize - 1) {
            Some(Link::Address(address)) => self.list.link(rect, address),
            Some(Link::Bookmark(name)) => match self.shared.bookmarks.get(name) {
                Some(page) => self.list.link(rect, &format!("#{page}")),
                None => self.open_links = true,
            },
            None => {}
        }
    }

    fn object(&mut self, para: &Rc<Para>, id: u32, run: &PlacedRun, text: &TextLine, baseline: f32) {
        let Some((object, link)) = para.objects.get(id as usize) else { return };
        let x = text.x + run.x;
        match object {
            Object::Drawing(drawing) => {
                let width = match drawing.graphic {
                    Graphic::Rule { .. } if drawing.width <= 0.0 => run.width,
                    _ => drawing.width,
                };
                let bottom = baseline - run.raise;
                let top = bottom - drawing.extent.bottom - drawing.height;
                let rect = Rect::new(x + drawing.extent.left, top, width, drawing.height);
                let drawing = drawing.clone();
                self.drawing(&drawing, rect);
                self.link(*link, rect);
            }
            Object::Math(math, rgb) => {
                let ink = rgb.map_or_else(|| automatic(text.back), color);
                self.math(math, x, baseline, ink);
            }
            Object::Ruby(ruby) => self.ruby(ruby, x, baseline, run.width, text.back),
            Object::Bullet(picture, side) => {
                let picture = crate::model::Picture { source: picture.clone(), ..Default::default() };
                self.picture(&picture, Rect::new(x, baseline - side, *side, *side));
            }
        }
    }

    fn ruby(&mut self, ruby: &Ruby, x: f32, baseline: f32, width: f32, back: Option<Rgb>) {
        let ink = ruby.color.map_or_else(|| automatic(back), color);
        for (text, size, y) in [(&ruby.base, ruby.size, baseline), (&ruby.reading, ruby.reading_size, baseline - ruby.size * 0.9)] {
            let own = self.layouter.fonts.text_width(ruby.font, size, text);
            let x = x + (width - own) / 2.0;
            self.run(&Run { text, font: ruby.font, size, x, baseline: y, width: own, rtl: false }, Place::Natural, ink);
        }
    }

    fn math(&mut self, math: &MathBox, x: f32, baseline: f32, ink: Color) {
        for part in &math.parts {
            match part {
                Part::Text { x: dx, y, text, font, size, width, stretch } => {
                    let run = Run { text, font: *font, size: *size, x: x + dx, baseline: baseline + y, width: *width, rtl: false };
                    if *stretch == (1.0, 1.0) {
                        self.run(&run, Place::Fit, ink);
                        continue;
                    }
                    self.list.save();
                    let at = Matrix::translate(-run.x, -run.baseline).then(Matrix::scale(stretch.0, stretch.1));
                    self.list.transform(at.then(Matrix::translate(run.x, run.baseline)));
                    self.run(&run, Place::Fit, ink);
                    self.list.restore();
                }
                Part::Line { points, width } => {
                    let mut path = Path::default();
                    for (i, (dx, dy)) in points.iter().enumerate() {
                        let at = Point { x: x + dx, y: baseline + dy };
                        if i == 0 { path.move_to(at.x, at.y) } else { path.line_to(at.x, at.y) };
                    }
                    self.list.stroke(&path, &Stroke::new(ink, *width));
                }
            }
        }
    }
}

/// Text in one font, ready to be painted.
#[derive(Clone, Copy)]
struct Run<'a> {
    text: &'a str,
    font: FontId,
    size: f32,
    x: f32,
    baseline: f32,
    width: f32,
    rtl: bool,
}

impl<'a> Run<'a> {
    fn text_run(&self, font: &'a uniview_drawing::Font, place: Place<'a>) -> TextRun<'a> {
        let Run { text, size, x, baseline, width, rtl, .. } = *self;
        TextRun { text, font, size, x, baseline, width, rtl, place }
    }
}

/// Whether a line of this style is wavy, dashed and so on, for the pen.
fn dashes(style: LineStyle, width: f32) -> Vec<f32> {
    let unit = width.max(0.5);
    let pattern: &[f32] = match style {
        LineStyle::Dotted => &[1.0, 1.0],
        LineStyle::Dashed => &[4.0, 3.0],
        LineStyle::LongDash => &[8.0, 3.0],
        LineStyle::DotDash => &[4.0, 3.0, 1.0, 3.0],
        LineStyle::DotDotDash => &[4.0, 3.0, 1.0, 3.0, 1.0, 3.0],
        _ => &[],
    };
    pattern.iter().map(|part| part * unit).collect()
}
