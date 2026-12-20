//! Letters of fonts that hold signs instead of letters.

/// Whether the letters of a font are signs.
pub fn is_sign_font(family: &str) -> bool {
    uniview_text::is_symbol_font(family)
}

/// The sign that a letter of a font stands for.
pub fn sign(family: &str, letter: char) -> char {
    uniview_text::symbol_to_unicode(family, letter).unwrap_or(letter)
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
