//! Lines under and through text, and borders.

use super::dashes;
use crate::props::{Border, LineStyle};
use uniview_drawing::paint::Stroke;
use uniview_drawing::{Color, List, Path, Point};

/// A line along text.
pub struct Pen {
    pub style: LineStyle,
    pub width: f32,
    pub color: Color,
}

impl Pen {
    pub fn draw(&self, list: &mut List, x: f32, y: f32, length: f32) {
        let line = |list: &mut List, y: f32, width: f32| {
            list.line(Point { x, y }, Point { x: x + length, y }, width, self.color, &dashes(self.style, width));
        };
        match self.style {
            LineStyle::Double | LineStyle::ThinThick | LineStyle::ThickThin | LineStyle::Triple => {
                line(list, y - self.width * 0.2, self.width * 0.8);
                line(list, y + self.width * 1.6, self.width * 0.8);
            }
            LineStyle::Thick => line(list, y, self.width * 2.0),
            LineStyle::Wave => wave(list, (x, y), (x + length, y), self.width, self.color),
            LineStyle::DoubleWave => {
                wave(list, (x, y), (x + length, y), self.width * 0.7, self.color);
                wave(list, (x, y + self.width * 2.0), (x + length, y + self.width * 2.0), self.width * 0.7, self.color);
            }
            _ => line(list, y, self.width),
        }
    }
}

/// A wave from left to right or from top to bottom, in step with its neighbours.
fn wave(list: &mut List, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
    let step = (width * 2.5).max(1.2);
    let across = (to.0 - from.0).abs() >= (to.1 - from.1).abs();
    let (start, end) = if across { (from.0, to.0) } else { (from.1, to.1) };
    if (end - start).abs() / step > 20_000.0 {
        return;
    }
    let mut path = Path::default();
    let point = |along: f32, off: f32| {
        if across { Point { x: along, y: from.1 + off } } else { Point { x: from.0 + off, y: along } }
    };
    let height = |along: f32| {
        let phase = (along / step).rem_euclid(2.0);
        step * 0.45 * if phase < 1.0 { 2.0 * phase - 1.0 } else { 3.0 - 2.0 * phase }
    };
    let first = point(start, height(start));
    path.move_to(first.x, first.y);
    let mut at = (start / step).floor() * step + step;
    while at < end {
        let next = point(at, height(at));
        path.line_to(next.x, next.y);
        at += step;
    }
    let last = point(end, height(end));
    path.line_to(last.x, last.y);
    list.stroke(&path, &Stroke::new(color, width));
}

pub fn border(list: &mut List, from: Point, to: Point, border: &Border, color: Color) {
    let width = border.width.max(0.25);
    let across = (to.x - from.x).abs() >= (to.y - from.y).abs();
    let mut line = |off: f32, width: f32| {
        let moved = |p: Point| if across { Point { x: p.x, y: p.y + off } } else { Point { x: p.x + off, y: p.y } };
        list.line(moved(from), moved(to), width, color, &dashes(border.style, width));
    };
    let all = border.thickness();
    match border.style {
        LineStyle::Double => {
            line(-(all - width) / 2.0, width);
            line((all - width) / 2.0, width);
        }
        LineStyle::Triple => {
            line(-(all - width) / 2.0, width);
            line(0.0, width);
            line((all - width) / 2.0, width);
        }
        LineStyle::ThinThick => {
            line(-(all - 0.5) / 2.0, 0.5);
            line((all - width) / 2.0, width);
        }
        LineStyle::ThickThin => {
            line(-(all - width) / 2.0, width);
            line((all - 0.5) / 2.0, 0.5);
        }
        LineStyle::Wave => wave(list, (from.x, from.y), (to.x, to.y), width, color),
        LineStyle::DoubleWave => {
            let off = width * 1.5;
            for side in [-off, off] {
                let (dx, dy) = if across { (0.0, side) } else { (side, 0.0) };
                wave(list, (from.x + dx, from.y + dy), (to.x + dx, to.y + dy), width, color);
            }
        }
        _ => line(0.0, width),
    }
}
