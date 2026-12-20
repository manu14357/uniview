//! The outline of a shape: a preset, or lines and curves of its own.

use super::{presets, Props};
use crate::data::Data;
use crate::geometry::{point, Matrix, Path, Point, Rect};
use crate::outline::{Outline, OutlinePart, Shade};

/// The outline in a box of this size.
pub fn outline(kind: u16, props: &Props, width: f32, height: f32) -> Outline {
    if props.data(0x145).is_some() {
        if let Some(own) = custom(props, width, height) {
            return own;
        }
    }
    let handle = |i: u16| props.int(0x147 + i);
    let found = presets::name(kind).and_then(|name| Outline::preset(name, width, height, &presets::handles(kind, width, height, handle)));
    let mut outline = found.unwrap_or_else(|| Outline::rect(width, height));
    if presets::is_upside_down(kind) {
        let turned = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, height);
        for part in &mut outline.parts {
            part.path = part.path.transformed(&turned);
        }
        outline.text = turned.apply_rect(outline.text);
    }
    outline
}

/// Formulas are followed this far.
const MOST_GUIDES: usize = 1024;

/// What the places and sizes in an outline can be calculated from.
struct Numbers {
    handles: [f32; 10],
    /// Left, top, right and bottom of the coordinates.
    edges: [f32; 4],
    size: Point,
    guides: Vec<f32>,
}

impl Numbers {
    fn new(props: &Props, edges: [f32; 4], size: Point) -> Self {
        let handles = std::array::from_fn(|i| props.int(0x147 + i as u16).unwrap_or(0) as f32);
        let mut numbers = Self { handles, edges, size, guides: Vec::new() };
        for guide in props.items(0x156).into_iter().take(MOST_GUIDES) {
            let value = numbers.guide(guide);
            numbers.guides.push(if value.is_finite() { value } else { 0.0 });
        }
        numbers
    }

    fn guide(&self, guide: Data) -> f32 {
        let flags = guide.u16(0);
        let value = |i: u16| {
            let raw = guide.u16(2 + usize::from(i) * 2);
            if flags & 0x2000 << i == 0 { f32::from(raw as i16) } else { self.named(raw) }
        };
        let (a, b, c) = (value(0), value(1), value(2));
        let angle = |value: f32| (value / 65536.0).to_radians();
        match flags & 0x1FFF {
            0 => a + b - c,
            1 => a * b / if c == 0.0 { 1.0 } else { c },
            2 => (a + b) / 2.0,
            3 => a.abs(),
            4 => a.min(b),
            5 => a.max(b),
            6 => if a > 0.0 { b } else { c },
            7 => (a * a + b * b + c * c).sqrt(),
            8 => b.atan2(a).to_degrees() * 65536.0,
            9 => a * angle(b).sin(),
            10 => a * angle(b).cos(),
            11 => a * c.atan2(b).cos(),
            12 => a * c.atan2(b).sin(),
            13 => a.max(0.0).sqrt(),
            14 => a + (b - c) * 65536.0,
            15 => c * (1.0 - (a / if b == 0.0 { 1.0 } else { b }).powi(2)).max(0.0).sqrt(),
            16 => a * angle(b).tan(),
            _ => 0.0,
        }
    }

    /// A number that stands for another property of the shape.
    fn named(&self, name: u16) -> f32 {
        let [left, top, right, bottom] = self.edges;
        match name {
            0x140 => left,
            0x141 => top,
            0x142 => right,
            0x143 => bottom,
            0x147..=0x150 => self.handles[usize::from(name - 0x147)],
            0x400.. => self.guides.get(usize::from(name - 0x400)).copied().unwrap_or(0.0),
            _ => 0.0,
        }
    }

    /// One coordinate of a point, which may be a formula.
    fn coordinate(&self, value: i32) -> f32 {
        let formula = (value as u32).checked_sub(0x8000_0000).filter(|index| (*index as usize) < self.guides.len());
        formula.map_or(value as f32, |index| self.guides[index as usize])
    }

    fn point(&self, item: Data) -> Point {
        if item.len() < 8 {
            return point(f32::from(item.i16(0)), f32::from(item.i16(2)));
        }
        point(self.coordinate(item.i32(0)), self.coordinate(item.i32(4)))
    }

    fn matrix(&self) -> Matrix {
        let [left, top, right, bottom] = self.edges;
        let (width, height) = (right - left, bottom - top);
        let scale = |size: f32, own: f32| if own == 0.0 { 1.0 } else { size / own };
        Matrix::translate(-left, -top).then(Matrix::scale(scale(self.size.x, width), scale(self.size.y, height)))
    }
}

fn custom(props: &Props, width: f32, height: f32) -> Option<Outline> {
    let edge = |id, usual| props.int(id).unwrap_or(usual) as f32;
    let edges = [edge(0x140, 0), edge(0x141, 0), edge(0x142, 21600), edge(0x143, 21600)];
    let numbers = Numbers::new(props, edges, point(width, height));
    let points: Vec<Point> = props.items(0x145).into_iter().map(|item| numbers.point(item)).collect();
    let mut pen = Pen { points: &points, at: 0, path: Path::default(), parts: Vec::new(), shade: Shade::Same, stroke: true };
    let steps = props.items(0x146);
    if steps.is_empty() {
        pen.whole(props.get(0x144).unwrap_or(1));
    }
    for step in steps {
        pen.step(step.u16(0));
    }
    pen.finish();
    if pen.parts.is_empty() {
        return None;
    }
    let matrix = numbers.matrix();
    let parts = pen.parts.into_iter().map(|part| OutlinePart { path: part.path.transformed(&matrix), ..part });
    let text = props.items(0x157).first().map(|item| {
        let [left, top, right, bottom] = [0, 4, 8, 12].map(|at| numbers.coordinate(item.i32(at)));
        matrix.apply_rect(Rect::new(left, top, right - left, bottom - top))
    });
    let whole = Rect::new(0.0, 0.0, width, height);
    Some(Outline { parts: parts.collect(), text: text.filter(|rect| !rect.is_empty()).unwrap_or(whole) })
}

struct Pen<'p> {
    points: &'p [Point],
    at: usize,
    path: Path,
    parts: Vec<OutlinePart>,
    shade: Shade,
    stroke: bool,
}

impl Pen<'_> {
    fn next(&mut self) -> Option<Point> {
        let next = self.points.get(self.at).copied();
        self.at += 1;
        next
    }

    /// Without steps, the points are all of one kind.
    fn whole(&mut self, kind: u32) {
        let Some(first) = self.next() else { return };
        self.path.move_to(first.x, first.y);
        let curved = matches!(kind, 2 | 3);
        while self.at < self.points.len() && self.draw(curved) {}
        if matches!(kind, 1 | 3) {
            self.path.close();
        }
    }

    /// A line or a curve to the next point; false if there is none.
    fn draw(&mut self, curved: bool) -> bool {
        if self.path.is_empty() {
            self.path.move_to(0.0, 0.0);
        }
        if curved {
            let (Some(a), Some(b), Some(to)) = (self.next(), self.next(), self.next()) else { return false };
            self.path.cubic_to(a.x, a.y, b.x, b.y, to.x, to.y);
        } else {
            let Some(to) = self.next() else { return false };
            self.path.line_to(to.x, to.y);
        }
        true
    }

    fn step(&mut self, step: u16) {
        let count = usize::from(step & 0x1FFF);
        match step >> 13 {
            0 | 1 => {
                let curved = step >> 13 == 1;
                for _ in 0..count.max(1) {
                    if !self.draw(curved) {
                        break;
                    }
                }
            }
            2 => {
                if let Some(to) = self.next() {
                    self.path.move_to(to.x, to.y);
                }
            }
            3 => {
                if !self.path.is_empty() {
                    self.path.close();
                }
            }
            4 => self.finish(),
            5 => self.special(step >> 8 & 0x1F, usize::from(step & 0xFF)),
            _ => {}
        }
    }

    /// Arcs, and what is not filled or stroked.
    fn special(&mut self, kind: u16, count: usize) {
        match kind {
            1 | 2 => {
                for _ in 0..count / 3 {
                    let (Some(middle), Some(size), Some(angles)) = (self.next(), self.next(), self.next()) else { return };
                    self.angles(kind == 2, middle, size, angles);
                }
            }
            3..=6 => {
                for _ in 0..count / 4 {
                    let (Some(a), Some(b), Some(from), Some(to)) = (self.next(), self.next(), self.next(), self.next()) else { return };
                    self.arc(matches!(kind, 4 | 6), matches!(kind, 5 | 6), Rect::around(a, b), from, to);
                }
            }
            7 | 8 => {
                let mut flat = kind == 7;
                for _ in 0..count {
                    let (Some(from), Some(to)) = (self.path.end(), self.next()) else { return };
                    self.quarter(from, to, flat);
                    flat = !flat;
                }
            }
            9 => {
                for _ in 0..count / 2 {
                    let (Some(a), Some(to)) = (self.next(), self.next()) else { return };
                    self.path.quad_to(a.x, a.y, to.x, to.y);
                }
            }
            10 => self.shade = Shade::None,
            11 => self.stroke = false,
            _ => {}
        }
    }

    /// A part of an ellipse by angles, 65536 in a degree.
    fn angles(&mut self, starts: bool, middle: Point, size: Point, angles: Point) {
        let (from, sweep) = (angles.x / 65536.0, (angles.y / 65536.0).clamp(-360.0, 360.0));
        let (sin, cos) = from.to_radians().sin_cos();
        self.begin(starts, point(middle.x + size.x * cos, middle.y + size.y * sin));
        self.path.arc(size.x, size.y, from, sweep);
    }

    /// A part of the ellipse in `rect`, between the directions of two points.
    fn arc(&mut self, starts: bool, clockwise: bool, rect: Rect, from: Point, to: Point) {
        let (middle, rx, ry) = (rect.center(), rect.width / 2.0, rect.height / 2.0);
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let angle = |p: Point| ((p.y - middle.y) / ry).atan2((p.x - middle.x) / rx).to_degrees();
        let (start, end) = (angle(from), angle(to));
        let sweep = if clockwise { (end - start).rem_euclid(360.0) } else { -(start - end).rem_euclid(360.0) };
        let (sin, cos) = start.to_radians().sin_cos();
        self.begin(starts, point(middle.x + rx * cos, middle.y + ry * sin));
        self.path.arc(rx, ry, start, if sweep == 0.0 { 360.0 } else { sweep });
    }

    fn begin(&mut self, starts: bool, at: Point) {
        if starts || self.path.is_empty() {
            self.path.move_to(at.x, at.y);
        } else {
            self.path.line_to(at.x, at.y);
        }
    }

    /// A quarter of an ellipse that leaves along the x axis, or the y axis.
    fn quarter(&mut self, from: Point, to: Point, flat: bool) {
        const K: f32 = 0.552_284_8;
        let corner = if flat { point(to.x, from.y) } else { point(from.x, to.y) };
        let (a, b) = (from.lerp(corner, K), to.lerp(corner, K));
        self.path.cubic_to(a.x, a.y, b.x, b.y, to.x, to.y);
    }

    fn finish(&mut self) {
        let path = std::mem::take(&mut self.path);
        if !path.is_empty() {
            self.parts.push(OutlinePart { path, shade: self.shade, stroke: self.stroke });
        }
        (self.shade, self.stroke) = (Shade::Same, true);
    }
}
