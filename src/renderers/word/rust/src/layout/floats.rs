//! Places of drawings beside the text, and the room they leave to lines.

use crate::model::{Anchor, Wrap, WrapSide};
use crate::props::{Edges, Origin, Position};
use uniview_drawing::Rect;

/// The page as positions are measured on it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frames {
    pub page: Rect,
    /// Inside the margins.
    pub margin: Rect,
    /// The column, or the cell of a table.
    pub column: Rect,
    /// Top of the paragraph.
    pub paragraph: f32,
    /// Inside and outside swap on left pages.
    pub is_left_page: bool,
}

impl Frames {
    fn span(&self, origin: Origin, vertical: bool) -> (f32, f32) {
        let (page, margin) = (self.page, self.margin);
        if vertical {
            return match origin {
                Origin::Page => (page.y, page.height),
                Origin::TopMargin => (page.y, margin.y - page.y),
                Origin::BottomMargin => (margin.bottom(), page.bottom() - margin.bottom()),
                Origin::Margin | Origin::InsideMargin | Origin::OutsideMargin => (margin.y, margin.height),
                _ => (self.paragraph, 0.0),
            };
        }
        let left = (page.x, margin.x - page.x);
        let right = (margin.right(), page.right() - margin.right());
        match origin {
            Origin::Page => (page.x, page.width),
            Origin::Margin => (margin.x, margin.width),
            Origin::LeftMargin => left,
            Origin::RightMargin => right,
            Origin::InsideMargin => if self.is_left_page { right } else { left },
            Origin::OutsideMargin => if self.is_left_page { left } else { right },
            _ => (self.column.x, self.column.width),
        }
    }

    fn place(&self, position: Position, origin: Origin, size: f32, vertical: bool) -> f32 {
        let (start, length) = self.span(origin, vertical);
        let inside = if self.is_left_page && !vertical { Position::End } else { Position::Start };
        let outside = if inside == Position::Start { Position::End } else { Position::Start };
        match position {
            Position::Offset(offset) => start + offset,
            Position::Part(part) => start + part * length,
            Position::Start => start,
            Position::Center => start + (length - size) / 2.0,
            Position::End => start + length - size,
            Position::Inside => self.place(inside, origin, size, vertical),
            Position::Outside => self.place(outside, origin, size, vertical),
        }
    }

    /// Where something of this size stands.
    pub fn rect(&self, x: (Position, Origin), y: (Position, Origin), width: f32, height: f32) -> Rect {
        let left = self.place(x.0, x.1, width, false);
        let mut top = self.place(y.0, y.1, height, true);
        // What hangs on the text stays on the page with it.
        if matches!(y.1, Origin::Paragraph | Origin::Line | Origin::Column | Origin::Character) {
            top = top.min(self.page.bottom() - height).max(self.page.y.min(top));
        }
        Rect::new(left, top, width, height)
    }

    /// The size and place of an anchored drawing.
    pub fn anchor(&self, anchor: &Anchor) -> Rect {
        let part = |size: Option<(Origin, f32)>, vertical, own: f32| match size {
            Some((origin, part)) => (self.span(origin, vertical).1 * part).clamp(0.0, 5000.0),
            None => own,
        };
        let width = part(anchor.relative_width, false, anchor.drawing.width);
        let height = part(anchor.relative_height, true, anchor.drawing.height);
        self.rect((anchor.x, anchor.from_x), (anchor.y, anchor.from_y), width, height)
    }
}

/// Something that lines go around.
#[derive(Clone, Debug)]
pub struct Float {
    /// Tells one from another when the same page is laid out again.
    pub id: usize,
    /// With its distance to the text.
    pub rect: Rect,
    pub side: WrapSide,
    /// No text beside it.
    pub whole_width: bool,
    /// Its outline in page coordinates, with the distance to the text.
    pub outline: Vec<(f32, f32)>,
}

/// Lines beside a drawing need at least this much room.
const LEAST_ROOM: f32 = 24.0;

impl Float {
    pub fn of_anchor(anchor: &Anchor, id: usize, rect: Rect) -> Option<Float> {
        if anchor.wrap == Wrap::None {
            return None;
        }
        let around = grown(rect, anchor.distance);
        let outline = match anchor.wrap {
            Wrap::Tight => anchor.polygon.iter().map(|(x, y)| (rect.x + x * rect.width, rect.y + y * rect.height)).collect(),
            _ => Vec::new(),
        };
        Some(Float { id, rect: around, side: anchor.side, whole_width: anchor.wrap == Wrap::TopAndBottom, outline })
    }

    /// Left and right end of what it takes between two heights.
    fn taken(&self, top: f32, bottom: f32) -> Option<(f32, f32)> {
        let rect = self.rect;
        if bottom <= rect.y + 0.01 || top >= rect.bottom() - 0.01 {
            return None;
        }
        if self.outline.len() < 3 {
            return Some((rect.x, rect.right()));
        }
        // The widest part of the outline between the two heights.
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        let mut add = |x: f32| (left, right) = (left.min(x), right.max(x));
        for (i, a) in self.outline.iter().enumerate() {
            let b = self.outline[(i + 1) % self.outline.len()];
            let (low, high) = if a.1 <= b.1 { (*a, b) } else { (b, *a) };
            if high.1 < top || low.1 > bottom {
                continue;
            }
            let at = |y: f32| {
                let part = if high.1 - low.1 < 1e-3 { 0.0 } else { ((y - low.1) / (high.1 - low.1)).clamp(0.0, 1.0) };
                low.0 + (high.0 - low.0) * part
            };
            add(at(top));
            add(at(bottom));
        }
        if left > right {
            return None;
        }
        // The distances around a drawing are those of its rectangle.
        let inner = self.outline.iter().fold((f32::MAX, f32::MIN), |(l, r), p| (l.min(p.0), r.max(p.0)));
        Some((left - (inner.0 - rect.x).max(0.0), right + (rect.right() - inner.1).max(0.0)))
    }
}

pub fn grown(rect: Rect, by: Edges<f32>) -> Rect {
    Rect::new(rect.x - by.left, rect.y - by.top, rect.width + by.left + by.right, rect.height + by.top + by.bottom)
}

/// The parts of a line between `left` and `right` that are free, from left to
/// right. `Err(y)`: none is; try again at `y`.
pub fn free_parts(floats: &[Float], top: f32, height: f32, left: f32, right: f32) -> Result<Vec<(f32, f32)>, f32> {
    let mut parts = vec![(left, right)];
    let mut next = f32::MAX;
    for float in floats {
        let Some((from, to)) = float.taken(top, top + height.max(0.1)) else { continue };
        if to <= left || from >= right {
            continue;
        }
        next = next.min(float.rect.bottom());
        if float.whole_width {
            parts.clear();
            continue;
        }
        let side = match float.side {
            WrapSide::Largest if from - left >= right - to => WrapSide::Left,
            WrapSide::Largest => WrapSide::Right,
            side => side,
        };
        let mut rest = Vec::new();
        for (a, b) in parts {
            if side != WrapSide::Right && from.min(b) > a {
                rest.push((a, from.min(b)));
            }
            if side != WrapSide::Left && b > to.max(a) {
                rest.push((to.max(a), b));
            }
        }
        parts = rest;
    }
    if next < f32::MAX {
        let least = LEAST_ROOM.min(right - left);
        parts.retain(|(a, b)| b - a >= least);
    }
    if parts.is_empty() { Err(next.max(top + 0.5)) } else { Ok(parts) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn float(x: f32, y: f32, width: f32, height: f32) -> Float {
        Float { id: 0, rect: Rect::new(x, y, width, height), side: WrapSide::Both, whole_width: false, outline: Vec::new() }
    }

    #[test]
    fn lines_go_around() {
        let at_left = float(0.0, 0.0, 100.0, 50.0);
        assert_eq!(free_parts(&[at_left.clone()], 10.0, 12.0, 0.0, 400.0), Ok(vec![(100.0, 400.0)]));
        assert_eq!(free_parts(&[at_left.clone()], 50.0, 12.0, 0.0, 400.0), Ok(vec![(0.0, 400.0)]));
        let middle = float(150.0, 0.0, 100.0, 50.0);
        assert_eq!(free_parts(&[middle.clone()], 0.0, 12.0, 0.0, 400.0), Ok(vec![(0.0, 150.0), (250.0, 400.0)]));
        // The gap between the two is too narrow for text.
        let near = float(115.0, 0.0, 285.0, 30.0);
        assert_eq!(free_parts(&[at_left, near], 0.0, 12.0, 0.0, 400.0), Err(30.0));
        let left_only = Float { side: WrapSide::Left, ..middle.clone() };
        assert_eq!(free_parts(&[left_only], 0.0, 12.0, 0.0, 400.0), Ok(vec![(0.0, 150.0)]));
        let whole = Float { whole_width: true, ..middle };
        assert_eq!(free_parts(&[whole], 0.0, 12.0, 0.0, 400.0), Err(50.0));
    }

    #[test]
    fn tight_text_follows_the_outline() {
        // A triangle with its tip at the top.
        let outline = vec![(50.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let shape = Float { outline, ..float(0.0, 0.0, 100.0, 100.0) };
        let (left, right) = shape.taken(0.0, 10.0).unwrap();
        assert!((left - 45.0).abs() < 0.1 && (right - 55.0).abs() < 0.1);
        assert_eq!(shape.taken(90.0, 120.0), Some((0.0, 100.0)));
    }

    #[test]
    fn places() {
        let frames = Frames {
            page: Rect::new(0.0, 0.0, 600.0, 800.0),
            margin: Rect::new(100.0, 80.0, 400.0, 600.0),
            column: Rect::new(100.0, 80.0, 190.0, 600.0),
            paragraph: 300.0,
            is_left_page: true,
        };
        let at = |x, y| frames.rect(x, y, 50.0, 40.0);
        let rect = at((Position::End, Origin::Column), (Position::Offset(10.0), Origin::Paragraph));
        assert_eq!((rect.x, rect.y), (240.0, 310.0));
        let rect = at((Position::Inside, Origin::Margin), (Position::Center, Origin::Page));
        assert_eq!((rect.x, rect.y), (450.0, 380.0));
        // Below the end of the page: moved up.
        assert_eq!(at((Position::Start, Origin::Page), (Position::Offset(490.0), Origin::Paragraph)).y, 760.0);
        assert_eq!(at((Position::Start, Origin::Page), (Position::Offset(-400.0), Origin::Paragraph)).y, -100.0);
    }
}
