//! `xl/styles.xml` and the colours of the theme.

use std::rc::Rc;

use uniview_opc::xml::{Reader, Start};
use uniview_opc::Tree;

use crate::color::{Color, Colors, OFFICE_THEME};
use crate::style::{
    Align, Border, Dxf, Fill, Font, Gradient, Horizontal, Line, Styles, Vertical, Xf, LINES, PATTERNS,
};
use crate::table::{Part, TableStyle};

/// A list in a file is cut after this many entries; Excel allows 64 000 formats.
const MOST: usize = 1 << 17;

/// The colours of a theme part, in the order in which cells number them.
pub fn theme_colors(tree: Option<&Tree>) -> [u32; 12] {
    let mut theme = OFFICE_THEME;
    let Some(scheme) = tree.and_then(|t| t.root()).and_then(|root| root.at("themeElements/clrScheme")) else { return theme };
    let names = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
    for (slot, name) in theme.iter_mut().zip(names) {
        let Some(color) = scheme.child(name).and_then(|c| c.children().next()) else { continue };
        // A colour of the system comes with the value it had.
        let hex = color.attr("lastClr").or(color.attr("val")).unwrap_or("");
        if let Some(rgb) = hex_color(hex) {
            *slot = rgb;
        }
    }
    theme
}

/// `RRGGBB`, or `AARRGGBB` whose transparency Excel does not use.
pub fn hex_color(text: &str) -> Option<u32> {
    let text = text.trim().trim_start_matches('#');
    let digits = text.get(text.len().checked_sub(6)?..)?;
    u32::from_str_radix(digits, 16).ok()
}

/// A colour element, whatever its name.
pub fn color(tag: &Start, colors: &Colors) -> Color {
    let tint = tag.num("tint").unwrap_or(0.0);
    if let Some(rgb) = tag.attr("rgb").and_then(|text| hex_color(&text)) {
        return Color::Rgb(crate::color::tinted(rgb, tint));
    }
    if let Some(index) = tag.int("theme").and_then(|n| u32::try_from(n).ok()) {
        return colors.themed(index, tint);
    }
    match tag.int("indexed").and_then(|n| u32::try_from(n).ok()).map(|n| colors.indexed(n)) {
        Some(Color::Rgb(rgb)) => Color::Rgb(crate::color::tinted(rgb, tint)),
        Some(color) => color,
        None => Color::Auto,
    }
}

/// The changes a font element makes; what it does not say stays open.
#[derive(Default)]
pub struct FontParts {
    name: Option<String>,
    size: Option<f64>,
    color: Option<Color>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    underline: Option<u8>,
    script: i8,
}

impl FontParts {
    /// Read the children of the element that was just opened.
    pub fn read(reader: &mut Reader, colors: &Colors) -> FontParts {
        let mut font = FontParts::default();
        let depth = reader.depth();
        while let Some(tag) = reader.child(depth) {
            let on = || tag.flag("val").unwrap_or(true);
            match tag.name {
                "name" | "rFont" => font.name = tag.attr("val").map(|n| n.into_owned()),
                "sz" => font.size = tag.num("val").filter(|n| *n > 0.0),
                "color" => font.color = Some(color(&tag, colors)),
                "b" => font.bold = Some(on()),
                "i" => font.italic = Some(on()),
                "strike" => font.strike = Some(on()),
                "u" => {
                    font.underline = Some(match tag.attr("val").as_deref() {
                        None | Some("single") => 1,
                        Some("double") => 2,
                        Some("singleAccounting") => 3,
                        Some("doubleAccounting") => 4,
                        _ => 0,
                    })
                }
                "vertAlign" => {
                    font.script = match tag.attr("val").as_deref() {
                        Some("superscript") => 1,
                        Some("subscript") => -1,
                        _ => 0,
                    }
                }
                _ => {}
            }
        }
        font
    }

    pub fn font(self) -> Font {
        let usual = Font::default();
        Font {
            name: self.name.filter(|n| !n.is_empty()).map_or(usual.name, Rc::from),
            size: self.size.map_or(usual.size, |n| n.clamp(1.0, 409.0) as f32),
            bold: self.bold.unwrap_or(false),
            italic: self.italic.unwrap_or(false),
            strike: self.strike.unwrap_or(false),
            underline: self.underline.unwrap_or(0),
            color: self.color.unwrap_or(Color::Auto),
            script: self.script,
        }
    }
}

/// `partial`: in a partial format, the colour of a solid fill is the back colour.
fn fill(reader: &mut Reader, colors: &Colors, partial: bool) -> Fill {
    let depth = reader.depth();
    let mut result = Fill::None;
    while let Some(tag) = reader.child(depth) {
        match tag.name {
            "patternFill" => {
                let kind = tag.attr("patternType").map(|name| PATTERNS.iter().position(|p| *p == name).unwrap_or(0) as u8);
                let (mut fg, mut bg) = (None, None);
                while let Some(tag) = reader.child(depth + 1) {
                    match tag.name {
                        "fgColor" => fg = Some(color(&tag, colors)),
                        "bgColor" => bg = Some(color(&tag, colors)),
                        _ => {}
                    }
                }
                result = match (partial, kind) {
                    (true, None | Some(1)) => bg.or(fg).map_or(Fill::None, Fill::Solid),
                    _ => Fill::pattern(kind.unwrap_or(0), fg.unwrap_or_default(), bg.unwrap_or_default()),
                };
            }
            "gradientFill" => {
                let side = |name: &str| tag.num(name).unwrap_or(0.0).clamp(0.0, 1.0);
                let mut gradient = Gradient {
                    path: tag.attr("type").as_deref() == Some("path"),
                    degree: tag.num("degree").unwrap_or(0.0),
                    inner: ["left", "right", "top", "bottom"].map(side),
                    stops: Vec::new(),
                };
                while let Some(stop) = reader.child(depth + 1) {
                    let at = stop.num("position").unwrap_or(0.0).clamp(0.0, 1.0);
                    if let Some(tag) = reader.child(depth + 2) {
                        gradient.stops.push((at, color(&tag, colors)));
                    }
                }
                gradient.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                if !gradient.stops.is_empty() {
                    result = Fill::Gradient(Rc::new(gradient));
                }
            }
            _ => {}
        }
    }
    result
}

fn border(tag: &Start, reader: &mut Reader, colors: &Colors) -> Border {
    let mut border = Border {
        up: tag.flag("diagonalUp").unwrap_or(false),
        down: tag.flag("diagonalDown").unwrap_or(false),
        ..Border::default()
    };
    let depth = reader.depth();
    while let Some(side) = reader.child(depth) {
        let kind = side.attr("style").map_or(0, |name| LINES.iter().position(|l| *l == name).unwrap_or(1) as u8);
        let mut line = Line { kind, color: Color::Auto };
        while let Some(tag) = reader.child(depth + 1) {
            if tag.name == "color" {
                line.color = color(&tag, colors);
            }
        }
        match side.name {
            "left" | "start" => border.left = line,
            "right" | "end" => border.right = line,
            "top" => border.top = line,
            "bottom" => border.bottom = line,
            "diagonal" => border.diagonal = line,
            "vertical" => border.vertical = line,
            "horizontal" => border.horizontal = line,
            _ => {}
        }
    }
    border
}

fn alignment(tag: &Start) -> Align {
    Align {
        h: tag.attr("horizontal").map_or(Horizontal::General, |name| Horizontal::from_name(&name)),
        v: tag.attr("vertical").map_or(Vertical::Bottom, |name| Vertical::from_name(&name)),
        wrap: tag.flag("wrapText").unwrap_or(false),
        shrink: tag.flag("shrinkToFit").unwrap_or(false),
        indent: tag.int("indent").unwrap_or(0).clamp(0, 250) as u8,
        rotation: Align::rotation_from_file(tag.int("textRotation").unwrap_or(0)),
        reading: tag.int("readingOrder").unwrap_or(0).clamp(0, 2) as u8,
    }
}

/// A partial format. `code` takes the number format that is written in it.
pub fn dxf(reader: &mut Reader, colors: &Colors, mut code: impl FnMut(u32, &str) -> Option<u32>) -> Dxf {
    let mut dxf = Dxf::default();
    let depth = reader.depth();
    while let Some(tag) = reader.child(depth) {
        match tag.name {
            "font" => {
                let font = FontParts::read(reader, colors);
                dxf.bold = font.bold;
                dxf.italic = font.italic;
                dxf.strike = font.strike;
                dxf.underline = font.underline;
                dxf.color = font.color;
            }
            "fill" => dxf.fill = Some(fill(reader, colors, true)).filter(|f| *f != Fill::None),
            "border" => dxf.border = border(&tag, reader, colors),
            "numFmt" => {
                let id = tag.int("numFmtId").and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
                dxf.format = code(id, &tag.attr("formatCode").unwrap_or_default());
            }
            _ => {}
        }
    }
    dxf
}

/// Read the styles part. `colors` has the theme already.
pub fn read(text: &str, colors: Colors) -> Styles {
    let mut styles = Styles::default();
    styles.colors = colors;
    own_palette(text, &mut styles.colors);
    let mut reader = Reader::new(text);
    reader.root();
    while let Some(list) = reader.child(1) {
        match list.name {
            "numFmts" => {
                while let Some(tag) = reader.child(2) {
                    let id = tag.int("numFmtId").and_then(|n| u32::try_from(n).ok());
                    if let (Some(id), Some(code)) = (id, tag.attr("formatCode")) {
                        if styles.formats.len() < MOST {
                            styles.define_format(id, &code);
                        }
                    }
                }
            }
            "fonts" => {
                while reader.child(2).is_some() && styles.fonts.len() < MOST {
                    styles.fonts.push(FontParts::read(&mut reader, &styles.colors).font());
                }
            }
            "fills" => {
                while reader.child(2).is_some() && styles.fills.len() < MOST {
                    styles.fills.push(fill(&mut reader, &styles.colors, false));
                }
            }
            "borders" => {
                while styles.borders.len() < MOST {
                    let Some(tag) = reader.child(2) else { break };
                    styles.borders.push(border(&tag, &mut reader, &styles.colors));
                }
            }
            "cellXfs" => {
                while styles.xfs.len() < MOST {
                    let Some(tag) = reader.child(2) else { break };
                    let number = |name: &str| tag.int(name).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
                    let mut xf = Xf {
                        font: number("fontId"),
                        fill: number("fillId"),
                        border: number("borderId"),
                        format: styles.format(number("numFmtId")),
                        align: Align::default(),
                    };
                    while let Some(child) = reader.child(3) {
                        if child.name == "alignment" {
                            xf.align = alignment(&child);
                        }
                    }
                    styles.xfs.push(xf);
                }
            }
            "dxfs" => {
                while reader.child(2).is_some() && styles.dxfs.len() < MOST {
                    let colors = styles.colors.clone();
                    let dxf = dxf(&mut reader, &colors, |id, code| {
                        if !code.is_empty() {
                            styles.define_format(id, code);
                        }
                        Some(styles.format(id))
                    });
                    styles.dxfs.push(dxf);
                }
            }
            "tableStyles" => {
                styles.default_table_style = list.attr("defaultTableStyle").unwrap_or_default().into_owned();
                while let Some(tag) = reader.child(2) {
                    let name = tag.attr("name").unwrap_or_default().into_owned();
                    let mut style = TableStyle::default();
                    while let Some(element) = reader.child(3) {
                        let part = element.attr("type").and_then(|name| Part::from_name(&name));
                        let dxf = element.int("dxfId").and_then(|n| styles.dxfs.get(usize::try_from(n).ok()?));
                        if let (Some(part), Some(dxf)) = (part, dxf) {
                            let size = element.int("size").unwrap_or(1).clamp(1, 1 << 20) as u32;
                            style.set(part, dxf.clone(), size);
                        }
                    }
                    styles.table_styles.insert(name, style);
                }
            }
            _ => {}
        }
    }
    styles.complete();
    styles
}

/// The file's own version of the old palette stands at the end of the part,
/// but is needed from the start.
fn own_palette(text: &str, colors: &mut Colors) {
    let Some(at) = memchr::memmem::find(text.as_bytes(), b"indexedColors") else { return };
    let start = text[..at].rfind('<').unwrap_or(at);
    let mut reader = Reader::new(&text[start..]);
    if reader.root().is_none() {
        return;
    }
    let mut index = 0;
    while let Some(tag) = reader.child(1) {
        let rgb = tag.attr("rgb").and_then(|text| hex_color(&text));
        if let (Some(slot), Some(rgb)) = (colors.palette.get_mut(usize::wrapping_sub(index, 8)), rgb) {
            *slot = rgb;
        }
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
        <numFmts count="1"><numFmt numFmtId="164" formatCode="0.0&quot; kg&quot;"/></numFmts>
        <fonts><font><sz val="11"/><color theme="1"/><name val="Calibri"/></font>
            <font><b/><i val="0"/><u val="double"/><sz val="20"/><color rgb="FFFF0000"/><name val="Arial"/><vertAlign val="superscript"/></font></fonts>
        <fills><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>
            <fill><patternFill patternType="solid"><fgColor theme="4" tint="0.5"/><bgColor indexed="64"/></patternFill></fill>
            <fill><gradientFill degree="90"><stop position="0"><color rgb="FFFFFFFF"/></stop><stop position="1"><color indexed="10"/></stop></gradientFill></fill></fills>
        <borders><border><left/></border><border diagonalUp="1"><left style="thin"><color auto="1"/></left><bottom style="double"><color indexed="9"/></bottom><diagonal style="hair"/></border></borders>
        <cellXfs><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
            <xf numFmtId="164" fontId="1" fillId="2" borderId="1"><alignment horizontal="center" vertical="top" wrapText="1" textRotation="135" indent="2"/></xf></cellXfs>
        <dxfs><dxf><font><b/><color rgb="FF9C0006"/></font><fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill></dxf></dxfs>
        <tableStyles defaultTableStyle="TableStyleMedium9"><tableStyle name="Mine"><tableStyleElement type="headerRow" dxfId="0"/></tableStyle></tableStyles>
        <colors><indexedColors><rgbColor rgb="00000000"/><rgbColor/><rgbColor/><rgbColor/><rgbColor/><rgbColor/><rgbColor/><rgbColor/>
            <rgbColor rgb="00000000"/><rgbColor rgb="00123456"/></indexedColors></colors></styleSheet>"#;

    #[test]
    fn reads_all_lists() {
        let styles = read(STYLES, Colors::default());
        let look = styles.look(1, std::iter::empty());
        assert_eq!((&*look.font.name, look.font.size, look.font.bold, look.font.italic), ("Arial", 20.0, true, false));
        assert_eq!((look.font.underline, look.font.script, look.font.color), (2, 1, Color::Rgb(0xFF0000)));
        assert!(matches!(look.fill, Fill::Solid(Color::Rgb(_))));
        assert_eq!((look.border.left.kind, look.border.bottom.kind, look.border.up), (1, 6, true));
        assert_eq!(look.border.bottom.color, Color::Rgb(0x123456), "from the palette of the file");
        assert_eq!((look.align.h, look.align.v, look.align.rotation), (Horizontal::Center, Vertical::Top, -45));
        assert_eq!(styles.formats[look.format as usize].number(1.25, false).text, "1.3 kg");
        assert_eq!(styles.default_font().color, Color::Text(0));
        assert!(matches!(&styles.fills[3], Fill::Gradient(g) if g.stops.len() == 2 && g.degree == 90.0));
        assert_eq!(styles.dxfs[0].fill, Some(Fill::Solid(Color::Rgb(0xFFC7CE))));
        assert!(styles.table_styles.contains_key("Mine"));
        assert_eq!(styles.default_table_style, "TableStyleMedium9");
    }

    #[test]
    fn nothing_in_it_is_fine() {
        for text in ["", "<styleSheet/>", "<styleSheet><cellXfs><xf fontId='99' numFmtId='-4'"] {
            let styles = read(text, Colors::default());
            assert_eq!(styles.look(0, std::iter::empty()).font.size, 11.0);
        }
    }

    #[test]
    fn colours_of_a_theme() {
        let tree = Tree::parse(
            "<a:theme xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'><a:themeElements><a:clrScheme>\
             <a:dk1><a:sysClr val='windowText' lastClr='111111'/></a:dk1><a:accent1><a:srgbClr val='156082'/></a:accent1>\
             </a:clrScheme></a:themeElements></a:theme>",
        );
        let theme = theme_colors(Some(&tree));
        assert_eq!((theme[0], theme[1], theme[4]), (0xFFFFFF, 0x111111, 0x156082));
        assert_eq!(theme_colors(None), OFFICE_THEME);
    }
}
