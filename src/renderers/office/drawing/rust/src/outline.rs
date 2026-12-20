//! The outlines of shapes: the presets of Office and outlines a file draws
//! itself. Both are written in the formula language of DrawingML.

use std::collections::HashMap;
use std::sync::OnceLock;

use uniview_opc::Node;

use crate::geometry::{point, Path, Point, Rect};

/// EMU, the unit of DrawingML, in a CSS pixel.
pub const EMU: f64 = 9525.0;

/// How a part of an outline is filled, compared to the fill of the shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shade {
    #[default]
    Same,
    None,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

#[derive(Clone, Debug)]
pub struct OutlinePart {
    pub path: Path,
    pub shade: Shade,
    pub stroke: bool,
}

/// An outline in the size of its shape, from its top left corner.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub parts: Vec<OutlinePart>,
    /// Where text goes, before its margins.
    pub text: Rect,
}

impl Outline {
    pub fn of_path(path: Path, text: Rect) -> Self {
        Self { parts: vec![OutlinePart { path, shade: Shade::Same, stroke: true }], text }
    }

    pub fn rect(width: f32, height: f32) -> Self {
        let rect = Rect::new(0.0, 0.0, width, height);
        Self::of_path(Path::rect(rect), rect)
    }

    /// A preset shape such as `roundRect`. `adjust` gives the positions of its
    /// yellow handles where they were moved. `None` if there is no such shape.
    pub fn preset(name: &str, width: f32, height: f32, adjust: &[(&str, f64)]) -> Option<Self> {
        if name == "rect" {
            return Some(Self::rect(width, height)); // by far the most frequent
        }
        let mut fields = preset_line(name)?.splitn(5, '|').skip(1);
        let (defaults, guides, text, paths) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        let mut values = Values::new(width, height);
        for (name, default) in defaults.split(';').filter_map(|gd| gd.split_once('=')) {
            let moved = adjust.iter().find(|(adjusted, _)| *adjusted == name).map(|(_, value)| *value);
            values.named.push((name, moved.unwrap_or_else(|| default.parse().unwrap_or(0.0))));
        }
        for formula in guides.split(';').filter(|formula| !formula.is_empty()) {
            let value = values.formula(formula.split(' '));
            values.numbered.push(value);
        }
        let mut box_ = text.split(' ').map(|name| values.get(name));
        let text = match (box_.next(), box_.next(), box_.next(), box_.next()) {
            (Some(l), Some(t), Some(r), Some(b)) if text.len() > 3 => edges(l, t, r, b),
            _ => Rect::new(0.0, 0.0, width, height),
        };
        let parts = paths.split(';').filter_map(|path| {
            let (options, steps) = path.split_once(':')?;
            let (mut own_width, mut own_height, mut shade, mut stroke) = (None, None, Shade::Same, true);
            for option in options.split(',').filter(|option| !option.is_empty()) {
                match option.split_at(1) {
                    ("w", width) => own_width = width.parse().ok(),
                    ("h", height) => own_height = height.parse().ok(),
                    ("f", name) => shade = shade_named(name),
                    _ => stroke = false,
                }
            }
            let mut pen = Pen::new(&values, own_width, own_height);
            let mut words = steps.split(' ');
            while let Some(step) = words.next() {
                let mut next = || values.get(words.next().unwrap_or(""));
                match step {
                    "M" => pen.step('M', &[next(), next()]),
                    "L" => pen.step('L', &[next(), next()]),
                    "Q" => pen.step('Q', &[next(), next(), next(), next()]),
                    "C" => pen.step('C', &[next(), next(), next(), next(), next(), next()]),
                    "A" => pen.step('A', &[next(), next(), next(), next()]),
                    _ => pen.step('Z', &[]),
                }
            }
            Some(OutlinePart { path: pen.path, shade, stroke })
        });
        Some(Self { parts: parts.collect(), text })
    }

    /// An outline of the file's own, `a:custGeom`.
    pub fn custom(geometry: Node, width: f32, height: f32) -> Self {
        let mut values = Values::new(width, height);
        for list in ["avLst", "gdLst"] {
            let guides = geometry.child(list).into_iter().flat_map(|list| list.all("gd")).take(MOST_GUIDES);
            for (name, formula) in guides.filter_map(|gd| Some((gd.attr("name")?, gd.attr("fmla")?))) {
                let value = values.formula(formula.split_ascii_whitespace());
                values.named.push((name, value));
            }
        }
        let text = geometry.child("rect").and_then(|rect| {
            let edge = |name| rect.attr(name).map(|value| values.get(value));
            Some(edges(edge("l")?, edge("t")?, edge("r")?, edge("b")?))
        });
        let paths = geometry.child("pathLst").into_iter().flat_map(|list| list.all("path"));
        let parts = paths.map(|path| {
            let size = |name| path.num(name).filter(|size| *size > 0.0);
            let mut pen = Pen::new(&values, size("w"), size("h"));
            for step in path.children() {
                let mut numbers = Vec::with_capacity(6);
                for at in step.all("pt") {
                    numbers.extend([at.attr("x"), at.attr("y")].map(|value| values.get(value.unwrap_or("0"))));
                }
                match step.name() {
                    "moveTo" => pen.step('M', &numbers),
                    "lnTo" => pen.step('L', &numbers),
                    "quadBezTo" => pen.step('Q', &numbers),
                    "cubicBezTo" => pen.step('C', &numbers),
                    "arcTo" => {
                        let number = |name| values.get(step.attr(name).unwrap_or("0"));
                        pen.step('A', &[number("wR"), number("hR"), number("stAng"), number("swAng")]);
                    }
                    "close" => pen.step('Z', &[]),
                    _ => {}
                }
            }
            let shade = path.attr("fill").map_or(Shade::Same, shade_named);
            OutlinePart { path: pen.path, shade, stroke: path.flag("stroke").unwrap_or(true) }
        });
        Self { parts: parts.collect(), text: text.unwrap_or(Rect::new(0.0, 0.0, width, height)) }
    }
}

/// More formulas than any shape needs.
const MOST_GUIDES: usize = 4096;

fn edges(left: f64, top: f64, right: f64, bottom: f64) -> Rect {
    let px = |value: f64| (value / EMU) as f32;
    Rect::around(point(px(left), px(top)), point(px(right), px(bottom)))
}

fn shade_named(name: &str) -> Shade {
    match name {
        "none" => Shade::None,
        "lighten" => Shade::Lighten,
        "lightenLess" => Shade::LightenLess,
        "darken" => Shade::Darken,
        "darkenLess" => Shade::DarkenLess,
        _ => Shade::Same,
    }
}

/// The line of a preset in the table that `make-presets.mjs` writes.
fn preset_line(name: &str) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let lines = include_str!("../assets/presets.txt").lines();
        lines.filter_map(|line| Some((line.split_once('|')?.0, line))).collect()
    });
    table.get(name).copied()
}

/// What the names in the formulas stand for.
struct Values<'a> {
    width: f64,
    height: f64,
    numbered: Vec<f64>,
    named: Vec<(&'a str, f64)>,
}

const DEGREE: f64 = 60_000.0;

impl<'a> Values<'a> {
    fn new(width: f32, height: f32) -> Self {
        let size = |value: f32| f64::from(value) * EMU;
        Self { width: size(width), height: size(height), numbered: Vec::new(), named: Vec::new() }
    }

    /// The value of a number, a guide, or a name that is always there.
    fn get(&self, name: &str) -> f64 {
        if let Some(value) = name.strip_prefix('g').and_then(|n| self.numbered.get(n.parse::<usize>().ok()?)) {
            return *value;
        }
        if name.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+') {
            if let Ok(value) = name.parse::<f64>() {
                return if value.is_finite() { value } else { 0.0 };
            }
        }
        if let Some((_, value)) = self.named.iter().rev().find(|(known, _)| *known == name) {
            return *value;
        }
        let (w, h) = (self.width, self.height);
        let short = w.min(h);
        match name {
            "w" | "r" => w,
            "h" | "b" => h,
            "hc" => w / 2.0,
            "vc" => h / 2.0,
            "ss" => short,
            "ls" => w.max(h),
            "cd2" => 180.0 * DEGREE,
            "cd4" => 90.0 * DEGREE,
            "cd8" => 45.0 * DEGREE,
            "3cd4" => 270.0 * DEGREE,
            "3cd8" => 135.0 * DEGREE,
            "5cd8" => 225.0 * DEGREE,
            "7cd8" => 315.0 * DEGREE,
            _ => {
                // A part of a side: wd2, hd4, ssd16.
                let part = |prefix: &str, side: f64| {
                    let parts: f64 = name.strip_prefix(prefix)?.parse().ok()?;
                    (parts > 0.0).then(|| side / parts)
                };
                part("wd", w).or_else(|| part("hd", h)).or_else(|| part("ssd", short)).unwrap_or(0.0)
            }
        }
    }

    /// `*/ a b c` and the other 16 functions; presets write some of them shorter.
    fn formula<'b>(&self, mut words: impl Iterator<Item = &'b str>) -> f64 {
        let function = words.next().unwrap_or("");
        let mut next = || words.next().map_or(0.0, |word| self.get(word));
        let angle = |value: f64| (value / DEGREE).to_radians();
        let divided = |a: f64, b: f64| if b == 0.0 { 0.0 } else { a / b };
        let value = match function {
            "*" | "*/" => {
                let (a, b, c) = (next(), next(), next());
                divided(a * b, c)
            }
            "+" | "+-" => next() + next() - next(),
            "/" | "+/" => {
                let (a, b, c) = (next(), next(), next());
                divided(a + b, c)
            }
            "?" | "?:" => {
                let (a, b, c) = (next(), next(), next());
                if a > 0.0 { b } else { c }
            }
            "val" => next(),
            "abs" => next().abs(),
            "sqrt" => next().max(0.0).sqrt(),
            "min" => next().min(next()),
            "max" => next().max(next()),
            "mod" => {
                let (a, b, c) = (next(), next(), next());
                (a * a + b * b + c * c).sqrt()
            }
            "pin" => {
                let (low, value, high) = (next(), next(), next());
                if value < low { low } else if value > high { high } else { value }
            }
            "at2" => {
                let (x, y) = (next(), next());
                y.atan2(x).to_degrees() * DEGREE
            }
            "cos" => next() * angle(next()).cos(),
            "sin" => next() * angle(next()).sin(),
            "tan" => next() * angle(next()).tan(),
            "cat2" | "sat2" => {
                let (a, x, y) = (next(), next(), next());
                let direction = y.atan2(x);
                a * if function == "cat2" { direction.cos() } else { direction.sin() }
            }
            constant => self.get(constant),
        };
        if value.is_finite() { value } else { 0.0 }
    }
}

/// Draws the steps of a path, whose own coordinates may be other than the shape's.
struct Pen {
    path: Path,
    scale_x: f64,
    scale_y: f64,
}

impl Pen {
    fn new(values: &Values, own_width: Option<f64>, own_height: Option<f64>) -> Self {
        let scale = |side: f64, own: Option<f64>| own.map_or(1.0, |own| side / own) / EMU;
        Self {
            path: Path::default(),
            scale_x: scale(values.width, own_width),
            scale_y: scale(values.height, own_height),
        }
    }

    fn step(&mut self, step: char, numbers: &[f64]) {
        let (scale_x, scale_y) = (self.scale_x, self.scale_y);
        let at = |i: usize| -> Point { point((numbers[i] * scale_x) as f32, (numbers[i + 1] * scale_y) as f32) };
        match (step, numbers.len()) {
            ('M', 2..) => drop(self.path.move_to(at(0).x, at(0).y)),
            // A path that does not say where it starts does so in the corner.
            ('L' | 'Q' | 'C', _) if self.path.is_empty() => {
                self.path.move_to(0.0, 0.0);
                self.step(step, numbers);
            }
            ('L', 2..) => drop(self.path.line_to(at(0).x, at(0).y)),
            ('Q', 4..) => drop(self.path.quad_to(at(0).x, at(0).y, at(2).x, at(2).y)),
            ('C', 6..) => drop(self.path.cubic_to(at(0).x, at(0).y, at(2).x, at(2).y, at(4).x, at(4).y)),
            ('A', 4..) => {
                let (rx, ry) = (numbers[0] * scale_x, numbers[1] * scale_y);
                let (start, sweep) = (numbers[2] / DEGREE, numbers[3] / DEGREE);
                let (from, to) = (on_ellipse(start, rx, ry), on_ellipse(start + sweep, rx, ry));
                if self.path.is_empty() {
                    self.path.move_to(0.0, 0.0);
                }
                self.path.arc(rx as f32, ry as f32, from as f32, (to - from) as f32);
            }
            ('Z', _) if !self.path.is_empty() => drop(self.path.close()),
            _ => {}
        }
    }
}

/// The angle that a point seen at `degrees` from the centre of an ellipse has
/// on the circle the ellipse was squeezed from.
fn on_ellipse(degrees: f64, rx: f64, ry: f64) -> f64 {
    if rx == ry || rx <= 0.0 || ry <= 0.0 {
        return degrees;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let squeezed = (rx * sin).atan2(ry * cos).to_degrees();
    let apart = (squeezed - degrees).rem_euclid(360.0);
    degrees + if apart > 180.0 { apart - 360.0 } else { apart }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_opc::Tree;

    fn bounds(outline: &Outline) -> Rect {
        let all = outline.parts.iter().flat_map(|part| part.path.flattened()).flat_map(|(line, _)| line);
        let mut path = Path::default();
        path.polygon(&all.collect::<Vec<_>>(), false);
        path.bounds()
    }

    fn near(a: Rect, b: Rect) -> bool {
        [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height].iter().all(|d| d.abs() < 0.6)
    }

    #[test]
    fn every_preset_can_be_drawn_in_any_size() {
        let names: Vec<_> = include_str!("../assets/presets.txt").lines().map(|l| l.split('|').next().unwrap()).collect();
        assert_eq!(names.len(), 187);
        for name in names {
            for (width, height) in [(100.0, 60.0), (5.0, 400.0), (0.0, 0.0), (0.0, 50.0), (1e6, 1e6)] {
                let outline = Outline::preset(name, width, height, &[("adj", 1e9), ("adj1", -1e9)]).unwrap();
                assert!(!outline.parts.is_empty(), "{name}");
            }
            let outline = Outline::preset(name, 100.0, 60.0, &[]).unwrap();
            let around = bounds(&outline);
            assert!(around.width <= 250.0 && around.height <= 250.0, "{name} {around:?}");
            assert!(outline.text.width <= 101.0 && outline.text.height <= 61.0, "{name} {:?}", outline.text);
        }
        assert!(Outline::preset("nothing", 1.0, 1.0, &[]).is_none());
    }

    #[test]
    fn presets_fill_their_box() {
        let whole = Rect::new(0.0, 0.0, 100.0, 60.0);
        for name in ["rect", "ellipse", "roundRect", "triangle", "can", "hexagon", "plus", "heart", "cube", "wave", "flowChartDocument"] {
            let around = bounds(&Outline::preset(name, 100.0, 60.0, &[]).unwrap());
            let tolerant = around.width > 92.0 && around.width < 101.0 && around.height > 50.0 && around.height < 61.0;
            assert!(near(around, whole) || (matches!(name, "wave" | "flowChartDocument" | "heart") && tolerant), "{name} {around:?}");
        }
    }

    #[test]
    fn handles_move_the_outline() {
        let corner = |adjust: &[(&str, f64)]| {
            let outline = Outline::preset("roundRect", 100.0, 100.0, adjust).unwrap();
            let start = outline.parts[0].path.flattened()[0].0[0];
            start.y.round()
        };
        assert_eq!((corner(&[]), corner(&[("adj", 50000.0)]), corner(&[("adj", 99000.0)])), (17.0, 50.0, 50.0));
    }

    #[test]
    fn arcs_of_flat_ellipses_meet_their_ends() {
        // A quarter seen at 45 degrees is not a quarter of the squeezed circle.
        assert!((on_ellipse(45.0, 2.0, 1.0) - 63.43).abs() < 0.01);
        for right in [-450.0, -90.0, 0.0, 90.0, 180.0, 270.0, 360.0, 540.0] {
            assert!((on_ellipse(right, 3.0, 1.0) - right).abs() < 1e-9);
        }
    }

    #[test]
    fn draws_outlines_of_the_file() {
        let tree = Tree::parse(
            "<custGeom><avLst><gd name='a' fmla='val 50'/></avLst><gdLst><gd name='x1' fmla='*/ a 2 1'/>\
             <gd name='bad' fmla='*/ 1 1 0'/><gd name='odd'/></gdLst><rect l='0' t='0' r='hc' b='b'/><pathLst>\
             <path w='200' h='100' fill='darken' stroke='0'><moveTo><pt x='bad' y='0'/></moveTo><lnTo><pt x='x1' y='50'/></lnTo>\
             <cubicBezTo><pt x='1' y='1'/><pt x='2' y='2'/></cubicBezTo><quadBezTo><pt x='1' y='1'/><pt x='200' y='100'/></quadBezTo>\
             <arcTo wR='10' hR='10' stAng='0' swAng='5400000'/><close/><huh/></path><path><lnTo><pt x='r' y='b'/></lnTo></path></pathLst></custGeom>",
        );
        let outline = Outline::custom(tree.root().unwrap(), 100.0, 100.0);
        assert_eq!(outline.text, Rect::new(0.0, 0.0, 50.0, 100.0));
        let part = &outline.parts[0];
        assert_eq!((part.shade, part.stroke), (Shade::Darken, false));
        assert_eq!(part.path.segments.len(), 5); // the curve without its end is left out
        assert_eq!(part.path.segments[1], crate::geometry::Segment::Line(point(50.0, 50.0)));
        assert_eq!(outline.parts[1].path.bounds(), Rect::new(0.0, 0.0, 100.0, 100.0));
    }

    #[test]
    fn all_functions_compute() {
        let values = Values::new(100.0, 50.0);
        for (formula, want) in [
            ("*/ 10 3 4", 7.5),
            ("*/ 10 3 0", 0.0),
            ("+- 10 3 4", 9.0),
            ("+/ 10 2 4", 3.0),
            ("?: 1 2 3", 2.0),
            ("?: 0 2 3", 3.0),
            ("abs -4", 4.0),
            ("sqrt -4", 0.0),
            ("sqrt 16", 4.0),
            ("min 1 2", 1.0),
            ("max 1 2", 2.0),
            ("mod 2 3 6", 7.0),
            ("pin 1 5 3", 3.0),
            ("pin 3 2 1", 3.0),
            ("at2 1 1", 2_700_000.0),
            ("cos 10 3600000", 5.0),
            ("sin 10 1800000", 5.0),
            ("tan 10 2700000", 10.0),
            ("cat2 10 3 4", 6.0),
            ("sat2 10 3 4", 8.0),
            ("val ssd2", 25.0 * EMU),
            ("*/ 1", 0.0),
            ("", 0.0),
            ("nothing", 0.0),
        ] {
            assert!((values.formula(formula.split(' ')) - want).abs() < 1e-6, "{formula}");
        }
    }
}
