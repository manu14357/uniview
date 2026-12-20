//! Lines, fills and letters of a chart.

use super::{Chart, Item, AREA_FORMAT, LINE_FORMAT};
use crate::bytes::{u16_at, u32_at};
use crate::color::Rgb;
use crate::style::Font;

pub fn element(name: &str, content: &str) -> String {
    format!("<{name}>{content}</{name}>")
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;").replace('\'', "&apos;")
}

pub fn solid(color: Rgb) -> String {
    format!("<solidFill><srgbClr val='{color:06X}'/></solidFill>")
}

/// Degrees clockwise for the way text is turned, which is written like that of a cell.
pub fn turn(written: u16) -> Option<i32> {
    match written {
        n @ 1..=90 => Some(-i32::from(n)),
        n @ 91..=180 => Some(i32::from(n) - 90),
        _ => None,
    }
}

/// Letters, and the way they are turned.
pub struct Text {
    pub font: Font,
    /// `None`: the one of the font.
    pub color: Option<Rgb>,
    /// Degrees clockwise.
    pub turn: Option<i32>,
}

impl Text {
    pub fn body(&self) -> String {
        self.turn.map_or("<bodyPr/>".into(), |turn| format!("<bodyPr rot='{}'/>", turn * 60_000))
    }

    /// Attributes and content of an `rPr`, from behind its name.
    pub fn run(&self) -> String {
        let Font { name, size, bold, italic, underline, color, .. } = &self.font;
        let color = self.color.or(color.rgb()).unwrap_or(0);
        let line = if *underline == 0 { "none" } else { "sng" };
        format!(
            " sz='{}' b='{}' i='{}' u='{line}'>{}<latin typeface='{}'/>",
            (size * 100.0) as i32,
            u8::from(*bold),
            u8::from(*italic),
            solid(color),
            escape(name)
        )
    }

    /// The content of a `txPr`.
    pub fn write(&self) -> String {
        format!("{}<p><pPr><defRPr{}</defRPr></pPr></p>", self.body(), self.run())
    }
}

/// Which colours are meant when a chart leaves the choice to Excel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Automatic {
    /// Those of a frame: black lines, white fill.
    Frame,
    /// Those of the series with this number: one for lines, one for areas.
    Series(usize),
}

impl Chart<'_> {
    /// The colour that Excel gives to a series.
    pub(super) fn automatic(&self, series: usize, is_line: bool) -> Rgb {
        // The palette has eight colours for the areas of charts, then eight for lines.
        let first = if is_line { 24 } else { 16 };
        let at = if series < 8 { first + series } else { series % 56 };
        self.styles.colors.palette[at]
    }

    /// A colour written as a number of the palette, or as red, green and blue.
    fn color(&self, index: Option<u16>, rgb: u32) -> Rgb {
        let index = index.filter(|index| (8..64).contains(index));
        let named = index.and_then(|index| self.styles.colors.indexed(index.into()).rgb());
        named.unwrap_or(rgb.swap_bytes() >> 8)
    }

    pub(super) fn line(&self, item: &Item, automatic: Automatic) -> String {
        let data = item.data;
        let index = (data.len() >= 12).then(|| u16_at(data, 10));
        let is_automatic = u16_at(data, 8) & 1 != 0;
        let color = match automatic {
            Automatic::Series(n) if is_automatic => self.automatic(n, true),
            Automatic::Frame if is_automatic => 0,
            _ => self.color(index, u32_at(data, 0)),
        };
        let dash = match u16_at(data, 4) {
            5 if !is_automatic => return "<ln><noFill/></ln>".into(),
            1 => "lgDash",
            2 => "sysDot",
            3 => "lgDashDot",
            4 => "lgDashDotDot",
            _ => "solid",
        };
        let width = match u16_at(data, 6) as i16 {
            -1 => 3175,
            1 => 19_050,
            2 => 28_575,
            _ => 9525,
        };
        format!("<ln w='{width}'>{}<prstDash val='{dash}'/></ln>", solid(color))
    }

    pub(super) fn area(&self, item: &Item, automatic: Automatic) -> String {
        let data = item.data;
        let index = |at| (data.len() >= 16).then(|| u16_at(data, at));
        if u16_at(data, 10) & 1 != 0 {
            return solid(match automatic {
                Automatic::Series(n) => self.automatic(n, false),
                Automatic::Frame => 0xFF_FFFF,
            });
        }
        let (front, back) = (self.color(index(12), u32_at(data, 0)), self.color(index(14), u32_at(data, 4)));
        // In the order of the patterns of cells.
        let pattern = match u16_at(data, 8) {
            0 => return "<noFill/>".into(),
            2 => "pct50",
            3 => "pct75",
            4 => "pct25",
            5 => "dkHorz",
            6 => "dkVert",
            7 => "dkDnDiag",
            8 => "dkUpDiag",
            9 => "smCheck",
            10 => "trellis",
            11 => "ltHorz",
            12 => "ltVert",
            13 => "ltDnDiag",
            14 => "ltUpDiag",
            15 => "smGrid",
            16 => "openDmnd",
            17 => "pct10",
            18 => "pct5",
            _ => return solid(front),
        };
        let color = |color| format!("<srgbClr val='{color:06X}'/>");
        format!(
            "<pattFill prst='{pattern}'>{}{}</pattFill>",
            element("fgClr", &color(front)),
            element("bgClr", &color(back))
        )
    }

    /// The `spPr` of the frame around something; without one it has neither line nor fill.
    pub(super) fn frame(&self, frame: Option<&Item>) -> String {
        let fill = frame.and_then(|frame| frame.one(AREA_FORMAT));
        let line = frame.and_then(|frame| frame.one(LINE_FORMAT));
        let fill = fill.map_or("<noFill/>".into(), |area| self.area(area, Automatic::Frame));
        let line = line.map_or("<ln><noFill/></ln>".into(), |line| self.line(line, Automatic::Frame));
        element("spPr", &(fill + &line))
    }
}
