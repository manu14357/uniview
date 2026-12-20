//! Asks `systemGlyph.ts` for characters that no font of the engine has.

use js_sys::{Array, Float64Array, Function, Uint8Array};
use pagerust::GlyphPicture;
use pagerust::pagerust_interpret::font::{Language, MissingGlyph};
use wasm_bindgen::{JsCast, JsValue};

/// The place and size that come before the pixels.
const HEADER: usize = 16;

pub fn draw(function: &Function, glyph: &MissingGlyph, matrix: [f64; 6]) -> Option<GlyphPicture> {
    let style = glyph.style;
    let flags = [style.is_bold, style.is_italic, style.is_serif, style.is_monospace];
    let flags = flags.iter().rev().fold(0, |sum, flag| sum << 1 | u32::from(*flag));
    let language = match style.language {
        Some(Language::Japanese) => "ja",
        Some(Language::SimplifiedChinese) => "zh-Hans",
        Some(Language::TraditionalChinese) => "zh-Hant",
        Some(Language::Korean) => "ko",
        None => "",
    };
    let arguments = Array::of5(
        &JsValue::from_str(&glyph.text),
        &JsValue::from(flags),
        &JsValue::from_str(language),
        &JsValue::from(glyph.advance.unwrap_or(0.0)),
        &Float64Array::from(&matrix[..]),
    );
    let picture = function.apply(&JsValue::NULL, &arguments).ok()?;
    let mut bytes = picture.dyn_into::<Uint8Array>().ok()?.to_vec();

    let number = |index: usize| {
        let bytes = bytes.get(index * 4..index * 4 + 4)?.try_into().ok()?;
        Some(i32::from_le_bytes(bytes))
    };
    let (x, y) = (number(0)?, number(1)?);
    let (width, height) = (number(2)?.try_into().ok()?, number(3)?.try_into().ok()?);
    bytes.drain(..HEADER);

    Some(GlyphPicture {
        x,
        y,
        width,
        height,
        coverage: bytes,
    })
}
