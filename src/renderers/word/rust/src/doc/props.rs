//! What the changes in a `.doc` file mean for text, paragraphs and sections.

use super::sprm::{sprms, Sprm};
use crate::model::*;
use crate::numbers::format_of_code;
use crate::props::{Frame, *};
use std::rc::Rc;
use uniview_drawing::data::Data;
use uniview_text::Leader;

/// Properties of text, with what is only known about old files.
#[derive(Clone, Debug, Default)]
pub struct RunLook {
    pub props: RunProps,
    /// The characters stand for something else, such as a picture.
    pub special: bool,
    /// Font and character of a symbol.
    pub symbol: Option<(u16, u16)>,
    /// Where the picture is in the data stream.
    pub picture: Option<usize>,
    /// The place in the data stream holds the settings of a form.
    pub is_form: bool,
    pub deleted: bool,
    /// Switches that are the opposite of what the style says.
    pub opposite: Vec<u16>,
}

pub fn run(look: &mut RunLook, list: &[u8], fonts: &[Rc<str>]) {
    for sprm in sprms(list) {
        run_change(look, &sprm, fonts);
    }
}

fn run_change(look: &mut RunLook, sprm: &Sprm, fonts: &[Rc<str>]) {
    let value = sprm.value;
    let font = || fonts.get(usize::from(value.u16(0))).filter(|name| !name.is_empty()).map(|name| FontName::Name(name.clone()));
    match sprm.code {
        0x0800 => look.deleted = sprm.is_on(),
        0x0855 => look.special = sprm.is_on(),
        0x0806 => look.is_form = sprm.is_on(),
        0x6A03 => look.picture = Some(value.u32(0) as usize),
        0x6A09 => look.symbol = Some((value.u16(0), value.u16(2))),
        // Back to the looks of the style, but for what the text is.
        0x2A33 => look.props = RunProps { style: look.props.style.take(), ..RunProps::default() },
        _ => {}
    }
    let p = &mut look.props;
    if let Some(slot) = switch(p, sprm.code) {
        match value.u8(0) {
            0x80 => *slot = None,
            0x81 => look.opposite.push(sprm.code),
            on => *slot = Some(on & 1 != 0),
        }
        return;
    }
    match sprm.code {
        0x4A30 => p.style = Some(style_name(value.u16(0))),
        0x4A4F => p.font_latin = font().or(p.font_latin.take()),
        0x4A50 => p.font_east_asian = font().or(p.font_east_asian.take()),
        0x4A51 => p.font_high = font().or(p.font_high.take()),
        0x4A5E => p.font_complex = font().or(p.font_complex.take()),
        0x4A43 => p.size = half_points(value),
        0x4A61 => p.size_complex = half_points(value),
        0x2A0C => p.highlight = Some(index_color(value.u8(0))),
        0x2A42 => p.color = Some(index_color(value.u8(0))),
        0x6870 => p.color = Some(color(value.u32(0))),
        0x2A3E => p.underline = Some(underline(value.u8(0), p.underline.flatten().and_then(|u| u.color))),
        0x6877 => {
            if let Some(Some(underline)) = &mut p.underline {
                underline.color = color(value.u32(0));
            }
        }
        0x8840 => p.spacing = Some(sprm.points().clamp(-1584.0, 1584.0)),
        0x4845 => p.raise = Some((f32::from(value.i16(0)) / 2.0).clamp(-1584.0, 1584.0)),
        0x2A48 => {
            p.vertical = Some(match value.u8(0) {
                1 => VerticalAlign::Superscript,
                2 => VerticalAlign::Subscript,
                _ => VerticalAlign::Baseline,
            });
        }
        0x4852 => p.scale = Some((f32::from(value.u16(0)) / 100.0).clamp(0.01, 6.0)),
        0x6865 => p.border = Some(old_border(value)),
        0xCA72 => p.border = Some(border(value)),
        0x4866 => p.shade = Some(old_shade(value.u16(0))),
        0xCA71 => p.shade = Some(shade(value)),
        0x286F => p.hint_east_asian = Some(value.u8(0) == 1),
        0xCA76 => p.fit_width = Some((value.u32(0) as f32 / 20.0).min(1584.0)).filter(|width| *width > 0.0),
        0x2A34 => p.emphasis = Some(match value.u8(0) {
            1 => '・',
            2 => '、',
            3 => '゜',
            4 => '．',
            _ => return,
        }),
        _ => {}
    }
}

/// The switch that a change turns on or off.
pub fn switch(p: &mut RunProps, code: u16) -> Option<&mut Option<bool>> {
    Some(match code {
        0x0835 => &mut p.bold,
        0x0836 => &mut p.italic,
        0x0837 => &mut p.strike,
        0x0838 => &mut p.outline,
        0x0839 => &mut p.shadow,
        0x083A => &mut p.small_caps,
        0x083B => &mut p.caps,
        0x083C => &mut p.hidden,
        0x2A53 => &mut p.double_strike,
        0x0854 => &mut p.imprint,
        0x0858 => &mut p.emboss,
        0x085A => &mut p.rtl,
        0x085C => &mut p.bold_complex,
        0x085D => &mut p.italic_complex,
        _ => return None,
    })
}

/// Styles have numbers, which serve as their names.
pub fn style_name(number: u16) -> Rc<str> {
    number.to_string().into()
}

fn half_points(value: Data) -> Option<f32> {
    Some(f32::from(value.u16(0)) / 2.0).filter(|size| (0.5..=1638.0).contains(size))
}

/// One of the 16 colours that Word began with. `None`: automatic.
fn index_color(index: u8) -> MaybeAuto {
    const COLORS: [u32; 16] = [
        0x000000, 0x0000FF, 0x00FFFF, 0x00FF00, 0xFF00FF, 0xFF0000, 0xFFFF00, 0xFFFFFF, 0x000080, 0x008080, 0x008000, 0x800080,
        0x800000, 0x808000, 0x808080, 0xC0C0C0,
    ];
    let [_, red, green, blue] = COLORS.get(usize::from(index).checked_sub(1)?)?.to_be_bytes();
    Some(Rgb(red, green, blue))
}

pub fn color(value: u32) -> MaybeAuto {
    let [red, green, blue, auto] = value.to_le_bytes();
    (auto != 0xFF).then_some(Rgb(red, green, blue))
}

fn underline(kind: u8, color: MaybeAuto) -> Option<Underline> {
    let style = match kind {
        0 | 5 => return None,
        3 => LineStyle::Double,
        4 | 20 => LineStyle::Dotted,
        7 | 23 => LineStyle::Dashed,
        9 | 25 => LineStyle::DotDash,
        10 | 26 => LineStyle::DotDotDash,
        11 | 27 => LineStyle::Wave,
        39 | 55 => LineStyle::LongDash,
        43 => LineStyle::DoubleWave,
        _ => LineStyle::Single,
    };
    Some(Underline { style, color, words_only: kind == 2, thick: matches!(kind, 6 | 20 | 23 | 25..=27 | 55) })
}

fn line(kind: u8, eighths: u8, space: u8, color: MaybeAuto) -> Option<Border> {
    let style = match kind {
        0 | 255 => return None,
        2 => LineStyle::Thick,
        3 => LineStyle::Double,
        6 => LineStyle::Dotted,
        7 | 22 => LineStyle::Dashed,
        8 | 23 => LineStyle::DotDash,
        9 => LineStyle::DotDotDash,
        10 => LineStyle::Triple,
        11 | 13 | 14 | 16 | 17 | 19 => LineStyle::ThinThick,
        12 | 15 | 18 => LineStyle::ThickThin,
        20 => LineStyle::Wave,
        21 => LineStyle::DoubleWave,
        _ => LineStyle::Single,
    };
    Some(Border { style, width: f32::from(eighths.max(2)) / 8.0, space: f32::from(space & 0x1F), color })
}

/// A line as Word 97 writes it, in four bytes.
pub fn old_border(value: Data) -> Option<Border> {
    line(value.u8(1), value.u8(0), value.u8(3), index_color(value.u8(2)))
}

/// A line with any colour, in eight bytes.
pub fn border(value: Data) -> Option<Border> {
    line(value.u8(5), value.u8(4), value.u8(6), color(value.u32(0)))
}

fn mixed(front: MaybeAuto, back: MaybeAuto, pattern: u16) -> MaybeAuto {
    let part = match pattern {
        0 | 0xFFFF => return back,
        1 => 1.0,
        2 => 0.05,
        3 => 0.1,
        4 => 0.2,
        5 => 0.25,
        6 => 0.3,
        7 => 0.4,
        8 => 0.5,
        9 => 0.6,
        10 => 0.7,
        11 => 0.75,
        12 => 0.8,
        13 => 0.9,
        // Stripes and checks come out as their average shade.
        14..=19 => 0.5,
        20..=25 => 0.25,
        35..=62 => [
            2.5, 7.5, 12.5, 15.0, 17.5, 22.5, 27.5, 32.5, 35.0, 37.5, 42.5, 45.0, 47.5, 52.5, 55.0, 57.5, 62.5, 65.0, 67.5, 72.5,
            77.5, 82.5, 85.0, 87.5, 92.5, 95.0, 97.5, 97.5,
        ][usize::from(pattern - 35)] / 100.0,
        _ => return back,
    };
    Some(front.unwrap_or(Rgb::BLACK).over(back.unwrap_or(Rgb::WHITE), part))
}

pub fn old_shade(value: u16) -> MaybeAuto {
    if value == 0xFFFF {
        return None;
    }
    mixed(index_color(value as u8 & 0x1F), index_color((value >> 5) as u8 & 0x1F), value >> 10)
}

pub fn shade(value: Data) -> MaybeAuto {
    mixed(color(value.u32(0)), color(value.u32(4)), value.u16(8))
}

/// Properties of a paragraph, and where it stands in tables.
#[derive(Clone, Debug, Default)]
pub struct ParaLook {
    pub props: ParaProps,
    pub tabs: Vec<TabStop>,
    /// How many tables it is in.
    pub depth: usize,
    in_table: bool,
    /// It is the mark at the end of a row.
    pub ends_row: bool,
    /// It ends a cell of a table inside another one.
    pub ends_inner_cell: bool,
    ends_inner_row: bool,
    /// Another style than the one it was written with.
    pub style: Option<u16>,
    frame: Frame,
    has_frame: bool,
    stands_alone: bool,
}

impl ParaLook {
    pub fn table_depth(&self) -> usize {
        if self.in_table { self.depth.max(1) } else { self.depth }
    }

    pub fn is_row_end(&self) -> bool {
        self.ends_row || self.ends_inner_row
    }

    /// The frame that the paragraph is in, which tables do not have.
    pub fn finish(&mut self) {
        let frame = Frame { wrap: !self.stands_alone, ..self.frame };
        let has_size = frame.drop > 0 || frame.width.is_some() || frame.height.is_some();
        if self.table_depth() == 0 && self.has_frame && (has_size || frame.x != Position::default() || frame.y != Position::default()) {
            self.props.frame = Some(frame);
        }
    }
}

pub fn para(look: &mut ParaLook, list: &[u8]) {
    sprms(list).for_each(|sprm| para_change(look, &sprm));
}

/// All the changes of a paragraph, also those in the data stream.
pub fn with_large<'a>(list: &'a [u8], data: Data<'a>) -> Vec<&'a [u8]> {
    let mut lists = vec![list];
    for sprm in sprms(list).filter(|sprm| matches!(sprm.code, 0x6645 | 0x6646)) {
        let at = sprm.value.u32(0) as usize;
        lists.push(data.part(at.saturating_add(2), usize::from(data.u16(at))));
    }
    lists
}

fn para_change(look: &mut ParaLook, sprm: &Sprm) {
    let value = sprm.value;
    let on = Some(sprm.is_on());
    let length = Some(sprm.points());
    let chars = Some(f32::from(value.i16(0)) / 100.0);
    let p = &mut look.props;
    let frame = &mut look.frame;
    match sprm.code {
        0x2403 | 0x2461 => {
            p.align = Some(match (value.u8(0), sprm.code) {
                (0, 0x2403) => Align::Left,
                (2, 0x2403) => Align::Right,
                (1, _) => Align::Center,
                (2, _) => Align::End,
                (3 | 5 | 7..=9, _) => Align::Justify,
                (4, _) => Align::Distribute,
                _ => Align::Start,
            });
        }
        0x4600 => look.style = Some(value.u16(0)),
        0x2405 => p.keep_lines = on,
        0x2406 => p.keep_next = on,
        0x2407 => p.page_break_before = on,
        0x240C => p.suppress_line_numbers = on,
        0x2431 => p.widow_control = on,
        0x2433 => p.kinsoku = on,
        0x2434 => p.whole_words = on,
        0x2435 => p.hanging_punctuation = on,
        0x2441 => p.rtl = on,
        0x2447 => p.snap_to_grid = on,
        0x245B => p.space_before_auto = on,
        0x245C => p.space_after_auto = on,
        0x246D => p.contextual_spacing = on,
        0x2470 => p.mirror_indents = on,
        0x840E | 0x845D => p.indent_end = length,
        0x840F | 0x845E => p.indent_start = length,
        0x8411 | 0x8460 => p.first_line = length,
        0x4610 | 0x465F => p.indent_start = Some((p.indent_start.unwrap_or(0.0) + sprm.points()).max(0.0)),
        0x4455 => p.indent_end_chars = chars,
        0x4456 => p.indent_start_chars = chars,
        0x4457 => p.first_line_chars = chars,
        0xA413 => p.space_before = Some(f32::from(value.u16(0)) / 20.0),
        0xA414 => p.space_after = Some(f32::from(value.u16(0)) / 20.0),
        0x6412 => {
            let line = f32::from(value.i16(0));
            p.line = Some(match (value.u16(2), line) {
                (1, line) if line > 0.0 => LineRule::Multiple(line / 240.0),
                (_, line) if line < 0.0 => LineRule::Exactly(-line / 20.0),
                (0, line) if line > 0.0 => LineRule::AtLeast(line / 20.0),
                _ => LineRule::Multiple(1.0),
            });
        }
        0x2640 => p.outline_level = Some(value.u8(0)),
        0x260A => p.list = Some(ListRef { level: Some(value.u8(0).min(8)), ..p.list.unwrap_or_default() }),
        0x460B => {
            let number = match value.u16(0) {
                number @ 1..=0x7FE => u32::from(number),
                // The same list, with indents of its own.
                number @ 0xF802.. => 0x1_0000 - u32::from(number),
                _ => 0,
            };
            p.list = Some(ListRef { number: Some(number), ..p.list.unwrap_or_default() });
        }
        0xC60D | 0xC615 => tabs(&mut look.tabs, value, sprm.code == 0xC615),
        0x6424..=0x6428 => *border_of(p, sprm.code - 0x6424) = Some(old_border(value)),
        0xC64E..=0xC652 => *border_of(p, sprm.code - 0xC64E) = Some(border(value)),
        0x442D => p.shade = Some(old_shade(value.u16(0))),
        0xC64D => p.shade = Some(shade(value)),
        0x2416 => look.in_table = sprm.is_on(),
        0x2417 => look.ends_row = sprm.is_on(),
        0x6649 => look.depth = value.u32(0).min(32) as usize,
        0x244B => look.ends_inner_cell = sprm.is_on(),
        0x244C => look.ends_inner_row = sprm.is_on(),
        0x8418 => {
            look.has_frame = true;
            frame.x = match value.i16(0) {
                0 => Position::default(),
                -4 => Position::Center,
                -8 => Position::End,
                -12 => Position::Inside,
                -16 => Position::Outside,
                _ => Position::Offset(sprm.points()),
            };
        }
        0x8419 => {
            look.has_frame = true;
            frame.y = match value.i16(0) {
                0 => Position::default(),
                -4 => Position::Start,
                -8 => Position::Center,
                -12 => Position::End,
                _ => Position::Offset(sprm.points()),
            };
        }
        0x841A => {
            look.has_frame = true;
            frame.width = Some(sprm.points()).filter(|width| *width > 0.0);
        }
        0x261B => (frame.from_x, frame.from_y) = origins(value.u8(0)),
        0x2423 => look.stands_alone = value.u8(0) == 1,
        0x442B => {
            let height = f32::from(value.u16(0) & 0x7FFF) / 20.0;
            let exact = value.u16(0) & 0x8000 == 0;
            frame.height = (height > 0.0).then_some(if exact { RowHeight::Exactly(height) } else { RowHeight::AtLeast(height) });
        }
        0x442C => {
            look.has_frame = true;
            (frame.drop, frame.drop_in_margin) = match value.u8(0) & 7 {
                kind @ 1..=2 => (u32::from(value.u8(0) >> 3).clamp(1, 10), kind == 2),
                _ => (0, false),
            };
        }
        0x842E => frame.space_y = sprm.points().max(0.0),
        0x842F => frame.space_x = sprm.points().max(0.0),
        _ => {}
    }
}

/// What the position of a frame or table is measured from.
pub fn origins(code: u8) -> (Origin, Origin) {
    let across = match code >> 6 {
        1 => Origin::Margin,
        2 => Origin::Page,
        _ => Origin::Column,
    };
    let down = match code >> 4 & 3 {
        0 => Origin::Margin,
        1 => Origin::Page,
        _ => Origin::Paragraph,
    };
    (across, down)
}

fn border_of(p: &mut ParaProps, side: u16) -> &mut BorderChoice {
    match side {
        0 => &mut p.border_top,
        1 => &mut p.border_left,
        2 => &mut p.border_bottom,
        3 => &mut p.border_right,
        _ => &mut p.border_between,
    }
}

fn tabs(tabs: &mut Vec<TabStop>, value: Data, with_distance: bool) {
    let position = |at: usize| f32::from(value.i16(at)) / 20.0;
    let removed = usize::from(value.u8(0));
    let clear = (0..removed).map(|i| TabStop { position: position(1 + 2 * i), kind: TabKind::Clear, leader: Leader::None });
    let after = 1 + removed * if with_distance { 4 } else { 2 };
    let added = usize::from(value.u8(after));
    let stops = (0..added).filter(|i| after + 1 + 2 * added + i < value.len()).map(|i| {
        let look = value.u8(after + 1 + 2 * added + i);
        TabStop {
            position: position(after + 1 + 2 * i),
            kind: match look & 7 {
                1 => TabKind::Center,
                2 => TabKind::End,
                3 => TabKind::Decimal,
                4 => TabKind::Bar,
                _ => TabKind::Start,
            },
            leader: match look >> 3 & 7 {
                1 => Leader::Dot,
                2 => Leader::Hyphen,
                3 | 4 => Leader::Underscore,
                5 => Leader::MiddleDot,
                _ => Leader::None,
            },
        }
    });
    let new: Vec<TabStop> = clear.chain(stops).collect();
    // A stop removed here may be one of the style, so that it has to stay known.
    for tab in new {
        tabs.retain(|old| (old.position - tab.position).abs() > 0.5);
        tabs.push(tab);
    }
}

/// The shape of a section.
pub fn section(list: &[u8], settings: &Settings) -> Section {
    let mut s = Section {
        margins: Edges { top: 72.0, right: 90.0, bottom: 72.0, left: 90.0 },
        footnote_format: settings.footnote_format,
        endnote_format: settings.endnote_format,
        ..Section::default()
    };
    let (mut equal, mut count, mut space, mut restarts) = (true, 1usize, 36.0f32, false);
    let mut columns = [Column::default(); 45];
    let (mut numbers, mut line_restart) = (LineNumbers { start: 1, distance: 18.0, ..LineNumbers::default() }, 0);
    let (mut grid, mut pitch) = (0, 0.0);
    for sprm in sprms(list) {
        let value = sprm.value;
        let points = sprm.points();
        let unsigned = f32::from(value.u16(0)) / 20.0;
        let restart = match value.u8(0) {
            1 => NoteRestart::Section,
            2 => NoteRestart::Page,
            _ => NoteRestart::Never,
        };
        match sprm.code {
            0x3009 => {
                s.start = match value.u8(0) {
                    0 => SectionStart::Continuous,
                    1 => SectionStart::NextColumn,
                    3 => SectionStart::EvenPage,
                    4 => SectionStart::OddPage,
                    _ => SectionStart::NextPage,
                };
            }
            0x300A => s.title_page = sprm.is_on(),
            0x3005 => equal = sprm.is_on(),
            0x500B => count = usize::from(value.u16(0)).min(44) + 1,
            0x900C => space = points.max(0.0),
            0xF203 | 0xF204 => {
                if let Some(column) = columns.get_mut(usize::from(value.u8(0))) {
                    let length = f32::from(value.u16(1)) / 20.0;
                    *if sprm.code == 0xF203 { &mut column.width } else { &mut column.space } = length;
                }
            }
            0x3019 => s.column_line = sprm.is_on(),
            0x300E => s.page_format = Some(format_of_code(u32::from(value.u8(0)))),
            0x3011 => restarts = sprm.is_on(),
            0x501C => s.page_start = Some(i64::from(value.u16(0))),
            0x7044 => s.page_start = Some(i64::from(value.u32(0))),
            0xB017 => s.header_distance = unsigned,
            0xB018 => s.footer_distance = unsigned,
            0xB01F if unsigned >= 10.0 => s.width = unsigned,
            0xB020 if unsigned >= 10.0 => s.height = unsigned,
            0xB021 => s.margins.left = unsigned,
            0xB022 => s.margins.right = unsigned,
            0x9023 => s.margins.top = points,
            0x9024 => s.margins.bottom = points,
            0xB025 => s.gutter = unsigned,
            0x301A => {
                s.align = match value.u8(0) {
                    1 => PageAlign::Center,
                    2 => PageAlign::Justify,
                    3 => PageAlign::Bottom,
                    _ => PageAlign::Top,
                };
            }
            0x3013 => line_restart = value.u8(0),
            0x5015 => numbers.every = u32::from(value.u16(0)).min(100),
            0x9016 if points > 0.0 => numbers.distance = points,
            0x501B => numbers.start = u32::from(value.u16(0)) + 1,
            0x3228 => s.rtl = sprm.is_on(),
            0x322A => s.gutter_right = sprm.is_on(),
            0x702B..=0x702E => *side(&mut s.borders.edges, sprm.code - 0x702B) = old_border(value),
            0xD234..=0xD237 => *side(&mut s.borders.edges, sprm.code - 0xD234) = border(value),
            0x522F => {
                let look = value.u8(0);
                s.borders.first_page = look & 7 != 2;
                s.borders.other_pages = look & 7 != 1;
                s.borders.behind = look >> 3 & 3 == 1;
                s.borders.from_page = look >> 5 == 1;
            }
            0x7030 => s.character_grid = value.i32(0) as f32 / 4096.0,
            0x9031 => pitch = points,
            0x5032 => grid = value.u16(0),
            0x5033 => {
                s.direction = match value.u16(0) {
                    1 | 5 => TextDirection::Down,
                    3 => TextDirection::Up,
                    _ => TextDirection::Horizontal,
                };
            }
            0x303B => s.footnote_format.near = value.u8(0) == 2,
            0x303C => s.footnote_format.restart = restart,
            0x303E => s.endnote_format.restart = restart,
            0x503F => s.footnote_format.start = Some(i64::from(value.u16(0))),
            0x5041 => s.endnote_format.start = Some(i64::from(value.u16(0))),
            0x5040 => s.footnote_format.format = Some(format_of_code(u32::from(value.u16(0)))),
            0x5042 => s.endnote_format.format = Some(format_of_code(u32::from(value.u16(0)))),
            _ => {}
        }
    }
    if !restarts {
        s.page_start = None;
    }
    if s.borders.edges != Edges::default() && !s.borders.first_page && !s.borders.other_pages {
        (s.borders.first_page, s.borders.other_pages) = (true, true);
    }
    if numbers.every > 0 {
        numbers.restart = [NoteRestart::Page, NoteRestart::Section, NoteRestart::Never][usize::from(line_restart.min(2))];
        s.line_numbers = Some(numbers);
    }
    s.grid = Some(pitch).filter(|pitch| grid != 0 && *pitch > 1.0);
    if grid != 1 {
        s.character_grid = 0.0;
    }
    (s.width, s.height) = (s.width.min(3000.0), s.height.min(3000.0));
    s.set_columns(equal, count, space, columns[..count].to_vec());
    s
}

/// Top, left, bottom, right: the order of old files.
fn side(edges: &mut Edges<Option<Border>>, number: u16) -> &mut Option<Border> {
    match number {
        0 => &mut edges.top,
        1 => &mut edges.left,
        2 => &mut edges.bottom,
        _ => &mut edges.right,
    }
}
