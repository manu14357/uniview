//! SolidWorks drawings (`.slddrw`) for the CAD viewer.
//!
//! SolidWorks keeps what it shows of every sheet: the lines, texts and
//! dimensions as drawing commands, and the outlines of the parts as edges.
//! Nothing is computed from the models, which a drawing only refers to. This is
//! known for files since SolidWorks 2008; of older ones the preview is shown.

use uniview_solidworks::{commands, curves};
mod document;
mod fill;
mod grey;
mod json;
mod keywords;
mod letters;
mod outlines;
mod pictures;
mod plot;
mod png;
mod shading;
mod sheets;
mod symbols;
mod tables;
#[cfg(test)]
mod sample;
#[cfg(test)]
#[path = "../../../../model/solidworks/rust/src/testing.rs"]
mod testing;
#[cfg(test)]
mod tests;

use uniview_solidworks::bytes::Reader;
use uniview_solidworks::container::{self, Container};
use wasm_bindgen::prelude::*;

use json::Json;
use pictures::Object;
use plot::{Label, Plot, Segment, Vertex, Width};
use sheets::Sheets;
use tables::Side;

const NOT_A_DRAWING: &str = "This file is not a SolidWorks drawing, or it is damaged.";
const A_MODEL: &str = "This is a SolidWorks part or assembly, not a drawing. Rename it to .sldprt or .sldasm to open it.";
const NOTHING_SAVED: &str = "This SolidWorks drawing has nothing saved to show. Open it in SolidWorks and save it again.";

const ONLY_PREVIEW: &str =
    "Only the preview saved in this file can be shown. Export the drawing as PDF or DWG, or save it again in SolidWorks, to see all of it.";

const ONLY_PICTURE: &str =
    "The lines of the views on this sheet were not saved, so its saved picture is shown. Save the drawing again in SolidWorks with this sheet open to see all of it.";

/// The layer list has this for what is on no layer, as SolidWorks does.
const NO_LAYER: &str = "-None-";
/// What the preview of old files is called in the list of sheets.
const PREVIEW: &str = "Preview";
/// Millimetres for a dot of a preview, as on a screen.
const PREVIEW_DOT: f64 = 25.4 / 96.0;
/// Millimetres, as the header of a DWG file says it.
const UNITS: u32 = 4;

/// An opened drawing.
#[wasm_bindgen]
pub struct SolidWorksDrawing {
    version: u32,
    content: Content,
}

enum Content {
    /// With the saved picture of each sheet, where there is one.
    Sheets(Box<Sheets>, Vec<Option<Vec<u8>>>),
    /// Pictures of the sheets, when there is nothing better.
    Previews(Vec<Vec<u8>>),
}

impl SolidWorksDrawing {
    pub fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        let file = Container::open(bytes).ok_or(NOT_A_DRAWING)?;
        // Old drawings are not marked, but models have a folder for each configuration.
        if !file.is_drawing() && file.names().any(|name| name.starts_with("Config-")) {
            return Err(A_MODEL);
        }
        let version = file.display_version().unwrap_or_default();
        let sheets = Sheets::read(&file, version);
        // The right picture is better than a drawing without some of its lines.
        // There is one for every sheet only in newer files.
        let is_enough = |sheets: &Sheets, count: usize| sheets.is_whole && (sheets.missing_notes == 0 || sheets.names().count() > count);
        let content = match previews(&file).filter(|files| !sheets.as_ref().is_some_and(|sheets| is_enough(sheets, files.len()))) {
            Some(files) => Content::Previews(files),
            None => {
                let sheets = sheets.ok_or(NOTHING_SAVED)?;
                let pictures = sheets.names().map(|name| sheet_picture(&file, name)).collect();
                Content::Sheets(Box::new(sheets), pictures)
            }
        };
        Ok(Self { version, content })
    }
}

#[wasm_bindgen]
impl SolidWorksDrawing {
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: Vec<u8>) -> Result<SolidWorksDrawing, JsValue> {
        Self::read(&bytes).map_err(JsValue::from_str)
    }

    /// What is in the file, as the JSON of `CadDrawingInfo`.
    pub fn info(&self) -> String {
        let mut json = Json::object();
        json.key("version").string(&container::version_name(self.version)).key("units").value(UNITS);
        let (mut names, mut layers, mut count) = (Vec::new(), Vec::new(), 0);
        match &self.content {
            Content::Sheets(sheets, _) => {
                names.extend(sheets.names().map(str::to_owned));
                layers.extend(sheets.layers().map(|layer| (&*layer.name, layer.visible)));
                count = sheets.command_count();
            }
            Content::Previews(files) => names.extend((0..files.len()).map(preview_name)),
        }
        layers.push((NO_LAYER, true));
        json.key("entityCount").value(count).key("layouts").list(names, |json, name| {
            json.string(&name);
        });
        json.key("layers").list(layers, |json, (name, visible)| {
            json.nested(|json| {
                json.key("name").string(name).key("color").string("#000000");
                json.key("off").value(!visible).key("frozen").value(false);
            });
        });
        json.finish()
    }

    /// Draw the sheet with this name, or the first one.
    pub fn compile(&self, layout: &str) -> SheetScene {
        match &self.content {
            Content::Sheets(sheets, pictures) => {
                let index = sheets.names().position(|name| name == layout).unwrap_or(0);
                let [without_lines, views] = sheets.without_lines(index);
                if let Some(picture) = pictures[index].as_ref().filter(|_| without_lines > 0 && 2 * without_lines >= views) {
                    let mut scene = SheetScene::of_picture(picture);
                    // The list of layers belongs to all sheets.
                    scene.layers = sheets.layers().map(|layer| layer.name.clone()).chain([NO_LAYER.into()]).collect();
                    scene.notes.push(ONLY_PICTURE.into());
                    return scene;
                }
                let [width, height] = sheets.size(index);
                let mut scene = SheetScene::new(width * 500.0, height * 500.0);
                let plot = sheets.plot(index, self.version);
                let without_shading = plot.without_shading;
                scene.layers = sheets.layers().map(|layer| layer.name.clone()).chain([NO_LAYER.into()]).collect();
                for object in sheets.objects(index) {
                    match object {
                        Object::Picture(picture) => {
                            let [x0, y0, x1, y1] = picture.corners;
                            let box_ = [x0 - width / 2.0, y0 - height / 2.0, x1 - width / 2.0, y1 - height / 2.0];
                            scene.pictures.push((box_.map(|v| (v * 1000.0) as f32), picture.file.to_vec()));
                        }
                        // Its charts and pictures are not drawn.
                        Object::Table(_, table) => scene.skipped += usize::from(table.has_drawings),
                        Object::Unknown(_) => scene.skipped += 1,
                    }
                }
                let objects = scene.skipped;
                scene.take(plot);
                scene.notes = notes(objects, sheets.missing_notes, scene.skipped - objects, without_shading, without_lines);
                scene
            }
            Content::Previews(files) => {
                let index = (0..files.len()).find(|i| preview_name(*i) == layout).unwrap_or(0);
                let mut scene = SheetScene::of_picture(&files[index]);
                scene.layers.push(NO_LAYER.into());
                scene.notes.push(ONLY_PREVIEW.into());
                scene
            }
        }
    }
}

/// What is missing on a sheet, in sentences to show.
fn notes(objects: usize, missing: usize, skipped: usize, without_shading: usize, without_lines: usize) -> Vec<String> {
    let mut notes = Vec::new();
    match objects {
        0 => {}
        1 => notes.push("1 picture or embedded table (Excel) of this sheet cannot be shown.".into()),
        count => notes.push(format!("{count} pictures or embedded tables (Excel) of this sheet cannot be shown.")),
    }
    if missing > 0 {
        notes.push(format!("{missing} notes of this drawing, and dimensions with them, were not saved in a way that can be shown."));
    }
    match skipped {
        0 => {}
        1 => notes.push("1 object of this sheet cannot be read and is not shown.".into()),
        count => notes.push(format!("{count} objects of this sheet cannot be read and are not shown.")),
    }
    match without_shading {
        0 => {}
        1 => notes.push("The shading of 1 view cannot be shown.".into()),
        count => notes.push(format!("The shading of {count} views cannot be shown.")),
    }
    match without_lines {
        0 => {}
        1 => notes.push("1 view was saved without its lines.".into()),
        count => notes.push(format!("{count} views were saved without their lines.")),
    }
    notes
}

fn preview_name(index: usize) -> String {
    match index {
        0 => PREVIEW.into(),
        _ => format!("{PREVIEW} {}", index + 1),
    }
}

/// The saved picture of a sheet. They are numbered as in a list of names.
fn sheet_picture(file: &Container, name: &str) -> Option<Vec<u8>> {
    let list = file.stream("SheetPreviews", "SheetNames")?;
    let mut reader = Reader::new(&list, 2);
    let index = std::iter::from_fn(|| reader.text()).position(|other| other == name)?;
    let picture = file.stream("Images", &format!("Sheet_{index}"))?.into_owned();
    pictures::size(&picture).is_some().then_some(picture)
}

/// The pictures of the sheets, or else the one of the file. The oldest kind
/// shows the window with the drawing in it, and can lack the dimensions.
fn previews(file: &Container) -> Option<Vec<Vec<u8>>> {
    let is_picture = |file: &Vec<u8>| pictures::size(file).is_some();
    let sheet = |i: usize| file.stream("Images", &format!("Sheet_{i}")).map(|data| data.into_owned());
    let sheets: Vec<Vec<u8>> = (0..).map_while(sheet).filter(is_picture).collect();
    if !sheets.is_empty() {
        return Some(sheets);
    }
    let newer = file.stream("", "PreviewPNG").map(|data| data.into_owned()).filter(is_picture);
    let older = || file.stream("", "Preview").and_then(|data| pictures::preview(&data)).filter(is_picture);
    newer.or_else(older).map(|preview| vec![preview])
}

/// A drawn sheet. Each buffer can be taken once.
#[wasm_bindgen]
pub struct SheetScene {
    /// Half the width and height of the sheet in millimetres.
    half: [f64; 2],
    segments: Vec<Segment>,
    dots: Vec<Vertex>,
    fills: Vec<Vertex>,
    pattern_elements: Vec<f32>,
    pattern_offsets: Vec<u32>,
    labels: String,
    layers: Vec<String>,
    /// Corners from the middle of the sheet, and picture files.
    pictures: Vec<([f32; 4], Vec<u8>)>,
    lines: usize,
    skipped: usize,
    /// What is missing, in sentences to show.
    notes: Vec<String>,
}

impl SheetScene {
    fn of_picture(file: &[u8]) -> Self {
        let half = pictures::size(file).unwrap_or([1; 2]).map(|side| f64::from(side) * PREVIEW_DOT / 2.0);
        let mut scene = Self::new(half[0], half[1]);
        let [x, y] = half.map(|side| side as f32);
        scene.pictures.push(([-x, -y, x, y], file.to_vec()));
        scene
    }

    fn new(half_width: f64, half_height: f64) -> Self {
        Self {
            half: [half_width, half_height],
            segments: Vec::new(),
            dots: Vec::new(),
            fills: Vec::new(),
            pattern_elements: Vec::new(),
            pattern_offsets: Vec::new(),
            labels: "[]".into(),
            layers: Vec::new(),
            pictures: Vec::new(),
            lines: 0,
            skipped: 0,
            notes: Vec::new(),
        }
    }

    fn take(&mut self, plot: Plot) {
        self.labels = labels_json(&plot.labels);
        self.segments = plot.segments;
        self.dots = plot.dots;
        self.fills = plot.fills;
        self.pattern_elements = plot.pattern_elements;
        self.pattern_offsets = plot.pattern_offsets;
        self.pictures.extend(plot.pictures);
        self.lines = plot.lines;
        self.skipped += plot.skipped;
    }
}

fn texts_json(texts: &[String]) -> String {
    let mut json = Json::default();
    json.list(texts, |json, text| {
        json.string(text);
    });
    json.finish()
}

/// Labels as the JSON of `CadLabel`.
fn labels_json(labels: &[Label]) -> String {
    let mut json = Json::default();
    json.list(labels, |json, label| {
        json.nested(|json| label_json(json, label));
    });
    json.finish()
}

fn label_json(json: &mut Json, label: &Label) {
    let (sin, cos) = label.angle.sin_cos();
    let [x, y] = label.at.map(|v| v as f32);
    let direction = |json: &mut Json, v: f64| {
        json.value(v as f32);
    };
    json.key("t").string(&label.text).key("f").string(&label.font).key("em").value(label.em as f32);
    json.key("x").value(x).key("y").value(y);
    json.key("ax").list([cos, sin], direction).key("ay").list([-sin, cos], direction);
    // The height of a capital letter.
    json.key("h").value((0.72 * label.em) as f32);
    match label.width {
        Width::Fit(width) => {
            json.key("w").value(1).key("ha").value(5).key("fx").value(x).key("fy").value(y).key("fl").value(width as f32)
        }
        Width::Factor(factor) => json.key("w").value(factor as f32).key("ha").value(match label.side {
            Side::Left => 0,
            Side::Middle => 1,
            Side::Right => 2,
        }),
    };
    if label.bold {
        json.key("b").value(true);
    }
    json.key("va").value(0).key("ob").value(0).key("bk").value(false).key("ud").value(false);
    json.key("c").list(label.rgb, |json, v| {
        json.value(v);
    });
    json.key("a7").value(label.rgb == [0; 3]).key("op").value(1).key("l").value(label.layer);
}

/// Plain data without gaps between its fields.
trait Packed: Copy {}
impl Packed for Segment {}
impl Packed for Vertex {}

/// Copy items to a JavaScript array with a buffer of its own.
fn to_js<T: Packed>(items: Vec<T>) -> js_sys::Uint8Array {
    // SAFETY: `Packed` types have no padding, so all the bytes are initialised.
    let bytes = unsafe { std::slice::from_raw_parts(items.as_ptr().cast::<u8>(), std::mem::size_of_val(&items[..])) };
    js_sys::Uint8Array::from(bytes)
}

/// The same names as those of a compiled DWG layout.
#[wasm_bindgen]
impl SheetScene {
    pub fn origin(&self) -> Vec<f64> {
        self.half.to_vec()
    }
    /// The sheet, also when something is beside it.
    pub fn bounds(&self) -> Vec<f32> {
        let [x, y] = self.half.map(|side| side as f32);
        vec![-x, -y, x, y]
    }
    pub fn paper(&self) -> Vec<f32> {
        self.bounds()
    }
    pub fn segments(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.segments))
    }
    pub fn points(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.dots))
    }
    pub fn fills(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.fills))
    }
    pub fn pattern_elements(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.pattern_elements)
    }
    pub fn pattern_offsets(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pattern_offsets)
    }
    pub fn layer_names(&self) -> String {
        texts_json(&self.layers)
    }
    pub fn notes(&self) -> String {
        texts_json(&self.notes)
    }
    pub fn labels(&mut self) -> String {
        std::mem::take(&mut self.labels)
    }
    pub fn stats(&self) -> String {
        let mut json = Json::object();
        json.key("strokes").value(self.lines).key("fills").value(self.fills.len() / 3);
        json.key("skipped").value(self.skipped).key("truncated").value(false);
        json.finish()
    }
    /// Left, bottom, right and top of every picture.
    pub fn picture_boxes(&self) -> Vec<f32> {
        self.pictures.iter().flat_map(|(corners, _)| *corners).collect()
    }
    /// A picture as a PNG or BMP file.
    pub fn picture(&mut self, index: usize) -> Vec<u8> {
        self.pictures.get_mut(index).map(|(_, file)| std::mem::take(file)).unwrap_or_default()
    }
}
