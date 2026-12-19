//! Values of attributes: lengths, colours, borders.

use crate::props::{Border, BorderChoice, LineStyle, Rgb, Width};
use uniview_opc::xml::{parse_num, Start};

/// A length in points. A bare number counts `per_point` to the point; numbers
/// may also carry their unit, as files of Teams and strict files do.
pub fn length(text: &str, per_point: f32) -> Option<f32> {
    let text = text.trim();
    let split = text.len().checked_sub(2).filter(|at| text.is_char_boundary(*at));
    let (number, unit) = match split.map(|at| text.split_at(at)) {
        Some((number, "pt")) => (number, 1.0),
        Some((number, "mm")) => (number, 72.0 / 25.4),
        Some((number, "cm")) => (number, 72.0 / 2.54),
        Some((number, "in")) => (number, 72.0),
        Some((number, "pc" | "pi")) => (number, 12.0),
        Some((number, "px")) => (number, 0.75),
        _ => (text, 1.0 / per_point),
    };
    // Nothing on a page is longer than 100 m.
    parse_num(number).map(|n| (n as f32 * unit).clamp(-300_000.0, 300_000.0))
}

/// Twentieths of a point.
pub fn twips(tag: &Start, name: &str) -> Option<f32> {
    length(&tag.attr(name)?, 20.0)
}

pub fn emu(tag: &Start, name: &str) -> Option<f32> {
    length(&tag.attr(name)?, 12_700.0)
}

/// `val` as a switch; an element without it means yes.
pub fn switch(tag: &Start) -> bool {
    match tag.attr("val") {
        Some(value) => uniview_opc::xml::parse_flag(&value).unwrap_or(true),
        None => true,
    }
}

pub fn hex_color(text: &str) -> Option<Rgb> {
    let text = text.trim().trim_start_matches('#');
    if text.len() == 6 && text.is_ascii() {
        let part = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).ok();
        if let (Some(r), Some(g), Some(b)) = (part(0), part(2), part(4)) {
            return Some(Rgb(r, g, b));
        }
    }
    named_color(text)
}

/// Names of `w:highlight`, VML and HTML.
pub fn named_color(name: &str) -> Option<Rgb> {
    Some(match name {
        "black" | "windowText" => Rgb(0, 0, 0),
        "blue" => Rgb(0, 0, 255),
        "cyan" | "aqua" => Rgb(0, 255, 255),
        "green" | "lime" => Rgb(0, 255, 0),
        "magenta" | "fuchsia" => Rgb(255, 0, 255),
        "red" => Rgb(255, 0, 0),
        "yellow" => Rgb(255, 255, 0),
        "white" | "window" => Rgb(255, 255, 255),
        "darkBlue" | "navy" => Rgb(0, 0, 139),
        "darkCyan" | "teal" => Rgb(0, 139, 139),
        "darkGreen" => Rgb(0, 100, 0),
        "darkMagenta" | "purple" => Rgb(139, 0, 139),
        "darkRed" | "maroon" => Rgb(139, 0, 0),
        "darkYellow" | "olive" => Rgb(128, 128, 0),
        "darkGray" | "gray" => Rgb(169, 169, 169),
        "lightGray" | "silver" => Rgb(211, 211, 211),
        "orange" => Rgb(255, 165, 0),
        "buttonFace" => Rgb(240, 240, 240),
        _ => return None,
    })
}

/// A shading: `None` is no or an automatic background.
pub fn shading(tag: &Start) -> Option<Rgb> {
    let color = |name| tag.attr(name).and_then(|text| hex_color(&text));
    let pattern = tag.attr("val").unwrap_or_default();
    let part = match &*pattern {
        "nil" => return None,
        "clear" | "" => return color("fill"),
        "solid" => 1.0,
        _ => match pattern.strip_prefix("pct").and_then(|n| n.parse::<f32>().ok()) {
            Some(percent) => percent.min(100.0) / 100.0,
            // Stripes and checks come out as their average shade.
            None if pattern.starts_with("thin") => 0.25,
            None => 0.5,
        },
    };
    let (front, back) = (color("color").unwrap_or(Rgb::BLACK), color("fill").unwrap_or(Rgb::WHITE));
    Some(mix(front, back, part))
}

/// `part` of `front` over `back`.
pub fn mix(front: Rgb, back: Rgb, part: f32) -> Rgb {
    let one = |a: u8, b: u8| (f32::from(a) * part + f32::from(b) * (1.0 - part)).round() as u8;
    Rgb(one(front.0, back.0), one(front.1, back.1), one(front.2, back.2))
}

pub fn line_style(name: &str) -> Option<LineStyle> {
    Some(match name {
        "nil" | "none" => return None,
        "thick" => LineStyle::Thick,
        "double" => LineStyle::Double,
        "dotted" => LineStyle::Dotted,
        "dashed" | "dashSmallGap" | "dash" => LineStyle::Dashed,
        "dashLong" => LineStyle::LongDash,
        "dotDash" | "dashDotStroked" => LineStyle::DotDash,
        "dotDotDash" => LineStyle::DotDotDash,
        "triple" => LineStyle::Triple,
        "wave" => LineStyle::Wave,
        "doubleWave" | "wavyDouble" => LineStyle::DoubleWave,
        _ if name.starts_with("thinThick") => LineStyle::ThinThick,
        _ if name.starts_with("thickThin") => LineStyle::ThickThin,
        _ => LineStyle::Single,
    })
}

pub fn border(tag: &Start) -> BorderChoice {
    let Some(style) = tag.attr("val").and_then(|name| line_style(&name)) else { return Some(None) };
    let width = tag.attr("sz").and_then(|text| length(&text, 8.0)).unwrap_or(0.5).clamp(0.25, 60.0);
    let space = tag.attr("space").and_then(|text| length(&text, 1.0)).unwrap_or(0.0).clamp(0.0, 60.0);
    let color = tag.attr("color").and_then(|text| hex_color(&text));
    Some(Some(Border { style, width, space, color }))
}

/// `w:tblW`, `w:tcW` and the like.
pub fn width(tag: &Start) -> Width {
    let Some(value) = tag.attr("w") else { return Width::Auto };
    if let Some(percent) = value.trim().strip_suffix('%').and_then(parse_num) {
        return Width::Part(percent as f32 / 100.0);
    }
    match tag.attr("type").as_deref() {
        Some("auto" | "nil") => Width::Auto,
        Some("pct") => parse_num(&value).map_or(Width::Auto, |n| Width::Part(n as f32 / 5000.0)),
        _ => length(&value, 20.0).map_or(Width::Auto, Width::Points),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_with_and_without_units() {
        assert_eq!(length("240", 20.0), Some(12.0));
        assert_eq!(length("1in", 20.0), Some(72.0));
        assert_eq!(length("6mm", 2.0).map(|n| (n * 100.0).round()), Some(1701.0));
        assert_eq!(length("12pt", 2.0), Some(12.0));
        assert_eq!(length("-5.5", 1.0), Some(-5.5));
        assert_eq!(length("", 1.0), None);
        assert_eq!(length("é", 1.0), None);
        assert_eq!(length("1e30", 1.0), Some(300_000.0));
    }

    #[test]
    fn colors() {
        assert_eq!(hex_color("2F5496"), Some(Rgb(0x2f, 0x54, 0x96)));
        assert_eq!(hex_color("auto"), None);
        assert_eq!(hex_color("ééé"), None);
        assert_eq!(hex_color("yellow"), Some(Rgb(255, 255, 0)));
    }
}
