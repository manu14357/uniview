//! Styles of OpenDocument: they have names, and take from each other what they
//! do not say themselves.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_opc::xml::{Reader, Start};

use crate::color::Color;
use crate::numfmt::Format;
use crate::style::{Align, Border, Dxf, Fill, Font, Horizontal, Line, Styles, Vertical, Xf, STACKED};
use crate::xlsx::styles::hex_color;

use super::formats::{is_format, Formats};
use super::places::length;

/// Points in a pixel.
const POINTS: f64 = 0.75;

/// What a style says about cells and text; `None` leaves it to its parent.
#[derive(Clone, Debug, Default)]
struct Changes {
    family: Option<Rc<str>>,
    size: Option<f32>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    underline: Option<u8>,
    color: Option<Color>,
    script: Option<i8>,
    fill: Option<Fill>,
    left: Option<Line>,
    right: Option<Line>,
    top: Option<Line>,
    bottom: Option<Line>,
    up: Option<Line>,
    down: Option<Line>,
    h: Option<Horizontal>,
    v: Option<Vertical>,
    wrap: Option<bool>,
    shrink: Option<bool>,
    indent: Option<u8>,
    rotation: Option<i16>,
    reading: Option<u8>,
    format: Option<String>,
}

impl Changes {
    /// These, and where they say nothing, those of `base`.
    fn over(self, base: &Changes) -> Changes {
        let base = base.clone();
        Changes {
            family: self.family.or(base.family),
            size: self.size.or(base.size),
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            strike: self.strike.or(base.strike),
            underline: self.underline.or(base.underline),
            color: self.color.or(base.color),
            script: self.script.or(base.script),
            fill: self.fill.or(base.fill),
            left: self.left.or(base.left),
            right: self.right.or(base.right),
            top: self.top.or(base.top),
            bottom: self.bottom.or(base.bottom),
            up: self.up.or(base.up),
            down: self.down.or(base.down),
            h: self.h.or(base.h),
            v: self.v.or(base.v),
            wrap: self.wrap.or(base.wrap),
            shrink: self.shrink.or(base.shrink),
            indent: self.indent.or(base.indent),
            rotation: self.rotation.or(base.rotation),
            reading: self.reading.or(base.reading),
            format: self.format.or(base.format),
        }
    }

    fn font(&self, base: &Font) -> Font {
        Font {
            name: self.family.clone().unwrap_or_else(|| base.name.clone()),
            size: self.size.unwrap_or(base.size),
            bold: self.bold.unwrap_or(base.bold),
            italic: self.italic.unwrap_or(base.italic),
            strike: self.strike.unwrap_or(base.strike),
            underline: self.underline.unwrap_or(base.underline),
            color: self.color.unwrap_or(base.color),
            script: self.script.unwrap_or(base.script),
        }
    }

    fn border(&self) -> Border {
        let line = |line: Option<Line>| line.unwrap_or_default();
        let (up, down) = (line(self.up), line(self.down));
        Border {
            left: line(self.left),
            right: line(self.right),
            top: line(self.top),
            bottom: line(self.bottom),
            diagonal: if up.kind != 0 { up } else { down },
            up: up.kind != 0,
            down: down.kind != 0,
            ..Border::default()
        }
    }

    fn align(&self) -> Align {
        Align {
            h: self.h.unwrap_or_default(),
            v: self.v.unwrap_or_default(),
            wrap: self.wrap.unwrap_or(false),
            shrink: self.shrink.unwrap_or(false),
            indent: self.indent.unwrap_or(0),
            rotation: self.rotation.unwrap_or(0),
            reading: self.reading.unwrap_or(0),
        }
    }
}

#[derive(Debug, Default)]
struct Style {
    parent: Option<String>,
    changes: Changes,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TableLook {
    pub hidden: bool,
    pub right_to_left: bool,
    pub tab: Color,
}

/// All styles of a document by their names.
#[derive(Debug, Default)]
pub struct Sheets {
    formats: Formats,
    fonts: HashMap<String, Rc<str>>,
    /// What cells look like when no style says anything.
    usual: Changes,
    cells: HashMap<String, Style>,
    texts: HashMap<String, Style>,
    /// Widths in pixels.
    pub columns: HashMap<String, f64>,
    /// Heights in points.
    pub rows: HashMap<String, f32>,
    pub tables: HashMap<String, TableLook>,
    /// Places in the workbook's lists, for what was used so far.
    xfs: HashMap<String, u32>,
    numbers: HashMap<String, u32>,
}

/// Styles that take from each other further than this go in a circle.
const DEEPEST: usize = 20;

impl Sheets {
    /// Read the styles of one part of the document.
    pub fn read(&mut self, text: &str) {
        let mut reader = Reader::new(text);
        reader.root();
        while let Some(part) = reader.child(1) {
            match part.name {
                "font-face-decls" => {
                    while let Some(tag) = reader.child(2) {
                        if let (Some(name), Some(family)) = (tag.attr_any("name"), tag.attr_any("font-family")) {
                            self.fonts.insert(name.into_owned(), family_name(&family));
                        }
                    }
                }
                "styles" | "automatic-styles" => {
                    while let Some(tag) = reader.child(2) {
                        match tag.name {
                            "style" | "default-style" => self.style(&tag, &mut reader),
                            name if is_format(name) => self.formats.read(&tag, &mut reader),
                            _ => {}
                        }
                    }
                }
                // The cells are read later, and are nearly all of the text.
                "body" => return,
                _ => {}
            }
        }
    }

    fn style(&mut self, tag: &Start, reader: &mut Reader) {
        let family = tag.attr_any("family").unwrap_or_default();
        let name = tag.attr_any("name").unwrap_or_default().into_owned();
        let depth = reader.depth();
        match &*family {
            "table-cell" | "text" => {
                let mut changes = Changes { format: tag.attr_any("data-style-name").map(|name| name.into_owned()), ..Changes::default() };
                while let Some(part) = reader.child(depth) {
                    self.properties(&part, &mut changes);
                }
                let style = Style { parent: tag.attr_any("parent-style-name").map(|name| name.into_owned()), changes };
                match (&*family, tag.name) {
                    ("table-cell", "default-style") => self.usual = style.changes,
                    ("table-cell", _) => drop(self.cells.insert(name, style)),
                    (_, "style") => drop(self.texts.insert(name, style)),
                    _ => {}
                }
            }
            "table-column" => {
                while let Some(part) = reader.child(depth) {
                    if let Some(width) = part.attr_any("column-width").and_then(|text| length(&text)) {
                        self.columns.insert(name.clone(), width.clamp(0.0, 4000.0));
                    }
                }
            }
            "table-row" => {
                while let Some(part) = reader.child(depth) {
                    if let Some(height) = part.attr_any("row-height").and_then(|text| length(&text)) {
                        self.rows.insert(name.clone(), (height * POINTS).clamp(0.0, 2000.0) as f32);
                    }
                }
            }
            "table" => {
                let mut look = TableLook::default();
                while let Some(part) = reader.child(depth) {
                    look.hidden |= part.attr_any("display").as_deref() == Some("false");
                    look.right_to_left |= part.attr_any("writing-mode").is_some_and(|mode| mode.starts_with("rl"));
                    if let Some(rgb) = part.attr_any("tab-color").and_then(|text| color_of(&text)) {
                        look.tab = Color::Rgb(rgb);
                    }
                }
                self.tables.insert(name, look);
            }
            _ => {}
        }
    }

    fn properties(&self, part: &Start, changes: &mut Changes) {
        // `border` stands for all sides, whatever comes after it.
        if let Some(all) = part.attr_any("border") {
            let line = Some(line(&all));
            (changes.left, changes.right, changes.top, changes.bottom) = (line, line, line, line);
        }
        let (mut slant, mut doubled) = (None, false);
        for attribute in part.attrs() {
            let value = attribute.value();
            let value = &*value;
            match attribute.name {
                "font-name" => changes.family = Some(self.fonts.get(value).cloned().unwrap_or_else(|| value.into())),
                "font-family" => changes.family = Some(family_name(value)),
                "font-size" => changes.size = length(value).map(|size| ((size * POINTS) as f32).clamp(1.0, 409.0)).or(changes.size),
                "font-weight" => changes.bold = Some(value == "bold" || value.parse::<u32>().is_ok_and(|n| n >= 600)),
                "font-style" => changes.italic = Some(matches!(value, "italic" | "oblique")),
                "text-line-through-style" => changes.strike = Some(value != "none"),
                "text-underline-style" => changes.underline = Some(u8::from(value != "none")),
                "text-underline-type" => doubled = value == "double",
                "text-position" => {
                    changes.script = Some(match value.split(' ').next().unwrap_or("") {
                        "sub" => -1,
                        shift if shift.starts_with('-') => -1,
                        "0%" | "" => 0,
                        _ => 1,
                    })
                }
                "color" => changes.color = color_of(value).map(Color::Rgb).or(changes.color),
                "use-window-font-color" if value == "true" => changes.color = Some(Color::Auto),
                "background-color" if part.name == "table-cell-properties" => {
                    changes.fill = Some(color_of(value).map_or(Fill::None, |rgb| Fill::Solid(Color::Rgb(rgb))));
                }
                "border-left" => changes.left = Some(line(value)),
                "border-right" => changes.right = Some(line(value)),
                "border-top" => changes.top = Some(line(value)),
                "border-bottom" => changes.bottom = Some(line(value)),
                "diagonal-bl-tr" => changes.up = Some(line(value)),
                "diagonal-tl-br" => changes.down = Some(line(value)),
                "vertical-align" => {
                    changes.v = match value {
                        "top" => Some(Vertical::Top),
                        "middle" => Some(Vertical::Center),
                        "bottom" | "automatic" => Some(Vertical::Bottom),
                        _ => None,
                    }
                }
                "wrap-option" => changes.wrap = Some(value == "wrap"),
                "shrink-to-fit" => changes.shrink = Some(value == "true"),
                "rotation-angle" => slant = value.trim_end_matches("deg").parse::<f64>().ok(),
                "direction" if value == "ttb" => changes.rotation = Some(STACKED),
                "writing-mode" => {
                    changes.reading = Some(match value {
                        _ if value.starts_with("rl") => 2,
                        _ if value.starts_with("lr") => 1,
                        _ => 0,
                    })
                }
                "text-align" => {
                    changes.h = Some(match value {
                        "center" => Horizontal::Center,
                        "end" | "right" => Horizontal::Right,
                        "justify" => Horizontal::Justify,
                        _ => Horizontal::Left,
                    })
                }
                // A step of the indent is ten points.
                "margin-left" => changes.indent = length(value).map(|px| (px * POINTS / 10.0).round().clamp(0.0, 250.0) as u8),
                _ => {}
            }
        }
        if doubled && changes.underline == Some(1) {
            changes.underline = Some(2);
        }
        if let Some(angle) = slant.filter(|_| changes.rotation != Some(STACKED)) {
            let angle = angle.rem_euclid(360.0).round() as i16;
            changes.rotation = Some(match angle {
                0..=90 => angle,
                270..=360 => angle - 360,
                // Upside down has no like in other spreadsheets.
                _ => 0,
            });
        }
        match part.attr_any("text-align-source").as_deref() {
            // Numbers to the right and texts to the left, whatever the alignment says.
            Some("value-type") => changes.h = Some(Horizontal::General),
            _ if part.attr_any("repeat-content").as_deref() == Some("true") => changes.h = Some(Horizontal::Fill),
            _ => {}
        }
    }

    /// A style with what its parents say.
    fn complete(&self, list: &HashMap<String, Style>, name: &str) -> Changes {
        let (mut changes, mut name) = (Changes::default(), name);
        for _ in 0..DEEPEST {
            let Some(style) = list.get(name) else { break };
            changes = changes.over(&style.changes);
            let Some(parent) = &style.parent else { break };
            name = parent;
        }
        changes
    }

    /// The number of a cell style in the workbook's list.
    pub fn xf(&mut self, name: &str, styles: &mut Styles) -> u32 {
        if let Some(&at) = self.xfs.get(name) {
            return at;
        }
        let look = self.complete(&self.cells, name).over(&self.usual);
        let usual = Font { name: "Liberation Sans".into(), size: 10.0, ..Font::default() };
        let xf = Xf {
            font: place(&mut styles.fonts, look.font(&usual)),
            fill: place(&mut styles.fills, look.fill.clone().unwrap_or_default()),
            border: place(&mut styles.borders, look.border()),
            format: self.number(look.format.as_deref(), styles),
            align: look.align(),
        };
        styles.xfs.push(xf);
        let at = styles.xfs.len() as u32 - 1;
        self.xfs.insert(name.to_string(), at);
        at
    }

    fn number(&mut self, name: Option<&str>, styles: &mut Styles) -> u32 {
        let Some(name) = name else { return styles.format(0) };
        if let Some(&at) = self.numbers.get(name) {
            return at;
        }
        let at = match self.formats.code(name) {
            Some(code) => {
                styles.formats.push(Format::new(&code));
                styles.formats.len() as u32 - 1
            }
            None => styles.format(0),
        };
        self.numbers.insert(name.to_string(), at);
        at
    }

    /// The font of a part of a text in a cell.
    pub fn font(&self, name: &str, xf: u32, styles: &mut Styles) -> u32 {
        let cell = styles.font(styles.xf(xf).font).clone();
        let font = self.complete(&self.texts, name).font(&cell);
        place(&mut styles.fonts, font)
    }

    /// What a cell style changes when a condition is met: a place in the
    /// workbook's list of partial formats.
    pub fn partial(&mut self, name: &str, styles: &mut Styles) -> u32 {
        // Conditions name styles as people see them, with spaces.
        let name = if self.cells.contains_key(name) { name.to_string() } else { name.replace(' ', "_20_") };
        let look = self.complete(&self.cells, &name);
        let format = look.format.clone().map(|format| self.number(Some(&format), styles));
        styles.dxfs.push(Dxf {
            bold: look.bold,
            italic: look.italic,
            strike: look.strike,
            underline: look.underline,
            color: look.color,
            border: look.border(),
            fill: look.fill.filter(|fill| *fill != Fill::None),
            format,
        });
        styles.dxfs.len() as u32 - 1
    }
}

/// The place of an item in a list, added when it is not among the last ones.
fn place<T: PartialEq>(list: &mut Vec<T>, item: T) -> u32 {
    let from = list.len().saturating_sub(64);
    let at = list[from..].iter().position(|other| *other == item).map(|at| at + from);
    at.unwrap_or_else(|| {
        list.push(item);
        list.len() - 1
    }) as u32
}

/// The first of the families, without its quotes.
fn family_name(text: &str) -> Rc<str> {
    text.split(',').next().unwrap_or(text).trim().trim_matches(['\'', '"']).into()
}

/// `None` for `transparent`.
pub fn color_of(text: &str) -> Option<u32> {
    if text.trim().starts_with('#') { hex_color(text) } else { None }
}

/// `0.74pt solid #000000`
fn line(text: &str) -> Line {
    let (mut width, mut kind, mut color) = (1.0, "solid", Color::Auto);
    for part in text.split_ascii_whitespace() {
        if let Some(px) = length(part) {
            width = px * POINTS;
        } else if let Some(rgb) = color_of(part) {
            color = Color::Rgb(rgb);
        } else {
            kind = part;
        }
    }
    let thick = width >= 1.5;
    let kind = match kind {
        "none" | "hidden" => 0,
        "dotted" => 4,
        "dashed" | "fine-dashed" => if thick { 8 } else { 3 },
        "dash-dot" => if thick { 10 } else { 9 },
        "dash-dot-dot" => if thick { 12 } else { 11 },
        "double" | "double-thin" => 6,
        _ if width >= 2.25 => 5,
        _ if thick => 2,
        _ if width < 0.5 => 7,
        _ => 1,
    };
    Line { kind, color: if kind == 0 { Color::Auto } else { color } }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "<office:document-styles xmlns:office='o' xmlns:style='s' xmlns:fo='f' xmlns:svg='v' xmlns:table='t' xmlns:number='n'>\
        <office:font-face-decls><style:font-face style:name='F1' svg:font-family=\"'Times New Roman'\"/></office:font-face-decls>\
        <office:styles><style:default-style style:family='table-cell'><style:text-properties style:font-name='F1' fo:font-size='12pt'/></style:default-style>\
        <style:style style:name='Default' style:family='table-cell'/>\
        <style:style style:name='Loop' style:family='table-cell' style:parent-style-name='Loop'/>\
        <style:style style:name='Good' style:family='table-cell' style:parent-style-name='Default' style:data-style-name='N2'>\
        <style:table-cell-properties fo:background-color='#00ff00' fo:border-left='2.49pt solid #ff0000' fo:border='0.06pt solid #000000' style:rotation-angle='315' fo:wrap-option='wrap' style:vertical-align='middle'/>\
        <style:paragraph-properties fo:text-align='end' fo:margin-left='0.353cm'/><style:text-properties fo:font-weight='bold' fo:color='#0000ff' style:text-underline-style='solid' style:text-underline-type='double'/></style:style>\
        <number:number-style style:name='N2'><number:number number:decimal-places='2' number:min-integer-digits='1'/></number:number-style></office:styles>\
        <office:automatic-styles><style:style style:name='ce1' style:family='table-cell' style:parent-style-name='Good'><style:text-properties fo:font-weight='normal'/></style:style>\
        <style:style style:name='T1' style:family='text'><style:text-properties fo:font-style='italic' style:text-position='super 58%'/></style:style>\
        <style:style style:name='co1' style:family='table-column'><style:table-column-properties style:column-width='1in'/></style:style>\
        <style:style style:name='ta1' style:family='table'><style:table-properties table:display='false' style:writing-mode='rl-tb' table:tab-color='#123456'/></style:style>\
        </office:automatic-styles></office:document-styles>";

    #[test]
    fn styles_take_from_their_parents() {
        let mut sheets = Sheets::default();
        sheets.read(TEXT);
        let mut styles = Styles::default();
        assert_eq!(sheets.xf("Default", &mut styles), 0);
        let (good, own) = (sheets.xf("Good", &mut styles), sheets.xf("ce1", &mut styles));
        assert_eq!(sheets.xf("Good", &mut styles), good);
        let look = styles.look(good, std::iter::empty());
        assert_eq!((&*look.font.name, look.font.size, look.font.bold, look.font.underline), ("Times New Roman", 12.0, true, 2));
        assert_eq!((look.align.h, look.align.v, look.align.rotation, look.align.indent, look.align.wrap), (Horizontal::Right, Vertical::Center, -45, 1, true));
        assert_eq!((look.border.left.kind, look.border.right.kind), (5, 7));
        assert_eq!(look.fill, Fill::Solid(Color::Rgb(0x00FF00)));
        assert_eq!(styles.formats[look.format as usize].number(1.0, false).text, "1.00");
        let own = styles.look(own, std::iter::empty());
        assert_eq!((own.font.bold, own.font.color), (false, Color::Rgb(0x0000FF)));
        let part = sheets.font("T1", good, &mut styles);
        assert_eq!((styles.font(part).italic, styles.font(part).bold, styles.font(part).script), (true, true, 1));
        sheets.xf("Loop", &mut styles);
    }

    #[test]
    fn sizes_and_tables() {
        let mut sheets = Sheets::default();
        sheets.read(TEXT);
        assert_eq!(sheets.columns["co1"], 96.0);
        let table = sheets.tables["ta1"];
        assert_eq!((table.hidden, table.right_to_left, table.tab), (true, true, Color::Rgb(0x123456)));
    }
}
