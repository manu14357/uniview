//! How cells look: fonts, fills, borders, alignment, and the partial formats
//! that tables and conditional formatting lay over them.

use std::collections::HashMap;
use std::rc::Rc;

use crate::color::{Color, Colors};
use crate::json::Json;
use crate::numfmt::{builtin, Format};
use crate::table::TableStyle;

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub name: Rc<str>,
    /// In points.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// 0 none, 1 single, 2 double, 3 and 4 the same for accounting.
    pub underline: u8,
    pub color: Color,
    /// 1 superscript, -1 subscript.
    pub script: i8,
}

impl Default for Font {
    fn default() -> Self {
        Font {
            name: "Calibri".into(),
            size: 11.0,
            bold: false,
            italic: false,
            strike: false,
            underline: 0,
            color: Color::Auto,
            script: 0,
        }
    }
}

/// The colour runs from the first stop to the last one.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// From the edges to an inner rectangle instead of along a line.
    pub path: bool,
    pub degree: f64,
    /// The inner rectangle as parts of the cell: left, right, top, bottom.
    pub inner: [f64; 4],
    pub stops: Vec<(f64, Color)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Fill {
    #[default]
    None,
    Solid(Color),
    /// `kind` as in `.xls`: 2 medium grey to 18 grey 6.25 %.
    Pattern { kind: u8, fg: Color, bg: Color },
    Gradient(Rc<Gradient>),
}

impl Fill {
    pub fn pattern(kind: u8, fg: Color, bg: Color) -> Fill {
        match kind {
            0 => Fill::None,
            1 => Fill::Solid(fg),
            2..=18 => Fill::Pattern { kind, fg, bg },
            _ => Fill::None,
        }
    }
}

/// Names of fill patterns in `.xlsx`, by their number in `.xls`.
pub const PATTERNS: [&str; 19] = [
    "none", "solid", "mediumGray", "darkGray", "lightGray", "darkHorizontal", "darkVertical", "darkDown", "darkUp", "darkGrid",
    "darkTrellis", "lightHorizontal", "lightVertical", "lightDown", "lightUp", "lightGrid", "lightTrellis", "gray125", "gray0625",
];

/// Names of border lines in `.xlsx`, by their number in `.xls`.
pub const LINES: [&str; 14] = [
    "none", "thin", "medium", "dashed", "dotted", "thick", "double", "hair", "mediumDashed", "dashDot", "mediumDashDot",
    "dashDotDot", "mediumDashDotDot", "slantDashDot",
];

/// One side of a border; `kind` is a place in [`LINES`], 0 for no line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line {
    pub kind: u8,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Border {
    pub left: Line,
    pub right: Line,
    pub top: Line,
    pub bottom: Line,
    pub diagonal: Line,
    /// The diagonal goes from bottom left to top right, and the other way.
    pub up: bool,
    pub down: bool,
    /// Between the cells of a range; only in tables.
    pub vertical: Line,
    pub horizontal: Line,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Horizontal {
    #[default]
    General,
    Left,
    Center,
    Right,
    Fill,
    Justify,
    /// Centred over the empty cells to the right.
    CenterContinuous,
    Distributed,
}

impl Horizontal {
    pub fn from_number(n: u8) -> Horizontal {
        use Horizontal::*;
        [General, Left, Center, Right, Fill, Justify, CenterContinuous, Distributed].get(n as usize).copied().unwrap_or_default()
    }

    pub fn from_name(name: &str) -> Horizontal {
        let names = ["general", "left", "center", "right", "fill", "justify", "centerContinuous", "distributed"];
        Self::from_number(names.iter().position(|n| *n == name).unwrap_or(0) as u8)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Vertical {
    Top,
    Center,
    #[default]
    Bottom,
    Justify,
    Distributed,
}

impl Vertical {
    pub fn from_number(n: u8) -> Vertical {
        use Vertical::*;
        [Top, Center, Bottom, Justify, Distributed].get(n as usize).copied().unwrap_or_default()
    }

    pub fn from_name(name: &str) -> Vertical {
        let names = ["top", "center", "bottom", "justify", "distributed"];
        Self::from_number(names.iter().position(|n| *n == name).unwrap_or(2) as u8)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Align {
    pub h: Horizontal,
    pub v: Vertical,
    pub wrap: bool,
    pub shrink: bool,
    pub indent: u8,
    /// Degrees upwards, -90 to 90; [`STACKED`] for letters below each other.
    pub rotation: i16,
    /// 1 left to right, 2 right to left, 0 as the text needs.
    pub reading: u8,
}

pub const STACKED: i16 = 255;

impl Align {
    /// The rotation as files store it: 0 to 90 up, 91 to 180 down.
    pub fn rotation_from_file(n: i64) -> i16 {
        match n {
            0..=90 => n as i16,
            91..=180 => 90 - n as i16,
            255 => STACKED,
            -90..=-1 => n as i16,
            _ => 0,
        }
    }
}

/// The format of a cell: places in the lists of [`Styles`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Xf {
    pub font: u32,
    pub fill: u32,
    pub border: u32,
    pub format: u32,
    pub align: Align,
}

/// The place of an item in a list, added when it is not among the last ones.
pub fn place<T: PartialEq>(list: &mut Vec<T>, item: T) -> u32 {
    let from = list.len().saturating_sub(64);
    let at = list[from..].iter().position(|other| *other == item).map(|at| at + from);
    at.unwrap_or_else(|| {
        list.push(item);
        list.len() - 1
    }) as u32
}

/// What a table style or a conditional format changes; `None` leaves it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dxf {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub strike: Option<bool>,
    pub underline: Option<u8>,
    pub color: Option<Color>,
    pub fill: Option<Fill>,
    pub border: Border,
    pub format: Option<u32>,
}

#[derive(Debug, Default)]
pub struct Styles {
    pub colors: Colors,
    pub fonts: Vec<Font>,
    pub fills: Vec<Fill>,
    pub borders: Vec<Border>,
    pub formats: Vec<Format>,
    /// Where each format number of the file is in `formats`.
    format_ids: HashMap<u32, u32>,
    format_codes: HashMap<String, u32>,
    pub xfs: Vec<Xf>,
    pub dxfs: Vec<Dxf>,
    pub table_styles: HashMap<String, TableStyle>,
    pub default_table_style: String,
}

impl Styles {
    /// The least a workbook has: one font, no fill, no border, one format.
    pub fn basic() -> Styles {
        let mut styles = Styles::default();
        styles.complete();
        styles
    }

    /// Fill what a damaged or sparse file left out, so that 0 is always a place.
    pub fn complete(&mut self) {
        if self.fonts.is_empty() {
            self.fonts.push(Font::default());
        }
        if self.fills.is_empty() {
            self.fills.push(Fill::None);
        }
        if self.borders.is_empty() {
            self.borders.push(Border::default());
        }
        if self.xfs.is_empty() {
            let format = self.format(0);
            self.xfs.push(Xf { format, ..Xf::default() });
        }
        if self.formats.is_empty() {
            self.formats.push(Format::new("General"));
        }
    }

    /// A number format of the file itself.
    pub fn define_format(&mut self, id: u32, code: &str) {
        self.formats.push(Format::new(code));
        self.format_ids.insert(id, self.formats.len() as u32 - 1);
    }

    /// The place in `formats` of a format that is given by its code.
    pub fn format_of(&mut self, code: &str) -> u32 {
        if let Some(&at) = self.format_codes.get(code) {
            return at;
        }
        self.formats.push(Format::new(code));
        let at = self.formats.len() as u32 - 1;
        self.format_codes.insert(code.to_string(), at);
        at
    }

    /// Add the format of a cell, and those of its parts that are new.
    pub fn add(&mut self, font: Font, fill: Fill, border: Border, format: u32, align: Align) -> u32 {
        let (font, fill, border) = (place(&mut self.fonts, font), place(&mut self.fills, fill), place(&mut self.borders, border));
        self.xfs.push(Xf { font, fill, border, format, align });
        self.xfs.len() as u32 - 1
    }

    /// The place in `formats` of a format number.
    pub fn format(&mut self, id: u32) -> u32 {
        if let Some(&at) = self.format_ids.get(&id) {
            return at;
        }
        let code = builtin(id).unwrap_or("General");
        self.define_format(id, code);
        self.formats.len() as u32 - 1
    }

    /// The code that the file itself gives to a format number.
    pub fn code(&self, id: u32) -> Option<&str> {
        self.formats.get(*self.format_ids.get(&id)? as usize).map(|format| &*format.code)
    }

    pub fn xf(&self, at: u32) -> Xf {
        self.xfs.get(at as usize).or(self.xfs.first()).copied().unwrap_or_default()
    }

    pub fn font(&self, at: u32) -> &Font {
        self.fonts.get(at as usize).unwrap_or(&self.fonts[0])
    }

    /// The font of the Normal style, whose digits column widths are counted in.
    pub fn default_font(&self) -> &Font {
        self.font(self.xfs.first().map_or(0, |xf| xf.font))
    }

    /// A cell format with the changes of `over` laid on it, the last one on top.
    pub fn look<'a>(&self, xf: u32, over: impl Iterator<Item = &'a Dxf>) -> Look {
        let xf = self.xf(xf);
        let mut look = Look {
            font: self.font(xf.font).clone(),
            fill: self.fills.get(xf.fill as usize).cloned().unwrap_or_default(),
            border: self.borders.get(xf.border as usize).copied().unwrap_or_default(),
            format: xf.format,
            align: xf.align,
        };
        for dxf in over {
            look.apply(dxf);
        }
        look
    }
}

/// The complete look of a cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub font: Font,
    pub fill: Fill,
    pub border: Border,
    pub format: u32,
    pub align: Align,
}

impl Look {
    pub fn apply(&mut self, dxf: &Dxf) {
        let font = &mut self.font;
        font.bold = dxf.bold.unwrap_or(font.bold);
        font.italic = dxf.italic.unwrap_or(font.italic);
        font.strike = dxf.strike.unwrap_or(font.strike);
        font.underline = dxf.underline.unwrap_or(font.underline);
        font.color = dxf.color.unwrap_or(font.color);
        if let Some(fill) = &dxf.fill {
            self.fill = fill.clone();
        }
        let own = &mut self.border;
        let sides = [
            (&mut own.left, dxf.border.left),
            (&mut own.right, dxf.border.right),
            (&mut own.top, dxf.border.top),
            (&mut own.bottom, dxf.border.bottom),
        ];
        for (side, line) in sides {
            if line.kind != 0 {
                *side = line;
            }
        }
        self.format = dxf.format.unwrap_or(self.format);
    }

    /// An empty cell of this look is still drawn.
    pub fn is_visible(&self) -> bool {
        let b = &self.border;
        self.fill != Fill::None || [b.left, b.right, b.top, b.bottom].iter().any(|l| l.kind != 0) || (b.diagonal.kind != 0 && (b.up || b.down))
    }

    /// As the page reads it (`CellStyle` in protocol.ts). What is usual is left out.
    pub fn write(&self, css: &str, json: &mut Json) {
        json.object(|j| {
            write_font(&self.font, css, j);
            match &self.fill {
                Fill::None => {}
                Fill::Solid(color) => {
                    j.key("fill").raw(&solid(*color));
                }
                Fill::Pattern { kind, fg, bg } => {
                    j.key("pattern").list(|j| {
                        j.number(f64::from(*kind)).raw(&fg.json()).raw(&bg.json());
                    });
                }
                Fill::Gradient(g) => {
                    j.key("gradient").object(|j| {
                        j.key("path").flag(g.path).key("degree").number(g.degree);
                        j.key("inner").list(|j| g.inner.iter().for_each(|v| { j.number(*v); }));
                        j.key("stops").list(|j| {
                            for (at, color) in &g.stops {
                                j.list(|j| { j.number(*at).raw(&solid(*color)); });
                            }
                        });
                    });
                }
            }
            let b = &self.border;
            for (name, line) in [("left", b.left), ("right", b.right), ("top", b.top), ("bottom", b.bottom)] {
                write_line(name, line, j);
            }
            if b.up || b.down {
                write_line("diagonal", b.diagonal, j);
                j.key("up").flag(b.up).key("down").flag(b.down);
            }
            let a = &self.align;
            if a.h != Horizontal::General {
                j.key("h").number(f64::from(a.h as u8));
            }
            if a.v != Vertical::Bottom {
                j.key("v").number(f64::from(a.v as u8));
            }
            for (name, n) in [("indent", i16::from(a.indent)), ("rotation", a.rotation), ("reading", i16::from(a.reading))] {
                if n != 0 {
                    j.key(name).number(f64::from(n));
                }
            }
            for (name, on) in [("wrap", a.wrap), ("shrink", a.shrink)] {
                if on {
                    j.key(name).flag(true);
                }
            }
        });
    }
}

/// A fill has a colour even when the file leaves it to the program.
fn solid(color: Color) -> String {
    crate::color::hex(color.rgb().unwrap_or(0xFFFFFF))
}

fn write_line(name: &str, line: Line, j: &mut Json) {
    if line.kind != 0 {
        j.key(name).list(|j| { j.number(f64::from(line.kind)).raw(&line.color.json()); });
    }
}

/// The members of a font, in an object that is open.
pub fn write_font(font: &Font, css: &str, j: &mut Json) {
    j.key("font").text(css).key("size").number(f64::from(font.size));
    for (name, on) in [("bold", font.bold), ("italic", font.italic), ("strike", font.strike)] {
        if on {
            j.key(name).flag(true);
        }
    }
    for (name, n) in [("underline", i32::from(font.underline)), ("script", i32::from(font.script))] {
        if n != 0 {
            j.key(name).number(f64::from(n));
        }
    }
    let color = font.color.json();
    if color != "null" {
        j.key("color").raw(&color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sparse_file_still_has_a_style() {
        let styles = Styles::basic();
        let look = styles.look(12345, std::iter::empty());
        assert_eq!(look.font, Font::default());
        assert!(!look.is_visible());
        assert!(styles.formats[look.format as usize].is_general());
    }

    #[test]
    fn changes_are_laid_over() {
        let styles = Styles::basic();
        let red = Dxf { fill: Some(Fill::Solid(Color::Rgb(0xFF0000))), bold: Some(true), ..Dxf::default() };
        let blue = Dxf { fill: Some(Fill::Solid(Color::Rgb(0x0000FF))), ..Dxf::default() };
        let look = styles.look(0, [&red, &blue].into_iter());
        assert!(look.font.bold && look.fill == Fill::Solid(Color::Rgb(0x0000FF)));
        let mut json = Json::default();
        look.write("Calibri", &mut json);
        assert_eq!(json.finish(), r##"{"font":"Calibri","size":11,"bold":true,"fill":"#0000ff"}"##);
    }

    #[test]
    fn rotations() {
        assert_eq!([0, 45, 90, 91, 180, 255, 999].map(Align::rotation_from_file), [0, 45, 90, -1, -90, 255, 0]);
    }
}
