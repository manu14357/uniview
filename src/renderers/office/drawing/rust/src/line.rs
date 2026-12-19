//! Outlines and lines: width, dashes, ends and arrow heads.

use uniview_opc::Node;

use crate::color::Color;
use crate::fill::{Fill, PartLinks};
use crate::geometry::{direction, point, Matrix, Path, Point, Rect};
use crate::list::{List, Rule};
use crate::outline::EMU;
use crate::paint::{Cap, Join, Paint, Stroke};
use crate::theme::{percent, Colors};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKind {
    Triangle,
    Stealth,
    Diamond,
    Oval,
    /// Two strokes, not filled.
    Open,
}

/// The end of a line. Sizes are 0 (small) to 2 (large).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrow {
    pub kind: ArrowKind,
    pub width: u8,
    pub length: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Compound {
    #[default]
    Single,
    Double,
    Triple,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineStyle {
    pub fill: Fill,
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    /// In widths of the line.
    pub dashes: Vec<f32>,
    pub compound: Compound,
    pub head: Option<Arrow>,
    pub tail: Option<Arrow>,
}

impl LineStyle {
    pub fn solid(color: Color, width: f32) -> Self {
        Self {
            fill: Fill::Solid(color),
            width,
            cap: Cap::Flat,
            join: Join::Round,
            dashes: Vec::new(),
            compound: Compound::Single,
            head: None,
            tail: None,
        }
    }

    /// From `a:ln` elements, the most special one first: each gives what those
    /// before it leave open. `None` if none of them says how to fill the line.
    pub fn cascade(sources: &[(Node, Colors, PartLinks)]) -> Option<Self> {
        let fill = sources.iter().find_map(|(ln, colors, links)| Fill::inside(*ln, colors, links))?;
        let nodes = || sources.iter().map(|(ln, ..)| *ln);
        let width = nodes().find_map(|ln| ln.num("w")).unwrap_or(9525.0);
        let cap = match nodes().find_map(|ln| ln.attr("cap")) {
            Some("rnd") => Cap::Round,
            Some("sq") => Cap::Square,
            _ => Cap::Flat,
        };
        let join = nodes().flat_map(Node::children).find_map(|child| match child.name() {
            "round" => Some(Join::Round),
            "bevel" => Some(Join::Bevel),
            "miter" => Some(Join::Miter),
            _ => None,
        });
        let compound = match nodes().find_map(|ln| ln.attr("cmpd")) {
            Some("dbl" | "thickThin" | "thinThick") => Compound::Double,
            Some("tri") => Compound::Triple,
            _ => Compound::Single,
        };
        let dashes = nodes().flat_map(Node::children).find_map(|child| match child.name() {
            "prstDash" => Some(preset_dashes(child.attr("val").unwrap_or("solid"), cap)),
            "custDash" => {
                let lengths = child.all("ds").take(32).flat_map(|ds| ["d", "sp"].map(|name| percent(ds, name)));
                Some(lengths.map(|length| length.unwrap_or(1.0).clamp(0.0, 1000.0) as f32).collect())
            }
            _ => None,
        });
        Some(Self {
            fill,
            width: (width / EMU).clamp(0.0, 2112.0) as f32,
            cap,
            join: join.unwrap_or(Join::Round),
            dashes: dashes.unwrap_or_default(),
            compound,
            head: nodes().find_map(|ln| ln.child("headEnd")).and_then(arrow),
            tail: nodes().find_map(|ln| ln.child("tailEnd")).and_then(arrow),
        })
    }

    pub fn is_none(&self) -> bool {
        self.fill.is_none()
    }

    /// Draw `path`, part of the outline of something in `rect`.
    pub fn draw(&self, list: &mut List, path: &Path, rect: Rect) {
        let Some(paint) = self.fill.paint(rect) else { return };
        if path.is_empty() || paint.is_invisible() {
            return;
        }
        let ends = if self.head.is_some() || self.tail.is_some() { self.with_arrows(path) } else { None };
        let (path, heads) = match &ends {
            Some((line, heads)) => (line, heads.as_slice()),
            None => (path, &[][..]),
        };
        let stroke = self.stroke(paint.clone());
        if self.compound == Compound::Single || self.width < 2.0 {
            list.stroke(path, &stroke);
        } else {
            let part = |share: f32| Stroke { width: stroke.width * share, ..stroke.clone() };
            list.layer(path.bounds().grown(self.width * 1.5), 1.0, &[]);
            list.stroke(path, &stroke);
            if self.compound == Compound::Double {
                list.erase(path, &part(0.34));
            } else {
                list.erase(path, &part(0.66));
                list.stroke(path, &part(0.32));
            }
            list.end_layer();
        }
        for (head, filled) in heads {
            if *filled {
                list.fill(head, &paint, Rule::NonZero);
            } else {
                list.stroke(head, &Stroke { dashes: Vec::new(), cap: Cap::Round, ..stroke.clone() });
            }
        }
    }

    /// Draw a straight line. Plain ones are kept sharp where they are level or upright.
    pub fn draw_rule(&self, list: &mut List, from: Point, to: Point) {
        let plain = self.compound == Compound::Single && self.head.is_none() && self.tail.is_none();
        if let (Fill::Solid(color), true) = (&self.fill, plain) {
            let stroke = self.stroke((*color).into());
            return list.line(from, to, stroke.width, *color, &stroke.dashes);
        }
        let mut path = Path::default();
        path.move_to(from.x, from.y).line_to(to.x, to.y);
        self.draw(list, &path, Rect::around(from, to));
    }

    /// For outlines of text and borders, where nothing but the stroke matters.
    pub fn stroke(&self, paint: Paint) -> Stroke {
        // A line of width 0 is as thin as can be, not invisible.
        let width = self.width.max(0.05);
        let dashes = self.dashes.iter().map(|dash| dash * width.max(1.0)).collect();
        Stroke { paint, width, cap: self.cap, join: self.join, dashes }
    }

    /// The line without the parts under its arrow heads, and the heads, each
    /// filled or not. `None` if the path has no ends.
    fn with_arrows(&self, path: &Path) -> Option<(Path, Vec<(Path, bool)>)> {
        let lines = path.flattened();
        let [(points, false)] = lines.as_slice() else { return None };
        let (first, last) = (*points.first()?, *points.last()?);
        let mut points = points.clone();
        let mut heads = Vec::new();
        for (arrow, tip, at_start) in [(self.head, first, true), (self.tail, last, false)] {
            let Some(arrow) = arrow else { continue };
            let (width, length) = arrow.size(self.width);
            if at_start {
                points.reverse();
            }
            // The direction is that of the line where the head begins.
            let base = cut_end(&points, length).last().copied().unwrap_or(tip);
            let angle = if base == tip { 0.0 } else { direction(base, tip) };
            let overlap = match arrow.kind {
                ArrowKind::Triangle => length - self.width * 0.25,
                ArrowKind::Stealth => length * 0.6,
                ArrowKind::Diamond | ArrowKind::Oval => 0.0,
                ArrowKind::Open => self.width * 0.5,
            };
            points = cut_end(&points, overlap);
            if at_start {
                points.reverse();
            }
            let place = Matrix::rotate(angle).then(Matrix::translate(tip.x, tip.y));
            heads.push((arrow.outline(width, length).transformed(&place), arrow.kind != ArrowKind::Open));
        }
        let mut line = Path::default();
        if points.len() > 1 {
            line.polygon(&points, false);
        }
        Some((line, heads))
    }
}

/// What is left of a line after taking `length` off its end.
fn cut_end(points: &[Point], length: f32) -> Vec<Point> {
    let mut left = length.max(0.0);
    let mut points = points.to_vec();
    while let [.., before, last] = points[..] {
        let part = before.distance(last);
        points.pop();
        if part > left {
            points.push(last.lerp(before, left / part));
            break;
        }
        left -= part;
    }
    points
}

impl Arrow {
    /// Width and length of the head. Thin lines get heads as for a line of two
    /// points, or nobody would see them.
    fn size(&self, line: f32) -> (f32, f32) {
        let factor = |size: u8| match (self.kind, size) {
            (ArrowKind::Open, 0) => 3.5,
            (ArrowKind::Open, 1) => 4.5,
            (ArrowKind::Open, _) => 6.0,
            (_, 0) => 2.0,
            (_, 1) => 3.0,
            _ => 5.0,
        };
        let base = line.max(2.67);
        (base * factor(self.width), base * factor(self.length))
    }

    /// The head with its tip at the origin, pointing to the right.
    fn outline(&self, width: f32, length: f32) -> Path {
        let (half, mut path) = (width / 2.0, Path::default());
        match self.kind {
            ArrowKind::Triangle => {
                path.polygon(&[point(0.0, 0.0), point(-length, half), point(-length, -half)], true);
            }
            ArrowKind::Stealth => {
                let notch = point(-length * 0.6, 0.0);
                path.polygon(&[point(0.0, 0.0), point(-length, half), notch, point(-length, -half)], true);
            }
            ArrowKind::Diamond => {
                let along = length / 2.0;
                path.polygon(&[point(along, 0.0), point(0.0, half), point(-along, 0.0), point(0.0, -half)], true);
            }
            ArrowKind::Oval => path = Path::ellipse(Rect::new(-length / 2.0, -half, length, width)),
            ArrowKind::Open => {
                let (back, half) = (-length * 0.8, half * 0.8);
                path.polygon(&[point(back, half), point(0.0, 0.0), point(back, -half)], false);
            }
        }
        path
    }
}

fn arrow(node: Node) -> Option<Arrow> {
    let kind = match node.attr("type")? {
        "triangle" => ArrowKind::Triangle,
        "stealth" => ArrowKind::Stealth,
        "diamond" => ArrowKind::Diamond,
        "oval" => ArrowKind::Oval,
        "arrow" => ArrowKind::Open,
        _ => return None,
    };
    let size = |name| match node.attr(name) {
        Some("sm") => 0,
        Some("lg") => 2,
        _ => 1,
    };
    Some(Arrow { kind, width: size("w"), length: size("len") })
}

/// Dashes and gaps in widths of the line.
pub fn preset_dashes(name: &str, cap: Cap) -> Vec<f32> {
    let dashes: &[f32] = match name {
        "dot" => &[1.0, 3.0],
        "sysDot" => &[1.0, 1.0],
        "dash" => &[4.0, 3.0],
        "sysDash" => &[3.0, 1.0],
        "lgDash" => &[8.0, 3.0],
        "dashDot" => &[4.0, 3.0, 1.0, 3.0],
        "sysDashDot" => &[3.0, 1.0, 1.0, 1.0],
        "lgDashDot" => &[8.0, 3.0, 1.0, 3.0],
        "lgDashDotDot" => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
        "sysDashDotDot" => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        _ => &[],
    };
    // Round and square ends are part of the dash.
    let end = if cap == Cap::Flat { 0.0 } else { 1.0 };
    dashes.iter().enumerate().map(|(i, length)| if i % 2 == 0 { length - end } else { length + end }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heads_point_along_the_line() {
        let mut line = LineStyle::solid(Color::BLACK, 4.0);
        line.tail = Some(Arrow { kind: ArrowKind::Triangle, width: 1, length: 1 });
        let mut path = Path::default();
        path.move_to(0.0, 0.0).line_to(100.0, 0.0);
        let (cut, heads) = line.with_arrows(&path).unwrap();
        assert!((cut.end().unwrap().x - 89.0).abs() < 0.01);
        assert_eq!(heads[0].0.bounds(), Rect::new(88.0, -6.0, 12.0, 12.0));
        line.head = line.tail;
        path.cubic_to(120.0, 0.0, 120.0, 50.0, 120.0, 80.0);
        let (cut, heads) = line.with_arrows(&path).unwrap();
        assert!((cut.bounds().x - 11.0).abs() < 0.01);
        let tail = heads[1].0.bounds();
        assert!((tail.bottom() - 80.0).abs() < 0.1 && (tail.height - 12.0).abs() < 0.3, "{tail:?}");
    }

    #[test]
    fn closed_and_tiny_lines_do_no_harm() {
        let arrow = Some(Arrow { kind: ArrowKind::Stealth, width: 2, length: 2 });
        let line = LineStyle { head: arrow, tail: arrow, ..LineStyle::solid(Color::BLACK, 1.0) };
        assert!(line.with_arrows(&Path::rect(Rect::new(0.0, 0.0, 9.0, 9.0))).is_none());
        for end in [0.0, 0.001, 1.0, 5.0] {
            let mut path = Path::default();
            path.move_to(0.0, 0.0).line_to(end, 0.0);
            let mut list = List::new();
            line.draw(&mut list, &path, path.bounds());
            list.finish();
        }
    }

    #[test]
    fn round_dashes_are_shorter() {
        assert_eq!(preset_dashes("sysDot", Cap::Flat), [1.0, 1.0]);
        assert_eq!(preset_dashes("sysDot", Cap::Round), [0.0, 2.0]);
        assert!(preset_dashes("solid", Cap::Round).is_empty());
    }
}
