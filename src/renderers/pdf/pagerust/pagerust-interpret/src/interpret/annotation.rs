//! Annotations: form fields, comments, markings.

use super::default_appearance::DefaultAppearance;
use crate::InterpreterWarning;
use crate::context::Context;
use crate::device::Device;
use crate::interpret::interpret;
use crate::util::RectExt;
use crate::x_object::FormXObject;
use kurbo::{Affine, Shape};
use pagerust_syntax::content::TypedIter;
use pagerust_syntax::object::dict::keys::{AP, AS, F, N, RECT};
use pagerust_syntax::object::{Dict, Name, Object, Rect, Stream};
use pagerust_syntax::page::Resources;

const HIDDEN: u32 = 1 << 1;
const NO_VIEW: u32 = 1 << 5;

pub(super) fn interpret_annotation<'a>(
    annot: &Dict<'a>,
    resources: &Resources<'a>,
    context: &mut Context<'a>,
    device: &mut impl Device<'a>,
) {
    let flags = annot.get::<u32>(F).unwrap_or(0);
    if flags & (HIDDEN | NO_VIEW) != 0 {
        return;
    }
    let Some(rect) = annot.get::<Rect>(RECT).map(|rect| rect.to_kurbo()) else {
        return;
    };

    let appearance = annot
        .get::<Dict<'_>>(AP)
        .and_then(|appearances| appearances.get::<Object<'_>>(N));
    let has_appearance = appearance.is_some();
    let form = appearance
        .and_then(|appearance| appearance_stream(annot, appearance))
        .and_then(|stream| FormXObject::new(&stream));

    if let Some(form) = &form {
        draw_form(form, rect, resources, context, device);
    } else if has_appearance {
        (context.settings.warning_sink)(InterpreterWarning::UnresolvedAnnotationAppearance);
        return;
    }

    let shown = form.as_ref().map(|form| form.decoded.as_ref());
    if let Some(default) = DefaultAppearance::new(annot, rect, shown, context) {
        context.save_state();
        context.pre_concat_affine(default.transform);
        context.fill_paint_mut().alpha = default.alpha;
        context.stroke_paint_mut().alpha = default.alpha;
        context.compositing_mut().blend_mode = default.blend_mode;
        interpret(
            TypedIter::new(&default.content),
            default.resources.as_ref().unwrap_or(resources),
            context,
            device,
        );
        context.restore_state(device);
    }
}

/// Draw a form so that its box fills the rectangle of the annotation.
fn draw_form<'a>(
    form: &FormXObject<'a>,
    rect: kurbo::Rect,
    resources: &Resources<'a>,
    context: &mut Context<'a>,
    device: &mut impl Device<'a>,
) {
    let form_box = match form.bbox.map(|bbox| bbox.map(f64::from)) {
        Some([x0, y0, x1, y1]) => kurbo::Rect::new(x0, y0, x1, y1),
        None => rect.with_origin((0.0, 0.0)),
    };
    let bbox = (form.matrix * form_box.to_path(0.1)).bounding_box();
    let sx = rect.width() / bbox.width();
    let sy = rect.height() / bbox.height();

    context.save_state();
    context.pre_concat_affine(Affine::new([
        sx,
        0.0,
        0.0,
        sy,
        rect.x0 - sx * bbox.x0,
        rect.y0 - sy * bbox.y0,
    ]));
    context.push_root_transform();
    form.draw(resources, context, device);
    context.pop_root_transform();
    context.restore_state(device);
}

fn appearance_stream<'a>(annot: &Dict<'a>, appearance: Object<'a>) -> Option<Stream<'a>> {
    match appearance {
        Object::Stream(stream) => Some(stream),
        Object::Dict(states) => annot
            .get::<Name<'_>>(AS)
            .and_then(|state| states.get::<Stream<'_>>(state))
            .or_else(|| states.get::<Stream<'_>>(b"Off")),
        _ => None,
    }
}
