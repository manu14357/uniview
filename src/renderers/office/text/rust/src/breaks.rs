//! Kinds of characters, and where a line may end between two of them.
//!
//! The rules are those of the Office programs, which break less often than
//! Unicode's (UAX #14) allow: not after a slash, for example.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    /// Latin, Greek, Cyrillic and everything else that is written letter by letter.
    Simple,
    /// Chinese, Japanese and Korean.
    EastAsian,
    /// Hebrew, Arabic and others that run from right to left.
    RightToLeft,
    /// Scripts whose letters change with their neighbours: Indic, Thai, …
    Complex,
}

pub fn script_of(c: char) -> Script {
    match c as u32 {
        0..=0x58f => Script::Simple,
        0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefe | 0x10800..=0x10fff | 0x1e800..=0x1efff => {
            Script::RightToLeft
        }
        0x900..=0x109f | 0x1780..=0x17ff | 0x1900..=0x1cff | 0xa800..=0xa8ff | 0xa900..=0xabff
        | 0x11000..=0x11fff => Script::Complex,
        _ if is_cjk(c) => Script::EastAsian,
        _ => Script::Simple,
    }
}

/// Characters that stand in a square and between which a line may end.
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115f | 0x2e80..=0x2fff | 0x3000..=0x33ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
        | 0xa960..=0xa97f | 0xac00..=0xd7ff | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xffef
        | 0x1b000..=0x1b2ff | 0x20000..=0x3ffff)
}

pub fn is_rtl(c: char) -> bool {
    script_of(c) == Script::RightToLeft
}

/// Characters that have to be measured with their neighbours.
pub(crate) fn is_complex(c: char) -> bool {
    match c as u32 {
        0..=0x2ff => false,
        // Combining marks, variation selectors, joiners, emoji parts.
        0x300..=0x36f | 0x483..=0x489 | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x200d | 0x20d0..=0x20ff
        | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f | 0x3099 | 0x309a => true,
        0x1f000..=0x1faff | 0xe0000..=0xe01ef => true,
        0x1160..=0x11ff => true,
        _ => matches!(script_of(c), Script::RightToLeft | Script::Complex),
    }
}

/// Scripts without spaces between words.
pub(crate) fn needs_dictionary(c: char) -> bool {
    matches!(c as u32, 0xe00..=0xeff | 0x1000..=0x109f | 0x1780..=0x17ff | 0x1950..=0x19df | 0x1a20..=0x1aad
        | 0xa9e0..=0xa9ff | 0xaa60..=0xaadf)
}

fn is_hangul(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xac00..=0xd7ff)
}

/// White space a line may end after, and which then hangs over the margin.
pub(crate) fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}' | '\u{205f}' | '\u{3000}')
}

/// Must not start a line (East Asian typography).
fn not_at_start(c: char) -> bool {
    matches!(c,
        '!' | '%' | ')' | ',' | '.' | ':' | ';' | '?' | ']' | '}' | '¢' | '°' | '’' | '”' | '‰' | '′' | '″' | '℃'
        | '、' | '。' | '々' | '〉' | '》' | '」' | '』' | '】' | '〕' | '〗' | '〞' | '〟' | '︶' | '︸' | '︺'
        | '︼' | '︾' | '﹀' | '﹂' | '﹄' | '﹚' | '﹜' | '﹞' | '！' | '＂' | '％' | '＇' | '）' | '，' | '．' | '：'
        | '；' | '？' | '］' | '｀' | '｜' | '｝' | '～' | '￠' | '·' | '…' | '‥' | '•' | '›' | '»' | '｡' | '｣' | '､' | '･'
        | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'っ' | 'ゃ' | 'ゅ' | 'ょ' | 'ゎ' | 'ゕ' | 'ゖ' | '゛' | '゜' | 'ゝ' | 'ゞ'
        | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' | 'ッ' | 'ャ' | 'ュ' | 'ョ' | 'ヮ' | 'ヵ' | 'ヶ' | '・' | 'ー' | 'ヽ' | 'ヾ'
        | 'ｧ'..='ｰ' | 'ﾞ' | 'ﾟ')
}

/// Must not end a line.
fn not_at_end(c: char) -> bool {
    matches!(c,
        '$' | '(' | '[' | '{' | '£' | '¥' | '‘' | '“' | '«' | '‹' | '〈' | '《' | '「' | '『' | '【' | '〔' | '〖' | '〝'
        | '﹙' | '﹛' | '﹝' | '＄' | '（' | '．' | '［' | '｛' | '￡' | '￥' | '｢' | '︵' | '︷' | '︹' | '︻' | '︽' | '︿'
        | '﹁' | '﹃')
}

/// Punctuation that East Asian lines may let hang over the margin.
pub(crate) fn may_hang(c: char) -> bool {
    matches!(c, '、' | '。' | '，' | '．' | '｡' | '､')
}

pub(crate) struct BreakRules {
    /// Keep to the characters that must not start or end a line.
    pub kinsoku: bool,
    /// Latin and Korean words stay whole.
    pub whole_words: bool,
}

impl BreakRules {
    /// Whether a line may end after `a` when `b` follows. Spaces, tabs and
    /// breaks are decided elsewhere; `before` is the character in front of `a`.
    pub fn between(&self, before: Option<char>, a: char, b: char) -> bool {
        if matches!(a, '\u{200b}') {
            return true;
        }
        if is_glue(a) || is_glue(b) || is_complex(b) && !matches!(script_of(b), Script::RightToLeft) && is_mark(b) {
            return false;
        }
        match a {
            // A hyphen ends a line inside a word, not in front of a number or an option.
            '-' | '\u{2010}' => {
                return before.is_some_and(|p| p.is_alphanumeric() || p == a)
                    && (b.is_alphanumeric() || is_cjk(b) || not_at_end(b))
            }
            '\u{2012}'..='\u{2014}' => return !is_space(b) && !not_at_start(b) && b != a,
            _ => {}
        }
        let free = |c: char| is_cjk(c) && !(self.whole_words && is_hangul(c));
        if !(free(a) || free(b)) {
            return !self.whole_words && !(self.kinsoku && (not_at_start(b) || not_at_end(a)));
        }
        !self.kinsoku || !(not_at_start(b) || not_at_end(a))
    }
}

/// No line ends next to these.
fn is_glue(c: char) -> bool {
    matches!(c, '\u{a0}' | '\u{202f}' | '\u{2007}' | '\u{2011}' | '\u{2060}' | '\u{feff}' | '\u{200d}')
}

fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f | 0x483..=0x489 | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff
        | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f | 0x3099 | 0x309a | 0x200c | 0x200d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORD: BreakRules = BreakRules { kinsoku: true, whole_words: true };

    #[test]
    fn latin_words_stay_whole() {
        assert!(!WORD.between(None, 'a', 'b'));
        assert!(!WORD.between(Some('a'), '/', 'b'));
        assert!(WORD.between(Some('l'), '-', 'k'));
        assert!(!WORD.between(Some(' '), '-', '5'));
        assert!(!WORD.between(None, 'a', '\u{a0}'));
        assert!(!WORD.between(Some('a'), '\u{2011}', 'b'));
        assert!(WORD.between(Some('a'), '—', 'b'));
        assert!(WORD.between(None, '\u{200b}', 'b'));
    }

    #[test]
    fn east_asian_lines_end_almost_anywhere() {
        assert!(WORD.between(None, '漢', '字'));
        assert!(WORD.between(None, '漢', 'a'));
        assert!(!WORD.between(None, '字', '。'));
        assert!(!WORD.between(None, '「', '字'));
        assert!(!WORD.between(None, 'キ', 'ャ'));
        let loose = BreakRules { kinsoku: false, whole_words: true };
        assert!(loose.between(None, '字', '。'));
    }

    #[test]
    fn korean_breaks_at_spaces_unless_told_otherwise() {
        assert!(!WORD.between(None, '한', '글'));
        let anywhere = BreakRules { kinsoku: true, whole_words: false };
        assert!(anywhere.between(None, '한', '글'));
        assert!(anywhere.between(None, 'a', 'b'));
    }

    #[test]
    fn scripts() {
        assert_eq!(script_of('é'), Script::Simple);
        assert_eq!(script_of('漢'), Script::EastAsian);
        assert_eq!(script_of('א'), Script::RightToLeft);
        assert_eq!(script_of('ก'), Script::Complex);
        assert!(is_complex('\u{301}') && !is_complex('é'));
    }
}
