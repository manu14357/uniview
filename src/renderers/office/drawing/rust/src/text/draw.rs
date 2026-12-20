//! Paints laid out text.

use uniview_text::{Fonts, LineEnd, Placed, PlacedRun, RunKind};

use super::layout::{Laid, LaidLine, LaidParagraph};
use super::warp::{arc_length, on_arc};
use super::*;
use crate::geometry::{point, Matrix, Path, Rect};
use crate::list::{Break, Image, LayerEffect, List, Rule};
use crate::paint::{Font, Paint, Place, TextRun};

/// Paint the text of a shape into `rect`, the place its outline has for text.
pub fn draw_body(body: &TextBody, list: &mut List, fonts: &mut Fonts, rect: Rect) {
    if body.paragraphs.is_empty() {
        return;
    }
    let (place, matrix) = lines_place(body, rect);
    list.scope(|list| {
        if matrix != Matrix::IDENTITY {
            list.transform(matrix);
        }
        let laid = Laid::new(body, fonts, place.width, place.height);
        laid.draw(list, fonts, place);
    });
}

/// The area that the text of a shape covers when it is painted into `rect`:
/// text that does not fit runs over the edges of its shape.
pub fn body_bounds(body: &TextBody, fonts: &mut Fonts, rect: Rect) -> Rect {
    let (place, matrix) = lines_place(body, rect);
    let laid = Laid::new(body, fonts, place.width, place.height);
    matrix.apply_rect(laid.bounds(place)).union(&rect)
}

/// The box that the lines run along, and how it is turned around its middle.
fn lines_place(body: &TextBody, rect: Rect) -> (Rect, Matrix) {
    let turn = body.rotation
        + match body.direction {
            Direction::Down | Direction::EastAsian => 90.0,
            Direction::Up => -90.0,
            _ => 0.0,
        };
    let [left, top, right, bottom] = body.insets;
    let inner = shrink(rect, left, top, right, bottom);
    let quarter = matches!(body.direction, Direction::Down | Direction::EastAsian | Direction::Up);
    let middle = inner.center();
    let place = if quarter {
        Rect::new(middle.x - inner.height / 2.0, middle.y - inner.width / 2.0, inner.height, inner.width)
    } else {
        inner
    };
    (place, if turn == 0.0 { Matrix::IDENTITY } else { Matrix::turned(middle, turn, false, false) })
}

/// As small as the margins leave it, but never turned inside out.
fn shrink(rect: Rect, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    let side = |start: f32, length: f32, before: f32, after: f32| {
        let room = length - before - after;
        if room >= 1.0 { (start + before, room) } else { (start + (length + before - after) / 2.0 - 0.5, 1.0) }
    };
    let ((x, width), (y, height)) = (side(rect.x, rect.width, left, right), side(rect.y, rect.height, top, bottom));
    Rect::new(x, y, width, height)
}

impl Laid {
    /// Where the first line starts in a box of this height.
    pub fn top(&self, height: f32) -> f32 {
        match self.anchor {
            Anchor::Top => 0.0,
            Anchor::Middle => (height - self.height) / 2.0,
            Anchor::Bottom => height - self.height,
        }
    }

    /// The area of the lines when they are drawn in `rect`.
    fn bounds(&self, rect: Rect) -> Rect {
        if self.warp.is_some() {
            return rect;
        }
        let (x, y) = (rect.x + self.shift, rect.y + self.top(rect.height));
        let line = |line: &LaidLine| Rect::new(x + line.x, y + line.y, line.area.max(line.line.width), line.line.height);
        self.lines.iter().map(line).reduce(|all, line| all.union(&line)).unwrap_or(rect)
    }

    pub fn draw(&self, list: &mut List, fonts: &Fonts, rect: Rect) {
        match self.warp {
            Some(Warp::Arc { start, sweep }) => return self.draw_arc(list, fonts, rect, start, sweep),
            Some(Warp::Fill) if self.width > 0.0 && self.height > 0.0 => {
                let from = Rect::new(rect.x + self.shift.min(0.0), rect.y, self.width, self.height);
                list.scope(|list| {
                    list.transform(Matrix::fit(from, rect));
                    self.draw_lines(list, fonts, rect.x + self.shift.min(0.0) - self.shift, rect.y);
                });
                return;
            }
            _ => {}
        }
        self.draw_lines(list, fonts, rect.x, rect.y + self.top(rect.height));
    }

    fn draw_lines(&self, list: &mut List, fonts: &Fonts, x: f32, y: f32) {
        let mut placed = Placed::default();
        for line in &self.lines {
            let paragraph = &self.paragraphs[line.paragraph];
            placed.clear();
            paragraph.letters.place(&line.line, line.area, &mut placed);
            let pen = Pen { fonts, placed: &placed, paragraph, line };
            let (left, baseline) = (x + self.shift + line.x, y + line.y + line.line.baseline);
            for run in &placed.runs {
                pen.run(list, run, left + run.x, baseline);
            }
            match line.line.ends_with {
                LineEnd::Wrapped => {}
                LineEnd::Break(_) => list.text_break(Break::Line),
                LineEnd::Paragraph => list.text_break(Break::Paragraph),
            }
        }
    }

    /// Letter by letter along an ellipse.
    fn draw_arc(&self, list: &mut List, fonts: &Fonts, rect: Rect, start: f32, sweep: f32) {
        let length = arc_length(rect, start, sweep).max(1.0);
        let mut placed = Placed::default();
        let mut depth = 0.0;
        for line in &self.lines {
            let paragraph = &self.paragraphs[line.paragraph];
            placed.clear();
            paragraph.letters.place(&line.line, line.area, &mut placed);
            let pen = Pen { fonts, placed: &placed, paragraph, line };
            let from = placed.runs.iter().map(|run| run.x).fold(f32::INFINITY, f32::min);
            let scale = (length / line.line.width.max(1.0)).min(1.0);
            let before = (1.0 - line.line.width * scale / length) / 2.0;
            let ring = rect.inset(depth, depth, depth, depth);
            for run in placed.runs.iter().filter(|run| run.kind == RunKind::Text) {
                let mut x = run.x - from;
                let mut units = 0;
                for cluster in placed.clusters(run) {
                    let text = cut(placed.text(run), units, usize::from(cluster.len));
                    let share = before + (x + cluster.advance / 2.0) * scale / length;
                    list.scope(|list| {
                        list.transform(Matrix::scale(scale, scale).then(on_arc(ring, start, sweep, share)));
                        pen.letters(list, run, text, -cluster.advance / 2.0, 0.0, cluster.advance, Place::Natural);
                    });
                    units += usize::from(cluster.len);
                    x += cluster.advance;
                }
            }
            depth += if sweep > 0.0 { line.line.height } else { -line.line.height };
        }
    }
}

/// `length` UTF-16 units of `text` from `start` on.
fn cut(text: &str, start: usize, length: usize) -> &str {
    let mut units = 0;
    let (mut from, mut to) = (text.len(), text.len());
    for (at, c) in text.char_indices() {
        if units == start {
            from = at;
        }
        if units == start + length {
            to = at;
            break;
        }
        units += c.len_utf16();
    }
    text.get(from..to).unwrap_or("")
}

/// Paints the runs of one line.
struct Pen<'a> {
    fonts: &'a Fonts,
    placed: &'a Placed,
    paragraph: &'a LaidParagraph,
    line: &'a LaidLine,
}

impl Pen<'_> {
    fn run(&self, list: &mut List, run: &PlacedRun, x: f32, baseline: f32) {
        let Some(style) = self.paragraph.styles.get(run.tag as usize) else { return };
        let line = &self.line.line;
        let box_ = Rect::new(x, baseline - line.baseline, run.width, line.height);
        if let Some(color) = style.highlight {
            list.fill_rect(box_, color);
        }
        match run.kind {
            RunKind::Object(_) => {
                if let Some(picture) = &self.paragraph.picture {
                    let size = run.width;
                    let to = Rect::new(x, baseline - size * 0.8, size, size);
                    list.image(&Image { opacity: picture.opacity, ..Image::new(picture.picture, to) });
                }
                return;
            }
            RunKind::Tab => {}
            _ if run.upright => self.upright(list, run, x, baseline),
            _ => self.level(list, run, x, baseline),
        }
        self.rules(list, run, style, x, baseline);
        if let Some(link) = &style.link {
            list.link(box_, link);
        }
    }

    fn level(&self, list: &mut List, run: &PlacedRun, x: f32, baseline: f32) {
        let style = &self.paragraph.styles[run.tag as usize];
        let wrapped = self.line.line.ends_with == LineEnd::Wrapped;
        let align = self.paragraph.align;
        let text = self.placed.text(run);
        let spread = match align {
            TextAlign::Distribute => Some(false),
            TextAlign::Justify if wrapped => Some(!text.chars().any(uniview_text::is_cjk)),
            _ if style.spacing != 0.0 => Some(false),
            _ => None,
        };
        let places = spread.map(|words| self.places(run, words && style.spacing == 0.0));
        let place = places.as_deref().map_or(Place::Fit, Place::Each);
        self.letters(list, run, text, x, baseline, run.width, place);
    }

    /// Where every unit of the run stands; with `words`, where its word starts.
    fn places(&self, run: &PlacedRun, words: bool) -> Vec<f32> {
        let mut places = Vec::new();
        let (mut x, mut word, mut after_space) = (0.0, 0.0, true);
        let mut letters = self.placed.text(run).chars();
        let mut first_of_word = 0;
        for cluster in self.placed.clusters(run) {
            let mut units = 0;
            let mut space = false;
            while units < usize::from(cluster.len) {
                let Some(c) = letters.next() else { break };
                space = c == ' ';
                units += c.len_utf16();
            }
            if !words || (after_space && !space) {
                word = x;
                first_of_word = places.len();
            }
            after_space = space;
            x += cluster.advance;
            let left = if run.rtl { run.width - x } else { word };
            places.extend(std::iter::repeat_n(left, usize::from(cluster.len)));
            if run.rtl && words && !space {
                // A word that runs to the left starts at its last letter.
                places[first_of_word..].fill(left);
            }
        }
        places
    }

    /// Characters that stand upright while the line runs down.
    fn upright(&self, list: &mut List, run: &PlacedRun, x: f32, baseline: f32) {
        let (mut x, mut units) = (x, 0);
        for cluster in self.placed.clusters(run) {
            let text = cut(self.placed.text(run), units, usize::from(cluster.len));
            let middle = point(x + cluster.advance / 2.0, baseline - run.size * 0.36);
            list.scope(|list| {
                list.transform(Matrix::turned(middle, -90.0, false, false));
                let left = middle.x - cluster.advance / 2.0;
                self.letters(list, run, text, left, middle.y + run.size * 0.36, cluster.advance, Place::Natural);
            });
            units += usize::from(cluster.len);
            x += cluster.advance;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn letters(&self, list: &mut List, run: &PlacedRun, text: &str, x: f32, baseline: f32, width: f32, place: Place) {
        let Some(style) = self.paragraph.styles.get(run.tag as usize) else { return };
        let known = self.fonts.get(run.font);
        let weight = if known.bold { 700 } else { 400 };
        let font = Font { families: known.css.to_string(), weight, italic: known.italic };
        let text_run = TextRun {
            text,
            font: &font,
            size: run.size,
            x,
            baseline: baseline - run.raise,
            width,
            rtl: run.rtl,
            place,
        };
        let rect = Rect::new(x, baseline - run.size, width, run.size * 1.2);
        let effects = &style.effects.list;
        if !effects.is_empty() {
            // Its lower edge is where a reflection begins. Otherwise there is
            // room for accents, long tails and slanted letters.
            let is_mirrored = effects.iter().any(|effect| matches!(effect, LayerEffect::Reflection { .. }));
            list.layer(if is_mirrored { rect } else { rect.grown(run.size * 0.3) }, 1.0, effects);
        }
        match style.fill.paint(rect) {
            Some(paint) => list.text(&text_run, &paint),
            // It can still be selected.
            None => list.text(&text_run, &Paint::Solid(Color::CLEAR)),
        }
        if let Some(outline) = &style.outline {
            if let Some(paint) = outline.fill.paint(rect) {
                list.stroke_text(&text_run, &outline.stroke(paint));
            }
        }
        if !effects.is_empty() {
            list.end_layer();
        }
    }

    /// Lines under and through the text.
    fn rules(&self, list: &mut List, run: &PlacedRun, style: &CharStyle, x: f32, baseline: f32) {
        if style.underline == Underline::None && style.strike == Strike::None {
            return;
        }
        let Some(color) = style.fill.main_color() else { return };
        let width = (run.size * 0.055).max(0.5);
        let mut rule = |y: f32, width: f32, color: Color, dashes: &[f32]| {
            let dashes: Vec<f32> = dashes.iter().map(|dash| dash * width).collect();
            list.line(point(x, y), point(x + run.width, y), width, color, &dashes);
        };
        let under = baseline + run.size * 0.12;
        let underline = style.underline_color.unwrap_or(color);
        match style.underline {
            Underline::None | Underline::Wavy => {}
            Underline::Single => rule(under, width, underline, &[]),
            Underline::Heavy => rule(under, width * 2.0, underline, &[]),
            Underline::Dotted => rule(under, width, underline, &[1.0, 2.0]),
            Underline::Dashed => rule(under, width, underline, &[4.0, 3.0]),
            Underline::Double => {
                rule(under - width, width * 0.8, underline, &[]);
                rule(under + width, width * 0.8, underline, &[]);
            }
        }
        let through = baseline - run.raise - run.size * 0.26;
        match style.strike {
            Strike::None => {}
            Strike::Single => rule(through, width, color, &[]),
            Strike::Double => {
                rule(through - width, width * 0.8, color, &[]);
                rule(through + width, width * 0.8, color, &[]);
            }
        }
        if style.underline == Underline::Wavy {
            list.fill(&wave(x, under, run.width, width), &underline.into(), Rule::NonZero);
        }
    }
}

/// A wavy line as an area.
fn wave(x: f32, y: f32, length: f32, width: f32) -> Path {
    let (step, height) = (width * 3.0, width * 1.6);
    let count = (length / step).ceil().clamp(1.0, 2000.0) as usize;
    let step = length / count as f32;
    let at = |i: usize, shift: f32| point(x + step * i as f32, y + shift + if i % 2 == 0 { height / 2.0 } else { -height / 2.0 });
    let upper = (0..=count).map(|i| at(i, -width / 2.0));
    let lower = (0..=count).rev().map(|i| at(i, width / 2.0));
    let points: Vec<_> = upper.chain(lower).collect();
    let mut path = Path::default();
    path.polygon(&points, true);
    path
}
