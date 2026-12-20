//! Drawings of old files, with the text in them.

use super::{Canvas, PX};
use crate::layout::para::Context;
use crate::model::TextBox;
use crate::old::OldShape;
use crate::props::Rgb;
use std::rc::Rc;
use uniview_drawing::data::Data;
use uniview_drawing::escher::{self, Found, Host, Palette, PictureStore, Props, Record, Shape};
use uniview_drawing::media::{Media, PictureSource};
use uniview_drawing::{Color, Fill, List, Matrix, Rect, TextBody};

struct Page<'a> {
    store: Rc<PictureStore>,
    stream: &'a [u8],
    media: &'a Media,
    /// Of the one shape that is drawn, in pixels.
    place: Rect,
}

impl Palette for Page<'_> {
    fn scheme(&self, _index: u8) -> Color {
        Color::BLACK
    }

    fn picture(&self, number: u32) -> Option<Found> {
        self.store.picture(number, self.stream, self.media)
    }
}

impl<'a> Host<'a> for Page<'a> {
    fn anchor(&self, _shape: &Shape<'a>) -> Option<Rect> {
        Some(self.place)
    }

    fn inherited(&self, _shape: &Shape<'a>) -> Props<'a> {
        Props::default()
    }

    /// The texts are laid out like the rest of the document.
    fn text(&self, _shape: &Shape<'a>) -> Option<TextBody> {
        None
    }

    fn link(&self, _shape: &Shape<'a>) -> Option<Rc<str>> {
        None
    }

    fn is_shown(&self, _shape: &Shape<'a>) -> bool {
        true
    }

    fn page(&self) -> (Fill, Rect) {
        (Fill::None, self.place)
    }
}

impl Canvas<'_> {
    pub(super) fn old_shape(&mut self, old: &OldShape, rect: Rect) {
        let mut own = List::new();
        {
            let Some(pictures) = self.layouter.document.old_pictures() else { return };
            let media = &self.shared.pictures.media;
            let place = Rect::new(0.0, 0.0, rect.width * PX, rect.height * PX);
            let page = Page { store: pictures.store(old), stream: &pictures.stream, media, place };
            let drawing = escher::Drawing::read(Data(&old.record));
            escher::draw(&mut own, &mut self.layouter.fonts, &drawing.shapes, &page, PictureSource { media, package: None });
        }
        self.list.save();
        self.list.transform(Matrix::scale(1.0 / PX, 1.0 / PX).then(Matrix::translate(rect.x, rect.y)));
        self.list.append(&own);
        self.list.restore();
        if old.texts.is_empty() {
            return;
        }
        let mut places = Vec::new();
        let whole = Record::at(Data(&old.record), 0);
        // The first one is empty and stands for the page.
        for shape in whole.iter().flat_map(Record::children).skip(1) {
            find(shape, None, rect, &mut places, 0);
        }
        for (id, area, back) in places {
            let Some((_, text)) = old.texts.iter().find(|(shape, _)| *shape == id) else { continue };
            let text = TextBox { blocks: text.blocks.clone(), ..*text };
            let context = Context { back, ..self.context.clone() };
            self.text_box(&text, area, &context);
        }
    }
}

/// Finds where every shape is. `inner` are the coordinates of the group that it
/// is in, which fill `outer`.
fn find(record: Record, inner: Option<Rect>, outer: Rect, out: &mut Vec<(u32, Rect, Option<Rgb>)>, depth: u32) {
    let is_group = record.kind == 0xF003;
    let Some(shape) = (if is_group { record.child(0xF004) } else { Some(record) }) else { return };
    let rect = |kind| {
        let data = shape.child(kind)?.data;
        let [left, top, right, bottom] = [0, 4, 8, 12].map(|at| data.i32(at) as f32);
        Some(Rect::new(left, top, right - left, bottom - top))
    };
    let area = match (inner, rect(0xF00F)) {
        (Some(inner), Some(own)) => {
            let (x, y) = (outer.width / inner.width.max(1.0), outer.height / inner.height.max(1.0));
            Rect::new(outer.x + (own.x - inner.x) * x, outer.y + (own.y - inner.y) * y, own.width * x, own.height * y)
        }
        (Some(_), None) => return,
        (None, _) => outer,
    };
    if is_group {
        let inner = rect(0xF009).filter(|inner| inner.width > 0.0 && inner.height > 0.0);
        for child in record.children().skip(1).filter(|_| depth < 32) {
            find(child, inner.or(Some(area)), area, out, depth + 1);
        }
        return;
    }
    let mut props = Props::default();
    record.children().filter(|part| matches!(part.kind, 0xF00B | 0xF121 | 0xF122)).for_each(|part| props.read(&part));
    let is_filled = props.flag(0x1BF, 0x10) != Some(false);
    let back = props.get(0x181).filter(|color| is_filled && color >> 24 == 0).map(|color| {
        let [red, green, blue, _] = color.to_le_bytes();
        Rgb(red, green, blue)
    });
    if let Some(head) = shape.child(0xF00A) {
        out.push((head.data.u32(0), area, back));
    }
}
