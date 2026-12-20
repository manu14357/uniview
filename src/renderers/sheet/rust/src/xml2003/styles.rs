//! The styles of a workbook of Excel 2003 in XML.

use std::collections::HashMap;

use uniview_opc::xml::{Event, Reader, Start};

use crate::color::Color;
use crate::style::{Align, Border, Fill, Font, Horizontal, Line, Styles, Vertical, PATTERNS, STACKED};
use crate::tags::flag;

/// Names of fill patterns here, and those in `.xlsx`.
const PATTERN_NAMES: [(&str, &str); 18] = [
    ("Solid", "solid"),
    ("Gray75", "darkGray"),
    ("Gray50", "mediumGray"),
    ("Gray25", "lightGray"),
    ("Gray125", "gray125"),
    ("Gray0625", "gray0625"),
    ("HorzStripe", "darkHorizontal"),
    ("VertStripe", "darkVertical"),
    ("ReverseDiagStripe", "darkDown"),
    ("DiagStripe", "darkUp"),
    ("DiagCross", "darkGrid"),
    ("ThickDiagCross", "darkTrellis"),
    ("ThinHorzStripe", "lightHorizontal"),
    ("ThinVertStripe", "lightVertical"),
    ("ThinReverseDiagStripe", "lightDown"),
    ("ThinDiagStripe", "lightUp"),
    ("ThinHorzCross", "lightGrid"),
    ("ThinDiagCross", "lightTrellis"),
];

#[derive(Clone, Default)]
struct Style {
    font: Font,
    fill: Fill,
    border: Border,
    align: Align,
    format: Option<String>,
}

/// Read the element `Styles`: numbers in the workbook's list by their name.
pub fn read(text: &str, styles: &mut Styles) -> HashMap<String, u32> {
    let mut reader = Reader::new(text);
    let mut known = HashMap::new();
    let mut all: HashMap<String, Style> = HashMap::new();
    let (mut style, mut id) = (Style::default(), String::new());
    reader.root();
    while let Some(event) = reader.next_event() {
        match event {
            Event::Start(tag) if tag.name == "Style" => {
                id = tag.attr_any("ID").unwrap_or_default().into_owned();
                let parent = tag.attr_any("Parent");
                style = all.get(parent.as_deref().unwrap_or("Default")).cloned().unwrap_or_else(|| Style {
                    font: Font { name: "Arial".into(), size: 10.0, ..Font::default() },
                    ..Style::default()
                });
            }
            Event::Start(tag) => style.read(&tag),
            Event::End { name: "Style", .. } => {
                let format = styles.format_of(style.format.as_deref().map_or("General", named_format));
                let xf = styles.add(style.font.clone(), style.fill.clone(), style.border, format, style.align);
                all.insert(id.clone(), style.clone());
                known.insert(std::mem::take(&mut id), xf);
            }
            _ => {}
        }
    }
    if let Some(&usual) = known.get("Default") {
        // Cells without a style look like the first format, and columns are as
        // wide as the first font asks for.
        let first = styles.xfs[usual as usize];
        styles.xfs.insert(0, first);
        known.values_mut().for_each(|xf| *xf += 1);
        styles.fonts.swap(0, first.font as usize);
        for xf in &mut styles.xfs {
            xf.font = match xf.font {
                0 => first.font,
                n if n == first.font => 0,
                n => n,
            };
        }
    }
    known
}

impl Style {
    fn read(&mut self, tag: &Start) {
        match tag.name {
            "Alignment" => self.align = align(tag),
            "Borders" => self.border = Border::default(),
            "Border" => {
                let line = Line { kind: line_kind(tag), color: color_of(tag, "Color") };
                let border = &mut self.border;
                match tag.attr_any("Position").as_deref().unwrap_or("") {
                    "Left" => border.left = line,
                    "Right" => border.right = line,
                    "Top" => border.top = line,
                    "Bottom" => border.bottom = line,
                    "DiagonalLeft" => (border.diagonal, border.down) = (line, true),
                    "DiagonalRight" => (border.diagonal, border.up) = (line, true),
                    _ => {}
                }
            }
            "Font" => font(tag, &mut self.font),
            "Interior" => {
                let name = tag.attr_any("Pattern").unwrap_or_default();
                let name = PATTERN_NAMES.iter().find(|(here, _)| *here == name).map_or("none", |(_, name)| name);
                let kind = PATTERNS.iter().position(|known| *known == name).unwrap_or(0) as u8;
                let (front, back) = (color_of(tag, "PatternColor"), color_of(tag, "Color"));
                self.fill = if kind == 1 { Fill::Solid(back) } else { Fill::pattern(kind, front, back) };
            }
            "NumberFormat" => self.format = tag.attr_any("Format").map(|code| code.into_owned()),
            _ => {}
        }
    }
}

/// An attribute that says yes or no.
fn is(tag: &Start, name: &str) -> Option<bool> {
    tag.attr_any(name).map(|value| flag(value.as_bytes()))
}

fn number(tag: &Start, name: &str) -> Option<f64> {
    tag.attr_any(name)?.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `#RRGGBB`.
pub fn color_of(tag: &Start, name: &str) -> Color {
    let value = tag.attr_any(name).unwrap_or_default();
    let hex = value.strip_prefix('#').filter(|hex| hex.len() == 6).and_then(|hex| u32::from_str_radix(hex, 16).ok());
    hex.map_or(Color::Auto, Color::Rgb)
}

fn align(tag: &Start) -> Align {
    let h = tag.attr_any("Horizontal").unwrap_or_default();
    Align {
        h: match &*h {
            "CenterAcrossSelection" => Horizontal::CenterContinuous,
            "JustifyDistributed" => Horizontal::Distributed,
            name => Horizontal::from_name(&name.to_ascii_lowercase()),
        },
        v: Vertical::from_name(&tag.attr_any("Vertical").unwrap_or_default().to_ascii_lowercase()),
        wrap: is(tag, "WrapText") == Some(true),
        shrink: is(tag, "ShrinkToFit") == Some(true),
        indent: number(tag, "Indent").unwrap_or(0.0).clamp(0.0, 250.0) as u8,
        rotation: match is(tag, "VerticalText") {
            Some(true) => STACKED,
            _ => number(tag, "Rotate").unwrap_or(0.0).clamp(-90.0, 90.0) as i16,
        },
        reading: match tag.attr_any("ReadingOrder").as_deref() {
            Some("LeftToRight") => 1,
            Some("RightToLeft") => 2,
            _ => 0,
        },
    }
}

/// The line of a border, as a place in [`crate::style::LINES`].
fn line_kind(tag: &Start) -> u8 {
    let weight = number(tag, "Weight").unwrap_or(0.0);
    let thin = weight < 2.0;
    match tag.attr_any("LineStyle").as_deref().unwrap_or("") {
        "Continuous" if weight < 1.0 => 7,
        "Continuous" if thin => 1,
        "Continuous" if weight < 3.0 => 2,
        "Continuous" => 5,
        "Dash" => if thin { 3 } else { 8 },
        "Dot" => 4,
        "DashDot" => if thin { 9 } else { 10 },
        "DashDotDot" => if thin { 11 } else { 12 },
        "SlantDashDot" => 13,
        "Double" => 6,
        _ => 0,
    }
}

fn font(tag: &Start, font: &mut Font) {
    if let Some(name) = tag.attr_any("FontName") {
        font.name = (&*name).into();
    }
    font.size = number(tag, "Size").filter(|n| (1.0..=409.0).contains(n)).map_or(font.size, |n| n as f32);
    font.bold = is(tag, "Bold").unwrap_or(font.bold);
    font.italic = is(tag, "Italic").unwrap_or(font.italic);
    font.strike = is(tag, "StrikeThrough").unwrap_or(font.strike);
    if tag.attr_any("Color").is_some() {
        font.color = color_of(tag, "Color");
    }
    font.underline = match tag.attr_any("Underline").as_deref() {
        Some("Single") => 1,
        Some("Double") => 2,
        Some("SingleAccounting") => 3,
        Some("DoubleAccounting") => 4,
        Some(_) => 0,
        None => font.underline,
    };
    font.script = match tag.attr_any("VerticalAlign").as_deref() {
        Some("Superscript") => 1,
        Some("Subscript") => -1,
        Some(_) => 0,
        None => font.script,
    };
}

/// Formats that have a name in this kind of file.
pub fn named_format(code: &str) -> &str {
    match code {
        "General Number" => "General",
        "General Date" => "m/d/yyyy h:mm",
        "Long Date" | "Medium Date" => "d-mmm-yy",
        "Short Date" => "m/d/yyyy",
        "Long Time" => "h:mm:ss AM/PM",
        "Medium Time" => "h:mm AM/PM",
        "Short Time" => "h:mm",
        "Currency" => "$#,##0.00_);[Red]($#,##0.00)",
        "Euro Currency" => "[$€-2] #,##0.00_);[Red]([$€-2] #,##0.00)",
        "Fixed" => "0.00",
        "Standard" => "#,##0.00",
        "Percent" => "0.00%",
        "Scientific" => "0.00E+00",
        "Yes/No" => "\"Yes\";\"Yes\";\"No\"",
        "True/False" => "\"True\";\"True\";\"False\"",
        "On/Off" => "\"On\";\"On\";\"Off\"",
        code => code,
    }
}
