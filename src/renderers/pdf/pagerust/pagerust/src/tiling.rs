use crate::Renderer;
use kurbo::{Affine, Rect};
use pagerust_interpret::pattern::TilingPattern;
use pagerust_interpret::util::x_y_advances;
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;
use vello_cpu::peniko::{ImageQuality, ImageSampler};
use vello_cpu::{Image, ImageSource, Pixmap, peniko};

impl Renderer<'_> {
    pub(crate) fn tiling_paint(&self, t: &TilingPattern<'_>, area: Rect) -> (Image, Affine) {
        let area = t.matrix.inverse().transform_rect_bbox(area);
        let (x_advance, y_advance) = x_y_advances(&t.matrix);
        let x = TileAxis::new(
            x_advance.length(),
            t.bbox.x0..t.bbox.x1,
            t.x_step,
            area.x0..area.x1,
        );
        let y = TileAxis::new(
            y_advance.length(),
            t.bbox.y0..t.bbox.y1,
            t.y_step,
            area.y0..area.y1,
        );

        // So far away from the cell that there is nothing to see of it, only to calculate.
        let texture = if x.is_endless() || y.is_endless() {
            Pixmap::new(1, 1)
        } else {
            self.render_tiling(t, &x, &y)
        };
        let image = Image {
            image: ImageSource::Pixmap(Arc::new(texture)),
            sampler: ImageSampler {
                x_extend: x.extend,
                y_extend: y.extend,
                quality: if self.global.aliasing_threshold.is_some() {
                    ImageQuality::Low
                } else {
                    ImageQuality::Medium
                },
                alpha: t.opacity,
            },
        };
        let transform = t.matrix
            * Affine::translate((x.origin, y.origin))
            * Affine::scale_non_uniform(1.0 / x.scale, 1.0 / y.scale);

        (image, transform)
    }

    fn render_tiling(&self, t: &TilingPattern<'_>, x: &TileAxis, y: &TileAxis) -> Pixmap {
        let to_texture =
            Affine::scale_non_uniform(x.scale, y.scale) * Affine::translate((-x.start, -y.start));
        let mut ctx = self.child_context(x.size, y.size);
        let mut renderer = Renderer::new(&mut ctx, self.global);
        renderer.inside_pattern = true;

        'copies: for j in y.copies.clone() {
            for i in x.copies.clone() {
                let offset = Affine::translate((f64::from(i) * x.step, f64::from(j) * y.step));
                if t.interpret(&mut renderer, to_texture * offset).is_none() {
                    break 'copies;
                }
            }
        }

        let mut pixmap = Pixmap::new(x.size, y.size);
        ctx.flush();
        ctx.render(&mut pixmap, &mut vello_cpu::Resources::default());

        pixmap
    }
}

/// The longest side of the picture of a pattern, in pixels.
const MAX_TEXTURE_SIDE: f64 = 8192.0;

struct TileAxis {
    /// Where the texture starts in the cell.
    start: f64,
    /// Where it is laid first: `start`, or a whole number of steps away from
    /// it, close to the area. Far from its origin a texture gets imprecise.
    origin: f64,
    /// How many pixels of the texture, side by side, the area takes.
    length: f64,
    scale: f64,
    size: u16,
    step: f64,
    copies: RangeInclusive<i32>,
    extend: peniko::Extend,
}

impl TileAxis {
    fn new(scale: f64, cell: Range<f64>, step: f32, area: Range<f64>) -> Self {
        let step = f64::from(step.abs());
        let width = cell.end - cell.start;
        let visible = (area.end - area.start).max(0.0);
        let repeat = visible >= step;

        // A skewed pattern can need a texture of any size for a small area.
        let span = if repeat { step } else { visible };
        let scale = scale.min(MAX_TEXTURE_SIDE / span);
        let scale = (step * scale).round().max(1.0) / step;

        if repeat {
            Self {
                start: cell.start,
                origin: cell.start + ((area.start - cell.start) / step).floor() * step,
                length: visible * scale,
                scale,
                size: (step * scale).round().max(1.0) as u16,
                step,
                copies: last_copies((-width / step).floor() as i32 + 1, 0),
                extend: peniko::Extend::Repeat,
            }
        } else {
            let start = cell.start + ((area.start - cell.start) * scale).floor() / scale;

            Self {
                start,
                origin: start,
                length: visible * scale,
                scale,
                size: ((area.end - start) * scale)
                    .ceil()
                    .clamp(1.0, MAX_TEXTURE_SIDE) as u16,
                step,
                copies: last_copies(
                    ((area.start - cell.end) / step).ceil() as i32,
                    ((area.end - cell.start) / step).floor() as i32,
                ),
                extend: peniko::Extend::Pad,
            }
        }
    }
}

impl TileAxis {
    fn is_endless(&self) -> bool {
        const MAX_LENGTH: f64 = 1e6;

        !(self.length < MAX_LENGTH)
    }
}

/// The copies of a cell along one axis that lie over each other at one place.
/// Of very many, only the last ones are drawn: they cover the others.
fn last_copies(first: i32, last: i32) -> RangeInclusive<i32> {
    const MAX_COPIES: i32 = 1000;

    first.max(last.saturating_sub(MAX_COPIES))..=last
}
