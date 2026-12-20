//! What the tests have in common.
#![allow(dead_code)]

use pagerust::pagerust_interpret::InterpreterSettings;
use pagerust::pagerust_interpret::font::{FontData, FontQuery, StandardFont};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A file in the folder of the tests.
pub(crate) fn path(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(file)
}

pub(crate) fn read(file: &str) -> Vec<u8> {
    let path = path(file);
    std::fs::read(&path).unwrap_or_else(|err| panic!("couldn't read {}: {err}", path.display()))
}

/// Settings with fonts that cover more characters than the built-in ones.
pub(crate) fn settings() -> InterpreterSettings {
    InterpreterSettings {
        font_resolver: Arc::new(|query| match query {
            FontQuery::Standard(font) => Some((standard_font(font), 0)),
            FontQuery::Fallback(query) => Some((standard_font(&query.pick_standard_font()), 0)),
        }),
        ..Default::default()
    }
}

fn standard_font(font: &StandardFont) -> FontData {
    macro_rules! liberation {
        ($name:literal) => {
            &include_bytes!(concat!("../../assets/Liberation", $name, ".ttf"))[..]
        };
    }
    Arc::new(match font {
        StandardFont::Helvetica => liberation!("Sans-Regular"),
        StandardFont::HelveticaBold => liberation!("Sans-Bold"),
        StandardFont::HelveticaOblique => liberation!("Sans-Italic"),
        StandardFont::HelveticaBoldOblique => liberation!("Sans-BoldItalic"),
        StandardFont::Courier => liberation!("Mono-Regular"),
        StandardFont::CourierBold => liberation!("Mono-Bold"),
        StandardFont::CourierOblique => liberation!("Mono-Italic"),
        StandardFont::CourierBoldOblique => liberation!("Mono-BoldItalic"),
        StandardFont::TimesRoman => liberation!("Serif-Regular"),
        StandardFont::TimesBold => liberation!("Serif-Bold"),
        StandardFont::TimesItalic => liberation!("Serif-Italic"),
        StandardFont::TimesBoldItalic => liberation!("Serif-BoldItalic"),
        StandardFont::ZapfDingBats => {
            &include_bytes!("../../../pagerust-font/assets/FoxitDingbats.pfb")[..]
        }
        StandardFont::Symbol => {
            &include_bytes!("../../../pagerust-font/assets/FoxitSymbol.pfb")[..]
        }
    })
}

/// A file made of the given objects, numbered from 1. The first one is the catalog.
pub(crate) fn pdf(objects: &[impl AsRef<str>]) -> Vec<u8> {
    let mut file = String::from("%PDF-1.7\n");
    let mut offsets = vec![];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(file.len());
        file += &format!("{} 0 obj\n{}\nendobj\n", index + 1, object.as_ref());
    }
    let xref = file.len();
    let size = objects.len() + 1;
    file += &format!("xref\n0 {size}\n0000000000 65535 f \n");
    for offset in offsets {
        file += &format!("{offset:010} 00000 n \n");
    }
    file += &format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF");
    file.into_bytes()
}

/// A stream object without a filter.
pub(crate) fn stream(dict: &str, content: &str) -> String {
    format!("<< {dict} /Length {} >>\nstream\n{content}\nendstream", content.len())
}

/// A file with one page of 200 by 100 points; `page` adds entries to the page
/// (its own `/Resources` replace those with the font `F1`), and `more` are objects from number 6 on.
pub(crate) fn one_page(content: &str, page: &str, more: &[&str]) -> Vec<u8> {
    let resources = match page.contains("/Resources") {
        true => "",
        false => "/Resources << /Font << /F1 5 0 R >> >>",
    };
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R \
             {resources} {page} >>"
        ),
        stream("", content),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    objects.extend(more.iter().map(ToString::to_string));
    pdf(&objects)
}
