//! Text in code pages and named character sets.
//!
//! The tables for Chinese, Japanese and Korean are hundreds of kilobytes, and
//! every browser has them. So the engine asks `TextDecoder`, and has tables of
//! its own only for what browsers leave out: the DOS code pages 437, 850 and
//! 852, and UTF-7. Outside the browser, in tests, `encoding_rs` gives the same
//! encodings.

/// Decode text in a Windows code page. An unknown page is read as 1252, which
/// is what Windows itself is most often set to.
pub fn decode_code_page(bytes: &[u8], code_page: u16) -> String {
    match code_page {
        1200 => decode_utf16_le(bytes),
        437 => by_table(bytes, CP437),
        850 | 858 => by_table(bytes, CP850),
        852 => by_table(bytes, CP852),
        65000 => decode_utf7(bytes),
        _ => decode(bytes, label_of(code_page)).unwrap_or_else(|| decode_windows_1252(bytes)),
    }
}

/// Decode text in a character set known by name, such as `iso-2022-jp` or
/// `"GB2312"`. None when the name is unknown.
pub fn decode_label(bytes: &[u8], label: &str) -> Option<String> {
    let label = label.trim_matches(|c: char| matches!(c, '"' | '\'') || c.is_whitespace()).to_ascii_lowercase();
    match label.as_str() {
        "hz-gb-2312" | "hz" => return decode(&shifted_to_high(bytes, b"~{", b"~}"), "gbk"),
        "iso-2022-kr" | "csiso2022kr" => return decode(&shifted_to_high(bytes, b"\x0e", b"\x0f"), "euc-kr"),
        _ => {}
    }
    match code_page_of(&label) {
        Some(page) => Some(decode_code_page(bytes, page)),
        None => decode(bytes, &label),
    }
}

/// Two old sets for mail write Chinese and Korean with the letters of ASCII,
/// between two marks. Browsers no longer read them, but do read the same
/// characters with the high bit set.
fn shifted_to_high(bytes: &[u8], open: &[u8], close: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut high = 0;
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.starts_with(open) {
            high = 0x80;
            at += open.len();
        } else if rest.starts_with(close) {
            high = 0;
            at += close.len();
        } else if rest.starts_with(b"\x1b$)C") {
            at += 4; // announces the set
        } else {
            out.push(if rest[0] > b' ' { rest[0] | high } else { rest[0] });
            at += 1;
        }
    }
    out
}

/// Names of character sets that browsers do not know, or only under another name.
fn code_page_of(label: &str) -> Option<u16> {
    Some(match label {
        "utf-7" | "unicode-1-1-utf-7" | "unicode-2-0-utf-7" | "x-unicode-2-0-utf-7" => 65000,
        "ibm437" | "oem437" | "437" => 437,
        "ibm850" | "ibm00858" | "850" => 850,
        "ibm852" | "852" => 852,
        _ => {
            let page: u16 = ["cp-", "cp", "windows", "win-", "win", "x-ms-cp", "ms-cp", "ms"]
                .iter()
                .find_map(|prefix| label.strip_prefix(prefix)?.parse().ok())?;
            return Some(page).filter(|&page| matches!(page, 437 | 850 | 852 | 858) || label_of_known(page).is_some());
        }
    })
}

/// The browser's name of a Windows code page.
fn label_of(code_page: u16) -> &'static str {
    label_of_known(code_page).unwrap_or("windows-1252")
}

fn label_of_known(code_page: u16) -> Option<&'static str> {
    Some(match code_page {
        866 => "ibm866",
        874 => "windows-874",
        932 | 10001 => "shift_jis",
        936 | 10008 | 51936 => "gbk",
        949 | 1361 | 10003 | 51949 => "euc-kr",
        950 | 10002 => "big5",
        1201 => "utf-16be",
        1250 => "windows-1250",
        1251 => "windows-1251",
        1252 | 20127 => "windows-1252",
        1253 => "windows-1253",
        1254 => "windows-1254",
        1255 => "windows-1255",
        1256 => "windows-1256",
        1257 => "windows-1257",
        1258 => "windows-1258",
        10000 => "macintosh",
        10007 | 10017 => "x-mac-cyrillic",
        20866 => "koi8-r",
        21866 => "koi8-u",
        20932 | 51932 => "euc-jp",
        28591 => "iso-8859-1",
        28592 => "iso-8859-2",
        28593 => "iso-8859-3",
        28594 => "iso-8859-4",
        28595 => "iso-8859-5",
        28596 => "iso-8859-6",
        28597 => "iso-8859-7",
        28598 => "iso-8859-8",
        28599 => "iso-8859-9",
        28603 => "iso-8859-13",
        28605 => "iso-8859-15",
        38598 => "iso-8859-8-i",
        50220..=50222 => "iso-2022-jp",
        54936 => "gb18030",
        65001 => "utf-8",
        _ => return None,
    })
}

/// The code page of a Windows charset number, as fonts in `.doc`, `.xls` and
/// RTF give it. None for the default and the symbol charset.
pub fn code_page_of_charset(charset: u8) -> Option<u16> {
    Some(match charset {
        0 => 1252,
        77 => 10000,
        128 => 932,
        129 => 949,
        130 => 1361,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        254 => 437,
        255 => 850,
        _ => return None,
    })
}

/// Decode UTF-16 with the low byte first. Broken pairs become `U+FFFD`.
pub fn decode_utf16_le(bytes: &[u8]) -> String {
    let units = bytes.as_chunks().0.iter().map(|&unit| u16::from_le_bytes(unit));
    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// Decode Windows-1252, without asking the browser.
pub fn decode_windows_1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    bytes.iter().map(|&b| if (0x80..0xa0).contains(&b) { HIGH[b as usize - 0x80] } else { b as char }).collect()
}

/// Decode UTF-7, which old mail programs used.
pub fn decode_utf7(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        at += 1;
        if byte != b'+' {
            out.push(if byte < 0x80 { byte as char } else { char::REPLACEMENT_CHARACTER });
            continue;
        }
        if bytes.get(at) == Some(&b'-') {
            out.push('+');
            at += 1;
            continue;
        }
        let (mut bits, mut held) = (0u32, 0);
        let mut units = Vec::new();
        while let Some(value) = bytes.get(at).and_then(|&b| base64_value(b)) {
            bits = bits << 6 | value as u32;
            held += 6;
            if held >= 16 {
                held -= 16;
                units.push((bits >> held) as u16);
                bits &= (1 << held) - 1;
            }
            at += 1;
        }
        out.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
        if bytes.get(at) == Some(&b'-') {
            at += 1;
        }
    }
    out
}

/// What a letter of base64 stands for.
pub fn base64_value(byte: u8) -> Option<u8> {
    Some(match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    })
}

/// Decode with a table of the characters from 0x80 on.
fn by_table(bytes: &[u8], high: &str) -> String {
    let high: Vec<char> = high.chars().collect();
    let char_of = |b: u8| if b < 0x80 { b as char } else { high.get(b as usize - 0x80).copied().unwrap_or('\u{fffd}') };
    bytes.iter().map(|&b| char_of(b)).collect()
}

const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
const CP850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈ€ÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";
const CP852: &str = "ÇüéâäůćçłëŐőîŹÄĆÉĹĺôöĽľŚśÖÜŤťŁ×čáíóúĄąŽžĘę¬źČş«»░▒▓│┤ÁÂĚŞ╣║╗╝Żż┐└┴┬├─┼Ăă╚╔╩╦╠═╬¤đĐĎËďŇÍÎě┘┌█▄ŢŮ▀ÓßÔŃńňŠšŔÚŕŰýÝţ´\u{ad}˝˛ˇ˘§÷¸°¨˙űŘř■\u{a0}";

/// Decode in a character set of the web; none when its name is unknown.
fn decode(bytes: &[u8], label: &str) -> Option<String> {
    // Most texts are plain, and the way to the browser's decoder costs more than they do.
    let ascii_stays = !label.starts_with("utf-16") && !label.starts_with("iso-2022") && !label.starts_with("unicode");
    if label == "utf-8" || (ascii_stays && bytes.is_ascii() && platform::known(label)) {
        return Some(String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned());
    }
    platform::decode(bytes, label)
}

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use encoding_rs::{Encoding, REPLACEMENT};

    fn find(label: &str) -> Option<&'static Encoding> {
        Encoding::for_label(label.as_bytes()).filter(|&encoding| encoding != REPLACEMENT)
    }

    pub fn known(label: &str) -> bool {
        find(label).is_some()
    }

    pub fn decode(bytes: &[u8], label: &str) -> Option<String> {
        Some(find(label)?.decode_with_bom_removal(bytes).0.into_owned())
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use std::cell::RefCell;

    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        type TextDecoder;
        #[wasm_bindgen(constructor, catch)]
        fn new(label: &str) -> Result<TextDecoder, JsValue>;
        #[wasm_bindgen(method, catch)]
        fn decode(this: &TextDecoder, bytes: &[u8]) -> Result<String, JsValue>;
    }

    thread_local! {
        /// Decoders made so far, by name: at most one for every name the
        /// browser knows.
        static DECODERS: RefCell<Vec<(String, TextDecoder)>> = const { RefCell::new(Vec::new()) };
    }

    fn with<T>(label: &str, use_it: impl FnOnce(&TextDecoder) -> T) -> Option<T> {
        DECODERS.with_borrow_mut(|decoders| {
            if let Some((_, decoder)) = decoders.iter().find(|(name, _)| name == label) {
                return Some(use_it(decoder));
            }
            let decoder = TextDecoder::new(label).ok()?;
            let result = use_it(&decoder);
            decoders.push((label.to_owned(), decoder));
            Some(result)
        })
    }

    pub fn known(label: &str) -> bool {
        with(label, |_| ()).is_some()
    }

    pub fn decode(bytes: &[u8], label: &str) -> Option<String> {
        with(label, |decoder| decoder.decode(bytes).ok())?
    }
}
