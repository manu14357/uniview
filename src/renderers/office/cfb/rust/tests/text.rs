use uniview_cfb::text::{code_page_of_charset, decode_code_page, decode_label, decode_utf7};

#[test]
fn decodes_code_pages() {
    assert_eq!(decode_code_page(b"caf\xe9 \x80", 1252), "café €");
    assert_eq!(decode_code_page(b"\xcf\xf0\xe8", 1251), "При");
    assert_eq!(decode_code_page(b"\x93\xfa\x96\x7b", 932), "日本");
    assert_eq!(decode_code_page(b"\xc4\xe3", 936), "你");
    assert_eq!(decode_code_page(b"a\0\xac\x20", 1200), "a€");
    assert_eq!(decode_code_page(b"\x81\xe1", 437), "üß");
    assert_eq!(decode_code_page(b"\x9b\xd5", 850), "ø€");
    assert_eq!(decode_code_page(b"\x88", 852), "ł");
    assert_eq!(decode_code_page("é".as_bytes(), 65001), "é");
    assert_eq!(decode_code_page(b"caf\xe9", 12345), "café");
    assert_eq!(decode_code_page(b"", 932), "");
}

#[test]
fn the_dos_tables_are_complete() {
    let all: Vec<u8> = (0x80..=0xff).collect();
    for page in [437, 850, 852] {
        let text = decode_code_page(&all, page);
        assert_eq!(text.chars().count(), 128, "{page}");
        assert!(!text.contains('\u{fffd}'), "{page}");
        assert!(text.ends_with('\u{a0}'), "{page}");
    }
}

#[test]
fn decodes_by_name() {
    assert_eq!(decode_label(b"\x1b$B$3\x1b(B", "ISO-2022-JP").unwrap(), "こ");
    assert_eq!(decode_label(b"\xc4\xe3", "\"gb2312\"").unwrap(), "你");
    assert_eq!(decode_label(b"\xe9", "cp1252").unwrap(), "é");
    assert_eq!(decode_label(b"\x93\xfa", "MS932").unwrap(), "日");
    assert_eq!(decode_label(b"\xe9", "windows1252").unwrap(), "é");
    assert_eq!(decode_label(b"\xe9", " latin1 ").unwrap(), "é");
    assert_eq!(decode_label("é".as_bytes(), "UTF8").unwrap(), "é");
    assert_eq!(decode_label(b"Hi +AOk-", "utf-7").unwrap(), "Hi é");
    assert_eq!(decode_label(b"~{<:Ky2;S{~} ok", "HZ-GB-2312").unwrap(), "己所不欲 ok");
    assert_eq!(decode_label(b"\x1b$)C\x0e0!\x0f!", "iso-2022-kr").unwrap(), "가!");
    assert_eq!(decode_label(b"plain", "no-such-thing"), None);
    assert_eq!(decode_label(b"\xff", "no-such-thing"), None);
}

#[test]
fn decodes_utf7() {
    assert_eq!(decode_utf7(b"1 +- 1 +ZeVnLIqe- end"), "1 + 1 日本語 end");
    assert_eq!(decode_utf7(b"+2D3eAA"), "😀");
    assert_eq!(decode_utf7(b"+"), "");
}

#[test]
fn knows_the_charsets_of_fonts() {
    assert_eq!(code_page_of_charset(128), Some(932));
    assert_eq!(code_page_of_charset(204), Some(1251));
    assert_eq!(code_page_of_charset(2), None);
}
