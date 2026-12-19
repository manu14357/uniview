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

use std::collections::HashMap;

use caddyrust::entities::{AttributeEntity, EntityType};
use caddyrust::render::{stroke_font_has, EntityRef, GlyphRun};
use caddyrust::types::Handle;
use caddyrust::CadDocument;

/// File name the metrics font is registered under.
pub const METRICS_FONT: &str = "uv-metrics.ttf";
/// Advance widths only; see `scripts/make-metrics-font.py`.
pub const METRICS_FONT_BYTES: &[u8] = include_bytes!("../fonts/uv-metrics.ttf");

/// Whether `text` has a visible character the stroke font cannot draw.
pub fn needs_label(text: &str) -> bool {
    // The font has all of printable ASCII, so most text needs no look-up.
    text.chars()
        .filter(|ch| !ch.is_ascii() && !ch.is_control() && !ch.is_whitespace())
        .any(|ch| !stroke_font_has(ch))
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

/// What decides how a text between two points is stretched.
struct Fitted {
    height: f64,
    width_factor: f64,
    /// Length from the insertion to the alignment point.
    span: f64,
}

/// The text a run comes from, when it is fit or aligned.
fn fitted(doc: &CadDocument, attributes: &Attributes, handle: Handle) -> Option<Fitted> {
    let (fits, from, to, fitted) = if let Some(attribute) = attributes.0.get(&handle) {
        (
            matches!(attribute.horizontal_alignment as u8, 3 | 5),
            attribute.insertion_point,
            attribute.alignment_point,
            Fitted {
                height: attribute.height,
                width_factor: attribute.width_factor,
                span: 0.0,
            },
        )
    } else {
        let EntityType::Text(text) = doc.get_entity(handle)? else {
            return None;
        };
        (
            matches!(text.horizontal_alignment as u8, 3 | 5),
            text.insertion_point,
            text.alignment_point?,
            Fitted {
                height: text.height,
                width_factor: text.width_factor,
                span: 0.0,
            },
        )
    };
    let span = (to.x - from.x).hypot(to.y - from.y);
    (fits && fitted.height > 1e-12 && span > 1e-9 && span.is_finite()).then_some(Fitted { span, ..fitted })
}

/// The attributes of all block references by handle: a drawing keeps them with
/// their insert, not among its own objects.
pub struct Attributes<'a>(HashMap<Handle, &'a AttributeEntity>);

impl<'a> Attributes<'a> {
    pub fn of(doc: &'a CadDocument) -> Self {
        let inserts = doc.entities().filter_map(|entity| match entity {
            EntityType::Insert(insert) => Some(&insert.attributes),
            _ => None,
        });
        Attributes(
            inserts
                .flatten()
                .map(|attribute| (attribute.common.handle, attribute))
                .collect(),
        )
    }
}

/// For a fit or aligned run: where the text starts, relative to `origin`, and
/// the length it fills, in drawing units.
pub fn run_fit(
    doc: &CadDocument,
    attributes: &Attributes,
    run: &GlyphRun,
    origin: [f64; 2],
) -> Option<([f64; 2], f64)> {
    let text = fitted(doc, attributes, run.source.handle)?;
    let width = if text.width_factor > 0.0 {
        text.width_factor
    } else {
        1.0
    };
    let scale_y = run.height / text.height;
    let scale_x = run.width_factor * scale_y / width;
    let length = text.span * scale_x;
    let start = [
        run.anchor.x - run.axis_x.x * length - origin[0],
        run.anchor.y - run.axis_x.y * length - origin[1],
    ];
    Some((start, length))
}

/// Layer a run is drawn on: its entity's layer, or for an entity on layer 0
/// inside a block, the layer of the insert that places it.
pub fn run_layer<'a>(
    doc: &'a CadDocument,
    attributes: &Attributes<'a>,
    source: &EntityRef,
) -> &'a str {
    let mut layer = match attributes.0.get(&source.handle) {
        Some(attribute) => attribute.common.layer.as_str(),
        None => doc
            .get_entity(source.handle)
            .map_or("0", |entity| entity.common().layer.as_str()),
    };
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
            .filter(|ch| !stroke_font_has(*ch))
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
