//! As much of CSS as tables that are saved for Excel use.

use std::collections::HashMap;

use crate::color::Color;
use crate::style::{Align, Border, Fill, Font, Horizontal, Line, Vertical};

/// The rules of a page for an element, a class, or both: `td`, `.xl65`, `td.xl65`.
#[derive(Debug, Default)]
pub struct Rules(HashMap<String, String>);

impl Rules {
    /// Read the inside of an element `style`.
    pub fn read(&mut self, text: &str) {
        let text = without_comments(text);
        let mut rest = text.as_str();
        while let Some((selectors, after)) = rest.split_once('{') {
            let (inside, after) = after.split_once('}').unwrap_or((after, ""));
            rest = after;
            if selectors.trim_start().starts_with('@') {
                // Rules for paper or narrow screens have rules inside of them.
                rest = if inside.contains('{') { rest.split_once('}').map_or("", |(_, rest)| rest) } else { rest };
                continue;
            }
            for selector in selectors.split(',') {
                let mut parts = selector.split_ascii_whitespace().rev();
                let Some(last) = parts.next() else { continue };
                // Only where the elements around do not matter.
                let anywhere = parts.all(|part| matches!(part.to_ascii_lowercase().as_str(), "table" | "tr" | "tbody" | "thead" | "body" | "html" | ">"));
                if anywhere && !last.contains([':', '#', '[', '>', '+', '*']) {
                    let kept = self.0.entry(last.to_ascii_lowercase()).or_default();
                    kept.push_str(inside);
                    kept.push(';');
                }
            }
        }
    }

    /// The declarations for an element with these classes, the weakest first.
    pub fn add(&self, name: &str, classes: &str, to: &mut String) {
        let mut put = |selector: &str| to.push_str(self.0.get(selector).map_or("", String::as_str));
        put(name);
        for class in classes.to_ascii_lowercase().split_ascii_whitespace() {
            put(&format!(".{class}"));
            put(&format!("{name}.{class}"));
        }
    }
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, rest)| rest);
    }
    out.push_str(rest);
    // The whole is often in a comment for browsers that know no styles.
    out.replace("<!--", "").replace("-->", "")
}

/// How an element looks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub font: Font,
    pub fill: Fill,
    pub border: Border,
    pub align: Align,
    /// A number format as `mso-number-format` has it, without its escapes.
    pub format: Option<String>,
    pub hidden: bool,
    /// In pixels.
    pub width: Option<f64>,
    pub height: Option<f64>,
}

impl Look {
    /// What the elements inside of this one take over.
    pub fn inherited(&self) -> Look {
        let align = Align { h: self.align.h, v: self.align.v, wrap: self.align.wrap, ..Align::default() };
        Look { font: self.font.clone(), fill: self.fill.clone(), align, ..Look::default() }
    }

    pub fn apply(&mut self, declarations: &str) {
        for declaration in split(declarations, ';') {
            if let Some((name, value)) = declaration.split_once(':') {
                let value = value.trim().trim_end_matches("!important").trim_end();
                self.set(&name.trim().to_ascii_lowercase(), value);
            }
        }
    }

    fn set(&mut self, name: &str, value: &str) {
        let word = value.to_ascii_lowercase();
        match name {
            "color" => self.font.color = color(&word).unwrap_or(self.font.color),
            "background" | "background-color" => {
                let found = split(&word, ' ').find_map(color);
                match found {
                    Some(Color::Auto) | None if word == "transparent" || word == "none" || word == "auto" => self.fill = Fill::None,
                    Some(color) if color != Color::Auto => self.fill = Fill::Solid(color),
                    _ => {}
                }
            }
            "font" => {
                let mut parts = word.split_ascii_whitespace();
                for part in parts.by_ref() {
                    self.set("font-weight", part);
                    self.set("font-style", part);
                    if let Some(size) = length(part.split('/').next().unwrap_or(part)) {
                        self.size(size);
                        break;
                    }
                }
                let family = value.len() - parts.map(|part| part.len() + 1).sum::<usize>().min(value.len());
                if let Some(family) = value.get(family..).filter(|family| !family.trim().is_empty()) {
                    self.set("font-family", family);
                }
            }
            "font-size" => self.size(length(&word).unwrap_or(0.0)),
            "font-weight" => match word.as_str() {
                "bold" | "bolder" => self.font.bold = true,
                "normal" => self.font.bold = false,
                number => self.font.bold = number.parse::<u32>().map_or(self.font.bold, |n| n >= 600),
            },
            "font-style" => match word.as_str() {
                "italic" | "oblique" => self.font.italic = true,
                "normal" => self.font.italic = false,
                _ => {}
            },
            "font-family" => {
                let family = value.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']);
                if !family.is_empty() {
                    self.font.name = family.into();
                }
            }
            "text-decoration" | "text-decoration-line" => {
                self.font.underline = u8::from(word.contains("underline"));
                self.font.strike = word.contains("line-through");
            }
            "text-underline-style" if word == "double" => self.font.underline = 2,
            "text-align" => self.align.h = horizontal(&word).unwrap_or(self.align.h),
            "vertical-align" => match word.as_str() {
                "sub" => self.font.script = -1,
                "super" => self.font.script = 1,
                word => self.align.v = vertical(word).unwrap_or(self.align.v),
            },
            "white-space" => self.align.wrap = matches!(word.as_str(), "normal" | "pre-wrap" | "pre-line"),
            "mso-rotate" => self.align.rotation = word.parse::<i16>().unwrap_or(0).clamp(-90, 90),
            "mso-char-indent-count" => self.align.indent = word.parse().unwrap_or(0),
            "mso-number-format" => self.format = Some(number_format(value)),
            "display" => self.hidden = word == "none",
            "width" => self.width = length(&word),
            "height" => self.height = length(&word),
            "border" => {
                let line = line(&word);
                self.border = Border { left: line, right: line, top: line, bottom: line, ..Border::default() };
            }
            "border-left" => self.border.left = line(&word),
            "border-right" => self.border.right = line(&word),
            "border-top" => self.border.top = line(&word),
            "border-bottom" => self.border.bottom = line(&word),
            _ => {}
        }
    }

    /// `size` in pixels.
    fn size(&mut self, size: f64) {
        let points = size * 0.75;
        if (1.0..=409.0).contains(&points) {
            self.font.size = points as f32;
        }
    }
}

pub fn horizontal(word: &str) -> Option<Horizontal> {
    Some(match word.to_ascii_lowercase().as_str() {
        "left" | "start" => Horizontal::Left,
        "right" | "end" => Horizontal::Right,
        "center" | "middle" => Horizontal::Center,
        "justify" => Horizontal::Justify,
        "general" => Horizontal::General,
        _ => return None,
    })
}

pub fn vertical(word: &str) -> Option<Vertical> {
    Some(match word.to_ascii_lowercase().as_str() {
        "top" => Vertical::Top,
        "middle" | "center" => Vertical::Center,
        "bottom" => Vertical::Bottom,
        _ => return None,
    })
}

/// The parts between separators that are not in quotes, brackets or escaped.
fn split(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let (mut quote, mut depth, mut escaped) = (None, 0u32, false);
        for (at, c) in text.char_indices() {
            if std::mem::take(&mut escaped) {
                continue;
            }
            match (c, quote) {
                ('\\', _) => escaped = true,
                (c, Some(open)) if c == open => quote = None,
                (_, Some(_)) => {}
                ('"' | '\'', None) => quote = Some(c),
                ('(', None) => depth += 1,
                (')', None) => depth = depth.saturating_sub(1),
                (c, None) if c == separator && depth == 0 => {
                    rest = Some(&text[at + c.len_utf8()..]);
                    return Some(&text[..at]);
                }
                _ => {}
            }
        }
        rest = None;
        Some(text)
    })
}

/// A length in pixels; parts of something else, such as `50%`, are unknown.
pub fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let digits = text.bytes().take_while(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+')).count();
    let number: f64 = text[..digits].parse().ok()?;
    let unit = match text[digits..].trim() {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    };
    Some(number * unit).filter(|n| (0.0..=100_000.0).contains(n))
}

/// One side of a border: `.5pt solid windowtext`.
fn line(text: &str) -> Line {
    let (mut width, mut style, mut found) = (2.0, "none", Color::Auto);
    for part in split(text, ' ').filter(|part| !part.is_empty()) {
        match part {
            "thin" => width = 1.0,
            "medium" => width = 2.0,
            "thick" => width = 3.0,
            "none" | "hidden" | "solid" | "dashed" | "dotted" | "double" | "hairline" | "groove" | "ridge" | "inset" | "outset"
            | "dot-dash" | "dot-dot-dash" | "dot-dash-slanted" => style = part,
            _ => match length(part) {
                Some(length) => width = length,
                None => found = color(part).unwrap_or(found),
            },
        }
    }
    let heavy = width >= 4.0 / 3.0 - 0.01;
    let kind = match style {
        "none" | "hidden" => 0,
        _ if width == 0.0 => 0,
        "hairline" => 7,
        "dashed" => if heavy { 8 } else { 3 },
        "dotted" => 4,
        "double" => 6,
        "dot-dash" => if heavy { 10 } else { 9 },
        "dot-dot-dash" => if heavy { 12 } else { 11 },
        "dot-dash-slanted" => 13,
        _ if width >= 2.0 - 0.01 && text.contains("pt") || width >= 3.0 => 5,
        _ => if heavy { 2 } else { 1 },
    };
    Line { kind, color: if kind == 0 { Color::Auto } else { found } }
}

/// The names of colours that tables use; the others are rare.
const NAMES: [(&str, u32); 40] = [
    ("black", 0x000000), ("silver", 0xC0C0C0), ("gray", 0x808080), ("grey", 0x808080), ("white", 0xFFFFFF), ("maroon", 0x800000),
    ("red", 0xFF0000), ("purple", 0x800080), ("fuchsia", 0xFF00FF), ("magenta", 0xFF00FF), ("green", 0x008000), ("lime", 0x00FF00),
    ("olive", 0x808000), ("yellow", 0xFFFF00), ("navy", 0x000080), ("blue", 0x0000FF), ("teal", 0x008080), ("aqua", 0x00FFFF),
    ("cyan", 0x00FFFF), ("orange", 0xFFA500), ("gold", 0xFFD700), ("pink", 0xFFC0CB), ("brown", 0xA52A2A), ("beige", 0xF5F5DC),
    ("ivory", 0xFFFFF0), ("lightgray", 0xD3D3D3), ("lightgrey", 0xD3D3D3), ("darkgray", 0xA9A9A9), ("darkgrey", 0xA9A9A9),
    ("gainsboro", 0xDCDCDC), ("whitesmoke", 0xF5F5F5), ("lightblue", 0xADD8E6), ("skyblue", 0x87CEEB), ("steelblue", 0x4682B4),
    ("darkblue", 0x00008B), ("lightgreen", 0x90EE90), ("darkgreen", 0x006400), ("darkred", 0x8B0000), ("lightyellow", 0xFFFFE0),
    ("khaki", 0xF0E68C),
];

/// A colour in small letters; `Auto` for that of the window.
pub fn color(text: &str) -> Option<Color> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        let n = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            3 => Some(Color::Rgb((n >> 8) * 0x110000 | (n >> 4 & 15) * 0x1100 | (n & 15) * 0x11)),
            6 => Some(Color::Rgb(n)),
            _ => None,
        };
    }
    if let Some(inside) = text.strip_prefix("rgb").and_then(|text| text.split_once('(')).map(|(_, inside)| inside) {
        let mut parts = inside.split([',', ' ', '/', ')']).filter_map(|part| part.trim().parse::<f64>().ok());
        let (r, g, b, a) = (parts.next()?, parts.next()?, parts.next()?, parts.next());
        return Some(if a == Some(0.0) { Color::Auto } else { Color::Rgb(crate::color::from_parts([r, g, b])) });
    }
    if text == "windowtext" || text == "window" {
        return Some(Color::Auto);
    }
    NAMES.iter().find(|(name, _)| *name == text).map(|(_, rgb)| Color::Rgb(*rgb))
}

/// The format in `"\#\,\#\#0\.00"`; `\0022` stands for a quote.
fn number_format(value: &str) -> String {
    let inside = value.strip_prefix('"').map_or(value, |value| value.strip_suffix('"').unwrap_or(value));
    let mut out = String::with_capacity(inside.len());
    let mut rest = inside;
    while let Some((before, after)) = rest.split_once('\\') {
        out.push_str(before);
        let code = after.get(..4).filter(|hex| hex.starts_with("00")).and_then(|hex| u32::from_str_radix(hex, 16).ok());
        match code.and_then(char::from_u32) {
            Some(c) => {
                out.push(c);
                rest = &after[4..];
            }
            None => {
                let mut chars = after.chars();
                out.extend(chars.next());
                rest = chars.as_str();
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_for_elements_and_classes() {
        let mut rules = Rules::default();
        rules.read("<!-- /* x { */ td {color:red} .A, TD.b {color:blue} @media print { td {color:lime} } table td {font-weight:700} div td {color:lime} a:hover{x:y} -->");
        let mut all = String::new();
        rules.add("td", "a B", &mut all);
        assert_eq!(all, "color:red;font-weight:700;color:blue;color:blue;");
    }

    #[test]
    fn declarations() {
        let mut look = Look::default();
        look.apply("color:#F00;background:rgb(1, 2, 3);font:italic bold 12pt 'Times New Roman', serif;text-align:right;vertical-align:middle;border:.5pt solid windowtext;border-left:none;white-space:normal;width:48pt");
        assert_eq!((look.font.color, look.fill.clone()), (Color::Rgb(0xFF0000), Fill::Solid(Color::Rgb(0x010203))));
        assert_eq!((&*look.font.name, look.font.size, look.font.bold, look.font.italic), ("Times New Roman", 12.0, true, true));
        assert_eq!((look.align.h, look.align.v, look.align.wrap), (Horizontal::Right, Vertical::Center, true));
        assert_eq!((look.border.top.kind, look.border.left.kind, look.width), (1, 0, Some(64.0)));
        look.apply("background-color:transparent;border:2px dashed red");
        assert_eq!((look.fill.clone(), look.border.left), (Fill::None, Line { kind: 8, color: Color::Rgb(0xFF0000) }));
    }

    #[test]
    fn formats_of_numbers() {
        let format = |text: &str| {
            let mut look = Look::default();
            look.apply(&format!("mso-number-format:{text};color:red"));
            assert_eq!(look.font.color, Color::Rgb(0xFF0000), "{text}");
            look.format.unwrap()
        };
        assert_eq!(format(r#""\@""#), "@");
        assert_eq!(format(r#""\#\,\#\#0\.00""#), "#,##0.00");
        assert_eq!(format(r#""0\.0\0022 kg\0022\;\[Red\]0""#), "0.0\" kg\";[Red]0");
        assert_eq!(format("Percent"), "Percent");
    }

    #[test]
    fn lengths_and_colours() {
        assert_eq!(["10", "10px", "7.5pt", "1in", "50%", "", "auto"].map(length), [Some(10.0), Some(10.0), Some(10.0), Some(96.0), None, None, None]);
        assert_eq!(["#abc", "navy", "rgba(0,0,0,0)", "nothing", "#12"].map(color), [Some(Color::Rgb(0xAABBCC)), Some(Color::Rgb(0x80)), Some(Color::Auto), None, None]);
    }
}
