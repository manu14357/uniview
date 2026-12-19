//! Characters drawn with the fonts of the computer, for files that name a font
//! without bringing it.

use crate::Renderer;
use crate::glyph_cache::CachedGlyph;
use kurbo::Affine;
use pagerust_interpret::font::{MissingGlyph, OutlineGlyph};
use rustc_hash::FxHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use vello_cpu::color::{AlphaColor, Srgb};

/// Draws a character with a font of the computer, or returns `None` if it can't.
/// The matrix leads from units of 1/1000 em, with y upwards, to pixels.
pub type SystemGlyphFn = Rc<dyn Fn(&MissingGlyph, [f64; 6]) -> Option<GlyphPicture>>;

/// How much of every pixel a glyph covers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlyphPicture {
    /// The left edge, from the origin of the glyph.
    pub x: i32,
    /// The top edge, from the origin of the glyph.
    pub y: i32,
    /// Pixels in a row.
    pub width: u16,
    /// Rows of pixels.
    pub height: u16,
    /// One value for every pixel, row by row; 255 is covered.
    pub coverage: Vec<u8>,
}

impl Renderer<'_> {
    /// Draw a glyph that no font of the file or of this library has.
    pub(crate) fn fill_system_glyph(
        &mut self,
        outline: &OutlineGlyph,
        transform: Affine,
        color: AlphaColor<Srgb>,
    ) {
        let Some(draw) = self.global.system_glyphs.clone() else {
            return;
        };
        let Some(glyph) = outline.missing() else {
            return;
        };

        self.fill_glyph_picture(key(&glyph), false, transform, color, |linear| {
            let picture = draw(&glyph, linear.as_coeffs())?;
            let len = usize::from(picture.width) * usize::from(picture.height);

            Some((picture.coverage.len() == len && len > 0).then(|| {
                CachedGlyph::new(
                    picture.x,
                    picture.y,
                    picture.width,
                    picture.height,
                    &picture.coverage,
                )
            }))
        });
    }
}

/// Glyphs of fonts in the file have other keys: these are those of text.
fn key(glyph: &MissingGlyph) -> u128 {
    let style = glyph.style;
    let half = |salt: u8| {
        let mut hasher = FxHasher::default();
        (
            salt,
            &glyph.text,
            glyph.advance.map(f32::to_bits),
            [style.is_bold, style.is_italic, style.is_serif, style.is_monospace],
            style.language.map(|language| language as u8),
        )
            .hash(&mut hasher);
        hasher.finish()
    };

    u128::from(half(1)) << 64 | u128::from(half(2))
}
