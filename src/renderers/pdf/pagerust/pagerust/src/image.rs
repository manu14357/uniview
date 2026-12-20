use crate::Renderer;
use crate::limited_cache::LimitedCache;
use fearless_simd::{Level, Select, Simd, SimdBase, SimdInto, mask8x32, u8x32, u16x16};
use kurbo::{Affine, Rect};
use pagerust_interpret::util::{hash128, x_y_advances};
use pagerust_interpret::{
    CacheKey, FillRule, ImageData, ImageDrawProps, LumaData, Paint, RgbData, StencilImage,
};
use pic_scale::{
    ImageSize, ImageStore, ImageStoreMut, PicScaleError, Resampling, ResamplingFunction, Scaler,
};
use std::sync::Arc;
use vello_cpu::peniko::{Compose, Fill, ImageQuality, ImageSampler, Mix};
use vello_cpu::{Image, ImageSource, Mask, PixelMetadata, Pixmap, peniko};

/// The most pixels on a side of a picture to paint, with room for the border of
/// images in Type 3 glyphs.
const MAX_SIDE: u32 = u16::MAX as u32 - 4;

impl Renderer<'_> {
    pub(super) fn draw_pdf_image<'a>(
        &mut self,
        image: pagerust_interpret::Image<'a, '_>,
        props: ImageDrawProps<'a>,
    ) {
        let local = Rect::new(0.0, 0.0, image.width() as f64, image.height() as f64);
        if self.misses_target(props.transform.transform_rect_bbox(local)) {
            return;
        }

        self.apply_image_props(&props);
        let mut transform = props.transform;
        self.ctx.set_paint_transform(Affine::IDENTITY);
        self.ctx.set_aliasing_threshold(Some(1));

        let (x, y) = x_y_advances(&transform);
        let target_width = (x.length() * image.width() as f64).ceil() as u32;
        let target_height = (y.length() * image.height() as f64).ceil() as u32;

        match image {
            pagerust_interpret::Image::Stencil(s) => {
                if let Paint::Color(color) = s.paint() {
                    let target = (target_width, target_height);
                    self.draw_color_stencil(&s, color.to_rgba().to_rgba8(), transform, target);
                    self.ctx
                        .set_aliasing_threshold(self.global.aliasing_threshold);
                    return;
                }

                s.with_stencil(
                    |stencil, paint| {
                        transform *= Affine::scale_non_uniform(
                            stencil.scale_factors.0 as f64,
                            stencil.scale_factors.1 as f64,
                        );

                        let (width, height) = (self.ctx.width(), self.ctx.height());
                        let stencil_rect =
                            Rect::new(0.0, 0.0, stencil.width as f64, stencil.height as f64);
                        let mask_pix = {
                            let rgb_bytes = ImageData::Rgb(RgbData {
                                data: vec![
                                    255;
                                    stencil.width as usize * stencil.height as usize * 3
                                ],
                                width: stencil.width,
                                height: stencil.height,
                                interpolate: stencil.interpolate,
                                scale_factors: stencil.scale_factors,
                            });
                            let mut ctx = self.child_context(width, height);
                            let mut sub_renderer = Renderer::new(&mut ctx, self.global);
                            let mut sub_pix = Pixmap::new(width, height);
                            sub_renderer.ctx.set_transform(transform);
                            sub_renderer.draw_image(rgb_bytes, Some(stencil));
                            sub_renderer.ctx.flush();
                            let mut resources = vello_cpu::Resources::default();
                            sub_renderer.ctx.render(&mut sub_pix, &mut resources);
                            sub_pix
                        };

                        self.ctx.push_layer(
                            None,
                            Some(self.ctx.blend_mode()),
                            None,
                            Some(Mask::new_luminance(&mask_pix)),
                            None,
                        );
                        self.ctx.set_transform(transform);

                        let clip_path = self.set_paint(paint, || stencil_rect, false);
                        if let Some(clip_path) = clip_path.as_ref() {
                            self.push_clip_path_inner(clip_path, FillRule::NonZero);
                        }
                        self.ctx.fill_rect(&stencil_rect);
                        if clip_path.is_some() {
                            self.ctx.pop_clip();
                        }

                        self.ctx.pop_layer();
                    },
                    Some((target_width, target_height)),
                );
            }
            pagerust_interpret::Image::Raster(r) => {
                let special = self.in_type3_glyph || self.global.force_image_interpolation;
                let reusable = r.reuse_key().filter(|_| !special);
                let key = reusable.map(|image| picture_key(image, &transform));
                self.ctx.set_transform(transform);

                let kept = key.and_then(|key| self.global.picture_cache.borrow().get(&key));
                if let Some(picture) = kept {
                    self.draw_picture(&picture);
                } else {
                    r.with_rgba(
                        |image, alpha| {
                            let (sx, sy) = image.scale_factors();
                            let decoded = Affine::scale_non_uniform(sx as f64, sy as f64);
                            let picture = self
                                .make_picture(image.into(), alpha, transform * decoded)
                                .placed(decoded);
                            self.draw_picture(&picture);
                            if let Some(key) = key {
                                self.keep_picture(key, picture);
                            }
                        },
                        Some((target_width, target_height)),
                    );
                }
            }
        }

        self.ctx
            .set_aliasing_threshold(self.global.aliasing_threshold);
    }

    /// Paint the marked pixels of a stencil. Scanned text, and the letters of
    /// fonts made of pictures, show the same stencil again and again, so what is
    /// painted is kept.
    fn draw_color_stencil(
        &mut self,
        stencil: &StencilImage<'_, '_>,
        [r, g, b, alpha]: [u8; 4],
        transform: Affine,
        target: (u32, u32),
    ) {
        let looks = (
            stencil.cache_key(),
            [r, g, b],
            self.in_type3_glyph,
            self.global.force_image_interpolation,
        );
        let key = picture_key(hash128(&looks), &transform);
        let kept = self.global.picture_cache.borrow().get(&key);
        let picture = kept.or_else(|| {
            let mut made = None;
            stencil.with_stencil(
                |mask, _| {
                    let (sx, sy) = mask.scale_factors;
                    let decoded = Affine::scale_non_uniform(sx as f64, sy as f64);
                    let solid = RenderImageData::Solid(SolidColorImage {
                        color: [r, g, b],
                        width: mask.width,
                        height: mask.height,
                        interpolate: mask.interpolate,
                    });
                    let picture = self
                        .make_picture(solid, Some(mask), transform * decoded)
                        .placed(decoded);
                    self.keep_picture(key, picture.clone());
                    made = Some(picture);
                },
                Some(target),
            );
            made
        });
        let Some(picture) = picture else {
            return;
        };

        let blend_mode = self.ctx.blend_mode();
        let push_layer = alpha != 255 || blend_mode != peniko::BlendMode::default();
        self.ctx.set_transform(transform);
        if push_layer {
            let opacity = Some(alpha as f32 / 255.0);
            self.ctx
                .push_layer(None, Some(blend_mode), opacity, None, None);
        }
        let old_rule = *self.ctx.fill_rule();
        self.ctx.set_fill_rule(Fill::NonZero);

        self.draw_picture(&picture);

        if push_layer {
            self.ctx.pop_layer();
        }
        self.ctx.set_fill_rule(old_rule);
    }

    fn keep_picture(&self, key: (u128, u64, u64), picture: Picture) {
        let bytes = picture.bytes();
        let mut kept = self.global.picture_cache.borrow_mut();
        kept.insert(key, picture, bytes);
    }

    fn draw_image(&mut self, image_data: impl Into<RenderImageData>, alpha_data: Option<LumaData>) {
        let picture = self.make_picture(image_data.into(), alpha_data, *self.ctx.transform());
        self.draw_picture(&picture);
    }

    /// Make the picture to paint for an image that is shown with the given transform:
    /// no larger than it is shown, and premultiplied.
    fn make_picture(
        &self,
        image_data: RenderImageData,
        alpha_data: Option<LumaData>,
        cur_transform: Affine,
    ) -> Picture {
        let alpha_data = alpha_data.filter(|alpha| alpha.data.iter().any(|value| *value != 255));
        let mut additional_transform = Affine::IDENTITY;

        let (x_scale, y_scale) = {
            let (x, y) = x_y_advances(&cur_transform);
            (x.length() as f32, y.length() as f32)
        };
        let mut img_width = image_data.width();
        let mut img_height = image_data.height();
        let interpolate = image_data.interpolate() || self.global.force_image_interpolation;

        if let Some(a) = &alpha_data
            && (a.width != img_width
                || a.height != img_height
                || (a.interpolate || self.global.force_image_interpolation) != interpolate)
        {
            return self.make_masked_picture(image_data, alpha_data.unwrap(), cur_transform);
        }

        let mut quality = if interpolate {
            ImageQuality::Medium
        } else {
            ImageQuality::Low
        };

        let has_alpha = alpha_data.is_some();
        let mut may_have_transparency = has_alpha;
        let too_large = img_width.max(img_height) > MAX_SIDE;
        let needs_resize = x_scale < 1.0 || y_scale < 1.0 || too_large;
        let (new_width, new_height) = if needs_resize {
            let w = (img_width as f32 * x_scale.min(1.0))
                .ceil()
                .max(1.0)
                .min((u16::MAX / 2) as f32) as u32;
            let h = (img_height as f32 * y_scale.min(1.0))
                .ceil()
                .max(1.0)
                .min((u16::MAX / 2) as f32) as u32;
            // The scaler made the picture as large as it is shown, so the costly
            // filter would only smooth what is smooth already.
            if self.in_type3_glyph {
                quality = ImageQuality::Medium;
            }
            (w, h)
        } else {
            (img_width, img_height)
        };

        let mut needs_premultiplication = has_alpha;
        let mut rgba_data = if matches!(&image_data, RenderImageData::Solid(_)) && has_alpha {
            let RenderImageData::Solid(solid) = image_data else {
                unreachable!()
            };
            let alpha = alpha_data.unwrap();

            let alpha_data = if !needs_resize {
                alpha.data
            } else {
                let resized_alpha = resize_image_data(
                    &self.global.scaler,
                    alpha.data,
                    img_width,
                    img_height,
                    new_width,
                    new_height,
                    ImagePixelFormat::Luma,
                );
                additional_transform = Affine::scale_non_uniform(
                    img_width as f64 / new_width as f64,
                    img_height as f64 / new_height as f64,
                );
                img_width = new_width;
                img_height = new_height;
                resized_alpha
            };

            let [r, g, b] = solid.color;
            alpha_data
                .iter()
                .flat_map(|a| [r, g, b, *a])
                .collect::<Vec<_>>()
        } else if matches!(&image_data, RenderImageData::Luma(_)) && !has_alpha {
            let RenderImageData::Luma(luma) = image_data else {
                unreachable!()
            };

            let luma_data = if !needs_resize {
                luma.data
            } else {
                let resized = resize_image_data(
                    &self.global.scaler,
                    luma.data,
                    img_width,
                    img_height,
                    new_width,
                    new_height,
                    ImagePixelFormat::Luma,
                );
                additional_transform = Affine::scale_non_uniform(
                    img_width as f64 / new_width as f64,
                    img_height as f64 / new_height as f64,
                );
                img_width = new_width;
                img_height = new_height;
                resized
            };

            let mut out = vec![0; luma_data.len() * 4];
            for (out, g) in out.as_chunks_mut::<4>().0.iter_mut().zip(&luma_data) {
                *out = [*g, *g, *g, 255];
            }
            out
        } else if matches!(&image_data, RenderImageData::Luma(_)) && has_alpha {
            let RenderImageData::Luma(luma) = image_data else {
                unreachable!()
            };
            let alpha = alpha_data.unwrap();

            if !needs_resize {
                luma.data
                    .iter()
                    .zip(&alpha.data)
                    .flat_map(|(g, a)| [*g, *g, *g, *a])
                    .collect::<Vec<_>>()
            } else {
                let resized = downscale_with_alpha::<1>(
                    self.global.level,
                    &self.global.scaler,
                    luma.data,
                    alpha.data,
                    img_width,
                    img_height,
                    new_width,
                    new_height,
                );
                additional_transform = Affine::scale_non_uniform(
                    img_width as f64 / new_width as f64,
                    img_height as f64 / new_height as f64,
                );
                img_width = new_width;
                img_height = new_height;
                needs_premultiplication = false;
                resized
            }
        } else if matches!(&image_data, RenderImageData::Rgb(_)) && needs_resize {
            let RenderImageData::Rgb(rgb) = image_data else {
                unreachable!()
            };

            let resized = if let Some(alpha) = alpha_data {
                needs_premultiplication = false;
                downscale_with_alpha::<3>(
                    self.global.level,
                    &self.global.scaler,
                    rgb.data,
                    alpha.data,
                    img_width,
                    img_height,
                    new_width,
                    new_height,
                )
            } else {
                let resized = resize_image_data(
                    &self.global.scaler,
                    rgb.data,
                    img_width,
                    img_height,
                    new_width,
                    new_height,
                    ImagePixelFormat::Rgb,
                );
                resized
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
                    .collect::<Vec<_>>()
            };
            additional_transform = Affine::scale_non_uniform(
                img_width as f64 / new_width as f64,
                img_height as f64 / new_height as f64,
            );
            img_width = new_width;
            img_height = new_height;
            resized
        } else {
            let (rgb_data, alpha_data) = match image_data {
                RenderImageData::Rgb(rgb) => (rgb.data, alpha_data.map(|a| a.data)),
                RenderImageData::Luma(luma) => {
                    let mut rgb = vec![0; luma.data.len() * 3];
                    for (rgb, g) in rgb.as_chunks_mut::<3>().0.iter_mut().zip(&luma.data) {
                        *rgb = [*g, *g, *g];
                    }
                    (rgb, alpha_data.map(|a| a.data))
                }
                RenderImageData::Solid(solid) => {
                    let rgb = solid
                        .color
                        .repeat(solid.width as usize * solid.height as usize);
                    (rgb, alpha_data.map(|a| a.data))
                }
            };

            let mut rgba_data = match alpha_data {
                None => rgb_data
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
                    .collect::<Vec<_>>(),
                Some(alpha) => rgb_data
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(alpha)
                    .flat_map(|(rgb, a)| [rgb[0], rgb[1], rgb[2], a])
                    .collect::<Vec<_>>(),
            };

            if !needs_resize {
                rgba_data
            } else {
                premultiply_rgba(self.global.level, &mut rgba_data);

                needs_premultiplication = false;
                let resized = resize_image_data(
                    &self.global.scaler,
                    rgba_data,
                    img_width,
                    img_height,
                    new_width,
                    new_height,
                    ImagePixelFormat::PremultipliedRgba,
                );
                additional_transform = Affine::scale_non_uniform(
                    img_width as f64 / new_width as f64,
                    img_height as f64 / new_height as f64,
                );
                img_width = new_width;
                img_height = new_height;
                resized
            }
        };

        if needs_premultiplication {
            premultiply_rgba(self.global.level, &mut rgba_data);
        }

        // Pad Type3 glyph images with transparent pixels so edge sampling doesn't make them look bold.
        if self.in_type3_glyph {
            let mut padded_image = vec![];
            padded_image.extend(vec![0; (4 * img_width as usize + 16) * 2]);

            for row in rgba_data.chunks_exact(img_width as usize * 4) {
                padded_image.extend([0; 8]);
                padded_image.extend(row);
                padded_image.extend([0; 8]);
            }

            padded_image.extend(vec![0; (4 * img_width as usize + 16) * 2]);
            img_width += 4;
            img_height += 4;
            additional_transform *= Affine::translate((-2.0, -2.0));
            may_have_transparency = true;

            rgba_data = padded_image;
        }

        let pixmap = Pixmap::from_parts(
            rgba_data,
            img_width as u16,
            img_height as u16,
            PixelMetadata {
                may_have_transparency,
                ..Default::default()
            },
        );

        Picture {
            pixmap: Arc::new(pixmap),
            quality,
            transform: additional_transform,
            mask: None,
        }
    }

    /// The picture of an image whose mask has another size.
    fn make_masked_picture(
        &self,
        image_data: RenderImageData,
        alpha_data: LumaData,
        transform: Affine,
    ) -> Picture {
        let mask_to_image = Affine::scale_non_uniform(
            image_data.width() as f64 / alpha_data.width as f64,
            image_data.height() as f64 / alpha_data.height as f64,
        );
        let mask_image = SolidColorImage {
            color: [0; 3],
            width: alpha_data.width,
            height: alpha_data.height,
            interpolate: alpha_data.interpolate,
        };

        // No recursion: the solid image's size and interpolation always match `alpha_data`.
        let mask = self
            .make_picture(
                RenderImageData::Solid(mask_image),
                Some(alpha_data),
                transform * mask_to_image,
            )
            .placed(mask_to_image);

        Picture {
            mask: Some(Box::new(mask)),
            ..self.make_picture(image_data, None, transform)
        }
    }

    fn draw_picture(&mut self, picture: &Picture) {
        let Some(mask) = &picture.mask else {
            return self.draw_pixmap(picture);
        };

        let transform = *self.ctx.transform();
        self.ctx.push_layer(None, None, None, None, None);
        self.draw_pixmap(picture);
        self.ctx.push_layer(
            None,
            Some(peniko::BlendMode::new(Mix::Normal, Compose::DestIn)),
            None,
            None,
            None,
        );
        self.ctx.set_transform(transform);
        self.draw_pixmap(mask);
        self.ctx.pop_layer();
        self.ctx.pop_layer();
        self.ctx.set_transform(transform);
    }

    fn draw_pixmap(&mut self, picture: &Picture) {
        let (width, height) = (picture.pixmap.width(), picture.pixmap.height());
        let image = Image {
            image: ImageSource::Pixmap(picture.pixmap.clone()),
            sampler: ImageSampler {
                x_extend: peniko::Extend::Pad,
                y_extend: peniko::Extend::Pad,
                quality: picture.quality,
                alpha: 1.0,
            },
        };

        self.ctx
            .set_transform(*self.ctx.transform() * picture.transform);
        self.ctx.set_paint(image);
        self.ctx
            .fill_rect(&Rect::new(0.0, 0.0, width as f64, height as f64));
    }
}

/// The pictures that were made, by image and scale.
pub(crate) type PictureCache = LimitedCache<(u128, u64, u64), Picture>;

/// Where the picture of an image is kept: nothing is made smaller for a scale
/// of 1 or more, so that all such scales share one.
fn picture_key(image: u128, transform: &Affine) -> (u128, u64, u64) {
    let (x, y) = x_y_advances(transform);
    let full = x.length() >= 1.0 && y.length() >= 1.0;
    let (x, y) = if full {
        (1.0, 1.0)
    } else {
        (x.length(), y.length())
    };
    (image, x.to_bits(), y.to_bits())
}

/// An image, ready to be painted.
#[derive(Clone)]
pub(crate) struct Picture {
    pixmap: Arc<Pixmap>,
    quality: ImageQuality,
    /// From the picture to the space of the image.
    transform: Affine,
    /// What to show of it, if that is a picture of another size.
    mask: Option<Box<Picture>>,
}

impl Picture {
    /// The picture in another space, which `transform` leads to.
    fn placed(mut self, transform: Affine) -> Self {
        self.transform = transform * self.transform;
        self.mask = self.mask.map(|mask| Box::new(mask.placed(transform)));
        self
    }

    fn bytes(&self) -> usize {
        let pixels = usize::from(self.pixmap.width()) * usize::from(self.pixmap.height());
        pixels * 4 + self.mask.as_ref().map_or(0, |mask| mask.bytes())
    }
}

// Hermite has no negative weights, so resampled premultiplied color never exceeds alpha.
pub(super) const RESAMPLING_FUNCTION: ResamplingFunction = ResamplingFunction::Hermite;

enum RenderImageData {
    Rgb(RgbData),
    Luma(LumaData),
    Solid(SolidColorImage),
}

impl RenderImageData {
    fn width(&self) -> u32 {
        match self {
            Self::Rgb(d) => d.width,
            Self::Luma(d) => d.width,
            Self::Solid(d) => d.width,
        }
    }

    fn height(&self) -> u32 {
        match self {
            Self::Rgb(d) => d.height,
            Self::Luma(d) => d.height,
            Self::Solid(d) => d.height,
        }
    }

    fn interpolate(&self) -> bool {
        match self {
            Self::Rgb(d) => d.interpolate,
            Self::Luma(d) => d.interpolate,
            Self::Solid(d) => d.interpolate,
        }
    }
}

impl From<ImageData> for RenderImageData {
    fn from(value: ImageData) -> Self {
        match value {
            ImageData::Rgb(rgb) => Self::Rgb(rgb),
            ImageData::Luma(luma) => Self::Luma(luma),
        }
    }
}

impl From<RgbData> for RenderImageData {
    fn from(value: RgbData) -> Self {
        Self::Rgb(value)
    }
}

struct SolidColorImage {
    color: [u8; 3],
    width: u32,
    height: u32,
    interpolate: bool,
}

#[derive(Clone, Copy)]
enum ImagePixelFormat {
    Luma,
    Rgb,
    PremultipliedRgba,
}

fn resize_image_data(
    scaler: &Scaler,
    data: Vec<u8>,
    src_width: u32,
    src_height: u32,
    new_width: u32,
    new_height: u32,
    pixel_format: ImagePixelFormat,
) -> Vec<u8> {
    match pixel_format {
        ImagePixelFormat::Luma => resize_image_data_impl::<1>(
            scaler,
            data,
            src_width,
            src_height,
            new_width,
            new_height,
            |scaler, source_size, target_size| {
                scaler.plan_planar_resampling(source_size, target_size)
            },
        ),
        ImagePixelFormat::Rgb => resize_image_data_impl::<3>(
            scaler,
            data,
            src_width,
            src_height,
            new_width,
            new_height,
            |scaler, source_size, target_size| scaler.plan_rgb_resampling(source_size, target_size),
        ),
        ImagePixelFormat::PremultipliedRgba => resize_image_data_impl::<4>(
            scaler,
            data,
            src_width,
            src_height,
            new_width,
            new_height,
            |scaler, source_size, target_size| {
                scaler.plan_rgba_resampling(source_size, target_size, false)
            },
        ),
    }
}

fn resize_image_data_impl<const N: usize>(
    scaler: &Scaler,
    data: Vec<u8>,
    src_width: u32,
    src_height: u32,
    new_width: u32,
    new_height: u32,
    plan: impl FnOnce(&Scaler, ImageSize, ImageSize) -> Result<Arc<Resampling<u8, N>>, PicScaleError>,
) -> Vec<u8> {
    let source_size = ImageSize::new(src_width as usize, src_height as usize);
    let target_size = ImageSize::new(new_width as usize, new_height as usize);
    let src =
        ImageStore::<u8, N>::from_slice(&data, src_width as usize, src_height as usize).unwrap();
    let mut out = vec![0; new_width as usize * new_height as usize * N];
    let mut dst =
        ImageStoreMut::<u8, N>::from_slice(&mut out, new_width as usize, new_height as usize)
            .unwrap();
    let plan = plan(scaler, source_size, target_size).unwrap();
    plan.resample(&src, &mut dst).unwrap();
    out
}

fn downscale_with_alpha<const N: usize>(
    level: Level,
    scaler: &Scaler,
    mut color: Vec<u8>,
    alpha: Vec<u8>,
    src_width: u32,
    src_height: u32,
    new_width: u32,
    new_height: u32,
) -> Vec<u8> {
    premultiply_with_alpha::<N>(level, &mut color, &alpha);

    let color_format = if N == 1 {
        ImagePixelFormat::Luma
    } else {
        ImagePixelFormat::Rgb
    };
    let color = resize_image_data(
        scaler,
        color,
        src_width,
        src_height,
        new_width,
        new_height,
        color_format,
    );
    let alpha = resize_image_data(
        scaler,
        alpha,
        src_width,
        src_height,
        new_width,
        new_height,
        ImagePixelFormat::Luma,
    );

    color
        .as_chunks::<N>()
        .0
        .iter()
        .zip(alpha)
        .flat_map(|(pixel, a)| match pixel.as_slice() {
            [g] => [*g, *g, *g, a],
            [r, g, b] => [*r, *g, *b, a],
            _ => unreachable!(),
        })
        .collect()
}

fn premultiply_with_alpha<const N: usize>(level: Level, color: &mut [u8], alpha: &[u8]) {
    let simd_pixels = alpha.len() / 32 * 32;
    let (simd_color, tail_color) = color.split_at_mut(simd_pixels * N);
    let (simd_alpha, tail_alpha) = alpha.split_at(simd_pixels);

    #[inline(always)]
    fn premultiply_luma_simd<S: Simd>(simd: S, luma: &mut [u8], alpha: &[u8]) {
        for (luma, alpha) in luma
            .as_chunks_mut::<32>()
            .0
            .iter_mut()
            .zip(alpha.as_chunks::<32>().0)
        {
            let premultiplied = normalized_mul(
                simd,
                u8x32::from_slice(simd, luma),
                u8x32::from_slice(simd, alpha),
            );
            premultiplied.store_slice(luma);
        }
    }

    #[inline(always)]
    fn premultiply_rgb_simd<S: Simd>(simd: S, rgb: &mut [u8], alpha: &[u8]) {
        const ALPHA_INDICES: [[u8; 16]; 3] = [
            [0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5],
            [5, 5, 6, 6, 6, 7, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10],
            [
                10, 11, 11, 11, 12, 12, 12, 13, 13, 13, 14, 14, 14, 15, 15, 15,
            ],
        ];

        let [i0, i1, i2] = ALPHA_INDICES;
        let (i0, i1, i2) = (i0.simd_into(simd), i1.simd_into(simd), i2.simd_into(simd));

        for (rgb, alpha) in rgb
            .as_chunks_mut::<96>()
            .0
            .iter_mut()
            .zip(alpha.as_chunks::<32>().0)
        {
            let (low, high) = simd.split_u8x32(u8x32::from_slice(simd, alpha));
            let alphas = [
                simd.combine_u8x16(
                    simd.swizzle_dyn_u8x16(low, i0),
                    simd.swizzle_dyn_u8x16(low, i1),
                ),
                simd.combine_u8x16(
                    simd.swizzle_dyn_u8x16(low, i2),
                    simd.swizzle_dyn_u8x16(high, i0),
                ),
                simd.combine_u8x16(
                    simd.swizzle_dyn_u8x16(high, i1),
                    simd.swizzle_dyn_u8x16(high, i2),
                ),
            ];

            for (rgb, alpha) in rgb.as_chunks_mut::<32>().0.iter_mut().zip(alphas) {
                normalized_mul(simd, u8x32::from_slice(simd, rgb), alpha).store_slice(rgb);
            }
        }
    }

    if N == 1 {
        fearless_simd::dispatch!(level, simd => premultiply_luma_simd(simd, simd_color, simd_alpha));
    } else {
        fearless_simd::dispatch!(level, simd => premultiply_rgb_simd(simd, simd_color, simd_alpha));
    }

    for (pixel, a) in tail_color.as_chunks_mut::<N>().0.iter_mut().zip(tail_alpha) {
        for c in pixel {
            *c = div_255(u16::from(*c) * u16::from(*a)) as u8;
        }
    }
}

fn premultiply_rgba(level: Level, data: &mut [u8]) {
    let simd_len = data.len() / 32 * 32;
    let (simd_data, tail) = data.split_at_mut(simd_len);

    #[inline(always)]
    fn premultiply_rgba_simd<S: Simd>(simd: S, data: &mut [u8]) {
        let alpha_lanes: mask8x32<S> = [
            0, 0, 0, -1, 0, 0, 0, -1, 0, 0, 0, -1, 0, 0, 0, -1, 0, 0, 0, -1, 0, 0, 0, -1, 0, 0, 0,
            -1, 0, 0, 0, -1,
        ]
        .simd_into(simd);
        for chunk in data.as_chunks_mut::<32>().0 {
            let rgba = u8x32::from_slice(simd, chunk);
            let premultiplied = normalized_mul(simd, rgba, rgba.splat_4th());
            alpha_lanes.select(rgba, premultiplied).store_slice(chunk);
        }
    }

    fearless_simd::dispatch!(level, simd => premultiply_rgba_simd(simd, simd_data));

    for pixel in tail.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        pixel[0] = div_255(u16::from(pixel[0]) * alpha) as u8;
        pixel[1] = div_255(u16::from(pixel[1]) * alpha) as u8;
        pixel[2] = div_255(u16::from(pixel[2]) * alpha) as u8;
    }
}

trait Splat4thExt {
    fn splat_4th(self) -> Self;
}

impl<S: Simd> Splat4thExt for u8x32<S> {
    #[inline(always)]
    fn splat_4th(self) -> Self {
        [
            self[3], self[3], self[3], self[3], self[7], self[7], self[7], self[7], self[11],
            self[11], self[11], self[11], self[15], self[15], self[15], self[15], self[19],
            self[19], self[19], self[19], self[23], self[23], self[23], self[23], self[27],
            self[27], self[27], self[27], self[31], self[31], self[31], self[31],
        ]
        .simd_into(self.simd)
    }
}

#[inline(always)]
fn normalized_mul<S: Simd>(simd: S, a: u8x32<S>, b: u8x32<S>) -> u8x32<S> {
    let (a_low, a_high) = simd.widen_u8x32(a);
    let (b_low, b_high) = simd.widen_u8x32(b);
    simd.narrow_u16x16((a_low * b_low).div_255(), (a_high * b_high).div_255())
}

trait Div255Ext {
    fn div_255(self) -> Self;
}

impl<S: Simd> Div255Ext for u16x16<S> {
    #[inline(always)]
    fn div_255(self) -> Self {
        (self + Self::splat(self.simd, 255)) >> 8
    }
}

#[inline(always)]
const fn div_255(value: u16) -> u16 {
    (value + 255) >> 8
}
