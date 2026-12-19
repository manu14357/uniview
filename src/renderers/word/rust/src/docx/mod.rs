//! Reads docx, docm, dotx and dotm files.

mod body;
mod drawing;
mod fields;
mod measure;
mod parts;
mod props;
mod story;
mod vml;

use crate::document::Document;
use crate::model::{Section, Settings};
use crate::styles::ThemeFonts;
use std::rc::Rc;
use story::{Body, PackageSource};
use uniview_opc::{Kind, OpenError, Package};

/// Opens a package. Of the body only the shape of its sections is read here.
pub fn open(package: Package) -> Result<Document, String> {
    let main = package.main_part().ok_or(OpenError::Damaged)?;
    if package.kind().is_some_and(|kind| kind != Kind::Word) {
        return Err("[unsupported] This is not a Word document. Its name may have the wrong ending.".into());
    }
    let text = package.xml(&main).ok_or(OpenError::Damaged)?.into_owned();
    let rels = package.rels(&main);
    let part = |kind: &str| rels.first(kind).and_then(|rel| rel.part()).and_then(|name| package.xml(name));

    let (mut settings, script) = part("settings").map_or((Settings::default(), None), |text| {
        let (mut settings, script) = parts::settings(&text);
        settings.shows_background = text.contains("displayBackgroundShape");
        (settings, script)
    });
    let styles = part("styles").map(|text| parts::styles(&text)).unwrap_or_default();
    let numbering = rels.first("numbering").and_then(|rel| rel.part()).map(|name| {
        let rels = package.rels(name);
        let picture = |id: &str| rels.part(id).map(Rc::from);
        parts::numbering(&package.xml(name).unwrap_or_default(), picture)
    });
    let fonts = part("theme").map_or_else(ThemeFonts::default, |text| parts::theme_fonts(&text, script));

    let body = Body::new(text);
    settings.background = body.background.filter(|_| settings.shows_background);
    let sections = sections(&body, &settings, &rels);
    let saved_pages = package.properties().pages.filter(|pages| *pages > 0);
    let source = PackageSource::new(package, main, rels, body);
    let mut document = Document::new(Box::new(source));
    document.styles = styles;
    document.lists = numbering.unwrap_or_default();
    document.settings = settings;
    document.fonts = fonts;
    document.sections = sections;
    document.saved_pages = saved_pages;
    Ok(document)
}

/// All sections of the document, before any of its text is read: the layout
/// needs the shape of a section at its start, and it is written at its end.
fn sections(body: &Body, settings: &Settings, rels: &uniview_opc::Relationships) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for raw in body.sections() {
        let text = format!("{}{raw}", body.root);
        let mut xml = body.reader(&text);
        if xml.child(body.depth).is_none() {
            continue;
        }
        let mut section = parts::section(&mut xml, settings, |id| rels.part(id).map(Rc::from));
        if let Some(before) = sections.last() {
            section.headers.inherit(&before.headers);
            section.footers.inherit(&before.footers);
        }
        sections.push(section);
    }
    if sections.is_empty() {
        sections.push(Section::default().with_columns());
    }
    sections
}
