//! The display list: everything to paint on a page, in order, as numbers that
//! the page reads without parsing.
//!
//! # Format
//!
//! A list is an array of 32-bit words (little endian; `f` marks a word that is
//! a 32-bit float) and one string that its texts are cut from. Positions in the
//! string count UTF-16 units, as JavaScript does. `office/painter/format.ts` is
//! the other side of this table.
//!
//! The first eight words are [`VERSION`], the position of the commands (8) and
//! of their end, position and number of the fonts, position and number of the
//! pictures, 0.
//!
//! * A font is four words: start and length of its families in the string,
//!   weight, 1 if italic.
//! * A picture is four words: its number, the largest width and height (f) it
//!   is painted at, to decode it no larger than that, and 1 if a part of it is
//!   cut off or repeated.
//!
//! A command is a word with its [`Op`] in the low 8 bits and its length in
//! words, this one included, in the others; unknown ones can be skipped.
//!
//! | Op | Words |
//! |---|---|
//! | `Save`, `Restore` | Both the transform and the clip |
//! | `Transform` | a b c d e f (f), before the current one, as on a canvas |
//! | `Path` | Becomes the current path: 0 x y (move), 1 x y (line), 2 x1 y1 x y, 3 x1 y1 x2 y2 x y, 4 (close), in any number |
//! | `Clip` | rule; with the current path |
//! | `Fill` | rule, paint; the current path |
//! | `Stroke` | stroke; the current path |
//! | `FillRect` | x y w h (f), colour |
//! | `Line` | x1 y1 x2 y2 width (f), colour, dashes: lengths (f). Snapped to whole pixels when level or upright |
//! | `Image` | picture, left top right bottom of the part to show (f, 0 to 1), x y w h (f), opacity (f), effects |
//! | `Text` | run, paint |
//! | `StrokeText` | run, stroke |
//! | `Layer` | x y w h (f), opacity (f), effects of 7 words each. What follows up to `EndLayer` is painted as one picture |
//! | `EndLayer` | |
//! | `Link` | x y w h (f), start and length of the address; `#3` is the page with index 3 |
//! | `Break` | 0 end of a line, 1 end of a paragraph, 2 end of a cell; for copying text |
//!
//! * rule: 0 nonzero, 1 even-odd. Colours are `0xRRGGBBAA`.
//! * paint: 0, colour | 1, x1 y1 x2 y2 (f), stops | 2, x1 y1 r1 x2 y2 r2 (f),
//!   matrix (6 f), stops | 3, picture, matrix (6 f), 1 to repeat, opacity (f),
//!   effects | 4, front, back, rows 0 to 3, rows 4 to 7 (the first in the
//!   highest byte). Stops: number, then offset (f) and colour each.
//! * effects of a picture: number, then kind and two values each: 0 gray,
//!   1 black and white (f), 2 brightness and contrast (f f), 3 duotone (colour
//!   colour), 4 replace (colour colour), 5 invert.
//! * stroke: width (f), cap, join, 1 to erase, number of dashes, lengths (f),
//!   paint.
//! * run: start and length in the string, font, size x baseline width (f),
//!   flags (1 right to left, 2 fit to the width), number of places, places (f).
//! * layer effects: kind, colour, and five values (f): 0 shadow (blur, dx, dy,
//!   scale x, scale y), 1 inner shadow (blur, dx, dy), 2 glow (radius), 3 soft
//!   edges (radius), 4 reflection (opacity at its start and end, distance,
//!   length 0 to 1, blur).

use std::collections::HashMap;

use crate::color::Color;
use crate::geometry::{Matrix, Path, Point, Rect, Segment};
use crate::paint::{Cap, Font, GradientStop, Join, Paint, PictureEffect, Place, Stroke, TextRun};

/// First word of a list. It changes with the format.
pub const VERSION: u32 = 0x5556_4C01;
const HEADER: usize = 8;
/// A list that grows beyond this (128 MB) is not for looking at.
const MOST_WORDS: usize = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    Save = 1,
    Restore,
    Transform,
    Path,
    Clip,
    Fill,
    Stroke,
    FillRect,
    Line,
    Image,
    Text,
    StrokeText,
    Layer,
    EndLayer,
    Link,
    Break,
}

/// Which parts of a path that crosses itself are inside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rule {
    #[default]
    NonZero,
    EvenOdd,
}

/// What ended, for text that is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    Line,
    Paragraph,
    Cell,
}

/// Effects on a whole [layer](List::layer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayerEffect {
    Shadow { color: Color, blur: f32, dx: f32, dy: f32, scale_x: f32, scale_y: f32 },
    InnerShadow { color: Color, blur: f32, dx: f32, dy: f32 },
    Glow { color: Color, radius: f32 },
    SoftEdge { radius: f32 },
    /// A mirror image below, fading from `from` to `to` over `length` of the
    /// height of the layer.
    Reflection { from: f32, to: f32, distance: f32, length: f32, blur: f32 },
}

/// A picture to paint; see [`List::image`].
#[derive(Clone, Debug)]
pub struct Image {
    /// The engine's number of the picture.
    pub picture: u32,
    /// The part to show, as fractions of the picture.
    pub part: Rect,
    pub to: Rect,
    pub opacity: f32,
    pub effects: Vec<PictureEffect>,
}

impl Image {
    pub fn new(picture: u32, to: Rect) -> Self {
        Self { picture, part: Rect::new(0.0, 0.0, 1.0, 1.0), to, opacity: 1.0, effects: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PictureSize {
    width: f32,
    height: f32,
    cut: bool,
}

/// A display list being written.
#[derive(Clone, Debug, Default)]
pub struct List {
    words: Vec<u32>,
    text: String,
    /// Length of `text` in UTF-16 units.
    units: u32,
    fonts: Vec<Font>,
    font_numbers: HashMap<Font, u32>,
    pictures: Vec<(u32, PictureSize)>,
    matrix: Matrix,
    /// The transforms to go back to, and the command that does.
    open: Vec<(Matrix, Op)>,
}

/// A finished list, ready for the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Encoded {
    pub words: Vec<u32>,
    pub text: String,
}

fn bits(value: f32) -> u32 {
    if value.is_finite() { value.to_bits() } else { 0 }
}

impl List {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The transform at this point, from the current coordinates to the page.
    pub fn matrix(&self) -> Matrix {
        self.matrix
    }

    /// Write a command; `fill` adds its words.
    fn command(&mut self, op: Op, fill: impl FnOnce(&mut Vec<u32>)) {
        let start = self.words.len();
        if start >= MOST_WORDS && !matches!(op, Op::Restore | Op::EndLayer) {
            return;
        }
        self.words.push(0);
        fill(&mut self.words);
        let length = self.words.len() - start;
        if length >= 1 << 24 {
            self.words.truncate(start); // longer than a command can be
            return;
        }
        self.words[start] = (length as u32) << 8 | op as u32;
    }

    pub fn save(&mut self) {
        self.open.push((self.matrix, Op::Restore));
        self.command(Op::Save, |_| {});
    }

    pub fn restore(&mut self) {
        self.close_last();
    }

    fn close_last(&mut self) {
        if let Some((matrix, op)) = self.open.pop() {
            self.matrix = matrix;
            self.command(op, |_| {});
        }
    }

    /// What `draw` does to transform and clip ends with it.
    pub fn scope<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T {
        let depth = self.open.len();
        self.save();
        let result = draw(self);
        while self.open.len() > depth {
            self.close_last();
        }
        result
    }

    pub fn transform(&mut self, matrix: Matrix) {
        if matrix.is_identity() {
            return;
        }
        self.matrix = matrix.then(self.matrix);
        self.command(Op::Transform, |words| words.extend(matrix.values().map(bits)));
    }

    fn path(&mut self, path: &Path) {
        self.command(Op::Path, |words| {
            let mut put = |verb: u32, points: &[Point]| {
                words.push(verb);
                words.extend(points.iter().flat_map(|p| [bits(p.x), bits(p.y)]));
            };
            for segment in &path.segments {
                match *segment {
                    Segment::Move(p) => put(0, &[p]),
                    Segment::Line(p) => put(1, &[p]),
                    Segment::Quad(a, p) => put(2, &[a, p]),
                    Segment::Cubic(a, b, p) => put(3, &[a, b, p]),
                    Segment::Close => put(4, &[]),
                }
            }
        });
    }

    /// Paint only inside this path until the next [`List::restore`].
    pub fn clip(&mut self, path: &Path, rule: Rule) {
        self.path(path);
        self.command(Op::Clip, |words| words.push(rule as u32));
    }

    pub fn fill(&mut self, path: &Path, paint: &Paint, rule: Rule) {
        if path.is_empty() || paint.is_invisible() {
            return;
        }
        self.path(path);
        self.fill_same(paint, rule);
    }

    /// Fill the path of the command before.
    fn fill_same(&mut self, paint: &Paint, rule: Rule) {
        self.note_paint(paint);
        self.command(Op::Fill, |words| {
            words.push(rule as u32);
            put_paint(words, paint);
        });
    }

    pub fn stroke(&mut self, path: &Path, stroke: &Stroke) {
        self.fill_and_stroke(path, None, Some(stroke));
    }

    fn stroke_same(&mut self, stroke: &Stroke, erase: bool) {
        self.note_paint(&stroke.paint);
        self.command(Op::Stroke, |words| put_stroke(words, stroke, erase));
    }

    /// Fill and outline the same path.
    pub fn fill_and_stroke(&mut self, path: &Path, fill: Option<&Paint>, stroke: Option<&Stroke>) {
        let fill = fill.filter(|paint| !paint.is_invisible());
        let stroke = stroke.filter(|stroke| stroke.width > 0.0 && !stroke.paint.is_invisible());
        if path.is_empty() || (fill.is_none() && stroke.is_none()) {
            return;
        }
        self.path(path);
        if let Some(paint) = fill {
            self.fill_same(paint, Rule::NonZero);
        }
        if let Some(stroke) = stroke {
            self.stroke_same(stroke, false);
        }
    }

    /// Remove what this stroke covers from the [layer](Self::layer) it is in,
    /// as between the two lines of a double outline.
    pub fn erase(&mut self, path: &Path, stroke: &Stroke) {
        self.path(path);
        self.stroke_same(stroke, true);
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        if rect.is_empty() || color.a == 0 {
            return;
        }
        self.command(Op::FillRect, |words| {
            put_rect(words, rect);
            words.push(color.bits());
        });
    }

    /// A straight line for borders and rules. Level and upright ones are kept
    /// sharp by moving them to whole pixels, and are never thinner than one.
    pub fn line(&mut self, from: Point, to: Point, width: f32, color: Color, dashes: &[f32]) {
        if color.a == 0 {
            return;
        }
        self.command(Op::Line, |words| {
            words.extend([from.x, from.y, to.x, to.y, width].map(bits));
            words.push(color.bits());
            words.extend(dashes.iter().map(|d| bits(*d)));
        });
    }

    pub fn image(&mut self, image: &Image) {
        let Image { picture, part, to, opacity, effects } = image;
        if to.is_empty() || part.is_empty() || *opacity <= 0.0 {
            return;
        }
        let whole = Matrix::scale(to.width / part.width, to.height / part.height);
        self.note_picture(*picture, &whole, part.width < 1.0 || part.height < 1.0);
        self.command(Op::Image, |words| {
            words.push(*picture);
            words.extend([part.x, part.y, part.right(), part.bottom()].map(bits));
            put_rect(words, *to);
            words.push(bits(*opacity));
            put_effects(words, effects);
        });
    }

    pub fn text(&mut self, run: &TextRun, paint: &Paint) {
        self.note_paint(paint);
        self.run(Op::Text, run, |words| put_paint(words, paint));
    }

    /// The outline of letters.
    pub fn stroke_text(&mut self, run: &TextRun, stroke: &Stroke) {
        self.note_paint(&stroke.paint);
        self.run(Op::StrokeText, run, |words| put_stroke(words, stroke, false));
    }

    fn run(&mut self, op: Op, run: &TextRun, rest: impl FnOnce(&mut Vec<u32>)) {
        if run.text.is_empty() || run.size <= 0.0 {
            return;
        }
        let (start, length) = self.push_text(run.text);
        let font = self.font(run.font);
        self.command(op, |words| {
            words.extend([start, length, font]);
            words.extend([run.size, run.x, run.baseline, run.width].map(bits));
            let fit = matches!(run.place, Place::Fit);
            words.push(u32::from(run.rtl) | u32::from(fit) << 1);
            let places = match run.place {
                Place::Each(places) if places.len() == length as usize => places,
                _ => &[],
            };
            words.push(places.len() as u32);
            words.extend(places.iter().map(|x| bits(*x)));
            rest(words);
        });
    }

    fn font(&mut self, font: &Font) -> u32 {
        if let Some(number) = self.font_numbers.get(font) {
            return *number;
        }
        let number = self.fonts.len() as u32;
        self.fonts.push(font.clone());
        self.font_numbers.insert(font.clone(), number);
        number
    }

    fn push_text(&mut self, text: &str) -> (u32, u32) {
        let start = self.units;
        self.text.push_str(text);
        self.units += text.encode_utf16().count() as u32;
        (start, self.units - start)
    }

    /// Paint everything up to [`List::end_layer`] as one picture: `bounds` must
    /// be around it, without what the effects add.
    pub fn layer(&mut self, bounds: Rect, opacity: f32, effects: &[LayerEffect]) {
        self.open.push((self.matrix, Op::EndLayer));
        self.command(Op::Layer, |words| {
            put_rect(words, bounds);
            words.push(bits(opacity));
            for effect in effects {
                let (kind, color, values) = match *effect {
                    LayerEffect::Shadow { color, blur, dx, dy, scale_x, scale_y } => {
                        (0, color, [blur, dx, dy, scale_x, scale_y])
                    }
                    LayerEffect::InnerShadow { color, blur, dx, dy } => (1, color, [blur, dx, dy, 0.0, 0.0]),
                    LayerEffect::Glow { color, radius } => (2, color, [radius, 0.0, 0.0, 0.0, 0.0]),
                    LayerEffect::SoftEdge { radius } => (3, Color::CLEAR, [radius, 0.0, 0.0, 0.0, 0.0]),
                    LayerEffect::Reflection { from, to, distance, length, blur } => {
                        (4, Color::CLEAR, [from, to, distance, length, blur])
                    }
                };
                words.extend([kind, color.bits()]);
                words.extend(values.map(bits));
            }
        });
    }

    pub fn end_layer(&mut self) {
        self.close_last();
    }

    /// Make a part of the page lead somewhere: to an address, or to another
    /// page (`#3` is the one with index 3). Addresses that a viewer must not
    /// open are left out.
    pub fn link(&mut self, rect: Rect, address: &str) {
        let inside = address.strip_prefix('#').is_some_and(|page| page.parse::<u32>().is_ok());
        if rect.is_empty() || !(inside || uniview_opc::relationships::is_safe_link(address)) {
            return;
        }
        let (start, length) = self.push_text(address);
        self.command(Op::Link, |words| {
            put_rect(words, rect);
            words.extend([start, length]);
        });
    }

    pub fn text_break(&mut self, kind: Break) {
        self.command(Op::Break, |words| words.push(kind as u32));
    }

    fn note_paint(&mut self, paint: &Paint) {
        if let Paint::Picture { picture, matrix, tile, .. } = paint {
            self.note_picture(*picture, matrix, *tile);
        }
    }

    /// Remember how large a picture is painted; `matrix` maps the unit square.
    fn note_picture(&mut self, picture: u32, matrix: &Matrix, cut: bool) {
        let m = matrix.then(self.matrix);
        let size = PictureSize { width: m.a.hypot(m.b), height: m.c.hypot(m.d), cut };
        match self.pictures.iter_mut().find(|(number, _)| *number == picture) {
            Some((_, known)) => {
                known.width = known.width.max(size.width);
                known.height = known.height.max(size.height);
                known.cut |= size.cut;
            }
            None => self.pictures.push((picture, size)),
        }
    }

    /// The numbers of all pictures that are painted.
    pub fn pictures(&self) -> impl Iterator<Item = u32> + '_ {
        self.pictures.iter().map(|(picture, _)| *picture)
    }

    /// Add everything from another list, as it would be painted here. A part
    /// that many pages share, such as a slide master, is built once this way.
    pub fn append(&mut self, other: &List) {
        if self.words.len() + other.words.len() >= MOST_WORDS {
            return;
        }
        let shift = self.units;
        self.text.push_str(&other.text);
        self.units += other.units;
        let fonts: Vec<u32> = other.fonts.iter().map(|font| self.font(font)).collect();
        for (picture, size) in &other.pictures {
            self.note_picture(*picture, &Matrix::scale(size.width, size.height), size.cut);
        }
        self.save();
        let mut at = self.words.len();
        self.words.extend_from_slice(&other.words);
        while let Some(head) = self.words.get(at).copied() {
            let op = head & 0xFF;
            let has_run = op == Op::Text as u32 || op == Op::StrokeText as u32;
            if let Some(font) = self.words.get_mut(at + 3).filter(|_| has_run) {
                *font = fonts.get(*font as usize).copied().unwrap_or(0);
            }
            if has_run || op == Op::Link as u32 {
                let start = at + if has_run { 1 } else { 5 };
                if let Some(start) = self.words.get_mut(start) {
                    *start += shift;
                }
            }
            at += (head >> 8).max(1) as usize;
        }
        for (_, op) in other.open.iter().rev() {
            self.command(*op, |_| {});
        }
        self.restore();
    }

    /// Close what is open and put the tables behind the commands.
    pub fn finish(mut self) -> Encoded {
        while !self.open.is_empty() {
            self.close_last();
        }
        let fonts = std::mem::take(&mut self.fonts);
        let families: Vec<_> = fonts.iter().map(|font| self.push_text(&font.families)).collect();
        let end = HEADER + self.words.len();
        let pictures = end + fonts.len() * 4;
        let mut words = Vec::with_capacity(pictures + self.pictures.len() * 4);
        words.extend([VERSION, HEADER as u32, end as u32, end as u32, fonts.len() as u32]);
        words.extend([pictures as u32, self.pictures.len() as u32, 0]);
        words.extend_from_slice(&self.words);
        for (font, (start, length)) in fonts.iter().zip(families) {
            words.extend([start, length, u32::from(font.weight), u32::from(font.italic)]);
        }
        for (picture, size) in &self.pictures {
            words.extend([*picture, bits(size.width), bits(size.height), u32::from(size.cut)]);
        }
        Encoded { words, text: self.text }
    }
}

fn put_rect(words: &mut Vec<u32>, rect: Rect) {
    words.extend([rect.x, rect.y, rect.width, rect.height].map(bits));
}

fn put_stops(words: &mut Vec<u32>, stops: &[GradientStop]) {
    words.push(stops.len() as u32);
    words.extend(stops.iter().flat_map(|stop| [bits(stop.offset.clamp(0.0, 1.0)), stop.color.bits()]));
}

fn put_effects(words: &mut Vec<u32>, effects: &[PictureEffect]) {
    words.push(effects.len() as u32);
    words.extend(effects.iter().flat_map(|effect| match *effect {
        PictureEffect::Gray => [0, 0, 0],
        PictureEffect::BlackWhite(at) => [1, bits(at), 0],
        PictureEffect::Brightness(brightness, contrast) => [2, bits(brightness), bits(contrast)],
        PictureEffect::Duotone(dark, bright) => [3, dark.bits(), bright.bits()],
        PictureEffect::Replace(from, to) => [4, from.bits(), to.bits()],
        PictureEffect::Invert => [5, 0, 0],
    }));
}

fn put_paint(words: &mut Vec<u32>, paint: &Paint) {
    match paint {
        Paint::Solid(color) => words.extend([0, color.bits()]),
        Paint::Linear { from, to, stops } => {
            words.push(1);
            words.extend([from.x, from.y, to.x, to.y].map(bits));
            put_stops(words, stops);
        }
        Paint::Radial { from, to, matrix, stops } => {
            words.push(2);
            words.extend([from.0.x, from.0.y, from.1.max(0.0), to.0.x, to.0.y, to.1.max(0.0)].map(bits));
            words.extend(matrix.values().map(bits));
            put_stops(words, stops);
        }
        Paint::Picture { picture, matrix, tile, opacity, effects } => {
            words.extend([3, *picture]);
            words.extend(matrix.values().map(bits));
            words.extend([u32::from(*tile), bits(*opacity)]);
            put_effects(words, effects);
        }
        Paint::Pattern { rows, front, back } => {
            let [a, b, c, d, e, f, g, h] = *rows;
            let halves = [u32::from_be_bytes([a, b, c, d]), u32::from_be_bytes([e, f, g, h])];
            words.extend([4, front.bits(), back.bits(), halves[0], halves[1]]);
        }
    }
}

fn put_stroke(words: &mut Vec<u32>, stroke: &Stroke, erase: bool) {
    let cap = match stroke.cap {
        Cap::Flat => 0,
        Cap::Round => 1,
        Cap::Square => 2,
    };
    let join = match stroke.join {
        Join::Miter => 0,
        Join::Round => 1,
        Join::Bevel => 2,
    };
    words.extend([bits(stroke.width), cap, join, u32::from(erase), stroke.dashes.len() as u32]);
    words.extend(stroke.dashes.iter().map(|d| bits(d.max(0.0))));
    put_paint(words, &stroke.paint);
}

/// What a list contains, one line for each command, for tests.
pub fn describe(list: &Encoded) -> Vec<String> {
    let units: Vec<u16> = list.text.encode_utf16().collect();
    let cut = |start: u32, length: u32| {
        let (start, length) = (start as usize, length as usize);
        String::from_utf16_lossy(units.get(start..start + length).unwrap_or(&[]))
    };
    let (mut at, end) = (list.words[1] as usize, list.words[2] as usize);
    let mut lines = Vec::new();
    while at < end {
        let (op, length) = (list.words[at] & 0xFF, (list.words[at] >> 8) as usize);
        let words = &list.words[at + 1..at + length];
        let floats = |range: std::ops::Range<usize>| {
            let rounded = words[range].iter().map(|w| (f32::from_bits(*w) * 100.0).round() / 100.0);
            rounded.map(|n| n.to_string()).collect::<Vec<_>>().join(" ")
        };
        lines.push(match op {
            1 => "save".into(),
            2 => "restore".into(),
            3 => format!("transform {}", floats(0..6)),
            4 => format!("path {}", words.len()),
            5 => "clip".into(),
            6 if words[1] == 0 => format!("fill {:08x}", words[2]),
            6 => format!("fill {}", ["", "linear", "radial", "picture", "pattern"][words[1] as usize]),
            7 => format!("stroke {}", floats(0..1)),
            8 => format!("rect {} {:08x}", floats(0..4), words[4]),
            9 => format!("line {} {:08x}", floats(0..5), words[5]),
            10 => format!("image {} {}", words[0], floats(5..9)),
            11 => format!("text {:?} {}", cut(words[0], words[1]), floats(3..7)),
            12 => format!("outline {:?}", cut(words[0], words[1])),
            13 => format!("layer {}", floats(0..5)),
            14 => "end layer".into(),
            15 => format!("link {} {}", floats(0..4), cut(words[4], words[5])),
            16 => format!("break {}", words[0]),
            _ => format!("unknown {op}"),
        });
        at += length;
    }
    lines
}

#[cfg(test)]
mod tests;
