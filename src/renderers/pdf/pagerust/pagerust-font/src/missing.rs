//! Characters that the font of a file would show, if it were in the file.

use pagerust_cmap::{BfString, CidFamily};

/// A character of a font that is not in the file, and that its substitute
/// doesn't have either.
#[derive(Clone, Debug, PartialEq)]
pub struct MissingGlyph {
    /// The character, or several that form one.
    pub text: String,
    /// How wide it is in the font of the file, with 1000 units per em.
    pub advance: Option<f32>,
    /// How the font looks.
    pub style: MissingStyle,
}

/// How a font that is not in the file looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MissingStyle {
    /// Whether the font is bold.
    pub is_bold: bool,
    /// Whether the font is italic.
    pub is_italic: bool,
    /// Whether the font is serif.
    pub is_serif: bool,
    /// Whether the font is monospaced.
    pub is_monospace: bool,
    /// The language whose letter forms the font has, if it says so.
    pub language: Option<Language>,
}

/// Languages that write the same characters in different ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// Japanese.
    Japanese,
    /// Chinese as written in mainland China.
    SimplifiedChinese,
    /// Chinese as written in Taiwan and Hong Kong.
    TraditionalChinese,
    /// Korean.
    Korean,
}

impl Language {
    pub(crate) fn of(family: &CidFamily) -> Option<Self> {
        match family {
            CidFamily::AdobeJapan1 => Some(Self::Japanese),
            CidFamily::AdobeGB1 => Some(Self::SimplifiedChinese),
            CidFamily::AdobeCNS1 => Some(Self::TraditionalChinese),
            CidFamily::AdobeKorea1 => Some(Self::Korean),
            _ => None,
        }
    }
}

/// The text of a glyph, if there is something to see.
pub(crate) fn visible_text(text: BfString) -> Option<String> {
    let text = match text {
        BfString::Char(c) => c.to_string(),
        BfString::String(s) => s,
    };

    text.chars()
        .any(|c| !c.is_whitespace() && !c.is_control())
        .then_some(text)
}
