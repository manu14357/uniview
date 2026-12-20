//! Tables and their styles: banded rows, header and total rows, and the 60
//! styles that Excel has built in and files only name.

use crate::color::{Color, Colors};
use crate::grid::Range;
use crate::style::{Border, Dxf, Fill, Line, Look};

/// The parts of a table, in the order in which they are laid over each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Part {
    Whole,
    ColumnStripe1,
    ColumnStripe2,
    RowStripe1,
    RowStripe2,
    LastColumn,
    FirstColumn,
    Header,
    Total,
}

const PARTS: usize = 9;

impl Part {
    pub fn from_name(name: &str) -> Option<Part> {
        Some(match name {
            "wholeTable" => Part::Whole,
            "firstColumnStripe" => Part::ColumnStripe1,
            "secondColumnStripe" => Part::ColumnStripe2,
            "firstRowStripe" => Part::RowStripe1,
            "secondRowStripe" => Part::RowStripe2,
            "lastColumn" => Part::LastColumn,
            "firstColumn" => Part::FirstColumn,
            "headerRow" => Part::Header,
            "totalRow" => Part::Total,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableStyle {
    parts: [Option<Dxf>; PARTS],
    /// Rows or columns in a stripe; 0 stands for 1.
    sizes: [u32; PARTS],
}

impl TableStyle {
    pub fn set(&mut self, part: Part, dxf: Dxf, size: u32) {
        self.parts[part as usize] = Some(dxf);
        self.sizes[part as usize] = size.min(1 << 20);
    }

    fn size(&self, part: Part) -> u32 {
        self.sizes[part as usize].max(1)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// What formulas call it.
    pub name: String,
    pub columns: Vec<String>,
    pub range: Range,
    pub header_rows: u32,
    pub total_rows: u32,
    pub style: String,
    pub first_column: bool,
    pub last_column: bool,
    pub row_stripes: bool,
    pub column_stripes: bool,
}

/// A rectangle of the table that one part formats, and where a cell is in it.
struct Place {
    part: Part,
    top: bool,
    bottom: bool,
    left: bool,
    right: bool,
}

impl Table {
    fn places(&self, style: &TableStyle, r: u32, c: u32) -> Vec<Place> {
        let t = &self.range;
        let first_data = t.r0 + self.header_rows;
        let end_data = (t.r1 + 1).saturating_sub(self.total_rows);
        let (left, right) = (c == t.c0, c == t.c1);
        let mut places = vec![Place { part: Part::Whole, top: r == t.r0, bottom: r == t.r1, left, right }];
        if r < first_data {
            places.push(Place { part: Part::Header, top: r == t.r0, bottom: r + 1 == first_data, left, right });
            return places;
        }
        if r >= end_data {
            places.push(Place { part: Part::Total, top: r == end_data, bottom: r == t.r1, left, right });
            return places;
        }
        let (top, bottom) = (r == first_data, r + 1 == end_data);
        if self.column_stripes {
            let (part, first, last) = stripe(style, c - t.c0, Part::ColumnStripe1, Part::ColumnStripe2);
            places.push(Place { part, top, bottom, left: first, right: last || right });
        }
        if self.row_stripes {
            let (part, first, last) = stripe(style, r - first_data, Part::RowStripe1, Part::RowStripe2);
            places.push(Place { part, top: first, bottom: last || bottom, left, right });
        }
        if self.last_column && right {
            places.push(Place { part: Part::LastColumn, top, bottom, left: true, right: true });
        }
        if self.first_column && left {
            places.push(Place { part: Part::FirstColumn, top, bottom, left: true, right: true });
        }
        places
    }

    /// A number that is the same for cells that the table formats the same way.
    pub fn key(&self, style: &TableStyle, r: u32, c: u32) -> u64 {
        self.places(style, r, c).iter().fold(1, |key, p| {
            let edges = u64::from(p.top) | u64::from(p.bottom) << 1 | u64::from(p.left) << 2 | u64::from(p.right) << 3;
            key << 8 | (p.part as u64) << 4 | edges
        })
    }

    /// What the table style gives the cell.
    pub fn format(&self, style: &TableStyle, r: u32, c: u32) -> Dxf {
        let mut all = Dxf::default();
        for place in self.places(style, r, c) {
            let Some(dxf) = &style.parts[place.part as usize] else { continue };
            let b = &dxf.border;
            let side = |edge: bool, outer: Line, inner: Line| if edge { outer } else { inner };
            let sides = [
                (&mut all.border.top, side(place.top, b.top, b.horizontal)),
                (&mut all.border.bottom, side(place.bottom, b.bottom, b.horizontal)),
                (&mut all.border.left, side(place.left, b.left, b.vertical)),
                (&mut all.border.right, side(place.right, b.right, b.vertical)),
            ];
            for (own, line) in sides {
                if line.kind != 0 {
                    *own = line;
                }
            }
            all.bold = dxf.bold.or(all.bold);
            all.italic = dxf.italic.or(all.italic);
            all.strike = dxf.strike.or(all.strike);
            all.underline = dxf.underline.or(all.underline);
            all.color = dxf.color.or(all.color);
            all.fill = dxf.fill.clone().or(all.fill);
        }
        all
    }
}

/// Which stripe a row or column is in, and whether it is the first and last of it.
fn stripe(style: &TableStyle, at: u32, one: Part, two: Part) -> (Part, bool, bool) {
    let (a, b) = (style.size(one), style.size(two));
    let at = at % (a + b);
    if at < a {
        (one, at == 0, at + 1 == a)
    } else {
        (two, at == a, at + 1 == a + b)
    }
}

impl Look {
    /// Lay the cell's own format over that of its table: what the cell leaves
    /// as usual comes from the table. `usual` is the text colour without one.
    pub fn over_table(&mut self, table: &Dxf, usual: Color) {
        if self.fill == Fill::None {
            self.fill = table.fill.clone().unwrap_or_default();
        }
        if self.font.color == usual || self.font.color == Color::Auto {
            self.font.color = table.color.unwrap_or(self.font.color);
        }
        self.font.bold |= table.bold.unwrap_or(false);
        self.font.italic |= table.italic.unwrap_or(false);
        self.font.strike |= table.strike.unwrap_or(false);
        if self.font.underline == 0 {
            self.font.underline = table.underline.unwrap_or(0);
        }
        let own = &mut self.border;
        let sides = [
            (&mut own.left, table.border.left),
            (&mut own.right, table.border.right),
            (&mut own.top, table.border.top),
            (&mut own.bottom, table.border.bottom),
        ];
        for (side, line) in sides {
            if side.kind == 0 {
                *side = line;
            }
        }
    }
}

const THIN: u8 = 1;
const MEDIUM: u8 = 2;
const THICK: u8 = 5;
const DOUBLE: u8 = 6;

fn line(kind: u8, color: Color) -> Line {
    Line { kind, color }
}

fn outline(l: Line) -> Border {
    Border { left: l, right: l, top: l, bottom: l, ..Border::default() }
}

/// A style such as `TableStyleMedium2`, in the colours of the theme.
pub fn builtin_style(name: &str, colors: &Colors) -> Option<TableStyle> {
    let name = name.strip_prefix("TableStyle")?;
    let digits = name.find(|c: char| c.is_ascii_digit())?;
    let n: u32 = name[digits..].parse().ok()?;
    let n = n.checked_sub(1)?;
    // The first of seven is in the text colour, the others in the six accents.
    let theme = if n % 7 == 0 { 1 } else { n % 7 + 3 };
    let of = |index: u32, tint: f64| match colors.themed(index, tint) {
        Color::Text(rgb) => Color::Rgb(rgb),
        color => color,
    };
    let own = |tint: f64| of(theme, tint);
    // Black has no lighter tints here: the styles use greys instead.
    let pale = |tint: f64, grey: f64| if theme == 1 { of(0, grey) } else { own(tint) };
    let (white, black) = (of(0, 0.0), of(1, 0.0));
    let solid = |color: Color| Some(Fill::Solid(color));
    let bold = |color: Option<Color>, fill: Option<Fill>, border: Border| Dxf { bold: Some(true), color, fill, border, ..Dxf::default() };
    let top = |l: Line| Border { top: l, ..Border::default() };
    let bottom = |l: Line| Border { bottom: l, ..Border::default() };

    let mut style = TableStyle::default();
    let mut set = |part: Part, dxf: Dxf| style.set(part, dxf, 1);
    let edges = |dxf: Dxf, set: &mut dyn FnMut(Part, Dxf)| {
        set(Part::FirstColumn, dxf.clone());
        set(Part::LastColumn, dxf);
    };
    let stripes = |dxf: Dxf, set: &mut dyn FnMut(Part, Dxf)| {
        set(Part::ColumnStripe1, dxf.clone());
        set(Part::RowStripe1, dxf);
    };
    match (&name[..digits], n) {
        ("Light", 0..=6) => {
            let text = Some(if theme == 1 { black } else { own(-0.25) });
            let rule = line(THIN, own(0.0));
            set(Part::Whole, Dxf { color: text, border: Border { top: rule, bottom: rule, ..Border::default() }, ..Dxf::default() });
            set(Part::Header, bold(text, None, bottom(rule)));
            set(Part::Total, bold(text, None, top(rule)));
            edges(bold(text, None, Border::default()), &mut set);
            stripes(Dxf { fill: solid(pale(0.8, -0.15)), ..Dxf::default() }, &mut set);
        }
        ("Light", 7..=13) => {
            let rule = line(THIN, own(0.0));
            set(Part::Whole, Dxf { color: Some(black), border: outline(rule), ..Dxf::default() });
            set(Part::Header, bold(Some(white), solid(own(0.0)), Border::default()));
            set(Part::Total, bold(Some(black), None, top(line(DOUBLE, own(0.0)))));
            edges(bold(None, None, Border::default()), &mut set);
            set(Part::RowStripe1, Dxf { border: Border { top: rule, bottom: rule, ..Border::default() }, ..Dxf::default() });
            set(Part::ColumnStripe1, Dxf { border: Border { left: rule, right: rule, ..Border::default() }, ..Dxf::default() });
        }
        ("Light", 14..=20) => {
            let rule = line(THIN, own(0.0));
            let grid = Border { vertical: rule, horizontal: rule, ..outline(rule) };
            set(Part::Whole, Dxf { color: Some(black), border: grid, ..Dxf::default() });
            set(Part::Header, bold(Some(black), None, bottom(line(MEDIUM, own(0.0)))));
            set(Part::Total, bold(Some(black), None, top(line(DOUBLE, own(0.0)))));
            edges(bold(None, None, Border::default()), &mut set);
            stripes(Dxf { fill: solid(pale(0.8, -0.15)), ..Dxf::default() }, &mut set);
        }
        ("Medium", 0..=6) => {
            let rule = line(THIN, if theme == 1 { black } else { own(0.4) });
            set(Part::Whole, Dxf { color: Some(black), border: Border { horizontal: rule, ..outline(rule) }, ..Dxf::default() });
            set(Part::Header, bold(Some(white), solid(own(0.0)), Border::default()));
            set(Part::Total, bold(Some(black), None, top(line(DOUBLE, own(0.0)))));
            edges(bold(None, None, Border::default()), &mut set);
            stripes(Dxf { fill: solid(pale(0.8, -0.15)), ..Dxf::default() }, &mut set);
        }
        ("Medium", 7..=13) => {
            let rule = line(THIN, white);
            let grid = Border { vertical: rule, horizontal: rule, ..Border::default() };
            set(Part::Whole, Dxf { color: Some(black), fill: solid(pale(0.8, -0.15)), border: grid, ..Dxf::default() });
            set(Part::Header, bold(Some(white), solid(own(0.0)), bottom(line(THICK, white))));
            set(Part::Total, bold(Some(white), solid(own(0.0)), top(line(THICK, white))));
            edges(bold(Some(white), solid(own(0.0)), Border::default()), &mut set);
            stripes(Dxf { fill: solid(pale(0.6, -0.35)), ..Dxf::default() }, &mut set);
        }
        ("Medium", 14..=20) => {
            let rule = line(MEDIUM, black);
            set(Part::Whole, Dxf { color: Some(black), border: Border { top: rule, bottom: rule, ..Border::default() }, ..Dxf::default() });
            set(Part::Header, bold(Some(white), solid(own(0.0)), bottom(rule)));
            set(Part::Total, bold(Some(black), None, top(line(DOUBLE, black))));
            edges(bold(Some(white), solid(own(0.0)), Border::default()), &mut set);
            stripes(Dxf { fill: solid(of(0, -0.15)), ..Dxf::default() }, &mut set);
        }
        ("Medium", 21..=27) => {
            let rule = line(THIN, if theme == 1 { black } else { own(0.4) });
            let grid = Border { vertical: rule, horizontal: rule, ..outline(rule) };
            set(Part::Whole, Dxf { color: Some(black), fill: solid(pale(0.8, -0.15)), border: grid, ..Dxf::default() });
            set(Part::Header, bold(None, None, Border::default()));
            set(Part::Total, bold(None, None, top(line(MEDIUM, own(0.0)))));
            edges(bold(None, None, Border::default()), &mut set);
            stripes(Dxf { fill: solid(pale(0.6, -0.35)), ..Dxf::default() }, &mut set);
        }
        ("Dark", 0..=6) => {
            let (body, band, total) = if theme == 1 { (own(0.45), own(0.25), own(0.15)) } else { (own(0.0), own(-0.25), own(-0.5)) };
            set(Part::Whole, Dxf { color: Some(white), fill: solid(body), ..Dxf::default() });
            set(Part::Header, bold(Some(white), solid(black), bottom(line(MEDIUM, white))));
            set(Part::Total, bold(Some(white), solid(total), top(line(MEDIUM, white))));
            edges(bold(None, solid(band), Border::default()), &mut set);
            stripes(Dxf { fill: solid(band), ..Dxf::default() }, &mut set);
        }
        ("Dark", 7..=10) => {
            // Pairs of accents: the body in the first, the header in the second.
            let (body, header) = if n == 7 { (1, 1) } else { (2 * (n - 8) + 4, 2 * (n - 8) + 5) };
            let pale = |tint: f64, grey: f64| if body == 1 { of(0, grey) } else { of(body, tint) };
            set(Part::Whole, Dxf { color: Some(black), fill: solid(pale(0.8, -0.15)), ..Dxf::default() });
            set(Part::Header, bold(Some(white), solid(of(header, 0.0)), Border::default()));
            set(Part::Total, bold(None, None, top(line(DOUBLE, black))));
            edges(bold(None, None, Border::default()), &mut set);
            stripes(Dxf { fill: solid(pale(0.6, -0.35)), ..Dxf::default() }, &mut set);
        }
        _ => return None,
    }
    Some(style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::OFFICE_THEME;

    fn table() -> Table {
        Table {
            range: Range { r0: 1, c0: 1, r1: 6, c1: 3 },
            header_rows: 1,
            total_rows: 1,
            row_stripes: true,
            first_column: true,
            ..Table::default()
        }
    }

    #[test]
    fn bands_header_and_total() {
        let style = builtin_style("TableStyleMedium2", &Colors::default()).unwrap();
        let t = table();
        let accent = OFFICE_THEME[4];
        let header = t.format(&style, 1, 2);
        assert_eq!(header.fill, Some(Fill::Solid(Color::Rgb(accent))));
        assert_eq!((header.bold, header.color), (Some(true), Some(Color::Rgb(0xFFFFFF))));
        let banded: Vec<bool> = (2..6).map(|r| t.format(&style, r, 2).fill.is_some()).collect();
        assert_eq!(banded, [true, false, true, false]);
        assert_eq!(t.format(&style, 6, 2).border.top.kind, DOUBLE);
        assert_eq!(t.format(&style, 3, 1).bold, Some(true));
        assert_eq!(t.format(&style, 3, 2).bold, None);
        assert_eq!(t.format(&style, 3, 1).border.left.kind, THIN);
        assert_eq!(t.format(&style, 3, 2).border.left.kind, 0);
    }

    #[test]
    fn equal_keys_mean_equal_formats() {
        let mut t = table();
        t.column_stripes = true;
        for name in ["Light1", "Light9", "Light16", "Medium2", "Medium9", "Medium15", "Medium28", "Dark1", "Dark9"] {
            let style = builtin_style(&format!("TableStyle{name}"), &Colors::default()).unwrap();
            let mut seen = std::collections::HashMap::new();
            for r in 1..=6 {
                for c in 1..=3 {
                    let format = t.format(&style, r, c);
                    assert_eq!(seen.entry(t.key(&style, r, c)).or_insert(format.clone()), &format);
                }
            }
        }
    }

    #[test]
    fn all_builtin_styles_exist() {
        for (group, count) in [("Light", 21), ("Medium", 28), ("Dark", 11)] {
            for n in 1..=count {
                assert!(builtin_style(&format!("TableStyle{group}{n}"), &Colors::default()).is_some(), "{group}{n}");
            }
            assert!(builtin_style(&format!("TableStyle{group}{}", count + 1), &Colors::default()).is_none());
        }
        for name in ["", "TableStyle", "TableStyleLight", "TableStyleLight0", "Nice", "TableStyleLight99999999999"] {
            assert!(builtin_style(name, &Colors::default()).is_none());
        }
    }

    #[test]
    fn the_cell_wins_over_the_table() {
        let style = builtin_style("TableStyleMedium2", &Colors::default()).unwrap();
        let styles = crate::style::Styles::basic();
        let mut look = styles.look(0, std::iter::empty());
        look.fill = Fill::Solid(Color::Rgb(0xFFFF00));
        look.over_table(&table().format(&style, 1, 1), Color::Auto);
        assert_eq!(look.fill, Fill::Solid(Color::Rgb(0xFFFF00)));
        assert_eq!(look.font.color, Color::Rgb(0xFFFFFF));
    }
}
