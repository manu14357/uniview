//! The fonts of a document and the widths of their characters.

use crate::breaks::is_complex;
use crate::known::{known, KnownFace};
use std::collections::HashMap;
use std::rc::Rc;

/// Height of a line of one font, as parts of the font size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    pub ascent: f32,
    pub descent: f32,
    /// Space that belongs to the line but to neither of the two.
    pub gap: f32,
}

impl LineMetrics {
    pub fn height(&self) -> f32 {
        self.ascent + self.descent + self.gap
    }
}

/// Asks whoever can see the fonts: the browser, or a stand-in in tests.
pub trait Measurer {
    /// Push the advance of every text in `texts` (separated by `\n`), as parts
    /// of the font size. Kerning and ligatures are off. `css` is the family
    /// list, without size.
    fn advances(&mut self, css: &str, bold: bool, italic: bool, texts: &str, out: &mut Vec<f32>);

    /// Line height of a font that is not in the built-in table.
    fn line_metrics(&mut self, _css: &str, _bold: bool, _italic: bool) -> Option<LineMetrics> {
        None
    }

    /// Byte positions in `text` after which a line may break, for scripts that
    /// do not write spaces between words (Thai, Lao, Khmer, Burmese).
    fn word_ends(&mut self, _text: &str) -> Vec<usize> {
        Vec::new()
    }
}

/// Every character is half as wide as the font is high; wide East Asian ones
/// as wide as high. For native tests.
pub struct FixedWidths;

impl Measurer for FixedWidths {
    fn advances(&mut self, _: &str, _: bool, _: bool, texts: &str, out: &mut Vec<f32>) {
        for text in texts.split('\n') {
            out.push(text.chars().map(|c| if crate::breaks::is_cjk(c) { 1.0 } else { 0.5 }).sum());
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontId(pub u16);

/// A font as the painter needs it.
pub struct Font {
    /// As the document names it.
    pub family: Rc<str>,
    pub bold: bool,
    pub italic: bool,
    /// Value for CSS `font-family`: the font, its stand-ins, and a generic family.
    pub css: Rc<str>,
    pub line: LineMetrics,
    face: Option<KnownFace>,
    /// Widths of U+0020 to U+007E; not a number: not measured yet.
    ascii: [f32; 95],
    chars: HashMap<char, f32>,
    texts: HashMap<Box<str>, f32>,
}

/// More fonts than this in one document are given the last one's widths.
const MAX_FONTS: usize = 4096;
/// Measured words kept per font.
const MAX_TEXTS: usize = 20_000;

impl Font {
    /// Its widths come from the built-in table: what the browser draws may be
    /// another font, and then has to be fitted to them.
    pub fn is_built_in(&self) -> bool {
        self.face.is_some()
    }
}

pub struct Fonts {
    measurer: Box<dyn Measurer>,
    fonts: Vec<Font>,
    ids: HashMap<(Box<str>, u8), FontId>,
    widths: Vec<f32>,
    line_height: Option<f32>,
}

impl Fonts {
    pub fn new(measurer: Box<dyn Measurer>) -> Self {
        Fonts { measurer, fonts: Vec::new(), ids: HashMap::new(), widths: Vec::new(), line_height: None }
    }

    /// Give the lines of every font the same height, as parts of the font
    /// size. Each font still divides it above and below the baseline.
    pub fn with_line_height(self, height: f32) -> Self {
        Self { line_height: Some(height), ..self }
    }

    /// The font of this name and style. Cheap to call again.
    pub fn font(&mut self, family: &str, bold: bool, italic: bool) -> FontId {
        let style = u8::from(bold) | u8::from(italic) << 1;
        let family = family.trim();
        if let Some(id) = self.ids.get(&(family, style) as &dyn FontKey) {
            return *id;
        }
        let id = if self.fonts.len() < MAX_FONTS {
            let font = self.create(family, bold, italic);
            self.fonts.push(font);
            FontId((self.fonts.len() - 1) as u16)
        } else {
            FontId((MAX_FONTS - 1) as u16)
        };
        if self.ids.len() < 4 * MAX_FONTS {
            self.ids.insert((family.into(), style), id);
        }
        id
    }

    pub fn get(&self, id: FontId) -> &Font {
        &self.fonts[usize::from(id.0).min(self.fonts.len() - 1)]
    }

    /// All fonts asked for so far; a [`FontId`] is the position in it.
    pub fn all(&self) -> &[Font] {
        &self.fonts
    }

    fn create(&mut self, family: &str, bold: bool, italic: bool) -> Font {
        let family = without_script(family);
        let lower = family.to_lowercase();
        let known = known(&lower, u8::from(bold) | u8::from(italic) << 1);
        let css = css_family(family, &lower);
        let line = match &known {
            Some(known) => known.face.line,
            None => self
                .measurer
                .line_metrics(&css, bold, italic)
                .filter(|m| m.height() > 0.2 && m.height() < 6.0)
                .unwrap_or(LineMetrics { ascent: 0.93, descent: 0.24, gap: 0.0 }),
        };
        let line = match self.line_height {
            Some(height) => {
                let share = line.ascent / (line.ascent + line.descent).max(0.1);
                LineMetrics { ascent: height * share, descent: height * (1.0 - share), gap: 0.0 }
            }
            None => line,
        };
        Font {
            family: family.into(),
            bold,
            italic,
            css: css.into(),
            line,
            // A similar font only helps with the line height: the browser knows the widths better.
            face: known.filter(|known| known.exact).map(|known| known.face),
            ascii: [f32::NAN; 95],
            chars: HashMap::new(),
            texts: HashMap::new(),
        }
    }

    /// Make sure that the width of every character of `text` is known.
    pub(crate) fn learn(&mut self, id: FontId, text: &str) {
        let font = &mut self.fonts[usize::from(id.0)];
        let mut unknown = String::new();
        for c in text.chars() {
            let at = (c as usize).wrapping_sub(0x20);
            if at < 95 {
                if !font.ascii[at].is_nan() {
                    continue;
                }
                match &font.face {
                    Some(face) => font.ascii[at] = face.advance(c).unwrap_or(0.5),
                    None => {
                        // All of them in one call; the rest of the text needs them too.
                        let all: String = (0x20..0x7f_u8).flat_map(|b| ['\n', char::from(b)]).skip(1).collect();
                        self.widths.clear();
                        self.measurer.advances(&font.css, font.bold, font.italic, &all, &mut self.widths);
                        for (i, slot) in font.ascii.iter_mut().enumerate() {
                            *slot = sane(self.widths.get(i).copied());
                        }
                    }
                }
            } else if c != '\n' && !font.chars.contains_key(&c) {
                let width = font.face.as_ref().and_then(|face| face.advance(c)).or_else(|| fixed(c));
                font.chars.insert(c, width.unwrap_or(0.0));
                if width.is_none() {
                    if !unknown.is_empty() {
                        unknown.push('\n');
                    }
                    unknown.push(c);
                }
            }
        }
        if !unknown.is_empty() {
            self.widths.clear();
            self.measurer.advances(&font.css, font.bold, font.italic, &unknown, &mut self.widths);
            for (c, width) in unknown.chars().filter(|c| *c != '\n').zip(&self.widths) {
                font.chars.insert(c, sane(Some(*width)));
            }
        }
    }

    /// Advance of a character that [`Fonts::learn`] has seen, in em.
    pub(crate) fn char_width(&self, id: FontId, c: char) -> f32 {
        let font = &self.fonts[usize::from(id.0)];
        match font.ascii.get((c as usize).wrapping_sub(0x20)) {
            Some(width) => *width,
            None => font.chars.get(&c).copied().unwrap_or(0.0),
        }
    }

    /// Advances of texts whose characters change each other's shape, in em.
    pub(crate) fn text_widths(&mut self, id: FontId, texts: &[&str]) -> Vec<f32> {
        let font = &mut self.fonts[usize::from(id.0)];
        let mut unknown = String::new();
        let mut asked: Vec<&str> = Vec::new();
        for text in texts {
            if !font.texts.contains_key(*text) && !asked.contains(text) {
                if !asked.is_empty() {
                    unknown.push('\n');
                }
                unknown.push_str(text);
                asked.push(text);
            }
        }
        if !asked.is_empty() {
            if font.texts.len() > MAX_TEXTS {
                font.texts.clear();
            }
            self.widths.clear();
            self.measurer.advances(&font.css, font.bold, font.italic, &unknown, &mut self.widths);
            for (i, text) in asked.iter().enumerate() {
                font.texts.insert((*text).into(), sane(self.widths.get(i).copied()));
            }
        }
        let font = &self.fonts[usize::from(id.0)];
        texts.iter().map(|text| font.texts.get(*text).copied().unwrap_or(0.0)).collect()
    }

    /// Width of a short text on one line, in points.
    pub fn text_width(&mut self, id: FontId, size: f32, text: &str) -> f32 {
        if text.chars().any(is_complex) {
            let text = text.replace('\n', " ");
            return self.text_widths(id, &[&text])[0] * size;
        }
        self.learn(id, text);
        text.chars().map(|c| self.char_width(id, c)).sum::<f32>() * size
    }

    pub(crate) fn word_ends(&mut self, text: &str) -> Vec<usize> {
        self.measurer.word_ends(text)
    }
}

/// Lookup in `ids` without making a `String` first.
trait FontKey {
    fn key(&self) -> (&str, u8);
}
impl FontKey for (&str, u8) {
    fn key(&self) -> (&str, u8) {
        (self.0, self.1)
    }
}
impl FontKey for (Box<str>, u8) {
    fn key(&self) -> (&str, u8) {
        (&self.0, self.1)
    }
}
impl std::hash::Hash for dyn FontKey + '_ {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}
impl PartialEq for dyn FontKey + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl Eq for dyn FontKey + '_ {}
impl<'a> std::borrow::Borrow<dyn FontKey + 'a> for (Box<str>, u8) {
    fn borrow(&self) -> &(dyn FontKey + 'a) {
        self
    }
}

fn sane(width: Option<f32>) -> f32 {
    width.filter(|w| w.is_finite()).unwrap_or(0.5).clamp(0.0, 50.0)
}

/// Characters whose width does not depend on the font.
fn fixed(c: char) -> Option<f32> {
    Some(match c {
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{ad}' => 0.0,
        '\0'..='\x1f' | '\x7f'..='\u{9f}' => 0.0,
        '\u{2001}' | '\u{2003}' | '\u{3000}' => 1.0,
        '\u{2000}' | '\u{2002}' => 0.5,
        // Ideographs and kana fill their square in every font that has them.
        '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' => 1.0,
        _ => return None,
    })
}

const SANS: &str = "\"Segoe UI\", Helvetica, Arial, sans-serif";
const SERIF: &str = "\"Times New Roman\", \"Liberation Serif\", Times, serif";
const MONO: &str = "\"Courier New\", \"Liberation Mono\", monospace";

/// The document's font, then fonts with the same widths, then a similar one.
/// Windows 95 had a font for every script, such as `Arial CYR`. Since then they
/// are names for the same font.
fn without_script(family: &str) -> &str {
    let Some((name, script)) = family.rsplit_once(' ') else { return family };
    let is_script = ["CYR", "CE", "Greek", "Tur", "Baltic", "(Arabic)", "(Hebrew)", "(Vietnamese)"]
        .iter()
        .any(|known| known.eq_ignore_ascii_case(script));
    if is_script && !name.trim().is_empty() { name.trim_end() } else { family }
}

fn css_family(family: &str, lower: &str) -> String {
    let stand_ins = match lower {
        "calibri" | "calibri light" => "Carlito, \"Segoe UI\", Helvetica, sans-serif",
        "cambria" => "Caladea, Georgia, \"Times New Roman\", serif",
        "cambria math" => "Cambria, \"STIX Two Math\", Caladea, serif",
        "carlito" => "Calibri, sans-serif",
        "caladea" => "Cambria, serif",
        "arial" | "helvetica" | "arialmt" | "arial mt" => "\"Liberation Sans\", Arimo, Arial, Helvetica, sans-serif",
        "arial narrow" => "\"Liberation Sans Narrow\", \"Helvetica Neue Condensed\", Arial, sans-serif",
        "liberation sans" | "arimo" => "Arial, Helvetica, sans-serif",
        "times new roman" | "times" => "\"Liberation Serif\", Tinos, \"Times New Roman\", Times, serif",
        "courier new" | "courier" => "\"Liberation Mono\", Cousine, \"Courier New\", Courier, monospace",
        "georgia" => "Gelasio, \"Times New Roman\", serif",
        "ms mincho" | "ms pmincho" | "yu mincho" | "ｍｓ 明朝" | "ｍｓ ｐ明朝" | "游明朝" => {
            "\"Yu Mincho\", \"MS Mincho\", \"Hiragino Mincho ProN\", \"Noto Serif CJK JP\", \"Yu Gothic\", serif"
        }
        "ms gothic" | "ms pgothic" | "ms ui gothic" | "yu gothic" | "meiryo" | "ｍｓ ゴシック" | "ｍｓ ｐゴシック"
        | "游ゴシック" | "游ゴシック light" => {
            "\"Yu Gothic\", \"MS Gothic\", Meiryo, \"Hiragino Sans\", \"Noto Sans CJK JP\", sans-serif"
        }
        "simsun" | "nsimsun" | "宋体" | "新宋体" | "fangsong" | "仿宋" | "kaiti" | "楷体" => {
            "SimSun, \"Songti SC\", \"Noto Serif CJK SC\", \"Microsoft YaHei\", serif"
        }
        "microsoft yahei" | "微软雅黑" | "simhei" | "黑体" | "dengxian" | "等线" => {
            "\"Microsoft YaHei\", \"PingFang SC\", \"Noto Sans CJK SC\", sans-serif"
        }
        "pmingliu" | "mingliu" | "新細明體" | "標楷體" | "dfkai-sb" => {
            "PMingLiU, \"PMingLiU-ExtB\", \"Songti TC\", \"Noto Serif CJK TC\", \"Microsoft JhengHei\", serif"
        }
        "malgun gothic" | "맑은 고딕" | "gulim" | "굴림" | "dotum" | "돋움" => {
            "\"Malgun Gothic\", \"Apple SD Gothic Neo\", \"Noto Sans CJK KR\", sans-serif"
        }
        "batang" | "바탕" | "batangche" => "Batang, AppleMyungjo, \"Noto Serif CJK KR\", \"Malgun Gothic\", serif",
        _ if is_mono(lower) => MONO,
        _ if is_serif(lower) => SERIF,
        _ => SANS,
    };
    // A name is a string in CSS: no quotes, backslashes or line ends may end it early.
    let name: String = family.chars().filter(|c| !matches!(c, '"' | '\\' | ';') && !c.is_control()).take(80).collect();
    if name.is_empty() {
        stand_ins.into()
    } else {
        format!("\"{name}\", {stand_ins}")
    }
}

fn is_mono(lower: &str) -> bool {
    ["mono", "consol", "courier", "typewriter", "code", "terminal", "fixedsys"].iter().any(|part| lower.contains(part))
}

fn is_serif(lower: &str) -> bool {
    const PARTS: &[&str] = &[
        "serif", "roman", "times", "garamond", "georgia", "bookman", "antiqua", "palatino", "century school",
        "constantia", "minion", "baskerville", "bodoni", "caslon", "goudy", "didot", "cambria", "perpetua", "sylfaen",
        "rockwell", "elephant", "bell mt", "calisto", "centaur", "californian", "high tower", "lucida bright",
        "lucida fax", "song", "ming", "mincho", "batang", "book", "cooper", "charter", "utopia",
    ];
    !lower.contains("sans") && (PARTS.iter().any(|part| lower.contains(part)) || lower == "century")
        && !lower.contains("franklin")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_is_made_once() {
        let mut fonts = Fonts::new(Box::new(FixedWidths));
        let a = fonts.font("Calibri", false, false);
        assert_eq!(a, fonts.font(" Calibri ", false, false));
        assert_ne!(a, fonts.font("Calibri", true, false));
        assert_eq!(fonts.all().len(), 2);
    }

    #[test]
    fn known_fonts_do_not_need_the_browser() {
        struct Never;
        impl Measurer for Never {
            fn advances(&mut self, _: &str, _: bool, _: bool, texts: &str, _: &mut Vec<f32>) {
                panic!("asked for {texts}");
            }
        }
        let mut fonts = Fonts::new(Box::new(Never));
        let times = fonts.font("Times New Roman", false, false);
        // 0.722 + 0.5 + 0.25 em
        assert!((fonts.text_width(times, 10.0, "A1 ") - 14.72).abs() < 0.01);
        assert_eq!(fonts.text_width(times, 10.0, "漢字"), 20.0);
    }

    #[test]
    fn unknown_fonts_are_measured_once() {
        struct Counting(std::rc::Rc<std::cell::Cell<u32>>);
        impl Measurer for Counting {
            fn advances(&mut self, _: &str, _: bool, _: bool, texts: &str, out: &mut Vec<f32>) {
                self.0.set(self.0.get() + 1);
                out.extend(texts.split('\n').map(|_| 0.6));
            }
        }
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut fonts = Fonts::new(Box::new(Counting(calls.clone())));
        let font = fonts.font("Nobody's Font", false, false);
        for _ in 0..3 {
            assert!((fonts.text_width(font, 10.0, "abc ж") - 30.0).abs() < 0.01);
        }
        assert_eq!(calls.get(), 2, "once for ASCII, once for the rest");
    }

    #[test]
    fn a_name_cannot_leave_its_css_string() {
        let css = css_family("x\", url(evil); \\", "x");
        assert_eq!(css.matches('"').count() % 2, 0);
        assert!(css.starts_with("\"x, url(evil) \", "));
    }

    #[test]
    fn answers_of_the_browser_are_checked() {
        struct Odd;
        impl Measurer for Odd {
            fn advances(&mut self, _: &str, _: bool, _: bool, _: &str, out: &mut Vec<f32>) {
                out.push(f32::NAN);
            }
            fn line_metrics(&mut self, _: &str, _: bool, _: bool) -> Option<LineMetrics> {
                Some(LineMetrics { ascent: f32::INFINITY, descent: 0.0, gap: 0.0 })
            }
        }
        let mut fonts = Fonts::new(Box::new(Odd));
        let font = fonts.font("Odd", false, false);
        assert!(fonts.text_width(font, 10.0, "ab").is_finite());
        assert!(fonts.get(font).line.height().is_finite());
    }

    #[test]
    fn names_of_old_script_fonts_mean_the_font_itself() {
        let mut fonts = Fonts::new(Box::new(FixedWidths));
        for (old, name) in [("Arial CYR", "Arial"), ("Times New Roman Greek", "Times New Roman"), ("Courier New (Hebrew)", "Courier New")] {
            let id = fonts.font(old, false, false);
            assert_eq!(&*fonts.get(id).family, name);
            assert!(fonts.get(id).is_built_in());
        }
        let id = fonts.font("CE", false, false);
        assert_eq!(&*fonts.get(id).family, "CE");
    }
}
