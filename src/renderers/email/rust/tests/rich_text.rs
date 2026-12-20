//! Documents in RTF, as the text viewer shows them.

use uniview_email::rich_text;

#[test]
fn turns_a_document_into_html() {
    let html = rich_text(b"\r\n {\\rtf1\\ansi Dear {\\b reader} <3\\par}").unwrap();
    assert!(html.contains("reader") && html.contains("bold") && html.contains("&lt;3"), "{html}");
}

#[test]
fn keeps_plain_text_as_it_was_and_harmless() {
    let html = rich_text(b"{\\rtf1\\ansi\\fromtext a <script>\\par b}").unwrap();
    assert!(html.starts_with("<pre>") && html.contains("a &lt;script&gt;\nb"), "{html}");
}

#[test]
fn refuses_what_is_no_rich_text() {
    for data in [&b""[..], b"plain", b"{\\rt", b"PK\x03\x04"] {
        assert!(rich_text(data).unwrap_err().starts_with("[damaged] "));
    }
}

#[test]
fn a_document_cut_anywhere_does_no_harm() {
    let whole = b"{\\rtf1\\ansicpg932{\\fonttbl{\\f0 A;}}\\trowd\\cellx9\\intbl x\\cell\\row{\\pict\\pngblip 89504e47}\\u-3\\'95\\'94\\bin3 abc}";
    for end in 5..=whole.len() {
        rich_text(&whole[..end]).unwrap();
    }
}
