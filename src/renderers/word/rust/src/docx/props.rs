//! Reads `w:rPr`, `w:pPr`, `w:tblPr`, `w:trPr` and `w:tcPr`.

use super::measure::{border, hex_color, length, line_style, shading, switch, twips, width};
use crate::model::Merge;
use crate::props::*;
use std::borrow::Cow;
use std::rc::Rc;
use uniview_opc::xml::{Ns, Reader, Start};
use uniview_text::Leader;

fn val<'a>(tag: &Start<'a>) -> Cow<'a, str> {
    tag.attr("val").unwrap_or_default()
}

/// The children of the element that just started, which are its properties.
pub fn run_props(xml: &mut Reader) -> RunProps {
    let depth = xml.depth();
    let mut p = RunProps::default();
    while let Some(tag) = xml.child(depth) {
        if tag.ns == Ns::Word {
            run_prop(&mut p, &tag);
        }
    }
    p
}

fn run_prop(p: &mut RunProps, tag: &Start) {
    let on = || Some(switch(tag));
    match tag.name {
        "rStyle" => p.style = Some(val(tag).into()),
        "rFonts" => fonts(p, tag),
        "b" => p.bold = on(),
        "bCs" => p.bold_complex = on(),
        "i" => p.italic = on(),
        "iCs" => p.italic_complex = on(),
        "caps" => p.caps = on(),
        "smallCaps" => p.small_caps = on(),
        "strike" => p.strike = on(),
        "dstrike" => p.double_strike = on(),
        "outline" => p.outline = on(),
        "shadow" => p.shadow = on(),
        "emboss" => p.emboss = on(),
        "imprint" => p.imprint = on(),
        "vanish" => p.hidden = on(),
        "rtl" => p.rtl = on(),
        "cs" => p.complex = on(),
        "color" => p.color = Some(hex_color(&val(tag))),
        "spacing" => p.spacing = twips(tag, "val"),
        "w" => p.scale = length(val(tag).trim_end_matches('%'), 100.0).map(|s| s.clamp(0.01, 6.0)),
        "position" => p.raise = length(&val(tag), 2.0),
        "sz" => p.size = font_size(tag),
        "szCs" => p.size_complex = font_size(tag),
        "highlight" => p.highlight = Some(hex_color(&val(tag))),
        "shd" => p.shade = Some(shading(tag)),
        "bdr" => p.border = border(tag),
        "fitText" => p.fit_width = twips(tag, "val").filter(|w| *w > 0.0),
        "u" => p.underline = underline(tag),
        "em" => {
            p.emphasis = Some(match &*val(tag) {
                "none" => '\0',
                "comma" => '﹅',
                "circle" => '○',
                _ => '•',
            });
        }
        "vertAlign" => {
            p.vertical = Some(match &*val(tag) {
                "superscript" => VerticalAlign::Superscript,
                "subscript" => VerticalAlign::Subscript,
                _ => VerticalAlign::Baseline,
            });
        }
        _ => {}
    }
}

/// `None` when the file only gives the underline a colour.
fn underline(tag: &Start) -> Option<Option<Underline>> {
    let name = tag.attr("val")?;
    let style = match &*name {
        "words" | "thick" => LineStyle::Single,
        "dashDotHeavy" => LineStyle::DotDash,
        "dashDotDotHeavy" => LineStyle::DotDotDash,
        "wavyHeavy" => LineStyle::Wave,
        _ => match line_style(name.trim_end_matches("Heavy")) {
            Some(style) => style,
            None => return Some(None),
        },
    };
    Some(Some(Underline {
        style,
        color: tag.attr("color").and_then(|c| hex_color(&c)),
        words_only: name == "words",
        thick: name == "thick" || name.ends_with("Heavy"),
    }))
}

fn font_size(tag: &Start) -> Option<f32> {
    length(&val(tag), 2.0).filter(|size| *size > 0.0).map(|size| size.clamp(0.5, 1638.0))
}

fn fonts(p: &mut RunProps, tag: &Start) {
    let set = |slot: &mut Option<FontName>, name: &str, theme: &str| {
        if let Some(theme) = tag.attr(theme).and_then(|t| theme_font(&t)) {
            *slot = Some(FontName::Theme(theme));
        } else if let Some(name) = tag.attr(name).filter(|n| !n.trim().is_empty()) {
            *slot = Some(FontName::Name(name.into()));
        }
    };
    set(&mut p.font_latin, "ascii", "asciiTheme");
    set(&mut p.font_high, "hAnsi", "hAnsiTheme");
    set(&mut p.font_east_asian, "eastAsia", "eastAsiaTheme");
    set(&mut p.font_complex, "cs", "cstheme");
    if let Some(hint) = tag.attr("hint") {
        p.hint_east_asian = Some(hint == "eastAsia");
    }
}

fn theme_font(name: &str) -> Option<ThemeFont> {
    let (major, rest) = match name.strip_prefix("major") {
        Some(rest) => (true, rest),
        None => (false, name.strip_prefix("minor")?),
    };
    let script = match rest {
        "EastAsia" => FontSlot::EastAsian,
        "Bidi" => FontSlot::Complex,
        _ => FontSlot::Latin,
    };
    Some(ThemeFont { major, script })
}

/// What a `w:pPr` says about more than its paragraph.
#[derive(Default)]
pub struct ParaExtras {
    pub style: Option<Rc<str>>,
    pub tabs: Vec<TabStop>,
    pub mark: RunProps,
    /// The paragraph mark was deleted: the next paragraph goes on in this one.
    pub joins_next: bool,
    pub section: bool,
}

pub fn para_props(xml: &mut Reader) -> (ParaProps, ParaExtras) {
    let depth = xml.depth();
    let (mut p, mut extras) = (ParaProps::default(), ParaExtras::default());
    while let Some(tag) = xml.child(depth) {
        if tag.ns != Ns::Word {
            continue;
        }
        let on = || Some(switch(&tag));
        match tag.name {
            "pStyle" => extras.style = Some(val(&tag).into()),
            "keepNext" => p.keep_next = on(),
            "keepLines" => p.keep_lines = on(),
            "pageBreakBefore" => p.page_break_before = on(),
            "widowControl" => p.widow_control = on(),
            "suppressLineNumbers" => p.suppress_line_numbers = on(),
            "contextualSpacing" => p.contextual_spacing = on(),
            "mirrorIndents" => p.mirror_indents = on(),
            "bidi" => p.rtl = on(),
            "snapToGrid" => p.snap_to_grid = on(),
            "kinsoku" => p.kinsoku = on(),
            "wordWrap" => p.whole_words = on(),
            "overflowPunct" => p.hanging_punctuation = on(),
            "jc" => p.align = align(&val(&tag)),
            "shd" => p.shade = Some(shading(&tag)),
            "outlineLvl" => p.outline_level = tag.int("val").map(|n| n.clamp(0, 9) as u8),
            "ind" => indent(&mut p, &tag),
            "spacing" => spacing(&mut p, &tag),
            "framePr" => p.frame = Some(frame(&tag)),
            "numPr" => p.list = Some(list_ref(xml)),
            "sectPr" => extras.section = true,
            "tabs" => {
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    extras.tabs.extend(tab_stop(&tag));
                }
            }
            "pBdr" => borders(xml, |name, border| match name {
                "top" => p.border_top = border,
                "bottom" => p.border_bottom = border,
                "left" | "start" => p.border_left = border,
                "right" | "end" => p.border_right = border,
                "between" => p.border_between = border,
                _ => {}
            }),
            "rPr" => {
                let depth = xml.depth();
                while let Some(tag) = xml.child(depth) {
                    match tag.name {
                        "del" | "moveFrom" if tag.ns == Ns::Word => extras.joins_next = true,
                        _ if tag.ns == Ns::Word => run_prop(&mut extras.mark, &tag),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (p, extras)
}

fn list_ref(xml: &mut Reader) -> ListRef {
    let mut list = ListRef::default();
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "numId" => list.number = tag.int("val").and_then(|n| u32::try_from(n).ok()),
            "ilvl" => list.level = tag.int("val").map(|n| n.clamp(0, 8) as u8),
            _ => {}
        }
    }
    list
}

pub fn align(name: &str) -> Option<Align> {
    Some(match name {
        "left" | "start" | "numTab" => Align::Start,
        "right" | "end" => Align::End,
        "center" => Align::Center,
        "both" | "mediumKashida" | "highKashida" | "lowKashida" | "justified" => Align::Justify,
        "distribute" | "thaiDistribute" => Align::Distribute,
        _ => return None,
    })
}

fn indent(p: &mut ParaProps, tag: &Start) {
    let either = |a: &str, b: &str| twips(tag, a).or_else(|| twips(tag, b));
    p.indent_start = either("start", "left").or(p.indent_start);
    p.indent_end = either("end", "right").or(p.indent_end);
    p.first_line = twips(tag, "hanging").map(|n| -n).or_else(|| twips(tag, "firstLine")).or(p.first_line);
    let chars = |a: &str, b: &str| tag.num(a).or_else(|| tag.num(b)).map(|n| n as f32 / 100.0);
    p.indent_start_chars = chars("startChars", "leftChars").or(p.indent_start_chars);
    p.indent_end_chars = chars("endChars", "rightChars").or(p.indent_end_chars);
    let hanging = tag.num("hangingChars").map(|n| -n);
    p.first_line_chars = hanging.or_else(|| tag.num("firstLineChars")).map(|n| n as f32 / 100.0).or(p.first_line_chars);
}

fn spacing(p: &mut ParaProps, tag: &Start) {
    p.space_before = twips(tag, "before").map(|n| n.max(0.0)).or(p.space_before);
    p.space_after = twips(tag, "after").map(|n| n.max(0.0)).or(p.space_after);
    // In hundredths of a line of 12 points.
    let lines = |name: &str| tag.num(name).filter(|n| *n > 0.0).map(|n| n as f32 * 0.12);
    p.space_before = lines("beforeLines").or(p.space_before);
    p.space_after = lines("afterLines").or(p.space_after);
    p.space_before_auto = tag.flag("beforeAutospacing").or(p.space_before_auto);
    p.space_after_auto = tag.flag("afterAutospacing").or(p.space_after_auto);
    if let Some(line) = tag.attr("line") {
        let points = length(&line, 20.0).unwrap_or(12.0).abs();
        p.line = Some(match tag.attr("lineRule").as_deref() {
            Some("exact") => LineRule::Exactly(points),
            Some("atLeast") => LineRule::AtLeast(points),
            _ if points == 0.0 => LineRule::Multiple(1.0),
            _ => LineRule::Multiple(points / 12.0),
        });
    }
}

fn tab_stop(tag: &Start) -> Option<TabStop> {
    let kind = match &*val(tag) {
        "center" => TabKind::Center,
        "right" | "end" => TabKind::End,
        "decimal" => TabKind::Decimal,
        "bar" => TabKind::Bar,
        "clear" => TabKind::Clear,
        _ => TabKind::Start,
    };
    Some(TabStop { position: twips(tag, "pos")?, kind, leader: leader(tag.attr("leader").as_deref()) })
}

pub fn leader(name: Option<&str>) -> Leader {
    match name {
        Some("dot") => Leader::Dot,
        Some("hyphen") => Leader::Hyphen,
        Some("underscore" | "heavy") => Leader::Underscore,
        Some("middleDot") => Leader::MiddleDot,
        _ => Leader::None,
    }
}

fn frame(tag: &Start) -> Frame {
    let drop = match tag.attr("dropCap").as_deref() {
        Some("drop" | "margin") => tag.int("lines").unwrap_or(1).clamp(1, 10) as u32,
        _ => 0,
    };
    let height = twips(tag, "h").filter(|h| *h > 0.0).map(|h| match tag.attr("hRule").as_deref() {
        Some("exact") => RowHeight::Exactly(h),
        _ => RowHeight::AtLeast(h),
    });
    Frame {
        width: twips(tag, "w").filter(|w| *w > 0.0),
        height,
        x: position(tag, "xAlign", "x"),
        y: position(tag, "yAlign", "y"),
        from_x: origin_x(tag.attr("hAnchor").as_deref(), Origin::Column),
        from_y: origin_y(tag.attr("vAnchor").as_deref(), Origin::Paragraph),
        space_x: twips(tag, "hSpace").unwrap_or(0.0),
        space_y: twips(tag, "vSpace").unwrap_or(0.0),
        drop,
        drop_in_margin: tag.attr("dropCap").as_deref() == Some("margin"),
        wrap: !matches!(tag.attr("wrap").as_deref(), Some("none" | "notBeside" | "through")),
    }
}

/// Position of a frame or floating table.
pub fn position(tag: &Start, align: &str, offset: &str) -> Position {
    match tag.attr(align).as_deref() {
        Some("left" | "top") => Position::Start,
        Some("center") => Position::Center,
        Some("right" | "bottom") => Position::End,
        Some("inside") => Position::Inside,
        Some("outside") => Position::Outside,
        _ => Position::Offset(twips(tag, offset).unwrap_or(0.0)),
    }
}

pub fn origin_x(name: Option<&str>, other: Origin) -> Origin {
    match name {
        Some("page") => Origin::Page,
        Some("margin") => Origin::Margin,
        Some("text" | "column") => Origin::Column,
        Some("character" | "char") => Origin::Character,
        Some("leftMargin" | "left-margin-area") => Origin::LeftMargin,
        Some("rightMargin" | "right-margin-area") => Origin::RightMargin,
        Some("insideMargin" | "inner-margin-area") => Origin::InsideMargin,
        Some("outsideMargin" | "outer-margin-area") => Origin::OutsideMargin,
        _ => other,
    }
}

pub fn origin_y(name: Option<&str>, other: Origin) -> Origin {
    match name {
        Some("page") => Origin::Page,
        Some("margin") => Origin::Margin,
        Some("text" | "paragraph") => Origin::Paragraph,
        Some("line") => Origin::Line,
        Some("topMargin" | "top-margin-area" | "insideMargin" | "inner-margin-area") => Origin::TopMargin,
        Some("bottomMargin" | "bottom-margin-area" | "outsideMargin" | "outer-margin-area") => Origin::BottomMargin,
        _ => other,
    }
}

fn borders(xml: &mut Reader, mut each: impl FnMut(&str, BorderChoice)) {
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        each(tag.name, border(&tag));
    }
}

fn margins(xml: &mut Reader, mut each: impl FnMut(&str, f32)) {
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        if let Width::Points(points) = width(&tag) {
            each(tag.name, points.max(0.0));
        }
    }
}

/// One child of `w:tblPr` or `w:tblPrEx`.
pub fn table_prop(p: &mut TableProps, tag: &Start, xml: &mut Reader) {
    match tag.name {
        "jc" => p.align = align(&val(tag)),
        "tblInd" => {
            if let Width::Points(points) = width(tag) {
                p.indent = Some(points);
            }
        }
        "tblW" => p.width = Some(width(tag)),
        "tblLayout" => p.fixed = Some(tag.attr("type").as_deref() == Some("fixed")),
        "tblCellSpacing" => {
            if let Width::Points(points) = width(tag) {
                p.cell_spacing = Some(points.max(0.0));
            }
        }
        "tblStyleRowBandSize" => p.row_band = tag.int("val").map(|n| n.clamp(1, 1000) as u32),
        "tblStyleColBandSize" => p.column_band = tag.int("val").map(|n| n.clamp(1, 1000) as u32),
        "bidiVisual" => p.rtl = Some(switch(tag)),
        "shd" => p.shade = Some(shading(tag)),
        "tblBorders" => borders(xml, |name, border| match name {
            "top" => p.border_top = border,
            "bottom" => p.border_bottom = border,
            "left" | "start" => p.border_left = border,
            "right" | "end" => p.border_right = border,
            "insideH" => p.inside_h = border,
            "insideV" => p.inside_v = border,
            _ => {}
        }),
        "tblCellMar" => margins(xml, |name, points| match name {
            "top" => p.margin_top = Some(points),
            "bottom" => p.margin_bottom = Some(points),
            "left" | "start" => p.margin_left = Some(points),
            "right" | "end" => p.margin_right = Some(points),
            _ => {}
        }),
        _ => {}
    }
}

pub fn table_props(xml: &mut Reader) -> TableProps {
    let depth = xml.depth();
    let mut p = TableProps::default();
    while let Some(tag) = xml.child(depth) {
        table_prop(&mut p, &tag, xml);
    }
    p
}

/// What only a row has, besides its properties.
#[derive(Default)]
pub struct RowExtras {
    pub before: u32,
    pub after: u32,
    pub before_width: Width,
    pub hidden: bool,
}

pub fn row_props(xml: &mut Reader) -> (RowProps, RowExtras) {
    let depth = xml.depth();
    let (mut p, mut extras) = (RowProps::default(), RowExtras::default());
    while let Some(tag) = xml.child(depth) {
        let columns = || tag.int("val").unwrap_or(0).clamp(0, 1000) as u32;
        match tag.name {
            "cantSplit" => p.cant_split = Some(switch(&tag)),
            "tblHeader" => p.header = Some(switch(&tag)),
            "jc" => p.align = align(&val(&tag)),
            "trHeight" => {
                let height = twips(&tag, "val").unwrap_or(0.0).max(0.0);
                p.height = Some(match tag.attr("hRule").as_deref() {
                    Some("exact") => RowHeight::Exactly(height),
                    _ => RowHeight::AtLeast(height),
                });
            }
            "gridBefore" => extras.before = columns(),
            "gridAfter" => extras.after = columns(),
            "wBefore" => extras.before_width = width(&tag),
            "hidden" => extras.hidden |= switch(&tag),
            // A deleted row is gone in the final text.
            "del" => extras.hidden = true,
            _ => {}
        }
    }
    (p, extras)
}

/// Cell properties, columns spanned, and whether it is merged over rows.
pub fn cell_props(xml: &mut Reader) -> (CellProps, u32, Merge) {
    let depth = xml.depth();
    let (mut p, mut span, mut merge) = (CellProps::default(), 1, Merge::None);
    while let Some(tag) = xml.child(depth) {
        match tag.name {
            "tcW" => p.width = Some(width(&tag)),
            "gridSpan" => span = tag.int("val").unwrap_or(1).clamp(1, 1000) as u32,
            "vMerge" => {
                let starts = tag.attr("val").as_deref() == Some("restart");
                merge = if starts { Merge::Start } else { Merge::Continue };
            }
            "shd" => p.shade = Some(shading(&tag)),
            "noWrap" => p.no_wrap = Some(switch(&tag)),
            "tcFitText" => p.fit_text = Some(switch(&tag)),
            "hideMark" => p.hide_mark = Some(switch(&tag)),
            "vAlign" => {
                p.align = Some(match &*val(&tag) {
                    "center" => CellAlign::Center,
                    "bottom" => CellAlign::Bottom,
                    _ => CellAlign::Top,
                });
            }
            "textDirection" => p.direction = Some(direction(&val(&tag))),
            "tcBorders" => borders(xml, |name, border| match name {
                "top" => p.border_top = border,
                "bottom" => p.border_bottom = border,
                "left" | "start" => p.border_left = border,
                "right" | "end" => p.border_right = border,
                "insideH" => p.inside_h = border,
                "insideV" => p.inside_v = border,
                "tl2br" => p.diagonal_down = border,
                "tr2bl" => p.diagonal_up = border,
                _ => {}
            }),
            "tcMar" => margins(xml, |name, points| match name {
                "top" => p.margin_top = Some(points),
                "bottom" => p.margin_bottom = Some(points),
                "left" | "start" => p.margin_left = Some(points),
                "right" | "end" => p.margin_right = Some(points),
                _ => {}
            }),
            _ => {}
        }
    }
    (p, span, merge)
}

pub fn direction(name: &str) -> TextDirection {
    match name {
        "tbRl" | "rl" | "tbRlV" | "rlV" | "tbLrV" | "lrV" => TextDirection::Down,
        "btLr" | "lr" => TextDirection::Up,
        _ => TextDirection::Horizontal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'";

    fn run(inner: &str) -> RunProps {
        let text = format!("<w:rPr {W}>{inner}</w:rPr>");
        let mut xml = Reader::new(&text);
        xml.root();
        run_props(&mut xml)
    }

    fn para(inner: &str) -> (ParaProps, ParaExtras) {
        let text = format!("<w:pPr {W}>{inner}</w:pPr>");
        let mut xml = Reader::new(&text);
        xml.root();
        para_props(&mut xml)
    }

    #[test]
    fn text_properties() {
        let p = run("<w:b/><w:i w:val='0'/><w:sz w:val='23'/><w:color w:val='auto'/><w:u w:val='wavyDouble' w:color='FF0000'/>\
            <w:rFonts w:asciiTheme='minorHAnsi' w:ascii='X' w:eastAsia='MS Mincho' w:cstheme='majorBidi'/><w:nonsense/>");
        assert_eq!((p.bold, p.italic, p.size, p.color), (Some(true), Some(false), Some(11.5), Some(None)));
        let underline = p.underline.unwrap().unwrap();
        assert_eq!((underline.style, underline.color), (LineStyle::DoubleWave, Some(Rgb(255, 0, 0))));
        assert_eq!(p.font_latin, Some(FontName::Theme(ThemeFont { major: false, script: FontSlot::Latin })));
        assert_eq!(p.font_east_asian, Some(FontName::Name("MS Mincho".into())));
        assert_eq!(p.font_high, None);
        assert_eq!(run("<w:u w:val='none'/>").underline, Some(None));
        assert_eq!(run("<w:sz w:val='3mm'/>").size.map(|s| (s * 10.0).round()), Some(85.0));
    }

    #[test]
    fn paragraph_properties() {
        let (p, extras) = para("<w:pStyle w:val='A'/><w:ind w:left='720' w:hanging='360'/>\
            <w:spacing w:before='120' w:line='360' w:lineRule='auto'/><w:numPr><w:ilvl w:val='2'/><w:numId w:val='4'/></w:numPr>\
            <w:tabs><w:tab w:val='right' w:pos='9000' w:leader='dot'/></w:tabs><w:rPr><w:del w:id='1'/><w:b/></w:rPr><w:jc w:val='both'/>");
        assert_eq!((p.indent_start, p.first_line, p.space_before), (Some(36.0), Some(-18.0), Some(6.0)));
        assert_eq!(p.line, Some(LineRule::Multiple(1.5)));
        assert_eq!(p.list, Some(ListRef { number: Some(4), level: Some(2) }));
        assert_eq!(p.align, Some(Align::Justify));
        assert_eq!(extras.tabs, [TabStop { position: 450.0, kind: TabKind::End, leader: Leader::Dot }]);
        assert!(extras.joins_next && extras.mark.bold == Some(true) && extras.style.as_deref() == Some("A"));
    }
}
