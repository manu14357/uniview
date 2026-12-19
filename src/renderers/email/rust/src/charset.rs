//! The character set of a text, when the mail says it, and when it is wrong or silent.

use uniview_cfb::text::{decode_label, decode_windows_1252};

/// Decode a text in the character set the mail names. Programs name sets that
/// do not exist, or `us-ascii` for text that is not; then the bytes decide.
pub fn decode(bytes: &[u8], charset: Option<&str>) -> String {
    let named = charset.map(|name| name.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace()));
    let silent = match named {
        None | Some("") => true,
        Some(name) => ["us-ascii", "ascii", "ansi_x3.4-1968", "default", "unknown-8bit", "x-unknown", "binary"]
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known)),
    };
    if silent {
        return guess(bytes);
    }
    let name = named.unwrap_or_default();
    if matches!(name.to_ascii_lowercase().as_str(), "utf-8" | "utf8") {
        return guess(bytes);
    }
    decode_label(bytes, name).unwrap_or_else(|| guess(bytes))
}

/// UTF-8 when the bytes are, or mostly are; otherwise Windows-1252.
pub fn guess(bytes: &[u8]) -> String {
    if bytes.starts_with(b"\xff\xfe") && bytes.len().is_multiple_of(2) {
        return decode_label(&bytes[2..], "utf-16le").unwrap_or_default();
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let wrong = text.matches('\u{fffd}').count();
    if wrong > 0 {
        // A text cut in the middle of a character is still UTF-8.
        let right = text.chars().filter(|&c| !c.is_ascii() && c != '\u{fffd}').count();
        if right < wrong {
            return decode_windows_1252(bytes);
        }
    }
    text.into_owned()
}

/// The character set an HTML page names itself, in its first kilobytes.
pub fn of_html(html: &[u8]) -> Option<String> {
    let start = String::from_utf8_lossy(&html[..html.len().min(4096)]).to_ascii_lowercase();
    let mut from = 0;
    while let Some(meta) = start[from..].find("<meta") {
        let tag = start[from + meta..].split('>').next().unwrap_or("");
        from += meta + 5;
        if let Some(at) = tag.find("charset") {
            let value = tag[at + 7..].trim_start().strip_prefix('=').map(|v| v.trim_start_matches([' ', '"', '\'']));
            let name: String = value?.chars().take_while(|c| c.is_ascii_alphanumeric() || "-_:.".contains(*c)).collect();
            return Some(name).filter(|name| !name.is_empty());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_the_bytes_over_a_wrong_name() {
        assert_eq!(decode("naïve".as_bytes(), Some("us-ascii")), "naïve");
        assert_eq!(decode(b"na\xefve", Some("us-ascii")), "naïve");
        assert_eq!(decode(b"na\xefve", Some("utf-8")), "naïve");
        assert_eq!(decode(b"na\xefve", Some("x-nonsense")), "naïve");
        assert_eq!(decode(b"na\xefve", Some("\"iso-8859-1\"")), "naïve");
        assert_eq!(decode(b"\xef\xbb\xbfna", None), "na");
        assert_eq!(decode("日本語".as_bytes().split_last().unwrap().1, Some("UTF-8")), "日本\u{fffd}");
        assert_eq!(decode(b"a\0b\0", Some("utf-16le")), "ab");
    }

    #[test]
    fn finds_the_name_in_a_page() {
        let name = |html: &str| of_html(html.as_bytes());
        assert_eq!(name("<html><META http-equiv=Content-Type content=\"text/html; charset=Shift_JIS\">").unwrap(), "shift_jis");
        assert_eq!(name("<meta name=x><meta charset='utf-8'/>").unwrap(), "utf-8");
        assert_eq!(name("<p>charset=x</p>"), None);
        assert_eq!(name("<meta charset="), None);
    }
}
