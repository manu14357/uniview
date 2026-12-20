//! WebAssembly bridge between [caddyrust] and the UniView WebGL renderer.
//!
//! caddyrust reads the DWG/DXF file and compiles one space (model space or a
//! layout) into a camera-independent display list. This crate flattens that
//! display list into buffers the browser can upload to the GPU as-is:
//!
//! * line segments, one [`Segment`] each,
//! * points (dots) and fill triangles, one [`Vertex`] per point or corner,
//! * the linetype pattern table used by the fragment shader.
//!
//! Positions are made relative to the centre of the drawing before they are
//! narrowed to `f32`, so drawings far from the origin keep their precision.

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
mod alloc;
mod align;
mod bends;
mod fonts;
mod labels;
/// Angular letters, which the engine for SolidWorks drawings has, too.
#[allow(dead_code)]
#[path = "../../src/renderers/cad/solidworks/rust/src/letters.rs"]
mod letters;
mod shx;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use caddyrust::entities::EntityType;
use caddyrust::objects::ObjectType;
use caddyrust::render::{
    compile, glyph_run_strokes, CompileOptions, DisplaySpace, DrawPath, EntityRef, GlyphRun,
    LinetypeMode, Scene, Stroke, Style,
};
use caddyrust::types::Vector3;
use caddyrust::{CadDocument, DwgReadOptions, DwgReader, DxfReader, DxfReaderConfiguration};
use wasm_bindgen::prelude::*;

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
#[global_allocator]
static ALLOCATOR: alloc::SmallBlocks = alloc::SmallBlocks::new();

/// Vertex flag: the colour follows the background (ACI 7: black on light
/// backgrounds, white on dark ones).
const FLAG_ADAPTIVE: u8 = 1;
/// Vertex flag: a background fill (wipeout) painted in the background colour.
const FLAG_BACKGROUND: u8 = 2;
/// Vertex flag: an arrowhead, a wide line or a letter, which keeps the same
/// contrast to the background as the lines.
const FLAG_LINEWORK: u8 = 4;

/// Upper bound on compiled vertices, so a pathological file cannot exhaust
/// the 4 GiB wasm address space. Entities past it are reported as skipped.
const MAX_VERTICES: usize = 40_000_000;

fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// Some of every common entity in each family of DWG file formats, written by
/// `examples/warm_up_drawing.rs`.
const WARM_UP_DRAWINGS: [(&[u8], bool); 4] = [
    (include_bytes!("../assets/warm-up-2000.dwg"), false),
    (include_bytes!("../assets/warm-up-2007.dwg"), false),
    (include_bytes!("../assets/warm-up-2010.dwg"), false),
    (include_bytes!("../assets/warm-up.dxf"), true),
];

/// Read and compile a small built-in drawing, a different one for each `run`.
///
/// Browsers compile WebAssembly functions when they first run, and optimise
/// the busy ones later. A worker that does this while it waits for a file
/// opens that file several times faster.
#[wasm_bindgen]
pub fn warm_up(run: usize) {
    let (bytes, is_dxf) = WARM_UP_DRAWINGS[run % WARM_UP_DRAWINGS.len()];
    if let Ok(mut drawing) = Drawing::new(bytes.to_vec(), is_dxf) {
        drawing.info();
        for layout in ["Model", "Layout1"] {
            let mut scene = drawing.compile(layout);
            scene.segments();
            scene.points();
            scene.fills();
            scene.labels();
        }
    }
}

/// An opened drawing. Kept alive in the worker so switching layouts only
/// recompiles instead of re-reading the file.
#[wasm_bindgen]
pub struct Drawing {
    doc: CadDocument,
    /// Some text needs characters the stroke font lacks; see [`labels`].
    needs_labels: bool,
    /// The shape fonts the app has, by their plain names; see [`fonts`].
    fonts: BTreeMap<String, fonts::FontFile>,
    /// Texts are where AutoCAD puts them; see [`align`].
    is_aligned: bool,
}

#[wasm_bindgen]
impl Drawing {
    /// Read a DWG (`is_dxf == false`) or DXF (ASCII or binary) file.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: Vec<u8>, is_dxf: bool) -> Result<Drawing, JsValue> {
        let doc = if is_dxf {
            DxfReader::from_reader(Cursor::new(bytes))
                .and_then(|reader| reader.with_configuration(DxfReaderConfiguration::display()).read())
                .map_err(js_error)?
        } else {
            DwgReader::from_stream_with_options(Cursor::new(bytes), DwgReadOptions::display())
                .read()
                .map_err(js_error)?
        };
        let needs_labels = labels::drawing_needs_labels(&doc);
        Ok(Drawing {
            doc,
            needs_labels,
            fonts: BTreeMap::new(),
            is_aligned: false,
        })
    }

    /// The shape fonts the drawing asks for, in lower case and without `.shx`,
    /// as a JSON array.
    pub fn fonts(&self) -> String {
        let mut json = String::from("[");
        for (index, name) in fonts::names(&self.doc).iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            push_json_string(&mut json, name);
        }
        json + "]"
    }

    /// Use an `.shx` file for the text in this font, before anything is
    /// compiled. `false` when the file is of another kind.
    pub fn add_font(&mut self, name: &str, bytes: &[u8]) -> bool {
        let font = shx::Font::read(bytes);
        let is_font = font.is_some();
        self.fonts
            .extend(font.map(|font| (fonts::plain_name(name), font.into())));
        is_font
    }

    /// Drawing metadata as JSON: file version, units, layout tabs and layers.
    pub fn info(&self) -> String {
        let mut layouts: Vec<(i16, String)> = self
            .doc
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(layout)
                    if !layout.name.is_empty() && !layout.name.eq_ignore_ascii_case("Model") =>
                {
                    Some((layout.tab_order, layout.name.clone()))
                }
                _ => None,
            })
            .collect();
        layouts.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        layouts.dedup_by(|a, b| a.1.eq_ignore_ascii_case(&b.1));

        let mut json = String::with_capacity(4096);
        json.push_str("{\"version\":");
        push_json_string(&mut json, self.doc.version.as_str());
        json.push_str(",\"units\":");
        json.push_str(&self.doc.header.insertion_units.to_string());
        json.push_str(",\"entityCount\":");
        json.push_str(&self.doc.entities().count().to_string());
        json.push_str(",\"layouts\":[\"Model\"");
        for (_, name) in &layouts {
            json.push(',');
            push_json_string(&mut json, name);
        }
        json.push_str("],\"layers\":[");
        for (index, layer) in self.doc.layers.iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            let (r, g, b) = layer.color.rgb().unwrap_or((255, 255, 255));
            json.push_str("{\"name\":");
            push_json_string(&mut json, &layer.name);
            json.push_str(&format!(
                ",\"color\":\"#{r:02x}{g:02x}{b:02x}\",\"off\":{},\"frozen\":{}}}",
                layer.is_off(),
                layer.is_frozen()
            ));
        }
        json.push_str("]}");
        json
    }

    /// Compile model space (`"Model"` or an empty name) or a layout tab.
    pub fn compile(&mut self, layout: &str) -> CompiledScene {
        if !std::mem::replace(&mut self.is_aligned, true) {
            align::align(&mut self.doc, &self.fonts);
        }
        let trimmed = layout.trim();
        let space = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("model") {
            DisplaySpace::Model
        } else {
            DisplaySpace::Layout(trimmed.to_string())
        };
        let options = CompileOptions {
            space: space.clone(),
            // Hidden layers are compiled too, tagged with their layer, so the
            // viewer can toggle them without compiling again.
            include_hidden_layers: true,
            // Patterned curves stay whole; the fragment shader draws dashes.
            // This is several times faster than cutting every dash.
            linetype_mode: LinetypeMode::Pattern,
            // Only the polylines are drawn, so the exact curves are not built.
            curves: false,
            // The viewer draws no pictures, only their frames.
            pictures: false,
            max_vertices: Some(MAX_VERTICES),
            font_files: fonts::files(&self.doc, &self.fonts),
            ..CompileOptions::default()
        };
        let paper = match &options.space {
            DisplaySpace::Layout(name) => self.paper_limits(name),
            DisplaySpace::Model => None,
        };
        let scene = compile(&self.doc, &options);
        // Text the stroke font cannot draw: compile again with SHX styles on
        // the metrics font, to get it as runs the browser can draw.
        let runs = if self.needs_labels {
            let swap = labels::StyleSwap::apply(&mut self.doc);
            let with_metrics = CompileOptions {
                space,
                include_hidden_layers: true,
                linetype_mode: LinetypeMode::Pattern,
                curves: false,
                pictures: false,
                max_vertices: Some(MAX_VERTICES),
                font_files: vec![(labels::METRICS_FONT.to_string(), labels::METRICS_FONT_BYTES.to_vec())],
                ..CompileOptions::default()
            };
            let runs = compile(&self.doc, &with_metrics).glyphs;
            swap.restore(&mut self.doc);
            runs
        } else {
            Vec::new()
        };
        CompiledScene::flatten(&self.doc, scene, paper, runs)
    }
}

impl Drawing {
    /// Paper `[minX, minY, maxX, maxY]` of a layout tab, if it can be known.
    ///
    /// The layout limits are used unless they are AutoCAD's untouched default
    /// of 12 x 9; otherwise the plot paper size, turned for rotated plots.
    /// Inventor sheets, for example, keep the default limits and an A1 paper.
    fn paper_limits(&self, name: &str) -> Option<[f64; 4]> {
        self.doc.objects.values().find_map(|object| match object {
            ObjectType::Layout(layout) if layout.name.eq_ignore_ascii_case(name) => {
                let (x0, y0) = layout.min_limits;
                let (x1, y1) = layout.max_limits;
                let finite = [x0, y0, x1, y1].iter().all(|v| v.is_finite());
                let default = x0 == 0.0 && y0 == 0.0 && x1 == 12.0 && y1 == 9.0;
                if finite && !default && x1 - x0 > 1e-6 && y1 - y0 > 1e-6 {
                    return Some([x0, y0, x1, y1]);
                }
                let (mut w, mut h) = (layout.paper_width, layout.paper_height);
                if layout.plot_rotation % 2 == 1 {
                    std::mem::swap(&mut w, &mut h);
                }
                (w.is_finite() && h.is_finite() && w > 1e-6 && h > 1e-6).then_some([0.0, 0.0, w, h])
            }
            _ => None,
        })
    }
}

/// Whether a paper rectangle really frames the drawing: it must cover most of
/// what is drawn, or it would only add a misleading white box.
fn paper_fits(paper: [f64; 4], min: [f64; 2], max: [f64; 2]) -> bool {
    let area = (max[0] - min[0]) * (max[1] - min[1]);
    if !(area > 0.0) {
        return true;
    }
    let ix = (max[0].min(paper[2]) - min[0].max(paper[0])).max(0.0);
    let iy = (max[1].min(paper[3]) - min[1].max(paper[1])).max(0.0);
    let paper_area = (paper[2] - paper[0]) * (paper[3] - paper[1]);
    // Most of the drawing on the paper, and the paper not absurdly larger.
    ix * iy >= 0.6 * area && paper_area <= 400.0 * area
}

/// One line segment as the GPU reads it. The layout is documented at
/// `CadScene` in `src/renderers/cad/protocol.ts`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Segment {
    start: [f32; 2],
    end: [f32; 2],
    /// Distance along the stroke at each end, in pattern units.
    dash: [f32; 2],
    rgba: [u8; 4],
    layer: u16,
    /// 1-based row of the pattern table, 0 for a solid line.
    pattern: u16,
    flags: u8,
    /// Hundredths of a millimetre, 0 for a hairline.
    weight: u8,
    /// How far a curve turns over this chord of it; see [`bends`].
    bend: i16,
}

/// One point, or one corner of a fill triangle, as the GPU reads it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 2],
    rgba: [u8; 4],
    layer: u16,
    flags: u8,
    padding: u8,
}

/// Plain data without implicit padding: every byte is initialised.
trait Packed: Copy {}
impl Packed for Segment {}
impl Packed for Vertex {}

const _: () = assert!(size_of::<Segment>() == 36 && size_of::<Vertex>() == 16);

/// Copy `items` to a JavaScript array with a buffer of its own, which the
/// worker then transfers, and free them.
fn to_js<T: Packed>(items: Vec<T>) -> js_sys::Uint8Array {
    // SAFETY: `Packed` types have no padding, so all the bytes are initialised.
    let bytes = unsafe {
        std::slice::from_raw_parts(items.as_ptr().cast::<u8>(), std::mem::size_of_val(&items[..]))
    };
    js_sys::Uint8Array::from(bytes)
}

/// GPU buffers of a compiled [`Scene`].
#[wasm_bindgen]
pub struct CompiledScene {
    origin: [f64; 2],
    bounds: [f32; 4],
    paper: Vec<f32>,
    segments: Vec<Segment>,
    points: Vec<Vertex>,
    fills: Vec<Vertex>,
    pattern_elements: Vec<f32>,
    pattern_offsets: Vec<u32>,
    /// Scene pattern index -> 1-based id in the de-duplicated table (0 = solid).
    pattern_ids: Vec<u16>,
    bends: bends::Bends,
    /// JSON array of text runs the browser draws; see [`labels`].
    labels: String,
    layer_names: Vec<String>,
    stats: String,
}

/// What all primitives of one [`Style`] share. The compiler hands out one
/// `Arc` per style, so consecutive strokes usually find theirs at once.
struct Look {
    style: Arc<Style>,
    layer: u16,
    flags: u8,
    rgba: [u8; 4],
    weight: u8,
}

impl Look {
    fn new(style: &Arc<Style>, layers: &mut LayerIndex) -> Self {
        Look {
            layer: layers.get(&style.layer),
            flags: style_flags(style),
            rgba: style_rgba(style),
            // Capped at the 2.11 mm AutoCAD maximum.
            weight: if style.cosmetic {
                0
            } else {
                (style.lineweight_mm * 100.0).round().clamp(0.0, 211.0) as u8
            },
            style: Arc::clone(style),
        }
    }
}

struct LayerIndex {
    by_name: HashMap<String, u16>,
    names: Vec<String>,
}

impl LayerIndex {
    fn new(doc: &CadDocument) -> Self {
        let mut index = LayerIndex {
            by_name: HashMap::new(),
            names: Vec::new(),
        };
        for layer in doc.layers.iter() {
            index.get(&layer.name);
        }
        index
    }

    fn get(&mut self, name: &str) -> u16 {
        let key = name.to_ascii_lowercase();
        if let Some(&id) = self.by_name.get(&key) {
            return id;
        }
        let id = u16::try_from(self.names.len()).unwrap_or(u16::MAX);
        self.by_name.insert(key, id);
        self.names.push(name.to_string());
        id
    }
}

fn style_flags(style: &Style) -> u8 {
    if style.aci7 {
        FLAG_ADAPTIVE
    } else {
        0
    }
}

fn style_rgba(style: &Style) -> [u8; 4] {
    let alpha = (style.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    [style.rgb[0], style.rgb[1], style.rgb[2], alpha]
}

impl CompiledScene {
    fn flatten(doc: &CadDocument, mut scene: Scene, paper: Option<[f64; 4]>, metric_runs: Vec<GlyphRun>) -> Self {
        // Entities with text the stroke font cannot draw become labels, all
        // their runs together so one entity is never drawn half and half.
        let mut label_runs: Vec<GlyphRun> = Vec::new();
        let from_metrics = Sources::needing_labels(metric_runs.iter().filter(|run| run.font == labels::METRICS_FONT));
        label_runs.extend(
            metric_runs
                .into_iter()
                .filter(|run| run.font == labels::METRICS_FONT && from_metrics.contains(&run.source)),
        );
        if !from_metrics.paths.is_empty() {
            scene.strokes.retain(|stroke| !from_metrics.contains(&stroke.source));
        }
        // TrueType text: runs that need a label stay runs, the rest is drawn
        // with the stroke font as no font file is available.
        let glyphs = std::mem::take(&mut scene.glyphs);
        let true_type = Sources::needing_labels(glyphs.iter());
        for run in glyphs {
            if true_type.contains(&run.source) {
                label_runs.push(run);
            } else {
                scene.strokes.extend(glyph_run_strokes(&run));
            }
        }

        let (mut min, mut max) = scene
            .bounds_min_max()
            .map(|(min, max)| ([min.x, min.y], [max.x, max.y]))
            .unwrap_or(([0.0, 0.0], [0.0, 0.0]));
        for run in &label_runs {
            min = [min[0].min(run.anchor.x), min[1].min(run.anchor.y)];
            max = [max[0].max(run.anchor.x), max[1].max(run.anchor.y)];
        }
        let paper = paper.filter(|&p| paper_fits(p, min, max));
        if let Some([x0, y0, x1, y1]) = paper {
            // A sheet is framed by its paper, not only by what is drawn on it.
            min = [min[0].min(x0), min[1].min(y0)];
            max = [max[0].max(x1), max[1].max(y1)];
        }
        let origin = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
        let bounds = [
            (min[0] - origin[0]) as f32,
            (min[1] - origin[1]) as f32,
            (max[0] - origin[0]) as f32,
            (max[1] - origin[1]) as f32,
        ];

        let mut layers = LayerIndex::new(doc);
        let segment_count: usize = scene
            .strokes
            .iter()
            .map(|s| s.points.len().saturating_sub(usize::from(!s.closed)))
            .sum();
        let mut out = CompiledScene {
            origin,
            bounds,
            paper: paper
                .map(|[x0, y0, x1, y1]| {
                    vec![
                        (x0 - origin[0]) as f32,
                        (y0 - origin[1]) as f32,
                        (x1 - origin[0]) as f32,
                        (y1 - origin[1]) as f32,
                    ]
                })
                .unwrap_or_default(),
            segments: Vec::with_capacity(segment_count),
            points: Vec::new(),
            fills: Vec::new(),
            pattern_elements: Vec::new(),
            pattern_offsets: Vec::new(),
            pattern_ids: Vec::new(),
            bends: bends::Bends::default(),
            labels: String::new(),
            layer_names: Vec::new(),
            stats: String::new(),
        };

        // Sheets repeat the same linetype at many scales: keep one entry per
        // distinct element list, so the table stays small and ids fit in u16.
        let mut unique: HashMap<Vec<u32>, u16> = HashMap::new();
        for pattern in &scene.patterns {
            let elements: Vec<f32> = pattern.iter().map(|&element| element as f32).collect();
            let key: Vec<u32> = elements.iter().map(|e| e.to_bits()).collect();
            let next = unique.len() + 1;
            let id = match unique.get(&key) {
                Some(&id) => id,
                None if next <= u16::MAX as usize => {
                    let id = next as u16;
                    unique.insert(key, id);
                    out.pattern_offsets.push(out.pattern_elements.len() as u32);
                    out.pattern_offsets.push(elements.len() as u32);
                    out.pattern_elements.extend_from_slice(&elements);
                    id
                }
                None => 0,
            };
            out.pattern_ids.push(id);
        }

        let mut look: Option<Look> = None;
        for stroke in &scene.strokes {
            let look = match &mut look {
                Some(look) if Arc::ptr_eq(&look.style, &stroke.style) => &*look,
                other => &*other.insert(Look::new(&stroke.style, &mut layers)),
            };
            out.push_stroke(doc, stroke, look);
        }

        for fill in &scene.fills {
            if fill.triangles.len() < 3 || (!fill.background && fill.style.opacity <= 0.0) {
                continue;
            }
            let layer = layers.get(&fill.style.layer);
            let mut flags = style_flags(&fill.style);
            if fill.background {
                flags |= FLAG_BACKGROUND;
            } else if !matches!(doc.get_entity(fill.source.handle), Some(EntityType::Hatch(_))) {
                flags |= FLAG_LINEWORK;
            }
            let base = style_rgba(&fill.style);
            let usable = fill.triangles.len() - fill.triangles.len() % 3;
            out.fills.extend(fill.triangles[..usable].iter().enumerate().map(|(i, point)| {
                let rgb = fill.vertex_rgb.get(i).copied().unwrap_or([base[0], base[1], base[2]]);
                Vertex {
                    position: relative(point, origin),
                    rgba: [rgb[0], rgb[1], rgb[2], base[3]],
                    layer,
                    flags,
                    padding: 0,
                }
            }));
        }

        let budget_hit = scene
            .skipped
            .iter()
            .any(|entry| entry.reason == caddyrust::render::VERTEX_BUDGET_EXCEEDED);
        out.stats = format!(
            "{{\"strokes\":{},\"fills\":{},\"skipped\":{},\"truncated\":{}}}",
            scene.strokes.len(),
            scene.fills.len(),
            scene.skipped.len(),
            budget_hit
        );
        let mut labels_json = String::from("[");
        if !label_runs.is_empty() {
            let attributes = labels::Attributes::of(doc);
            for run in &label_runs {
                let layer = layers.get(labels::run_layer(doc, &attributes, &run.source));
                let fit = labels::run_fit(doc, &attributes, run, origin);
                labels::push_label_json(&mut labels_json, run, origin, layer, fit);
            }
        }
        labels_json.push(']');
        out.labels = labels_json;
        out.layer_names = layers.names;
        out
    }

    fn push_stroke(&mut self, doc: &CadDocument, stroke: &Stroke, look: &Look) {
        let points = &stroke.points;
        if points.is_empty() || look.rgba[3] == 0 {
            return;
        }
        let origin = self.origin;
        if stroke.dot || points.len() == 1 {
            self.points.push(Vertex {
                position: relative(&points[0], origin),
                rgba: look.rgba,
                layer: look.layer,
                flags: look.flags,
                padding: 0,
            });
            return;
        }

        let pattern = stroke
            .pattern
            .as_deref()
            .filter(|pattern| pattern.stretch > 0.0 && stroke.path != DrawPath::Infinite);
        let pattern_id = pattern
            .and_then(|pattern| self.pattern_ids.get(pattern.pattern as usize).copied())
            .unwrap_or(0);
        let mut segment = Segment {
            start: relative(&points[0], origin),
            end: [0.0; 2],
            dash: [0.0; 2],
            rgba: look.rgba,
            layer: look.layer,
            pattern: pattern_id,
            flags: look.flags,
            weight: look.weight,
            bend: 0,
        };
        let bends = self.bends.of(points, stroke.closed && points.len() > 2, || {
            matches!(
                doc.get_entity(stroke.source.handle),
                Some(
                    EntityType::Circle(_)
                        | EntityType::Arc(_)
                        | EntityType::Ellipse(_)
                        | EntityType::Spline(_)
                )
            )
        });
        let bend_of = |index: usize| bends.get(index).copied().unwrap_or(0);
        let closing = (stroke.closed && points.len() > 2).then(|| &points[0]);
        let ends = points[1..].iter().chain(closing);
        match pattern {
            Some(pattern) if pattern_id != 0 => {
                // Dash coordinate: distance along the stroke in pattern units,
                // so the shader can take it modulo the unscaled period.
                let mut distance = 0.0f64;
                let mut previous = &points[0];
                let dash_at = |distance: f64| ((distance + pattern.phase) / pattern.stretch) as f32;
                segment.dash[0] = dash_at(0.0);
                for (index, end) in ends.enumerate() {
                    segment.bend = bend_of(index);
                    distance += ((end.x - previous.x).powi(2) + (end.y - previous.y).powi(2)).sqrt();
                    previous = end;
                    segment.end = relative(end, origin);
                    segment.dash[1] = dash_at(distance);
                    self.segments.push(segment);
                    segment.start = segment.end;
                    segment.dash[0] = segment.dash[1];
                }
            }
            _ => {
                for (index, end) in ends.enumerate() {
                    segment.bend = bend_of(index);
                    segment.end = relative(end, origin);
                    self.segments.push(segment);
                    segment.start = segment.end;
                }
            }
        }
    }
}

/// A point measured from `origin`, narrowed to `f32`.
fn relative(point: &Vector3, origin: [f64; 2]) -> [f32; 2] {
    [(point.x - origin[0]) as f32, (point.y - origin[1]) as f32]
}

/// Buffer getters move their data out: each may be read once.
#[wasm_bindgen]
impl CompiledScene {
    /// Drawing-space point that the relative positions are measured from.
    pub fn origin(&self) -> Vec<f64> {
        self.origin.to_vec()
    }
    /// `[minX, minY, maxX, maxY]` relative to [`Self::origin`].
    pub fn bounds(&self) -> Vec<f32> {
        self.bounds.to_vec()
    }
    /// Line segments, 36 bytes each.
    pub fn segments(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.segments))
    }
    /// Dots, 16 bytes each.
    pub fn points(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.points))
    }
    /// Corners of the fill triangles, 16 bytes each.
    pub fn fills(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.fills))
    }
    /// Paper rectangle of a layout tab, relative to the origin; empty for model space.
    pub fn paper(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.paper)
    }
    /// Unscaled pattern element lengths, all patterns back to back.
    pub fn pattern_elements(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.pattern_elements)
    }
    /// `[start, length]` pairs into [`Self::pattern_elements`], one per pattern.
    pub fn pattern_offsets(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pattern_offsets)
    }
    /// Layer names as JSON, indexed by the `*_layers` arrays.
    pub fn layer_names(&self) -> String {
        let mut json = String::from("[");
        for (i, name) in self.layer_names.iter().enumerate() {
            if i > 0 {
                json.push(',');
            }
            push_json_string(&mut json, name);
        }
        json.push(']');
        json
    }
    /// JSON array of text runs for the browser to draw with a system font:
    /// `{t, x, y, ax, ay, h, w, ha, va, ob, bk, ud, c, a7, op, l}`, plus
    /// `fx, fy, fl` (start and length) for fit and aligned text.
    pub fn labels(&mut self) -> String {
        std::mem::take(&mut self.labels)
    }

    /// Compile statistics as JSON.
    pub fn stats(&self) -> String {
        self.stats.clone()
    }
}

/// Entities, each with the inserts it is drawn through.
struct Sources {
    /// Asked first: the strokes of a drawing are many and few are in the set.
    handles: HashSet<u64>,
    paths: HashSet<(u64, Vec<u64>)>,
}

impl Sources {
    /// Entities that have at least one run the stroke font cannot draw.
    fn needing_labels<'a>(runs: impl Iterator<Item = &'a GlyphRun>) -> Self {
        let paths: HashSet<_> =
            runs.filter(|run| labels::needs_label(&run.text)).map(|run| Self::key(&run.source)).collect();
        Sources { handles: paths.iter().map(|(handle, _)| *handle).collect(), paths }
    }

    fn key(source: &EntityRef) -> (u64, Vec<u64>) {
        (source.handle.value(), source.insert_path.iter().map(|handle| handle.value()).collect())
    }

    fn contains(&self, source: &EntityRef) -> bool {
        self.handles.contains(&source.handle.value()) && self.paths.contains(&Self::key(source))
    }
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
