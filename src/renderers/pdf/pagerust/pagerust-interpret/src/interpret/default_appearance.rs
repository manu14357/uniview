//! What an annotation looks like when the file does not say: programs may
//! leave the drawing of filled in form fields and of markings to the viewer.

use super::field::Field;
use super::marking::Marking;
use crate::context::Context;
use crate::types::BlendMode;
use kurbo::{Affine, Rect};
use pagerust_syntax::object::dict::keys::SUBTYPE;
use pagerust_syntax::object::{Array, Dict, Name, Object};
use pagerust_syntax::page::Resources;
use std::fmt::Write;

/// More points, lines or characters than this are no marking or form field.
pub(super) const MAX_ITEMS: usize = 100_000;

/// Content to draw on the page, as a program would have written it.
pub(super) struct DefaultAppearance<'a> {
    pub(super) content: Vec<u8>,
    /// From the space of the content to that of the page.
    pub(super) transform: Affine,
    /// The resources of the form, for its fonts.
    pub(super) resources: Option<Resources<'a>>,
    pub(super) alpha: f32,
    pub(super) blend_mode: BlendMode,
}

impl<'a> DefaultAppearance<'a> {
    /// `shown` is the content that the file gives, if any.
    pub(super) fn new(
        annot: &Dict<'a>,
        rect: Rect,
        shown: Option<&[u8]>,
        context: &mut Context<'a>,
    ) -> Option<Self> {
        let subtype = annot.get::<Name<'_>>(SUBTYPE)?;
        if subtype.as_ref() == b"Widget" {
            return Field::new(annot, context)?.appearance(rect, shown, context);
        }
        if shown.is_some() {
            return None;
        }
        if subtype.as_ref() == b"FreeText" {
            return Field::text_box(annot, context).appearance(rect, None, context);
        }
        let content = Marking::new(annot, rect).content(subtype.as_ref())?;
        Some(Self {
            content: content.into_bytes(),
            transform: Affine::IDENTITY,
            resources: None,
            alpha: annot.get::<f32>(b"CA").unwrap_or(1.0).clamp(0.0, 1.0),
            blend_mode: if subtype.as_ref() == b"Highlight" {
                BlendMode::Multiply
            } else {
                BlendMode::Normal
            },
        })
    }
}

pub(super) fn numbers(array: &Array<'_>) -> Vec<f64> {
    array
        .iter::<Object<'_>>()
        .take(MAX_ITEMS)
        .map(|object| {
            object
                .into_number()
                .map_or(0.0, |number| number.as_f64())
        })
        .collect()
}

/// The operator for a colour with 1, 3 or 4 components. No components mean transparent.
pub(super) fn color_operator(color: &[f64], stroke: bool) -> Option<String> {
    let name = match (color.len(), stroke) {
        (1, true) => "G",
        (1, false) => "g",
        (3, true) => "RG",
        (3, false) => "rg",
        (4, true) => "K",
        (4, false) => "k",
        _ => return None,
    };
    let mut operator = String::new();
    for component in color {
        let _ = write!(operator, "{component} ");
    }
    Some(operator + name + " ")
}

/// The path of an ellipse that fills a rectangle.
pub(super) fn ellipse(Rect { x0, y0, x1, y1 }: Rect) -> String {
    /// How far the handles of a quarter circle are from its corner.
    const HANDLE: f64 = 0.447_715_3;
    let (x, y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (dx, dy) = ((x1 - x0) / 2.0 * HANDLE, (y1 - y0) / 2.0 * HANDLE);
    let (left, right) = (x0 + dx, x1 - dx);
    let (low, high) = (y0 + dy, y1 - dy);
    format!(
        "{x0} {y} m {x0} {high} {left} {y1} {x} {y1} c {right} {y1} {x1} {high} {x1} {y} c \
         {x1} {low} {right} {y0} {x} {y0} c {left} {y0} {x0} {low} {x0} {y} c h "
    )
}

/// The width of the border of an annotation.
pub(super) fn border_width(annot: &Dict<'_>) -> f64 {
    annot
        .get::<Dict<'_>>(b"BS")
        .and_then(|style| style.get::<f64>(b"W"))
        .or_else(|| {
            let border = annot.get::<Array<'_>>(b"Border")?;
            numbers(&border).get(2).copied()
        })
        .filter(|width| (0.0..1000.0).contains(width))
        .unwrap_or(1.0)
}
