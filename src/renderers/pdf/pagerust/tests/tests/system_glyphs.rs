//! Characters of fonts that are not in the file, drawn by the computer.

mod common;

use common::{one_page, settings};
use pagerust::pagerust_interpret::font::{Language, MissingGlyph};
use pagerust::{Area, Document, GlyphPicture, RenderSettings};
use std::cell::RefCell;
use std::rc::Rc;

/// What was asked for, and the picture of the page: every glyph is a full box
/// of 10 by 10 pixels over its origin.
fn drawn(content: &str, fonts: &[&str]) -> (Vec<(MissingGlyph, [f64; 6])>, Vec<u8>) {
    let page = "/Resources << /Font << /F1 6 0 R /F2 5 0 R >> >>";
    let mut document = Document::open(one_page(content, page, fonts), "", settings()).unwrap();
    let asked = Rc::new(RefCell::new(vec![]));
    document.set_system_glyphs(Rc::new({
        let asked = asked.clone();
        move |glyph, matrix| {
            asked.borrow_mut().push((glyph.clone(), matrix));
            Some(GlyphPicture { x: 0, y: -10, width: 10, height: 10, coverage: vec![255; 100] })
        }
    }));
    let area = Area { scale: 1.0, left: 0.0, top: 0.0, width: 200, height: 100 };
    let picture = document.draw(0, &area, &RenderSettings::default());
    (asked.take(), picture.data_as_u8_slice().to_vec())
}

fn at(picture: &[u8], x: usize, y: usize) -> &[u8] {
    &picture[(y * 200 + x) * 4..][..3]
}

const JAPANESE: [&str; 2] = [
    "<< /Type /Font /Subtype /Type0 /BaseFont /Ryumin-Light /Encoding /UniJIS-UTF16-H /DescendantFonts [7 0 R] >>",
    "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /Ryumin-Light /FontDescriptor << /Type /FontDescriptor /Flags 2 >> \
     /CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 6 >> /DW 1000 >>",
];

#[test]
fn a_japanese_font_that_is_not_in_the_file() {
    // Two characters, then a Latin one, which the substitute has.
    let content = "1 0 0 rg BT /F1 10 Tf 20 50 Td <65E5672C0041> Tj ET";
    let (asked, picture) = drawn(content, &JAPANESE);
    let text: Vec<_> = asked.iter().map(|(glyph, _)| glyph.text.as_str()).collect();
    assert_eq!(text, ["日", "本"]);
    let (glyph, matrix) = &asked[0];
    assert_eq!(glyph.style.language, Some(Language::Japanese));
    assert!(glyph.style.is_serif && !glyph.style.is_bold);
    assert_eq!(*matrix, [0.01, 0.0, 0.0, -0.01, 0.0, 0.0]);
    assert_eq!(at(&picture, 25, 45), [255, 0, 0]);
    assert_eq!(at(&picture, 35, 45), [255, 0, 0]);
    assert_eq!(at(&picture, 18, 45), [255, 255, 255]);
    assert_eq!(at(&picture, 25, 55), [255, 255, 255]);
}

#[test]
fn a_glyph_is_asked_for_once() {
    let content = "BT /F1 10 Tf 20 50 Td <65E565E565E5> Tj 0 20 Td <65E5> Tj ET";
    let (asked, _) = drawn(content, &JAPANESE);
    assert_eq!(asked.len(), 1);
}

#[test]
fn what_lies_over_the_text_hides_it() {
    let content = "BT /F1 10 Tf 20 50 Td <65E5> Tj ET 0 1 0 rg 0 0 200 100 re f";
    let (asked, picture) = drawn(content, &JAPANESE);
    assert_eq!(asked.len(), 1);
    assert_eq!(at(&picture, 25, 45), [0, 255, 0]);
}

#[test]
fn letters_that_the_substitute_does_not_have() {
    let font = "<< /Type /Font /Subtype /TrueType /BaseFont /Georgia-BoldItalic /FirstChar 65 /LastChar 66 /Widths [700 800] \
                /FontDescriptor << /Type /FontDescriptor /Flags 34 /ItalicAngle -12 >> \
                /Encoding << /Type /Encoding /Differences [65 /uni4E2D /A] >> >>";
    let (asked, _) = drawn("BT /F1 10 Tf 20 50 Td (AB) Tj ET", &[font]);
    assert_eq!(asked.len(), 1);
    let glyph = &asked[0].0;
    assert_eq!((glyph.text.as_str(), glyph.advance), ("中", Some(700.0)));
    let style = glyph.style;
    assert!(style.is_bold && style.is_italic && style.is_serif && !style.is_monospace);
    assert_eq!(style.language, None);
}

#[test]
fn invisible_text_and_blanks_are_not_asked_for() {
    let content = "BT /F1 10 Tf 20 50 Td <30003000> Tj 3 Tr <65E5> Tj ET";
    assert!(drawn(content, &JAPANESE).0.is_empty());
}

#[test]
fn a_picture_of_the_wrong_size_is_left_out() {
    let content = "BT /F1 10 Tf 20 50 Td <65E5> Tj ET";
    let page = "/Resources << /Font << /F1 6 0 R >> >>";
    let mut document = Document::open(one_page(content, page, &JAPANESE), "", settings()).unwrap();
    document.set_system_glyphs(Rc::new(|_, _| {
        Some(GlyphPicture { width: 500, height: 500, coverage: vec![255; 3], ..Default::default() })
    }));
    let area = Area { scale: 1.0, left: 0.0, top: 0.0, width: 200, height: 100 };
    let picture = document.draw(0, &area, &RenderSettings::default());
    assert!(picture.data_as_u8_slice().iter().all(|value| *value == 255));
}
