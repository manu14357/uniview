//! Autodesk Inventor drawings (`.idw`) for the CAD viewer.
//!
//! Inventor keeps what it shows of every sheet: the edges of the parts in
//! each view as curves, and the dimensions, notes and the title block as
//! lines and texts. Nothing is computed from the models, which a drawing only
//! refers to. Of a file that is kept in a way that is not known, the saved
//! preview is shown.

#[allow(dead_code)]
#[path = "../../../../model/inventor/rust/src/bytes.rs"]
mod bytes;
#[allow(dead_code)]
#[path = "../../../../model/inventor/rust/src/compound.rs"]
mod compound;
mod curves;
mod dashes;
mod document;
#[path = "../../../solidworks/rust/src/json.rs"]
mod json;
#[path = "../../../solidworks/rust/src/letters.rs"]
mod letters;
mod nodes;
mod pictures;
mod plot;
#[path = "../../../solidworks/rust/src/png.rs"]
mod png;
mod scene;
#[allow(dead_code)]
#[path = "../../../../model/inventor/rust/src/segment.rs"]
mod segment;
mod symbols;
#[cfg(test)]
mod sample;
#[cfg(test)]
#[path = "../../../../model/inventor/rust/tests/support/mod.rs"]
mod support;
#[cfg(test)]
mod tests;

use wasm_bindgen::prelude::*;

use compound::Compound;
use document::Document;
use json::Json;
use plot::Plot;
use scene::{Picture, SheetScene};

const NOT_A_DRAWING: &str = "This file is not an Autodesk Inventor drawing, or it is damaged.";
const A_MODEL: &str = "This is an Autodesk Inventor part or assembly, not a drawing. Rename it to .ipt or .iam to open it.";
const NOTHING_SAVED: &str = "This Inventor drawing has nothing saved to show. Open it in Inventor and save it again.";
const ONLY_PREVIEW: &str =
    "Only the small preview saved in this file can be shown. Export the drawing as PDF or DWG to see all of it.";

/// The layer list has this for what is on no layer.
const NO_LAYER: &str = "-None-";
/// What the preview of a file is called in the list of sheets.
const PREVIEW: &str = "Preview";
/// The properties of the document, with the preview among them.
const PROPERTIES: &str = "\u{5}Zrxrt4arFafyu34gYa3l3ohgHg";
/// Millimetres for a dot of a preview, as on a screen.
const PREVIEW_DOT: f64 = 25.4 / 96.0;
/// Millimetres, as the header of a DWG file says it.
const UNITS: u32 = 4;
/// Up to this version (2010) the records have other fields as well, which no
/// drawing at hand shows.
const OTHER_RECORDS: u8 = 14;

/// An opened drawing.
#[wasm_bindgen]
pub struct InventorDrawing {
    version: String,
    content: Content,
    /// The picture of the drawing as it was last saved.
    preview: Option<Vec<u8>>,
}

enum Content {
    /// The sheets with their sizes, and the files of the pictures on them.
    Sheets { document: Box<Document>, sizes: Vec<[f64; 2]>, files: Vec<(u32, Vec<u8>)> },
    OnlyPreview,
}

impl InventorDrawing {
    pub fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        let file = Compound::open(bytes).ok_or(NOT_A_DRAWING)?;
        let preview = segment::stream(&file, PROPERTIES).and_then(|data| pictures::preview(&data));
        let document = Document::read(&file);
        let sizes = document.as_ref().and_then(|document| document.sheets.iter().map(plot::size).collect::<Option<Vec<_>>>());
        if let Some((document, sizes)) = document.zip(sizes).filter(|(document, _)| document.version > OTHER_RECORDS) {
            let version = format!("Inventor {}", u32::from(document.version) + 1996);
            let content = Content::Sheets { document: Box::new(document), sizes, files: pictures::files(&file) };
            return Ok(Self { version, content, preview });
        }
        let has = |name: &str| segment::named(&file, |other| other.starts_with(name)).pop().is_some();
        if has("PmBRep") || has("AmBRep") || has("PmGraphics") || has("AmGraphics") {
            return Err(A_MODEL);
        }
        if file.entry("RSeSegInfo").is_none() {
            return Err(NOT_A_DRAWING);
        }
        if preview.is_none() {
            return Err(NOTHING_SAVED);
        }
        Ok(Self { version: "Inventor".into(), content: Content::OnlyPreview, preview })
    }

    fn sheet(document: &Document, sizes: &[[f64; 2]], files: &[(u32, Vec<u8>)], layout: &str) -> SheetScene {
        let index = document.sheets.iter().position(|sheet| sheet.name == layout).unwrap_or(0);
        let file = |number: u32| files.iter().find(|(own, _)| *own == number).map(|(_, file)| file.clone());
        let mut plot = Plot::new(document, &document.sheets[index], sizes[index], &file);
        plot.draw();
        let mut notes = Vec::new();
        match plot.skipped {
            0 => {}
            1 => notes.push("1 object of this sheet cannot be read and is not shown.".into()),
            count => notes.push(format!("{count} objects of this sheet cannot be read and are not shown.")),
        }
        SheetScene {
            half: sizes[index].map(|side| side / 2.0),
            segments: plot.strokes,
            fills: plot.fills,
            pattern_elements: plot.pattern_elements,
            pattern_offsets: plot.pattern_offsets,
            labels: plot.labels,
            layers: document.layers.iter().map(|layer| layer.name.clone()).chain([NO_LAYER.into()]).collect(),
            pictures: plot.pictures,
            lines: plot.lines,
            skipped: plot.skipped,
            notes,
        }
    }
}

#[wasm_bindgen]
impl InventorDrawing {
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: Vec<u8>) -> Result<InventorDrawing, JsValue> {
        Self::read(&bytes).map_err(JsValue::from_str)
    }

    /// What is in the file, as the JSON of `CadDrawingInfo`.
    pub fn info(&self) -> String {
        let mut json = Json::object();
        json.key("version").string(&self.version).key("units").value(UNITS);
        let (mut names, mut layers, mut count) = (Vec::new(), Vec::new(), 0);
        match &self.content {
            Content::Sheets { document, .. } => {
                names.extend(document.sheets.iter().map(|sheet| sheet.name.as_str()));
                layers.extend(document.layers.iter().map(|layer| (&*layer.name, layer.rgb)));
                count = document.sheets.iter().map(plot::count).sum();
            }
            Content::OnlyPreview => names.push(PREVIEW),
        }
        layers.push((NO_LAYER, [0; 3]));
        json.key("entityCount").value(count).key("layouts").list(names, |json, name| {
            json.string(name);
        });
        json.key("layers").list(layers, |json, (name, [r, g, b])| {
            json.nested(|json| {
                json.key("name").string(name).key("color").string(&format!("#{r:02x}{g:02x}{b:02x}"));
                json.key("off").value(false).key("frozen").value(false);
            });
        });
        json.finish()
    }

    /// Draw the sheet with this name, or the first one.
    pub fn compile(&self, layout: &str) -> SheetScene {
        match &self.content {
            Content::Sheets { document, sizes, files } => {
                let scene = Self::sheet(document, sizes, files, layout);
                // Nothing can be read of a sheet that is kept in a newer way.
                let is_lost = scene.skipped > 0 && scene.lines == 0 && scene.labels.is_empty();
                match &self.preview {
                    Some(preview) if is_lost && document.sheets.len() == 1 => only_picture(preview),
                    _ => scene,
                }
            }
            Content::OnlyPreview => self.preview.as_deref().map(only_picture).unwrap_or_default(),
        }
    }
}

fn only_picture(file: &[u8]) -> SheetScene {
    let half = pictures::size(file).unwrap_or([1; 2]).map(|side| f64::from(side) * PREVIEW_DOT / 2.0);
    let [x, y] = half.map(|side| side as f32);
    SheetScene {
        half,
        pictures: vec![Picture { corners: [-x, -y, x, y], file: file.to_vec() }],
        layers: vec![NO_LAYER.into()],
        notes: vec![ONLY_PREVIEW.into()],
        ..SheetScene::default()
    }
}
