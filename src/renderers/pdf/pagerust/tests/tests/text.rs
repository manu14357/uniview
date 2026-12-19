//! Text as devices receive it.

mod common;

use common::{read, settings};
use pagerust::pagerust_interpret::font::GlyphRun;
use pagerust::pagerust_interpret::kurbo::{Affine, BezPath, Rect};
use pagerust::pagerust_interpret::pagerust_cmap::BfString;
use pagerust::pagerust_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, SoftMask, interpret_page,
};
use pagerust_syntax::Pdf;
use pagerust_syntax::object::{Dict, Object};
use std::fmt::Write;

#[test]
fn glyph_names() {
    let file = &read("pdfs/text/glyph_names.pdf");

    assert_eq!(page_text(file), "Menu: Waffles, Café & Coffee-Shop");
}

#[test]
fn type3_glyph_names() {
    let file = &read("pdfs/text/type3_glyph_names.pdf");

    assert_eq!(page_text(file), "Hello, Type 3!");
}

#[test]
fn zapf_dingbats() {
    let file = &read("pdfs/text/zapf_dingbats.pdf");

    assert_eq!(page_text(file), "✔ ★ ☎");
}

#[test]
fn tex_glyph_names() {
    let file = &read("pdfs/text/tex_glyph_names.pdf");

    assert_eq!(page_text(file), "⌊ℓ⌋");
}

#[test]
fn marked_content() {
    let file = &read("pdfs/text/marked_content.pdf");

    assert_eq!(
        page_text(file),
        r#"<P /MCID 0>Hi</><Span /MCID 1 /ActualText "fi">x</><Artifact>.</>"#
    );
}

#[test]
fn clip_mode() {
    let file = &read("pdfs/text/clip_mode.pdf");

    assert_eq!(page_text(file), "Clip and fill");
}

#[test]
fn to_unicode_cid_ranges() {
    let file = &read("pdfs/text/to_unicode_cid_ranges.pdf");

    assert_eq!(page_text(file), "HI");
}

#[test]
fn embedded_cid_font_ucs2() {
    let file = &read("pdfs/text/embedded_cid_font_ucs2.pdf");

    assert_eq!(page_text(file), "가나다あいう");
}

fn page_text(file: &[u8]) -> String {
    let pdf = Pdf::new(file.to_vec()).unwrap();
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        Affine::IDENTITY,
        Rect::new(0.0, 0.0, 1.0, 1.0),
        &cache,
        pdf.xref(),
        settings(),
    );
    let mut collector = TextCollector::default();
    interpret_page(&pdf.pages()[0], &mut context, &mut collector);

    collector.0
}

#[test]
fn symbolic_truetype() {
    let file = &read("pdfs/custom/font_truetype_7.pdf");

    let text = page_text(file);
    assert!(
        text.starts_with("١تﺎﻴﻠﻛ تاﺮﻴﻴﻐﺗ"),
        "unexpected text: {text}"
    );
}

#[derive(Default)]
struct TextCollector(String);

impl<'a> Device<'a> for TextCollector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_glyph_run(&mut self, glyph_run: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {
        for glyph in glyph_run.glyphs() {
            match glyph.as_unicode() {
                Some(BfString::Char(c)) => self.0.push(c),
                Some(BfString::String(s)) => self.0.push_str(&s),
                None => self.0.push(char::REPLACEMENT_CHARACTER),
            }
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn begin_marked_content(&mut self, tag: &[u8], properties: Option<&Dict<'_>>) {
        write!(self.0, "<{}", String::from_utf8_lossy(tag)).unwrap();
        if let Some(properties) = properties {
            for key in properties.keys() {
                let value = properties.get::<Object<'_>>(&key).unwrap();
                write!(self.0, " {key} {value}").unwrap();
            }
        }
        self.0.push('>');
    }
    fn end_marked_content(&mut self) {
        self.0.push_str("</>");
    }
}
