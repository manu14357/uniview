//! Centred and right-aligned text.
//!
//! AutoCAD puts the middle or the end of what the letters draw on the point
//! the text is aligned to. caddyrust counts the blank space beside the first
//! and the last letter, too, so texts are moved here by that space.

use std::collections::{BTreeMap, HashMap};

use caddyrust::entities::{EntityType, MText};
use caddyrust::types::Vector3;
use caddyrust::CadDocument;

use crate::fonts::{self, FontFile};
use crate::labels::label_text;
use crate::shx::Font;

const CENTER: u8 = 1;
const RIGHT: u8 = 2;
const MIDDLE: u8 = 4;
/// Text that is mirrored runs the other way.
const BACKWARD: i16 = 2;

/// Move all texts in fonts whose letters are known, once for a drawing.
pub fn align(doc: &mut CadDocument, own: &BTreeMap<String, FontFile>) {
    let styles: HashMap<String, (&Font, f64)> = doc
        .text_styles
        .iter()
        .filter_map(|style| {
            let font = &fonts::find(&style.font_file, own)?.font;
            Some((style.name.to_lowercase(), (font, positive(style.width_factor))))
        })
        .collect();
    if styles.is_empty() {
        return;
    }
    let style = |name: &str| styles.get(&name.to_lowercase()).copied();
    for entity in doc.entities_mut() {
        match entity {
            EntityType::Text(text) if text.generation_flags & BACKWARD == 0 => {
                let Some(point) = &mut text.alignment_point else { continue };
                let side = text.horizontal_alignment as u8;
                if let Some((font, _)) = style(&text.style).filter(|_| is_moved(side)) {
                    let size = text.height * positive(text.width_factor);
                    *point = along(*point, text.rotation, shift(font, &text.value, side) * size);
                }
            }
            EntityType::Insert(insert) => {
                for text in &mut insert.attributes {
                    let side = text.horizontal_alignment as u8;
                    if text.text_generation_flags & BACKWARD != 0 || !is_moved(side) {
                        continue;
                    }
                    if let Some((font, _)) = style(&text.text_style) {
                        let by = shift(font, &text.value, side) * text.height * positive(text.width_factor);
                        text.alignment_point = along(text.alignment_point, text.rotation, by);
                    }
                }
            }
            EntityType::MText(text) if text.normal == Vector3::UNIT_Z => {
                let side = (text.attachment_point as u8).saturating_sub(1) % 3;
                if let Some((font, width)) = style(&text.style).filter(|_| is_moved(side)) {
                    let by = paragraph_shift(font, text, side) * text.height * width;
                    text.insertion_point = along(text.insertion_point, text.rotation, by);
                }
            }
            _ => {}
        }
    }
}

fn is_moved(side: u8) -> bool {
    matches!(side, CENTER | RIGHT | MIDDLE)
}

fn positive(factor: f64) -> f64 {
    if factor > 0.0 { factor } else { 1.0 }
}

fn along(point: Vector3, rotation: f64, by: f64) -> Vector3 {
    let (sin, cos) = rotation.sin_cos();
    Vector3::new(point.x + by * cos, point.y + by * sin, point.z)
}

/// How far a line of text moves, in text heights.
fn shift(font: &Font, text: &str, side: u8) -> f64 {
    let text = label_text(text);
    line_shift(font, &text, side)
}

fn line_shift(font: &Font, line: &str, side: u8) -> f64 {
    let blank = |letter: Option<char>| {
        letter.and_then(|letter| font.blank_sides(letter)).unwrap_or_default()
    };
    let (before, after) = (blank(line.chars().next())[0], blank(line.chars().last())[1]);
    let by = if side == RIGHT { after } else { (after - before) / 2.0 };
    by / font.above
}

/// The lines of a paragraph text keep their places to each other, so all move
/// by what they need on average.
fn paragraph_shift(font: &Font, text: &MText, side: u8) -> f64 {
    // Codes that only set the look of the whole text have no letters.
    let plain = if text.value.contains(['\\', '{']) {
        caddyrust::entities::mtext_format::parse_mtext(&text.value, true).to_plain_text()
    } else {
        text.value.clone()
    };
    let lines = plain.lines().filter(|line| !line.trim().is_empty());
    let shifts = lines.map(|line| shift(font, line.trim_end(), side));
    let (count, sum) = shifts.fold((0.0, 0.0), |(count, sum), by| (count + 1.0, sum + by));
    sum / f64::max(count, 1.0)
}
