//! What the layout puts on a page. Positions are in points from the top left
//! corner of the page.

use super::para::Para;
use crate::model::Drawing;
use crate::props::{Border, Rgb};
use std::rc::Rc;
use uniview_drawing::{Matrix, Point, Rect};
use uniview_text::{FontId, Line};

#[derive(Clone)]
pub enum Item {
    Text(TextLine),
    Fill(Rect, Rgb),
    Border { from: Point, to: Point, border: Border },
    /// Text that is not part of the document, such as the number of a line.
    Label { text: String, font: FontId, size: f32, x: f32, baseline: f32, width: f32 },
    Drawing { drawing: Rc<DrawingRef>, rect: Rect },
    /// Content with a transform of its own, such as text from bottom to top.
    Group { matrix: Matrix, clip: Option<Rect>, items: Vec<Item> },
}

/// A drawing in an anchor, which keeps both alive.
pub enum DrawingRef {
    Own(Rc<Drawing>),
    Anchor(Rc<crate::model::Anchor>),
}

impl DrawingRef {
    pub fn get(&self) -> &Drawing {
        match self {
            DrawingRef::Own(drawing) => drawing,
            DrawingRef::Anchor(anchor) => &anchor.drawing,
        }
    }
}

/// One line of a paragraph, or its part beside a picture.
#[derive(Clone)]
pub struct TextLine {
    pub para: Rc<Para>,
    pub line: Line,
    /// Left edge of the area that the paragraph is in, and top of the line.
    pub x: f32,
    pub y: f32,
    /// Width of the area.
    pub width: f32,
    /// From the top of the line: parts beside each other stand on one baseline.
    pub baseline: f32,
    /// The background that automatic colours have to be readable on.
    pub back: Option<Rgb>,
}

impl Item {
    pub fn shift(&mut self, dx: f32, dy: f32) {
        let moved = |rect: &mut Rect| {
            rect.x += dx;
            rect.y += dy;
        };
        match self {
            Item::Text(text) => {
                text.x += dx;
                text.y += dy;
            }
            Item::Fill(rect, _) | Item::Drawing { rect, .. } => moved(rect),
            Item::Border { from, to, .. } => {
                for point in [from, to] {
                    point.x += dx;
                    point.y += dy;
                }
            }
            Item::Label { x, baseline, .. } => {
                *x += dx;
                *baseline += dy;
            }
            Item::Group { matrix, .. } => *matrix = matrix.then(Matrix::translate(dx, dy)),
        }
    }
}

/// Items in the order in which they are painted.
#[derive(Clone, Default)]
pub struct Layers {
    /// Drawings behind the text, with their order.
    pub behind: Vec<(i64, Item)>,
    pub main: Vec<Item>,
    pub front: Vec<(i64, Item)>,
}

/// How many items there were at some point, to take back what came after.
#[derive(Clone, Copy, Default)]
pub struct LayerMark(usize, usize, usize);

impl Layers {
    pub fn mark(&self) -> LayerMark {
        LayerMark(self.behind.len(), self.main.len(), self.front.len())
    }

    pub fn take_back(&mut self, mark: LayerMark) {
        self.behind.truncate(mark.0);
        self.main.truncate(mark.1);
        self.front.truncate(mark.2);
    }

    /// Move everything that came after `mark`.
    pub fn shift_from(&mut self, mark: LayerMark, dx: f32, dy: f32) {
        self.behind[mark.0..].iter_mut().for_each(|(_, item)| item.shift(dx, dy));
        self.main[mark.1..].iter_mut().for_each(|item| item.shift(dx, dy));
        self.front[mark.2..].iter_mut().for_each(|(_, item)| item.shift(dx, dy));
    }

    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.shift_from(LayerMark::default(), dx, dy);
    }

    pub fn append(&mut self, mut other: Layers) {
        self.behind.append(&mut other.behind);
        self.main.append(&mut other.main);
        self.front.append(&mut other.front);
    }

    pub fn is_empty(&self) -> bool {
        self.behind.is_empty() && self.main.is_empty() && self.front.is_empty()
    }

    /// All items, the ones at the back first.
    pub fn ordered(&self) -> impl Iterator<Item = &Item> {
        let sorted = |items: &[(i64, Item)]| {
            let mut order: Vec<usize> = (0..items.len()).collect();
            order.sort_by_key(|i| items[*i].0);
            order
        };
        let behind = sorted(&self.behind).into_iter().map(|i| &self.behind[i].1);
        behind.chain(&self.main).chain(sorted(&self.front).into_iter().map(|i| &self.front[i].1))
    }

    pub fn into_ordered(self) -> Vec<Item> {
        if self.behind.is_empty() && self.front.is_empty() {
            return self.main;
        }
        self.ordered().cloned().collect()
    }
}
