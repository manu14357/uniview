//! Markings that a file describes without drawing them: lines, boxes, highlighted text.

use super::default_appearance::{MAX_ITEMS, border_width, color_operator, ellipse, numbers};
use kurbo::{Point, Rect};
use pagerust_syntax::object::{Array, Dict, Name};
use std::fmt::Write;

pub(super) struct Marking<'d, 'a> {
    dict: &'d Dict<'a>,
    rect: Rect,
    line_width: f64,
    /// The operators for the colours; `None` is transparent.
    stroke: Option<String>,
    fill: Option<String>,
}

impl<'d, 'a> Marking<'d, 'a> {
    pub(super) fn new(dict: &'d Dict<'a>, rect: Rect) -> Self {
        let interior = dict.get::<Array<'_>>(b"IC");
        Self {
            dict,
            rect,
            line_width: border_width(dict),
            stroke: match dict.get::<Array<'_>>(b"C") {
                Some(color) => color_operator(&numbers(&color), true),
                None => Some("0 G ".into()),
            },
            fill: interior.and_then(|color| color_operator(&numbers(&color), false)),
        }
    }

    /// The content that draws a kind of marking.
    pub(super) fn content(&self, kind: &[u8]) -> Option<String> {
        match kind {
            b"Line" => self.lines(&[self.numbers(b"L")], "S"),
            b"PolyLine" => self.lines(&[self.numbers(b"Vertices")], "S"),
            b"Polygon" => {
                let end = format!("h {}", self.paint_operator());
                self.lines(&[self.numbers(b"Vertices")], &end)
            }
            b"Ink" => {
                let strokes = self.dict.get::<Array<'_>>(b"InkList")?;
                let strokes = strokes.iter::<Array<'_>>().take(MAX_ITEMS);
                self.lines(&strokes.map(|stroke| numbers(&stroke)).collect::<Vec<_>>(), "S")
            }
            b"Square" => {
                let Rect { x0, y0, x1, y1 } = self.inner();
                let (width, height) = (x1 - x0, y1 - y0);
                let paint = self.paint_operator();
                Some(self.setup() + &format!("{x0} {y0} {width} {height} re {paint}"))
            }
            b"Circle" => Some(self.setup() + &ellipse(self.inner()) + self.paint_operator()),
            b"Highlight" => self.highlight(),
            b"Underline" => self.text_lines(|quad| quad.line(0.08)),
            b"StrikeOut" => self.text_lines(|quad| quad.line(0.42)),
            b"Squiggly" => self.text_lines(Quad::wave),
            _ => None,
        }
    }

    fn numbers(&self, key: &[u8]) -> Vec<f64> {
        let array = self.dict.get::<Array<'_>>(key);
        array.as_ref().map(numbers).unwrap_or_default()
    }

    /// Colours, line width and dashes.
    fn setup(&self) -> String {
        let mut content = self.stroke.clone().unwrap_or_default();
        content += self.fill.as_deref().unwrap_or_default();
        let _ = write!(content, "{} w 1 j 1 J ", self.line_width);
        let style = self.dict.get::<Dict<'_>>(b"BS");
        if let Some(style) = style
            && style.get::<Name<'_>>(b"S").as_deref() == Some(b"D".as_slice())
        {
            let dashes = style.get::<Array<'_>>(b"D");
            let dashes = dashes.as_ref().map_or_else(|| vec![3.0], numbers);
            content += "0 J [";
            for dash in dashes.iter().take(10) {
                let _ = write!(content, "{dash} ");
            }
            content += "] 0 d ";
        }
        content
    }

    /// How a closed shape is painted.
    fn paint_operator(&self) -> &'static str {
        match (
            self.fill.is_some(),
            self.stroke.is_some() && self.line_width > 0.0,
        ) {
            (true, true) => "B",
            (true, false) => "f",
            (false, true) => "S",
            (false, false) => "n",
        }
    }

    fn lines(&self, lines: &[Vec<f64>], end: &str) -> Option<String> {
        if self.stroke.is_none() && end == "S" {
            return None;
        }
        let mut content = self.setup();
        for line in lines {
            for (index, point) in line.chunks_exact(2).enumerate() {
                let operator = if index == 0 { "m" } else { "l" };
                let _ = write!(content, "{} {} {operator} ", point[0], point[1]);
            }
            let _ = write!(content, "{end} ");
        }
        Some(content)
    }

    /// The box of a square or circle, without the space that the file keeps free around it.
    fn inner(&self) -> Rect {
        let free = self.numbers(b"RD");
        let side = |index: usize| {
            free.get(index).copied().unwrap_or(0.0).max(0.0) + self.line_width / 2.0
        };
        Rect::new(
            self.rect.x0 + side(0),
            self.rect.y0 + side(1),
            self.rect.x1 - side(2),
            self.rect.y1 - side(3),
        )
    }

    /// The marked pieces of text.
    fn quads(&self) -> Vec<Quad> {
        let points = self.numbers(b"QuadPoints");
        let mut quads: Vec<_> = points.chunks_exact(8).map(Quad::new).collect();
        if quads.is_empty() {
            let Rect { x0, y0, x1, y1 } = self.rect;
            quads.push(Quad::new(&[x0, y1, x1, y1, x0, y0, x1, y0]));
        }
        quads
    }

    fn highlight(&self) -> Option<String> {
        let mut content = match self.dict.get::<Array<'_>>(b"C") {
            Some(color) => color_operator(&numbers(&color), false)?,
            None => "1 1 0 rg ".into(),
        };
        for Quad { top, bottom } in self.quads() {
            let corners = [top.0, top.1, bottom.1, bottom.0];
            for (corner, operator) in corners.iter().zip(["m", "l", "l", "l"]) {
                let _ = write!(content, "{} {} {operator} ", corner.x, corner.y);
            }
            content += "h f ";
        }
        Some(content)
    }

    fn text_lines(&self, line: impl Fn(&Quad) -> String) -> Option<String> {
        let mut content = self.stroke.clone()?;
        for quad in self.quads() {
            let width = (quad.height() * 0.06).max(0.5);
            let _ = write!(content, "{width} w {} S ", line(&quad));
        }
        Some(content)
    }
}

/// The four corners of a piece of text, the first of each pair on its left.
struct Quad {
    top: (Point, Point),
    bottom: (Point, Point),
}

impl Quad {
    /// Some programs give the lower corners from left to right, others go round.
    fn new(numbers: &[f64]) -> Self {
        let point = |index: usize| Point::new(numbers[2 * index], numbers[2 * index + 1]);
        let top = (point(0), point(1));
        let from_left = point(2).distance(top.0) <= point(3).distance(top.0);
        Self {
            top,
            bottom: if from_left {
                (point(2), point(3))
            } else {
                (point(3), point(2))
            },
        }
    }

    fn height(&self) -> f64 {
        self.top.0.distance(self.bottom.0)
    }

    /// The ends of a line at a height, 0 being the bottom and 1 the top.
    fn at(&self, height: f64) -> (Point, Point) {
        (
            self.bottom.0.lerp(self.top.0, height),
            self.bottom.1.lerp(self.top.1, height),
        )
    }

    fn line(&self, height: f64) -> String {
        let (from, to) = self.at(height);
        format!("{} {} m {} {} l", from.x, from.y, to.x, to.y)
    }

    fn wave(&self) -> String {
        let (low, high) = (self.at(0.03), self.at(0.13));
        let count = (low.0.distance(low.1) / (self.height() * 0.12)).ceil();
        if !(1.0..10_000.0).contains(&count) {
            return self.line(0.08);
        }
        let mut content = format!("{} {} m", low.0.x, low.0.y);
        for index in 1..=count as usize {
            let (from, to) = if index % 2 == 0 { low } else { high };
            let point = from.lerp(to, index as f64 / count);
            let _ = write!(content, " {} {} l", point.x, point.y);
        }
        content
    }
}
