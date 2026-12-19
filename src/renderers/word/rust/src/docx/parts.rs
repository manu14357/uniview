//! The parts around the text: styles, numbering, settings, theme, sections.

use super::measure::{border, hex_color, switch, twips};
use super::props::{align, cell_props, direction, para_props, row_props, run_props, table_props};
use crate::lists::{Definition, Level, List, Lists, LEVELS};
use crate::model::*;
use crate::numbers::format_of_name;
use crate::props::{Edges, FontSlot, TabStop, ThemeFont};
use crate::styles::{PartProps, Style, StyleKind, Styles, TablePart};
use std::collections::HashMap;
use std::rc::Rc;
use uniview_opc::xml::{Ns, Reader, Start};

fn val(tag: &Start) -> Rc<str> {
    tag.attr("val").unwrap_or_default().into()
}

pub fn styles(text: &str) -> Styles {
    let mut styles = Styles::default();
    let mut xml = Reader::new(text);
    if xml.root().is_none() {
        return styles;
    }
    while let Some(tag) = xml.child(1) {
        match tag.name {
            "docDefaults" => defaults(&mut xml, &mut styles),
            "style" => {
                let Some(id) = tag.attr("styleId") else { continue };
                let id: Rc<str> = id.into();
                let kind = match tag.attr("type").as_deref() {
                    Some("character") => StyleKind::Character,
                    Some("table") => StyleKind::Table,
                    Some("numbering") => StyleKind::List,
                    _ => StyleKind::Paragraph,
                };
                if tag.flag("default") == Some(true) {
                    let slot = match kind {
                        StyleKind::Paragraph => &mut styles.paragraph,
                        StyleKind::Character => &mut styles.character,
                        StyleKind::Table => &mut styles.table,
                        StyleKind::List => continue,
                    };
                    slot.get_or_insert_with(|| id.clone());
                }
                let style = style(&mut xml, kind);
                styles.all.insert(id, style);
            }
            _ => {}
        }
    }
    styles
}

fn defaults(xml: &mut Reader, styles: &mut Styles) {
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        let name = tag.name;
        let depth = xml.depth();
        while let Some(tag) = xml.child(depth) {
            match (name, tag.name) {
                ("rPrDefault", "rPr") => styles.default_run = run_props(xml),
                ("pPrDefault", "pPr") => {
                    let (para, extras) = para_props(xml);
                    styles.default_para = para;
                    styles.default_tabs = extras.tabs;
                }
                _ => {}
            }
        }
    }
}

fn style(xml: &mut Reader, kind: StyleKind) -> Style {
    let depth = xml.depth();
    let mut style = Style { kind, ..Style::default() };
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "name" => style.name = val(&tag),
            "basedOn" => style.based_on = Some(val(&tag)),
            "tblStylePr" => {
                let Some(part) = tag.attr("type").and_then(|t| table_part(&t)) else { continue };
                let depth = xml.depth();
                let mut props = PartProps::default();
                while let Some(tag) = xml.child(depth) {
                    part_props(xml, &tag, &mut props);
                }
                style.parts.push((part, props));
            }
            _ => part_props(xml, &tag, &mut style.own),
        }
    }
    style
}

fn part_props(xml: &mut Reader, tag: &Start, props: &mut PartProps) {
    match tag.name {
        "rPr" => props.run = run_props(xml),
        "pPr" => {
            let (para, extras) = para_props(xml);
            (props.para, props.tabs) = (para, extras.tabs);
        }
        "tblPr" => props.table = table_props(xml),
        "tcPr" => props.cell = cell_props(xml).0,
        "trPr" => props.row = row_props(xml).0,
        _ => {}
    }
}

fn table_part(name: &str) -> Option<TablePart> {
    Some(match name {
        "wholeTable" => TablePart::WholeTable,
        "band1Vert" => TablePart::OddColumns,
        "band2Vert" => TablePart::EvenColumns,
        "band1Horz" => TablePart::OddRows,
        "band2Horz" => TablePart::EvenRows,
        "firstRow" => TablePart::FirstRow,
        "lastRow" => TablePart::LastRow,
        "firstCol" => TablePart::FirstColumn,
        "lastCol" => TablePart::LastColumn,
        "nwCell" => TablePart::TopLeft,
        "neCell" => TablePart::TopRight,
        "swCell" => TablePart::BottomLeft,
        "seCell" => TablePart::BottomRight,
        _ => return None,
    })
}

/// `picture` gives the part of a relationship of the numbering part.
pub fn numbering(text: &str, picture: impl Fn(&str) -> Option<Rc<str>>) -> Lists {
    let mut lists = Lists::default();
    let mut xml = Reader::new(text);
    if xml.root().is_none() {
        return lists;
    }
    let mut bullets: HashMap<i64, Rc<str>> = HashMap::new();
    while let Some(tag) = xml.child(1) {
        match tag.name {
            "numPicBullet" => {
                let id = tag.int("numPicBulletId").unwrap_or(-1);
                let depth = xml.depth();
                while let Some(event) = xml.next_event() {
                    match event {
                        uniview_opc::xml::Event::Start(tag) => {
                            let rel = match tag.name {
                                "imagedata" => tag.rel("id"),
                                "blip" => tag.rel("embed"),
                                _ => None,
                            };
                            if let Some(part) = rel.and_then(|id| picture(&id)) {
                                bullets.insert(id, part);
                            }
                        }
                        uniview_opc::xml::Event::End { .. } if xml.depth() < depth => break,
                        _ => {}
                    }
                }
            }
            "abstractNum" => {
                let Some(id) = tag.int("abstractNumId") else { continue };
                let mut definition = Definition::default();
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    match tag.name {
                        "numStyleLink" => definition.same_as = Some(val(&tag)),
                        "styleLink" => definition.defines = Some(val(&tag)),
                        "lvl" => {
                            let at = tag.int("ilvl").unwrap_or(0).clamp(0, LEVELS as i64 - 1) as usize;
                            let level = level(&mut xml, &bullets);
                            if definition.levels.len() <= at {
                                definition.levels.resize_with(at + 1, Level::default);
                            }
                            definition.levels[at] = level;
                        }
                        _ => {}
                    }
                }
                lists.definitions.insert(id as u32, definition);
            }
            "num" => {
                let Some(id) = tag.int("numId") else { continue };
                let mut list = List::default();
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    match tag.name {
                        "abstractNumId" => list.definition = tag.int("val").unwrap_or(0) as u32,
                        "lvlOverride" => {
                            let at = tag.int("ilvl").unwrap_or(0).clamp(0, LEVELS as i64 - 1) as u8;
                            let depth = xml.depth();
                            while let Some(tag) = xml.child(depth) {
                                match tag.name {
                                    "startOverride" => list.starts.push((at, tag.int("val").unwrap_or(1))),
                                    "lvl" => list.levels.push((at, level(&mut xml, &bullets))),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
                lists.lists.insert(id as u32, list);
            }
            _ => {}
        }
    }
    lists
}

fn level(xml: &mut Reader, bullets: &HashMap<i64, Rc<str>>) -> Level {
    let depth = xml.depth();
    let mut level = Level::default();
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "start" => level.start = tag.int("val").unwrap_or(0),
            "numFmt" => {
                level.format = match tag.attr("val").as_deref() {
                    // "001, 002, …" and the like
                    Some("custom") => NumberFormat::DecimalZero,
                    name => format_of_name(name.unwrap_or("")),
                };
            }
            "lvlText" => level.text = val(&tag),
            "lvlJc" => level.align = align(&val(&tag)).unwrap_or_default(),
            "isLgl" => level.legal = switch(&tag),
            "lvlRestart" => level.restart = tag.int("val").map(|n| n.clamp(0, 9) as u8),
            "pStyle" => level.style = Some(val(&tag)),
            "lvlPicBulletId" => level.picture = tag.int("val").and_then(|id| bullets.get(&id).cloned()),
            "suff" => {
                level.suffix = match &*val(&tag) {
                    "space" => Suffix::Space,
                    "nothing" => Suffix::Nothing,
                    _ => Suffix::Tab,
                };
            }
            "rPr" => level.run = run_props(xml),
            "pPr" => {
                let (para, extras) = para_props(xml);
                (level.para, level.tabs) = (para, extras.tabs);
            }
            _ => {}
        }
    }
    level
}

#[derive(Clone, Debug, Default)]
pub struct ThemeFonts {
    /// By heading or text, and script.
    fonts: HashMap<ThemeFont, Rc<str>>,
}

impl ThemeFonts {
    pub fn get(&self, font: ThemeFont) -> Option<&Rc<str>> {
        self.fonts.get(&font)
    }

    /// `script`: the East Asian script of the document, such as `Jpan`.
    pub fn read(text: &str, script: Option<&str>) -> ThemeFonts {
        let mut fonts = HashMap::new();
        let mut xml = Reader::new(text);
        let mut major = None;
        while let Some(event) = xml.next_event() {
            let uniview_opc::xml::Event::Start(tag) = event else { continue };
            let slot = match tag.name {
                "majorFont" => {
                    major = Some(true);
                    continue;
                }
                "minorFont" => {
                    major = Some(false);
                    continue;
                }
                "fmtScheme" => break,
                "latin" => FontSlot::Latin,
                "ea" => FontSlot::EastAsian,
                "cs" => FontSlot::Complex,
                "font" if script.is_some() && tag.attr("script").as_deref() == script => FontSlot::EastAsian,
                _ => continue,
            };
            let (Some(major), Some(face)) = (major, tag.attr("typeface")) else { continue };
            if !face.trim().is_empty() {
                fonts.entry(ThemeFont { major, script: slot }).or_insert_with(|| face.into());
            }
        }
        ThemeFonts { fonts }
    }
}

/// Settings, and the East Asian script of the document.
pub fn settings(text: &str) -> (Settings, Option<&'static str>) {
    let mut settings = Settings::default();
    let mut script = None;
    let mut xml = Reader::new(text);
    if xml.root().is_none() {
        return (settings, script);
    }
    while let Some(tag) = xml.child(1) {
        match tag.name {
            "defaultTabStop" => settings.default_tab = twips(&tag, "val").filter(|t| *t > 0.0).unwrap_or(36.0),
            "evenAndOddHeaders" => settings.even_and_odd = switch(&tag),
            "mirrorMargins" => settings.mirror_margins = switch(&tag),
            "gutterAtTop" => settings.gutter_at_top = switch(&tag),
            "footnotePr" => settings.footnote_format = note_format(&mut xml),
            "endnotePr" => settings.endnote_format = note_format(&mut xml),
            "themeFontLang" => {
                let language = tag.attr("eastAsia").unwrap_or_default();
                script = match language.get(..5).unwrap_or(&language) {
                    "zh-TW" | "zh-HK" | "zh-MO" => Some("Hant"),
                    _ if language.starts_with("ja") => Some("Jpan"),
                    _ if language.starts_with("zh") => Some("Hans"),
                    _ if language.starts_with("ko") => Some("Hang"),
                    _ => None,
                };
            }
            "compat" => {
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    match tag.name {
                        "doNotExpandShiftReturn" => settings.justify_breaks = !switch(&tag),
                        "doNotUseHTMLParagraphAutoSpacing" => settings.no_html_spacing = switch(&tag),
                        "adjustLineHeightInTable" => settings.grid_in_tables = switch(&tag),
                        "splitPgBreakAndParaMark" => settings.split_pages_with_rules = switch(&tag),
                        "compatSetting" if tag.attr("name").as_deref() == Some("compatibilityMode") => {
                            settings.compatibility = tag.int("val").unwrap_or(12).clamp(11, 16) as u32;
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (settings, script)
}

fn note_format(xml: &mut Reader) -> NoteFormat {
    let depth = xml.depth();
    let mut format = NoteFormat::default();
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "numFmt" => format.format = Some(format_of_name(&val(&tag))),
            "numStart" => format.start = tag.int("val"),
            "numRestart" => format.restart = restart(&val(&tag)),
            "pos" => format.near = matches!(&*val(&tag), "sectEnd" | "beneathText"),
            _ => {}
        }
    }
    format
}

fn restart(name: &str) -> NoteRestart {
    match name {
        "eachSect" | "newSection" => NoteRestart::Section,
        "eachPage" | "newPage" => NoteRestart::Page,
        _ => NoteRestart::Never,
    }
}

/// `settings` gives what a section does not say. `part` gives the part of a
/// relationship of the document.
pub fn section(xml: &mut Reader, settings: &Settings, part: impl Fn(&str) -> Option<Rc<str>>) -> Section {
    let mut s = Section {
        footnote_format: settings.footnote_format,
        endnote_format: settings.endnote_format,
        ..Section::default()
    };
    let (mut equal, mut count, mut space) = (true, 1usize, 36.0f32);
    let mut columns: Vec<Column> = Vec::new();
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        if tag.ns != Ns::Word {
            continue;
        }
        match tag.name {
            "type" => {
                s.start = match &*val(&tag) {
                    "continuous" => SectionStart::Continuous,
                    "evenPage" => SectionStart::EvenPage,
                    "oddPage" => SectionStart::OddPage,
                    "nextColumn" => SectionStart::NextColumn,
                    _ => SectionStart::NextPage,
                };
            }
            "pgSz" => {
                // Word allows up to 22 inches; nobody needs a page of less than 10 points.
                let size = |name: &str, usual: f32| twips(&tag, name).filter(|n| *n >= 10.0).unwrap_or(usual).min(3000.0);
                (s.width, s.height) = (size("w", 612.0), size("h", 792.0));
            }
            "pgMar" => {
                let side = |names: [&str; 2], usual: f32| {
                    twips(&tag, names[0]).or_else(|| twips(&tag, names[1])).unwrap_or(usual)
                };
                s.margins = Edges {
                    top: side(["top", "top"], 72.0),
                    bottom: side(["bottom", "bottom"], 72.0),
                    left: side(["left", "start"], 72.0).max(0.0),
                    right: side(["right", "end"], 72.0).max(0.0),
                };
                s.header_distance = side(["header", "header"], 36.0).max(0.0);
                s.footer_distance = side(["footer", "footer"], 36.0).max(0.0);
                s.gutter = side(["gutter", "gutter"], 0.0).max(0.0);
            }
            "cols" => {
                count = tag.int("num").unwrap_or(1).clamp(1, 45) as usize;
                space = twips(&tag, "space").unwrap_or(36.0).max(0.0);
                equal = tag.flag("equalWidth").unwrap_or(true);
                s.column_line = tag.flag("sep").unwrap_or(false);
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    let width = twips(&tag, "w").unwrap_or(0.0).max(0.0);
                    columns.push(Column { width, space: twips(&tag, "space").unwrap_or(0.0).max(0.0) });
                }
            }
            "headerReference" | "footerReference" => {
                let story = tag.rel("id").and_then(|id| part(&id));
                let of = if tag.name == "headerReference" { &mut s.headers } else { &mut s.footers };
                match tag.attr("type").as_deref() {
                    Some("first") => of.first = story,
                    Some("even") => of.even = story,
                    _ => of.default = story,
                }
            }
            "titlePg" => s.title_page = switch(&tag),
            "pgNumType" => {
                s.page_start = tag.int("start");
                s.page_format = tag.attr("fmt").map(|name| format_of_name(&name));
            }
            "vAlign" => {
                s.align = match &*val(&tag) {
                    "center" => PageAlign::Center,
                    "bottom" => PageAlign::Bottom,
                    "both" => PageAlign::Justify,
                    _ => PageAlign::Top,
                };
            }
            "docGrid" => {
                let kind = tag.attr("type").unwrap_or_default();
                if matches!(&*kind, "lines" | "linesAndChars" | "snapToChars") {
                    s.grid = twips(&tag, "linePitch").filter(|p| *p > 1.0);
                }
                if kind == "linesAndChars" {
                    s.character_grid = tag.num("charSpace").unwrap_or(0.0) as f32 / 4096.0;
                }
            }
            "bidi" => s.rtl = switch(&tag),
            "rtlGutter" => s.gutter_right = switch(&tag),
            "textDirection" => s.direction = direction(&val(&tag)),
            "lnNumType" => {
                s.line_numbers = Some(LineNumbers {
                    every: tag.int("countBy").unwrap_or(0).clamp(0, 100) as u32,
                    start: tag.int("start").unwrap_or(0).clamp(0, 32_767) as u32 + 1,
                    distance: twips(&tag, "distance").filter(|d| *d > 0.0).unwrap_or(18.0),
                    restart: tag.attr("restart").map_or(NoteRestart::Page, |name| restart(&name)),
                });
            }
            "footnotePr" => s.footnote_format = over(s.footnote_format, note_format(xml)),
            "endnotePr" => s.endnote_format = over(s.endnote_format, note_format(xml)),
            "pgBorders" => {
                let display = tag.attr("display").unwrap_or_default();
                let mut borders = PageBorders {
                    from_page: tag.attr("offsetFrom").as_deref() == Some("page"),
                    first_page: display != "notFirstPage",
                    other_pages: display != "firstPage",
                    behind: tag.attr("zOrder").as_deref() == Some("back"),
                    ..PageBorders::default()
                };
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    let border = border(&tag).flatten();
                    match tag.name {
                        "top" => borders.edges.top = border,
                        "bottom" => borders.edges.bottom = border,
                        "left" => borders.edges.left = border,
                        "right" => borders.edges.right = border,
                        _ => {}
                    }
                }
                s.borders = borders;
            }
            _ => {}
        }
    }
    s.columns = make_columns(&s, equal, count, space, columns);
    s
}

fn over(below: NoteFormat, top: NoteFormat) -> NoteFormat {
    NoteFormat {
        format: top.format.or(below.format),
        start: top.start.or(below.start),
        restart: if top.restart == NoteRestart::Never { below.restart } else { top.restart },
        near: below.near || top.near,
    }
}

/// Columns that fit between the margins.
pub fn make_columns(s: &Section, equal: bool, count: usize, space: f32, given: Vec<Column>) -> Vec<Column> {
    let room = (s.width - s.margins.left - s.margins.right - s.gutter).max(12.0);
    let given: Vec<Column> = given.into_iter().filter(|c| c.width > 0.0).take(45).collect();
    if !equal && !given.is_empty() {
        return given;
    }
    let space = space.min(room / count as f32 / 2.0);
    let width = (room - space * (count - 1) as f32) / count as f32;
    vec![Column { width, space }; count]
}

/// Colour of `w:background`, read from the document.
pub fn background(tag: &Start) -> Option<crate::props::Rgb> {
    tag.attr("color").and_then(|c| hex_color(&c))
}

/// Whether the settings say that the background is to be shown.
pub fn shows_background(text: &str) -> bool {
    text.contains("displayBackgroundShape")
}

/// Tab stops of a level that are real stops.
pub fn real_stops(tabs: &[TabStop]) -> impl Iterator<Item = &TabStop> {
    tabs.iter().filter(|tab| tab.kind != crate::props::TabKind::Clear)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::{FontName, LineRule};

    const W: &str = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'";

    #[test]
    fn reads_styles() {
        let text = format!(
            "<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val='22'/></w:rPr></w:rPrDefault>\
             <w:pPrDefault><w:pPr><w:spacing w:after='160' w:line='259' w:lineRule='auto'/></w:pPr></w:pPrDefault></w:docDefaults>\
             <w:style w:type='paragraph' w:default='1' w:styleId='Normal'><w:name w:val='Normal'/></w:style>\
             <w:style w:type='paragraph' w:styleId='H1'><w:basedOn w:val='Normal'/><w:pPr><w:keepNext/></w:pPr><w:rPr><w:b/></w:rPr></w:style>\
             <w:style w:type='table' w:styleId='T'><w:tblPr><w:tblBorders><w:top w:val='single' w:sz='4'/></w:tblBorders></w:tblPr>\
             <w:tblStylePr w:type='firstRow'><w:rPr><w:b/></w:rPr><w:tcPr><w:shd w:val='clear' w:fill='FF0000'/></w:tcPr></w:tblStylePr></w:style></w:styles>"
        );
        let styles = styles(&text);
        assert_eq!(styles.paragraph.as_deref(), Some("Normal"));
        assert_eq!(styles.default_run.size, Some(11.0));
        assert_eq!(styles.default_para.line, Some(LineRule::Multiple(259.0 / 240.0)));
        assert_eq!(styles.all["H1"].own.run.bold, Some(true));
        assert!(styles.all["T"].own.table.border_top.unwrap().is_some());
        assert_eq!(styles.all["T"].parts[0].0, TablePart::FirstRow);
        assert!(styles.all["T"].parts[0].1.cell.shade.is_some());
    }

    #[test]
    fn reads_numbering() {
        let text = format!(
            "<w:numbering {W}><w:abstractNum w:abstractNumId='3'><w:lvl w:ilvl='1'><w:start w:val='4'/><w:numFmt w:val='lowerLetter'/>\
             <w:lvlText w:val='%2)'/><w:rPr><w:rFonts w:ascii='Symbol'/></w:rPr></w:lvl></w:abstractNum>\
             <w:num w:numId='1'><w:abstractNumId w:val='3'/><w:lvlOverride w:ilvl='1'><w:startOverride w:val='7'/></w:lvlOverride></w:num></w:numbering>"
        );
        let lists = numbering(&text, |_| None);
        let level = lists.level(1, 1).unwrap();
        assert_eq!((level.start, level.format, &*level.text), (4, NumberFormat::LowerLetter, "%2)"));
        assert_eq!(level.run.font_latin, Some(FontName::Name("Symbol".into())));
        assert_eq!(lists.lists[&1].starts, [(1, 7)]);
    }

    #[test]
    fn reads_sections() {
        let read = |inner: &str| {
            let text = format!("<w:sectPr {W}>{inner}</w:sectPr>");
            let mut xml = Reader::new(&text);
            xml.root();
            section(&mut xml, &Settings::default(), |_| None)
        };
        let s = read("<w:pgSz w:w='11906' w:h='16838'/><w:pgMar w:left='1440' w:right='1440' w:top='-720'/><w:cols w:num='2' w:space='720'/>");
        assert_eq!((s.width, s.margins.top), (595.3, -36.0));
        assert_eq!(s.columns.len(), 2);
        assert!((s.columns[0].width - (595.3 - 144.0 - 36.0) / 2.0).abs() < 0.01);
        let s = read("<w:cols w:num='2' w:equalWidth='0'><w:col w:w='2000' w:space='100'/><w:col w:w='4000'/></w:cols>");
        assert_eq!(s.columns, [Column { width: 100.0, space: 5.0 }, Column { width: 200.0, space: 0.0 }]);
        assert_eq!(read("<w:pgSz w:w='0' w:h='99999999'/>").height, 3000.0);
        assert_eq!(read("").columns.len(), 1);
    }

    #[test]
    fn theme_fonts() {
        let text = "<a:theme xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'><a:themeElements><a:fontScheme>\
            <a:majorFont><a:latin typeface='Cambria'/><a:ea typeface=''/><a:font script='Jpan' typeface='ＭＳ ゴシック'/></a:majorFont>\
            <a:minorFont><a:latin typeface='Calibri'/></a:minorFont></a:fontScheme></a:themeElements></a:theme>";
        let fonts = ThemeFonts::read(text, Some("Jpan"));
        let get = |major, script| fonts.get(ThemeFont { major, script }).map(|f| &**f);
        assert_eq!(get(true, FontSlot::Latin), Some("Cambria"));
        assert_eq!(get(true, FontSlot::EastAsian), Some("ＭＳ ゴシック"));
        assert_eq!(get(false, FontSlot::Latin), Some("Calibri"));
        assert_eq!(get(false, FontSlot::EastAsian), None);
    }
}
