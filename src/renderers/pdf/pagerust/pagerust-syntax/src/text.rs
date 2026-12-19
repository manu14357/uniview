//! Text strings: the strings of a file that are meant for people.

use alloc::string::String;

/// Decode a text string such as a title: UTF-16 or UTF-8 with a byte order
/// mark, `PDFDocEncoding` otherwise.
pub fn text_string(bytes: &[u8]) -> String {
    match bytes {
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => bytes.iter().filter_map(|byte| pdf_doc_char(*byte)).collect(),
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| unit(*pair));
    let mut in_language_code = false;
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        // A language code may stand between two escape characters.
        .filter(|c| {
            let escape = *c == '\u{1b}';
            in_language_code ^= escape;
            !escape && !in_language_code
        })
        .collect()
}

/// `PDFDocEncoding`, which is Latin-1 but for the codes 0x18 to 0x1F and 0x80 to 0xA0.
fn pdf_doc_char(byte: u8) -> Option<char> {
    const LOW: [char; 8] = ['˘', 'ˇ', 'ˆ', '˙', '˝', '˛', '˚', '˜'];
    const HIGH: [char; 33] = [
        '•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚',
        '™', 'ﬁ', 'ﬂ', 'Ł', 'Œ', 'Š', 'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž', '\0', '€',
    ];
    match byte {
        0x18..=0x1F => Some(LOW[usize::from(byte - 0x18)]),
        0x80..=0xA0 => Some(HIGH[usize::from(byte - 0x80)]).filter(|c| *c != '\0'),
        _ => Some(char::from(byte)),
    }
}

#[cfg(test)]
mod tests {
    use super::text_string;

    #[test]
    fn encodings() {
        assert_eq!(text_string(b"Plain"), "Plain");
        assert_eq!(text_string(b"\x84 \xA0 \xE9\x9F"), "— € é");
        assert_eq!(text_string(b"\xFE\xFF\x00A\x26\x3A"), "A☺");
        assert_eq!(text_string(b"\xFF\xFEA\x00"), "A");
        assert_eq!(text_string("\u{FEFF}é".as_bytes()), "é");
        assert_eq!(text_string(b"\xFE\xFF\x00\x1B\x00e\x00n\x00\x1B\x00A"), "A");
        assert_eq!(text_string(b"\xFE\xFF\xD8\x00"), "\u{FFFD}");
        assert_eq!(text_string(b""), "");
    }
}
