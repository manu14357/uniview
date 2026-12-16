//! Text the stroke font cannot draw, handed to the browser as labels.
//!
//! caddyrust draws SHX text with its own stroke font when the drawing's SHX
//! files are not available, which is always the case in a browser. That font
//! covers Latin, Greek and common symbols; Japanese, Chinese, Korean and
//! full-width Latin (`ＳＫＤ１１`) come out empty. AutoCAD draws those with
//! the style's bigfont.
//!
//! For such text the drawing is compiled a second time with every SHX style
//! pointed at `uv-metrics.ttf`, a font that only carries cell widths. caddyrust
//! then lays the text out as TrueType runs, and the browser draws each run
//! with a system font. The stroke-font version of the same entities is left
//! out, so nothing is drawn twice.

use std::collections::HashSet;
use std::sync::OnceLock;

use caddyrust::entities::{EntityType, Text, TextHorizontalAlignment, TextVerticalAlignment};
use caddyrust::render::{caddyrust_shp, glyph_run_strokes, EntityRef, GlyphRun};
use caddyrust::types::{Handle, Vector3};
use caddyrust::CadDocument;

/// File name the metrics font is registered under.
pub const METRICS_FONT: &str = "uv-metrics.ttf";
/// Advance widths only; see `scripts/make-metrics-font.py`.
pub const METRICS_FONT_BYTES: &[u8] = include_bytes!("../fonts/uv-metrics.ttf");

/// Characters the built-in stroke font has a glyph for.
fn stroke_font_chars() -> &'static HashSet<char> {
    static CHARS: OnceLock<HashSet<char>> = OnceLock::new();
    CHARS.get_or_init(|| {
        // Shape headers in the SHP source read `*<code>,<bytes>,<name>`.
        caddyrust_shp()
            .lines()
            .filter_map(|line| line.strip_prefix('*'))
            .filter_map(|rest| rest.split(',').next())
            .filter_map(|code| code.trim().parse::<u32>().ok())
            .filter(|&code| code != 0)
            .filter_map(char::from_u32)
            .collect()
    })
}

/// Whether `text` has a visible character the stroke font cannot draw.
pub fn needs_label(text: &str) -> bool {
    // The font has all of printable ASCII, so most text needs no look-up.
    text.chars()
        .filter(|ch| !ch.is_ascii() && !ch.is_control() && !ch.is_whitespace())
        .any(|ch| !stroke_font_chars().contains(&ch))
}

/// Whether any text in the drawing, block definitions included, needs a label.
pub fn drawing_needs_labels(doc: &CadDocument) -> bool {
    doc.entities().any(|entity| match entity {
        EntityType::Text(text) => needs_label(&text.value),
        EntityType::MText(text) => needs_label(&text.value),
        EntityType::AttributeEntity(attribute) => needs_label(&attribute.value),
        EntityType::AttributeDefinition(definition) => needs_label(&definition.default_value),
        EntityType::Insert(insert) => insert
            .attributes
            .iter()
            .any(|attribute| needs_label(&attribute.value)),
        EntityType::Dimension(dimension) => {
            let base = dimension.base();
            needs_label(&base.text) || base.user_text.as_deref().is_some_and(needs_label)
        }
        EntityType::MultiLeader(leader) => needs_label(&leader.context.text_string),
        EntityType::Tolerance(tolerance) => needs_label(&tolerance.text),
        _ => false,
    })
}

/// Swaps every SHX text style to the metrics font, and back.
pub struct StyleSwap {
    saved: Vec<(String, String, String, String)>,
}

impl StyleSwap {
    /// Point every style that is not a TrueType or shape-file style at the
    /// metrics font. TrueType styles already produce runs.
    pub fn apply(doc: &mut CadDocument) -> Self {
        let mut saved = Vec::new();
        for style in doc.text_styles.iter_mut() {
            let file = style.font_file.to_ascii_lowercase();
            let true_type = [".ttf", ".ttc", ".otf"]
                .iter()
                .any(|ext| file.ends_with(ext));
            if style.is_shape_file || true_type {
                continue;
            }
            saved.push((
                style.name.clone(),
                std::mem::replace(&mut style.font_file, METRICS_FONT.to_string()),
                std::mem::take(&mut style.big_font_file),
                std::mem::take(&mut style.true_type_font),
            ));
        }
        StyleSwap { saved }
    }

    pub fn restore(self, doc: &mut CadDocument) {
        for (name, font, big_font, true_type) in self.saved {
            if let Some(style) = doc.text_styles.get_mut(&name) {
                style.font_file = font;
                style.big_font_file = big_font;
                style.true_type_font = true_type;
            }
        }
    }
}

/// Width factor of a text style, 1 when unset.
fn style_width(doc: &CadDocument, style: &str) -> f64 {
    doc.text_styles
        .get(style)
        .map(|style| style.width_factor)
        .filter(|&width| width > 0.0)
        .unwrap_or(1.0)
}

/// Length from the insertion to the alignment point of fit or aligned text.
fn fit_span(text: &Text) -> Option<f64> {
    if !matches!(
        text.horizontal_alignment,
        TextHorizontalAlignment::Aligned | TextHorizontalAlignment::Fit
    ) {
        return None;
    }
    let end = text.alignment_point?;
    let span = ((end.x - text.insertion_point.x).powi(2)
        + (end.y - text.insertion_point.y).powi(2))
    .sqrt();
    (span > 1e-9 && span.is_finite()).then_some(span)
}

/// Ink width of `text` in the stroke font at height 1 and width factor 1.
fn stroke_width(text: &str) -> f64 {
    let run = GlyphRun {
        text: text.to_string(),
        anchor: Vector3::ZERO,
        rotation: 0.0,
        height: 1.0,
        width_factor: 1.0,
        horizontal: 0,
        vertical: 0,
        normal: Vector3::UNIT_Z,
        axis_x: Vector3::UNIT_X,
        axis_y: Vector3::UNIT_Y,
        oblique: 0.0,
        backward: false,
        upside_down: false,
        font: String::new(),
        font_path: std::path::PathBuf::new(),
        rgb: [0, 0, 0],
        aci7: false,
        opacity: 1.0,
        source: EntityRef {
            handle: Handle::NULL,
            insert_path: Vec::new().into(),
        },
        order: 0,
    };
    glyph_run_strokes(&run)
        .iter()
        .flat_map(|stroke| stroke.points.iter())
        .map(|point| point.x)
        .fold(0.0, f64::max)
}

/// Fit and aligned TEXT stretch between two points. caddyrust places them like
/// left-aligned text at the second point, so turn them into left-aligned text
/// at the first point with the width factor (fit) or height (aligned) that
/// fills the span in the stroke font. Text that becomes a label keeps its
/// alignment; the browser fits it.
pub fn fit_stroke_text(doc: &mut CadDocument) {
    let style_widths: std::collections::HashMap<Handle, f64> = doc
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Text(text) if !needs_label(&text.value) && fit_span(text).is_some() => {
                Some((text.common.handle, style_width(doc, &text.style)))
            }
            _ => None,
        })
        .collect();
    if style_widths.is_empty() {
        return;
    }
    for entity in doc.entities_mut() {
        let EntityType::Text(text) = entity else {
            continue;
        };
        let (Some(&style), Some(span)) = (style_widths.get(&text.common.handle), fit_span(text))
        else {
            continue;
        };
        let natural = stroke_width(&text.value);
        if natural <= 1e-9 || text.height <= 1e-12 {
            continue;
        }
        let width = if text.width_factor > 0.0 {
            text.width_factor
        } else {
            1.0
        };
        match text.horizontal_alignment {
            TextHorizontalAlignment::Fit => {
                text.width_factor = span / (natural * text.height) / style
            }
            _ => text.height = span / (natural * width * style),
        }
        text.horizontal_alignment = TextHorizontalAlignment::Left;
        text.vertical_alignment = TextVerticalAlignment::Baseline;
    }
}

/// For a fit or aligned run: where the text starts, relative to `origin`, and
/// the length it fills, in drawing units.
pub fn run_fit(doc: &CadDocument, run: &GlyphRun, origin: [f64; 2]) -> Option<([f64; 2], f64)> {
    let Some(EntityType::Text(text)) = doc.get_entity(run.source.handle) else {
        return None;
    };
    let span = fit_span(text)?;
    if text.height <= 1e-12 {
        return None;
    }
    let width = if text.width_factor > 0.0 {
        text.width_factor
    } else {
        1.0
    };
    let scale_y = run.height / text.height;
    let scale_x = run.width_factor * scale_y / (width * style_width(doc, &text.style));
    let length = span * scale_x;
    let start = [
        run.anchor.x - run.axis_x.x * length - origin[0],
        run.anchor.y - run.axis_x.y * length - origin[1],
    ];
    Some((start, length))
}

/// Layer a run is drawn on: its entity's layer, or for an entity on layer 0
/// inside a block, the layer of the insert that places it.
pub fn run_layer<'a>(doc: &'a CadDocument, source: &EntityRef) -> &'a str {
    let mut layer = doc
        .get_entity(source.handle)
        .map(|entity| entity.common().layer.as_str())
        .unwrap_or("0");
    for insert in source.insert_path.iter().rev() {
        if !layer.eq_ignore_ascii_case("0") {
            break;
        }
        if let Some(entity) = doc.get_entity(*insert) {
            layer = entity.common().layer.as_str();
        }
    }
    layer
}

/// One run as a JSON object; positions relative to `origin`.
/**
 * TEXT control codes, which the engine leaves in TrueType runs: %%p, %%d and
 * %%c become their symbols, %%nnn a character code and %%% a percent sign;
 * the %%u, %%o and %%k toggles are dropped.
 */
pub fn label_text(value: &str) -> String {
    if !value.contains("%%") {
        return value.to_string();
    }
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find("%%") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let digits = after.bytes().take(3).take_while(u8::is_ascii_digit).count();
        if digits == 3 {
            if let Some(ch) = after[..3].parse::<u32>().ok().and_then(char::from_u32) {
                out.push(ch);
            }
            rest = &after[3..];
            continue;
        }
        let (symbol, used) = match after.chars().next() {
            Some('p' | 'P') => (Some('\u{00B1}'), 1),
            Some('d' | 'D') => (Some('\u{00B0}'), 1),
            Some('c' | 'C') => (Some('\u{2300}'), 1),
            Some('%') => (Some('%'), 1),
            Some('u' | 'U' | 'o' | 'O' | 'k' | 'K') => (None, 1),
            _ => {
                out.push_str("%%");
                (None, 0)
            }
        };
        out.extend(symbol);
        rest = &after[used..];
    }
    out.push_str(rest);
    out
}

pub fn push_label_json(
    json: &mut String,
    run: &GlyphRun,
    origin: [f64; 2],
    layer: u16,
    fit: Option<([f64; 2], f64)>,
) {
    use std::fmt::Write;
    if json.len() > 1 {
        json.push(',');
    }
    json.push_str("{\"t\":");
    crate::push_json_string(json, &label_text(&run.text));
    let _ = write!(
        json,
        ",\"x\":{},\"y\":{},\"ax\":[{},{}],\"ay\":[{},{}],\"h\":{},\"w\":{},\"ha\":{},\"va\":{},\"ob\":{},\"bk\":{},\"ud\":{},\"c\":[{},{},{}],\"a7\":{},\"op\":{},\"l\":{}}}",
        num(run.anchor.x - origin[0]),
        num(run.anchor.y - origin[1]),
        num(run.axis_x.x),
        num(run.axis_x.y),
        num(run.axis_y.x),
        num(run.axis_y.y),
        num(run.height),
        num(if run.width_factor > 0.0 { run.width_factor } else { 1.0 }),
        run.horizontal,
        run.vertical,
        num(run.oblique),
        run.backward,
        run.upside_down,
        run.rgb[0],
        run.rgb[1],
        run.rgb[2],
        run.aci7,
        num(run.opacity as f64),
        layer,
    );
    if let Some((start, length)) = fit {
        // Reopen the object: the start point and length of the span.
        json.pop();
        let _ = write!(
            json,
            ",\"fx\":{},\"fy\":{},\"fl\":{}}}",
            num(start[0]),
            num(start[1]),
            num(length)
        );
    }
}

/// A finite number for JSON.
fn num(value: f64) -> f64 {
    if value.is_finite() {
        (value * 1e6).round() / 1e6
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_text_needs_no_label() {
        assert!(!needs_label("R72 %%p0.1 Ø12 ±0.05 50°"));
        assert!(!needs_label("   "));
    }

    /// `needs_label` skips ASCII without a look-up.
    #[test]
    fn the_stroke_font_has_all_of_ascii() {
        let missing: Vec<char> = ('!'..='~')
            .filter(|ch| !stroke_font_chars().contains(ch))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn label_text_decodes_control_codes() {
        assert_eq!(label_text("%%p０．１"), "±０．１");
        assert_eq!(label_text("%%u硬度%%u 45%%d %%%"), "硬度 45° %");
        assert_eq!(label_text("%%177%%c5"), "±⌀5");
        assert_eq!(label_text("100%% 熱"), "100%% 熱");
    }

    #[test]
    fn japanese_and_full_width_text_need_labels() {
        assert!(needs_label("熱処理"));
        assert!(needs_label("ＳＫＤ１１"));
        assert!(needs_label("ツメ L"));
    }
}
