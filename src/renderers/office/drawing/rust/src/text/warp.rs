//! Text that is bent into a shape.

use uniview_opc::Node;

use crate::geometry::{point, Matrix, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Warp {
    /// Stretched to fill the box. Waves and bulges are shown like this too.
    Fill,
    /// On an ellipse in the box: from this angle (degrees), clockwise or not.
    Arc { start: f32, sweep: f32 },
}

impl Warp {
    /// From `a:prstTxWarp`. `None` if it changes nothing.
    pub fn new(node: Node) -> Option<Self> {
        Some(match node.attr("prst")? {
            "textNoShape" => return None,
            "textArchUp" => Self::Arc { start: 180.0, sweep: 180.0 },
            "textArchDown" => Self::Arc { start: 180.0, sweep: -180.0 },
            "textCircle" => Self::Arc { start: 180.0, sweep: 360.0 },
            _ => Self::Fill,
        })
    }
}

/// Where a letter in the middle of `from..to` (shares of the arc) stands, and
/// which way up.
pub(super) fn on_arc(rect: Rect, start: f32, sweep: f32, share: f32) -> Matrix {
    let angle = (start + sweep * share).to_radians();
    let center = rect.center();
    let (rx, ry) = (rect.width / 2.0, rect.height / 2.0);
    let at = point(center.x + rx * angle.cos(), center.y + ry * angle.sin());
    let along = point(-rx * angle.sin(), ry * angle.cos());
    let sign = sweep.signum();
    let degrees = (along.y * sign).atan2(along.x * sign).to_degrees();
    Matrix::rotate(degrees).then(Matrix::translate(at.x, at.y))
}

/// Length of the arc.
pub(super) fn arc_length(rect: Rect, start: f32, sweep: f32) -> f32 {
    let steps = 64;
    let at = |i: i32| -> Point {
        let angle = (start + sweep * i as f32 / steps as f32).to_radians();
        point(rect.width / 2.0 * angle.cos(), rect.height / 2.0 * angle.sin())
    };
    (0..steps).map(|i| at(i).distance(at(i + 1))).sum()
}
