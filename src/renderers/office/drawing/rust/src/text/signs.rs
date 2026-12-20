//! Letters of fonts that hold signs instead of letters.

/// Whether the letters of a font are signs.
pub fn is_sign_font(family: &str) -> bool {
    is_dingbats(family) || uniview_text::is_symbol_font(family)
}

/// The sign that a letter of a font stands for.
pub fn sign(family: &str, letter: char) -> char {
    if is_dingbats(family) { dingbat(letter) } else { uniview_text::symbol_to_unicode(family, letter) }.unwrap_or(letter)
}

/// Monotype Sorts came with PowerPoint before Wingdings did, and was the font
/// of its bullets. Its signs are those of Zapf Dingbats.
fn is_dingbats(family: &str) -> bool {
    ["Monotype Sorts", "Zapf Dingbats", "ZapfDingbats", "ITC Zapf Dingbats"].iter().any(|name| family.trim().eq_ignore_ascii_case(name))
}

/// Unicode took over the order of the font, but not the signs it had already.
fn dingbat(letter: char) -> Option<char> {
    let code = match u32::from(letter) {
        code @ 0xF020..=0xF0FF => code - 0xF000,
        code => code,
    };
    char::from_u32(match code {
        0x25 => 0x260E,
        0x2A => 0x261B,
        0x2B => 0x261E,
        0x48 => 0x2605,
        0x6C => 0x25CF,
        0x6E => 0x25A0,
        0x73 => 0x25B2,
        0x74 => 0x25BC,
        0x75 => 0x25C6,
        0x77 => 0x25D7,
        0xA8 => 0x2663,
        0xA9 => 0x2666,
        0xAA => 0x2665,
        0xAB => 0x2660,
        0xAC..=0xB5 => 0x2460 + code - 0xAC,
        0xD5 => 0x2192,
        0xD6 => 0x2194,
        0xD7 => 0x2195,
        0x21..=0x7E | 0xA1..=0xA7 | 0xB6..=0xD4 | 0xD8..=0xEF | 0xF1..=0xFE => 0x26E0 + code - if code > 0xA0 { 0x20 } else { 0 },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_bullets_become_signs() {
        let signs = [('l', '●'), ('n', '■'), ('u', '◆'), ('4', '✔'), ('\u{f06c}', '●'), ('\u{b6}', '❶'), ('\u{e5}', '➥'), ('\u{a1}', '❡'), ('\u{d4}', '➔')];
        for (letter, expected) in signs {
            assert_eq!(sign("Monotype Sorts", letter), expected, "{letter:?}");
        }
        assert_eq!(sign("zapfdingbats", '\u{2022}'), '\u{2022}');
        assert_eq!(sign("Wingdings", '\u{a7}'), '▪');
        assert!(!is_sign_font("Arial"));
    }
}
