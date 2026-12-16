//! WebAssembly bridge between [caddyrust] and the UniView WebGL renderer.
//!
//! caddyrust reads the DWG/DXF file and compiles one space (model space or a
//! layout) into a camera-independent display list. This crate flattens that
//! display list into typed arrays the browser can upload to the GPU as-is:
//!
//! * line vertices (position, colour, flags, layer, dash coordinate) plus an
//!   index buffer of segment pairs,
//! * point vertices (dots),
//! * fill triangles,
//! * the linetype pattern table used by the fragment shader.
//!
//! Positions are made relative to the centre of the drawing before they are
//! narrowed to `f32`, so drawings far from the origin keep their precision.

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
mod alloc;
mod labels;

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use caddyrust::objects::ObjectType;
use caddyrust::render::{
    compile, glyph_run_strokes, CompileOptions, DisplaySpace, DrawPath, EntityRef, GlyphRun,
    LinetypeMode, Scene, Stroke, Style,
};
use caddyrust::entities::EntityType;
use caddyrust::{CadDocument, DwgReader, DxfReader};
use wasm_bindgen::prelude::*;

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
#[global_allocator]
static ALLOCATOR: alloc::SmallBlocks = alloc::SmallBlocks::new();

/// Vertex flag: the colour follows the background (ACI 7: black on light
/// backgrounds, white on dark ones).
const FLAG_ADAPTIVE: u8 = 1;
/// Vertex flag: a background fill (wipeout) painted in the background colour.
const FLAG_BACKGROUND: u8 = 2;

/// Upper bound on compiled vertices, so a pathological file cannot exhaust
/// the 4 GiB wasm address space. Entities past it are reported as skipped.
const MAX_VERTICES: usize = 40_000_000;

fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// An opened drawing. Kept alive in the worker so switching layouts only
/// recompiles instead of re-reading the file.
#[wasm_bindgen]
pub struct Drawing {
    doc: CadDocument,
    /// Some text needs characters the stroke font lacks; see [`labels`].
    needs_labels: bool,
}

#[wasm_bindgen]
impl Drawing {
    /// Read a DWG (`is_dxf == false`) or DXF (ASCII or binary) file.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: Vec<u8>, is_dxf: bool) -> Result<Drawing, JsValue> {
        let doc = if is_dxf {
            DxfReader::from_reader(Cursor::new(bytes))
                .and_then(|reader| reader.read())
                .map_err(js_error)?
        } else {
            DwgReader::from_stream(Cursor::new(bytes))
                .read()
                .map_err(js_error)?
        };
        let mut doc = doc;
        expand_mtext_symbols(&mut doc);
        labels::fit_stroke_text(&mut doc);
        let needs_labels = labels::drawing_needs_labels(&doc);
        Ok(Drawing { doc, needs_labels })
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
            max_vertices: Some(MAX_VERTICES),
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

/// Typed-array form of a compiled [`Scene`].
#[wasm_bindgen]
pub struct CompiledScene {
    origin: [f64; 2],
    bounds: [f32; 4],
    paper: Vec<f32>,
    line_positions: Vec<f32>,
    line_colors: Vec<u8>,
    line_flags: Vec<u8>,
    line_weights: Vec<u8>,
    line_layers: Vec<u16>,
    line_dash: Vec<f32>,
    line_patterns: Vec<u16>,
    line_indices: Vec<u32>,
    point_positions: Vec<f32>,
    point_colors: Vec<u8>,
    point_flags: Vec<u8>,
    point_layers: Vec<u16>,
    fill_positions: Vec<f32>,
    fill_colors: Vec<u8>,
    fill_flags: Vec<u8>,
    fill_layers: Vec<u16>,
    pattern_elements: Vec<f32>,
    pattern_offsets: Vec<u32>,
    /// Scene pattern index -> 1-based id in the de-duplicated table (0 = solid).
    pattern_ids: Vec<u16>,
    /// JSON array of text runs the browser draws; see [`labels`].
    labels: String,
    layer_names: Vec<String>,
    stats: String,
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
        let from_metrics = sources_needing_labels(metric_runs.iter().filter(|run| run.font == labels::METRICS_FONT));
        label_runs.extend(
            metric_runs
                .into_iter()
                .filter(|run| run.font == labels::METRICS_FONT && from_metrics.contains(&source_key(&run.source))),
        );
        if !from_metrics.is_empty() {
            scene.strokes.retain(|stroke| !from_metrics.contains(&source_key(&stroke.source)));
        }
        // TrueType text: runs that need a label stay runs, the rest is drawn
        // with the stroke font as no font file is available.
        let glyphs = std::mem::take(&mut scene.glyphs);
        let true_type = sources_needing_labels(glyphs.iter());
        for run in glyphs {
            if true_type.contains(&source_key(&run.source)) {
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
        let point_count: usize = scene.strokes.iter().map(|s| s.points.len()).sum();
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
            line_positions: Vec::with_capacity(point_count * 2),
            line_colors: Vec::with_capacity(point_count * 4),
            line_flags: Vec::with_capacity(point_count),
            line_weights: Vec::with_capacity(point_count),
            line_layers: Vec::with_capacity(point_count),
            line_dash: Vec::with_capacity(point_count),
            line_patterns: Vec::with_capacity(point_count),
            line_indices: Vec::with_capacity(point_count * 2),
            point_positions: Vec::new(),
            point_colors: Vec::new(),
            point_flags: Vec::new(),
            point_layers: Vec::new(),
            fill_positions: Vec::new(),
            fill_colors: Vec::new(),
            fill_flags: Vec::new(),
            fill_layers: Vec::new(),
            pattern_elements: Vec::new(),
            pattern_offsets: Vec::new(),
            pattern_ids: Vec::new(),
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

        for stroke in &scene.strokes {
            out.push_stroke(stroke, &mut layers);
        }

        for fill in &scene.fills {
            if fill.triangles.len() < 3 || (!fill.background && fill.style.opacity <= 0.0) {
                continue;
            }
            let layer = layers.get(&fill.style.layer);
            let mut flags = style_flags(&fill.style);
            if fill.background {
                flags |= FLAG_BACKGROUND;
            }
            let base = style_rgba(&fill.style);
            let usable = fill.triangles.len() - fill.triangles.len() % 3;
            for (i, point) in fill.triangles[..usable].iter().enumerate() {
                out.fill_positions.push((point.x - origin[0]) as f32);
                out.fill_positions.push((point.y - origin[1]) as f32);
                let rgb = fill.vertex_rgb.get(i).copied().unwrap_or([base[0], base[1], base[2]]);
                out.fill_colors.extend_from_slice(&[rgb[0], rgb[1], rgb[2], base[3]]);
                out.fill_flags.push(flags);
                out.fill_layers.push(layer);
            }
        }

        let budget_hit = scene
            .skipped
            .iter()
            .any(|entry| entry.reason == caddyrust::render::VERTEX_BUDGET_EXCEEDED);
        out.stats = format!(
            "{{\"strokes\":{},\"fills\":{},\"pictures\":{},\"skipped\":{},\"truncated\":{}}}",
            scene.strokes.len(),
            scene.fills.len(),
            scene.pictures.len(),
            scene.skipped.len(),
            budget_hit
        );
        let mut labels_json = String::from("[");
        for run in &label_runs {
            let layer = layers.get(labels::run_layer(doc, &run.source));
            let fit = labels::run_fit(doc, run, origin);
            labels::push_label_json(&mut labels_json, run, origin, layer, fit);
        }
        labels_json.push(']');
        out.labels = labels_json;
        out.layer_names = layers.names;
        out
    }

    fn push_stroke(&mut self, stroke: &Stroke, layers: &mut LayerIndex) {
        let points = &stroke.points;
        if points.is_empty() {
            return;
        }
        let layer = layers.get(&stroke.style.layer);
        let flags = style_flags(&stroke.style);
        let rgba = style_rgba(&stroke.style);
        // Hundredths of a millimetre, capped at the 2.11 mm AutoCAD maximum.
        let weight = if stroke.style.cosmetic {
            0
        } else {
            (stroke.style.lineweight_mm * 100.0).round().clamp(0.0, 211.0) as u8
        };
        if rgba[3] == 0 {
            return;
        }
        let origin = self.origin;

        if stroke.dot || points.len() == 1 {
            let point = points[0];
            self.point_positions.push((point.x - origin[0]) as f32);
            self.point_positions.push((point.y - origin[1]) as f32);
            self.point_colors.extend_from_slice(&rgba);
            self.point_flags.push(flags);
            self.point_layers.push(layer);
            return;
        }

        // Dash coordinate: distance along the stroke in pattern units, so the
        // shader can take it modulo the unscaled pattern period.
        let (pattern_id, stretch, phase) = match stroke.pattern.as_deref() {
            Some(pattern) if pattern.stretch > 0.0 => (
                self.pattern_ids.get(pattern.pattern as usize).copied().unwrap_or(0),
                pattern.stretch,
                pattern.phase,
            ),
            _ => (0, 1.0, 0.0),
        };
        let infinite = stroke.path == DrawPath::Infinite;

        let first = (self.line_positions.len() / 2) as u32;
        let mut distance = 0.0f64;
        for (i, point) in points.iter().enumerate() {
            if i > 0 && pattern_id != 0 {
                let prev = points[i - 1];
                distance += ((point.x - prev.x).powi(2) + (point.y - prev.y).powi(2)).sqrt();
            }
            self.line_positions.push((point.x - origin[0]) as f32);
            self.line_positions.push((point.y - origin[1]) as f32);
            self.line_colors.extend_from_slice(&rgba);
            self.line_flags.push(flags);
            self.line_weights.push(weight);
            self.line_layers.push(layer);
            self.line_dash.push(if pattern_id != 0 {
                ((distance + phase) / stretch) as f32
            } else {
                0.0
            });
            self.line_patterns.push(if infinite { 0 } else { pattern_id });
        }
        let count = points.len() as u32;
        for i in 0..count - 1 {
            self.line_indices.push(first + i);
            self.line_indices.push(first + i + 1);
        }
        if stroke.closed && count > 2 {
            // Closing segment gets its own vertex so the dash coordinate
            // keeps increasing instead of jumping back to zero.
            let start = points[0];
            let last = points[points.len() - 1];
            distance += ((start.x - last.x).powi(2) + (start.y - last.y).powi(2)).sqrt();
            let closing = (self.line_positions.len() / 2) as u32;
            self.line_positions.push((start.x - origin[0]) as f32);
            self.line_positions.push((start.y - origin[1]) as f32);
            self.line_colors.extend_from_slice(&rgba);
            self.line_flags.push(flags);
            self.line_weights.push(weight);
            self.line_layers.push(layer);
            self.line_dash.push(if pattern_id != 0 {
                ((distance + phase) / stretch) as f32
            } else {
                0.0
            });
            self.line_patterns.push(pattern_id);
            self.line_indices.push(first + count - 1);
            self.line_indices.push(closing);
        }
    }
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
    pub fn line_positions(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.line_positions)
    }
    pub fn line_colors(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.line_colors)
    }
    /// Lineweight per line vertex in hundredths of a millimetre (0 = hairline).
    pub fn line_weights(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.line_weights)
    }
    /// Paper rectangle of a layout tab, relative to the origin; empty for model space.
    pub fn paper(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.paper)
    }
    pub fn line_flags(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.line_flags)
    }
    pub fn line_layers(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.line_layers)
    }
    pub fn line_dash(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.line_dash)
    }
    pub fn line_patterns(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.line_patterns)
    }
    pub fn line_indices(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.line_indices)
    }
    pub fn point_positions(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.point_positions)
    }
    pub fn point_colors(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.point_colors)
    }
    pub fn point_flags(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.point_flags)
    }
    pub fn point_layers(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.point_layers)
    }
    pub fn fill_positions(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.fill_positions)
    }
    pub fn fill_colors(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.fill_colors)
    }
    pub fn fill_flags(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.fill_flags)
    }
    pub fn fill_layers(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.fill_layers)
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

/// Identity of the entity a primitive came from, insert path included.
type SourceKey = (u64, Vec<u64>);

fn source_key(source: &EntityRef) -> SourceKey {
    (
        source.handle.value(),
        source.insert_path.iter().map(|handle| handle.value()).collect(),
    )
}

/// Entities that have at least one run the stroke font cannot draw.
fn sources_needing_labels<'a>(runs: impl Iterator<Item = &'a GlyphRun>) -> HashSet<SourceKey> {
    runs.filter(|run| labels::needs_label(&run.text))
        .map(|run| source_key(&run.source))
        .collect()
}

/// Expand `%%p`, `%%d` and `%%c` in MTEXT. AutoCAD reads them there too, and
/// caddyrust leaves them as typed inside stacked tolerances (`\S%%p0.1^;`).
fn expand_mtext_symbols(doc: &mut CadDocument) {
    let needs = doc.entities().any(|entity| matches!(entity, EntityType::MText(text) if text.value.contains("%%")));
    if !needs {
        return;
    }
    for entity in doc.entities_mut() {
        if let EntityType::MText(text) = entity {
            if text.value.contains("%%") {
                text.value = replace_percent_codes(&text.value);
            }
        }
    }
}

fn replace_percent_codes(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find("%%") {
        out.push_str(&rest[..at]);
        let code = rest[at + 2..].chars().next();
        let symbol = match code {
            Some('p' | 'P') => Some('\u{00B1}'),
            Some('d' | 'D') => Some('\u{00B0}'),
            Some('c' | 'C') => Some('\u{2300}'),
            _ => None,
        };
        match symbol {
            Some(symbol) => {
                out.push(symbol);
                rest = &rest[at + 3..];
            }
            None => {
                out.push_str("%%");
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    out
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
