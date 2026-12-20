//! How old files write the looks of paragraphs and letters: a mask says which
//! of the fields follow.

use std::rc::Rc;

use uniview_drawing::data::Data;
use uniview_drawing::text::{BulletKind, CharStyle, ParaStyle, Spacing, Tab, TextAlign, Underline};
use uniview_drawing::list::LayerEffect;
use uniview_drawing::{Color, Effects, Fill};
use uniview_text::TabKind;

/// Lengths are in parts of an inch, of which a CSS pixel has six.
pub const UNIT: f32 = 96.0 / 576.0;

/// What the document says about fonts and colours.
pub struct Names<'a> {
    pub fonts: &'a [String],
    pub scheme: &'a [Color; 8],
}

impl Names<'_> {
    fn font(&self, number: u16) -> Option<Rc<str>> {
        self.fonts.get(usize::from(number)).filter(|name| !name.is_empty()).map(|name| name.as_str().into())
    }

    /// `None`: leave it as it is.
    fn color(&self, data: Data, at: usize) -> Option<Color> {
        match data.u8(at + 3) {
            index @ 0..=7 => Some(self.scheme[usize::from(index)]),
            0xFE => Some(Color::rgb(data.u8(at), data.u8(at + 1), data.u8(at + 2))),
            _ => None,
        }
    }
}

/// Reads fields one after the other.
pub struct Cursor<'a> {
    pub data: Data<'a>,
    pub at: usize,
}

impl Cursor<'_> {
    pub fn u16(&mut self) -> u16 {
        self.at = self.at.saturating_add(2);
        self.data.u16(self.at - 2)
    }

    pub fn u32(&mut self) -> u32 {
        self.at = self.at.saturating_add(4);
        self.data.u32(self.at - 4)
    }

    pub fn is_done(&self) -> bool {
        self.at >= self.data.len()
    }

    fn u16_if(&mut self, is_there: bool) -> Option<u16> {
        is_there.then(|| self.u16())
    }

    fn i16_if(&mut self, is_there: bool) -> Option<i16> {
        self.u16_if(is_there).map(|value| value as i16)
    }
}

/// The looks of a paragraph, as far as a style says them.
#[derive(Clone, Debug, Default)]
pub struct ParaChange {
    has_bullet: Option<bool>,
    /// Whether the font, the colour and the size of the bullet are its own.
    own: [Option<bool>; 3],
    bullet: Option<u16>,
    bullet_font: Option<Rc<str>>,
    bullet_size: Option<i16>,
    bullet_color: Option<Color>,
    align: Option<u16>,
    line: Option<i16>,
    before: Option<i16>,
    after: Option<i16>,
    pub left: Option<i16>,
    pub first: Option<i16>,
    pub default_tab: Option<i16>,
    pub tabs: Option<Rc<[Tab]>>,
    rtl: Option<bool>,
    /// A numbering scheme, and where it starts.
    pub number: Option<(Rc<str>, u32)>,
}

impl ParaChange {
    pub fn read(from: &mut Cursor, names: &Names) -> Self {
        let mask = from.u32();
        let has = |bit: u32| mask & bit != 0;
        let mut change = Self::default();
        if let Some(flags) = from.u16_if(has(0xF)) {
            let said = |bit: u16| has(u32::from(bit)).then_some(flags & bit != 0);
            change.has_bullet = said(1);
            change.own = [said(2), said(4), said(8)];
        }
        change.bullet = from.u16_if(has(0x80));
        change.bullet_font = from.u16_if(has(0x10)).and_then(|font| names.font(font));
        change.bullet_size = from.i16_if(has(0x40));
        if has(0x20) {
            change.bullet_color = names.color(from.data, from.at);
            from.u32();
        }
        change.align = from.u16_if(has(0x800));
        change.line = from.i16_if(has(0x1000));
        change.before = from.i16_if(has(0x2000));
        change.after = from.i16_if(has(0x4000));
        change.left = from.i16_if(has(0x100));
        change.first = from.i16_if(has(0x400));
        change.default_tab = from.i16_if(has(0x8000));
        if has(0x10_0000) {
            change.tabs = Some(read_tabs(from));
        }
        from.u16_if(has(0x1_0000)); // where letters of other sizes stand
        from.u16_if(has(0xE_0000)); // where lines may break
        change.rtl = from.u16_if(has(0x20_0000)).map(|direction| direction == 1);
        change
    }

    /// With what `later` says instead.
    pub fn then(&self, later: &Self) -> Self {
        Self {
            has_bullet: later.has_bullet.or(self.has_bullet),
            own: std::array::from_fn(|i| later.own[i].or(self.own[i])),
            bullet: later.bullet.or(self.bullet),
            bullet_font: later.bullet_font.clone().or_else(|| self.bullet_font.clone()),
            bullet_size: later.bullet_size.or(self.bullet_size),
            bullet_color: later.bullet_color.or(self.bullet_color),
            align: later.align.or(self.align),
            line: later.line.or(self.line),
            before: later.before.or(self.before),
            after: later.after.or(self.after),
            left: later.left.or(self.left),
            first: later.first.or(self.first),
            default_tab: later.default_tab.or(self.default_tab),
            tabs: later.tabs.clone().or_else(|| self.tabs.clone()),
            rtl: later.rtl.or(self.rtl),
            number: later.number.clone().or_else(|| self.number.clone()),
        }
    }

    pub fn style(&self) -> ParaStyle {
        let units = |length: i16| f32::from(length) * UNIT;
        // Shares of a line, or a length if negative.
        let spacing = |value: Option<i16>, usual: f32| match value {
            Some(value) if value < 0 => Spacing::Exactly(-units(value)),
            Some(value) => Spacing::Lines(f32::from(value) / 100.0),
            None => Spacing::Lines(usual),
        };
        let is_own = |i: usize| self.own[i].unwrap_or(false);
        let left = units(self.left.unwrap_or(0));
        ParaStyle {
            align: match self.align.unwrap_or(0) {
                1 => TextAlign::Center,
                2 => TextAlign::Right,
                3 | 6 => TextAlign::Justify,
                4 | 5 => TextAlign::Distribute,
                _ => TextAlign::Left,
            },
            rtl: self.rtl.unwrap_or(false),
            left,
            indent: units(self.first.unwrap_or(0)) - left,
            tabs: self.tabs.clone().unwrap_or_else(|| Rc::new([])),
            default_tab: units(self.default_tab.filter(|tab| *tab > 0).unwrap_or(576)),
            line: spacing(self.line, 1.0),
            before: spacing(self.before, 0.0),
            after: spacing(self.after, 0.0),
            bullet: match &self.number {
                _ if !self.has_bullet.unwrap_or(false) => BulletKind::None,
                Some((scheme, start)) => BulletKind::Number(scheme.clone(), *start),
                None => {
                    let sign = char::from_u32(u32::from(self.bullet.unwrap_or(0x2022))).unwrap_or('\u{2022}');
                    BulletKind::Char(sign.to_string().into())
                }
            },
            bullet_font: self.bullet_font.clone().filter(|_| is_own(0)),
            bullet_color: self.bullet_color.filter(|_| is_own(1)),
            bullet_size: match self.bullet_size.filter(|_| is_own(2)) {
                Some(size) if size < 0 => Spacing::Exactly(-f32::from(size)),
                Some(size) if size > 0 => Spacing::Lines(f32::from(size) / 100.0),
                _ => Spacing::Lines(1.0),
            },
            ..ParaStyle::default()
        }
    }
}

pub fn read_tabs(from: &mut Cursor) -> Rc<[Tab]> {
    let count = usize::from(from.u16()).min(from.data.len() / 4);
    let tab = |_| Tab {
        position: f32::from(from.u16() as i16) * UNIT,
        kind: match from.u16() {
            1 => TabKind::Center,
            2 => TabKind::End,
            3 => TabKind::Decimal,
            _ => TabKind::Start,
        },
    };
    (0..count).map(tab).collect()
}

/// The looks of letters, as far as a style says them.
#[derive(Clone, Debug, Default)]
pub struct CharChange {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    shadow: Option<bool>,
    font: Option<Rc<str>>,
    east_asian: Option<Rc<str>>,
    symbol: Option<Rc<str>>,
    size: Option<u16>,
    color: Option<Color>,
    position: Option<i16>,
    /// Which of the newer looks belong to this text; see [`super::text`].
    pub newer: u16,
}

impl CharChange {
    pub fn read(from: &mut Cursor, names: &Names) -> Self {
        let mask = from.u32();
        let has = |bit: u32| mask & bit != 0;
        let mut change = Self::default();
        if let Some(flags) = from.u16_if(has(0xFFFF)) {
            let said = |bit: u16| has(u32::from(bit)).then_some(flags & bit != 0);
            (change.bold, change.italic, change.underline) = (said(1), said(2), said(4));
            change.shadow = said(0x10);
            change.newer = flags >> 10 & 0xF;
        }
        let mut font = |bit| from.u16_if(has(bit)).and_then(|font| names.font(font));
        let main = font(0x1_0000);
        change.east_asian = font(0x20_0000);
        let ansi = font(0x40_0000);
        change.font = main.or(ansi);
        change.symbol = font(0x80_0000);
        change.size = from.u16_if(has(0x2_0000));
        if has(0x4_0000) {
            change.color = names.color(from.data, from.at);
            from.u32();
        }
        change.position = from.i16_if(has(0x8_0000));
        change
    }

    pub fn apply(&self, style: &mut CharStyle) {
        style.bold = self.bold.unwrap_or(style.bold);
        style.italic = self.italic.unwrap_or(style.italic);
        if let Some(underline) = self.underline {
            style.underline = if underline { Underline::Single } else { Underline::None };
        }
        let set = |to: &mut Rc<str>, from: &Option<Rc<str>>| {
            if let Some(font) = from {
                *to = font.clone();
            }
        };
        set(&mut style.latin, &self.font);
        set(&mut style.east_asian, &self.east_asian);
        set(&mut style.symbol, &self.symbol);
        if let Some(size) = self.size {
            style.size = f32::from(size.clamp(1, 4000));
        }
        if let Some(color) = self.color {
            style.fill = Fill::Solid(color);
        }
        if self.shadow == Some(false) {
            style.effects = Rc::default();
        } else if self.shadow == Some(true) || !style.effects.list.is_empty() {
            style.effects = text_shadow(&style.fill);
        }
        if let Some(position) = self.position {
            style.raise = f32::from(position.clamp(-100, 100)) / 100.0;
        }
    }
}

/// The only shadow that letters have, lighter for dark ones.
fn text_shadow(letters: &Fill) -> Rc<Effects> {
    let is_dark = matches!(letters, Fill::Solid(color) if color.luminance() < 0.5);
    let color = if is_dark { Color::hex(0xC0C0C0) } else { Color::BLACK };
    let shadow = LayerEffect::Shadow { color, blur: 4.0, dx: 2.8, dy: 2.8, scale_x: 1.0, scale_y: 1.0 };
    Rc::new(Effects { list: vec![shadow], shadow_stays: false })
}

/// The looks of one level of a list; those of letters one on top of the other.
#[derive(Clone, Debug, Default)]
pub struct Level {
    pub para: ParaChange,
    pub chars: Vec<CharChange>,
}

/// Five levels of text of one kind.
pub type Levels = [Level; 5];

/// A master style, on top of the one it is based on.
pub fn read_levels(data: Data, kind: usize, base: &Levels, names: &Names) -> Levels {
    let mut levels = base.clone();
    let mut from = Cursor { data, at: 0 };
    for i in 0..usize::from(from.u16()).min(5) {
        // Styles that are based on another kind say which level they mean. The
        // others only write what is different from the level above.
        let level = if kind >= 5 { usize::from(from.u16()).min(4) } else { i };
        if kind < 5 && i > 0 {
            levels[i] = levels[i - 1].clone();
        }
        let (para, chars) = (ParaChange::read(&mut from, names), CharChange::read(&mut from, names));
        levels[level].para = levels[level].para.then(&para);
        levels[level].chars.push(chars);
    }
    levels
}

/// The names of the ways to count, by number.
pub fn scheme_name(number: u16) -> &'static str {
    const NAMES: [&str; 38] = [
        "alphaLcPeriod", "alphaUcPeriod", "arabicParenR", "arabicPeriod", "romanLcParenBoth", "romanLcParenR", "romanLcPeriod",
        "romanUcPeriod", "alphaLcParenBoth", "alphaLcParenR", "alphaUcParenBoth", "alphaUcParenR", "arabicParenBoth",
        "arabicPlain", "romanUcParenBoth", "romanUcParenR", "ea1ChsPlain", "ea1ChsPeriod", "circleNumDbPlain",
        "circleNumWdWhitePlain", "circleNumWdBlackPlain", "ea1ChtPlain", "ea1ChtPeriod", "arabic1Minus", "arabic2Minus",
        "hebrew2Minus", "ea1JpnKorPlain", "ea1JpnKorPeriod", "arabicDbPlain", "arabicDbPeriod", "thaiAlphaPeriod",
        "thaiAlphaParenR", "thaiAlphaParenBoth", "thaiNumPeriod", "thaiNumParenR", "thaiNumParenBoth", "hindiAlphaPeriod",
        "hindiNumPeriod",
    ];
    NAMES.get(usize::from(number)).copied().unwrap_or("arabicPeriod")
}
