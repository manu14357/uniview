//! Turns what is on a sheet into the buffers of the viewer. Lengths are
//! millimetres from the middle of the sheet.

use std::collections::HashMap;

use crate::commands::{Command, Font, List, Point, Style};
use crate::curves::{self, length, Curve, P};
use crate::document::{Document, View};
use crate::fill;
use crate::letters::{lines_of, Letter, Letters, CAPITAL, SPACE};
use crate::outlines::{each_edge, Edge, Head, Tangents};
use crate::shading::{Corner, Painted, Shaded};
use crate::symbols;
use crate::tables::{Side, Stroke, Table, Text};

/// Vertex flag: the colour follows the background, as black does.
const FLAG_ADAPTIVE: u8 = 1;
/// Vertex flag: keeps the same contrast to the background as the lines.
const FLAG_LINEWORK: u8 = 4;

const MM: f64 = 1000.0;
/// The line weights of SolidWorks by number, in hundredths of a millimetre.
const WEIGHTS: [u8; 8] = [18, 25, 35, 50, 70, 100, 140, 200];
/// The length of 1 in the dashes of a line style: a fifth of an inch.
const DASH_UNIT: f64 = 5.08;
const INCH: f64 = 25.4;
/// The size of a font for a text height of 1.
const EM: f64 = 4.0 / 3.0;
/// In points.
const USUAL_POINTS: u32 = 12;
/// What an `i16` turn of the largest size stands for, in radians.
const FULL_TURN: f64 = 0.5;
/// Points closer than this are one, in millimetres.
const SAME: f64 = 1e-4;

/// One line segment as the GPU reads it; see `CadScene` in `protocol.ts`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub start: [f32; 2],
    pub end: [f32; 2],
    /// Distance along the line at each end, in dash units.
    pub dash: [f32; 2],
    pub rgba: [u8; 4],
    pub layer: u16,
    /// 1-based row of the pattern table, 0 for a solid line.
    pub pattern: u16,
    pub flags: u8,
    /// Hundredths of a millimetre.
    pub weight: u8,
    /// How far a curve turns over this chord of it.
    pub bend: i16,
}

/// One dot, or one corner of a fill triangle.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 2],
    pub rgba: [u8; 4],
    pub layer: u16,
    pub flags: u8,
    pub padding: u8,
}

const _: () = assert!(size_of::<Segment>() == 36 && size_of::<Vertex>() == 16);

/// Text for the browser to write with a font of the computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    pub font: String,
    pub bold: bool,
    /// A place on the base line, and which one of the text that is. It counts
    /// where the width is not known.
    pub at: P,
    pub side: Side,
    pub angle: f64,
    /// The size of the font.
    pub em: f64,
    pub width: Width,
    pub rgb: [u8; 3],
    pub layer: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    /// The text is as wide as this.
    Fit(f64),
    /// A factor for the width the font gives it.
    Factor(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Pen {
    rgb: [u8; 3],
    layer: u16,
    pattern: u16,
    weight: u8,
}

impl Pen {
    fn flags(self) -> u8 {
        u8::from(self.rgb == [0; 3]) * FLAG_ADAPTIVE
    }

    fn rgba(self) -> [u8; 4] {
        [self.rgb[0], self.rgb[1], self.rgb[2], 255]
    }
}

struct State {
    pen: Pen,
    font: Font,
    /// The lines of the filled area that is being drawn.
    area: Option<Vec<Vec<P>>>,
}

pub struct Plot<'a> {
    document: &'a Document,
    /// The data the document was read from.
    data: &'a [u8],
    middle: P,
    layers: HashMap<i32, u16>,
    /// The layer of what is on none.
    no_layer: u16,
    patterns: HashMap<String, u16>,
    angular: Option<Letters>,
    round: Option<Letters>,
    pub pattern_elements: Vec<f32>,
    pub pattern_offsets: Vec<u32>,
    pub segments: Vec<Segment>,
    pub dots: Vec<Vertex>,
    pub fills: Vec<Vertex>,
    pub labels: Vec<Label>,
    /// Views with many triangles: their corners from the middle of the sheet, and
    /// picture files.
    pub pictures: Vec<([f32; 4], Vec<u8>)>,
    pub lines: usize,
    /// What is not drawn because it is not known.
    pub skipped: usize,
    /// Views of which only the lines are drawn.
    pub without_shading: usize,
}

impl<'a> Plot<'a> {
    /// For a sheet of this size in metres.
    pub fn new(document: &'a Document, data: &'a [u8], width: f64, height: f64) -> Self {
        let number = |i: usize| u16::try_from(i).unwrap_or(u16::MAX);
        Self {
            document,
            data,
            middle: [width / 2.0, height / 2.0],
            layers: document.layers.iter().enumerate().map(|(i, layer)| (layer.id, number(i))).collect(),
            no_layer: number(document.layers.len()),
            patterns: HashMap::new(),
            angular: None,
            round: None,
            pattern_elements: Vec::new(),
            pattern_offsets: Vec::new(),
            segments: Vec::new(),
            dots: Vec::new(),
            fills: Vec::new(),
            labels: Vec::new(),
            pictures: Vec::new(),
            lines: 0,
            skipped: 0,
            without_shading: 0,
        }
    }

    fn place(&self, p: Point) -> P {
        [(p[0] - self.middle[0]) * MM, (p[1] - self.middle[1]) * MM]
    }

    fn places(&self, points: &[Point]) -> Vec<P> {
        points.iter().map(|p| self.place(*p)).collect()
    }

    fn layer(&self, id: i32) -> u16 {
        self.layers.get(&id).copied().unwrap_or(self.no_layer)
    }

    /// The row of a line style in the pattern table; 0 for a solid one.
    fn pattern(&mut self, style: &str) -> u16 {
        if let Some(id) = self.patterns.get(style) {
            return *id;
        }
        let dashes = self.document.line_styles.get(style).filter(|dashes| dashes.iter().any(|dash| *dash < 0.0));
        let id = match dashes {
            Some(dashes) => {
                self.pattern_offsets.extend([self.pattern_elements.len() as u32, dashes.len() as u32]);
                self.pattern_elements.extend(dashes.iter().map(|dash| *dash as f32));
                (self.pattern_offsets.len() / 2) as u16
            }
            None => 0,
        };
        self.patterns.insert(style.to_owned(), id);
        id
    }

    fn pen(&mut self, style: &Style) -> Pen {
        let weight = match style.thickness {
            own if own > 0.0 => (f64::from(own) * MM * 100.0).clamp(1.0, 211.0) as u8,
            _ => weight(style.weight),
        };
        Pen { rgb: style.rgb, layer: self.layer(style.layer), pattern: self.pattern(&style.line), weight }
    }

    // ── What SolidWorks says to draw ─────────────────────────────────────

    pub fn draw(&mut self, list: List) {
        let pen = Pen { rgb: [0; 3], layer: self.no_layer, pattern: 0, weight: WEIGHTS[0] };
        self.run(list, &mut State { pen, font: usual_font(), area: None });
    }

    fn run(&mut self, list: List, state: &mut State) {
        for command in list.commands(self.data) {
            self.command(command, state);
        }
    }

    fn command(&mut self, command: Command, state: &mut State) {
        match command {
            Command::Style(style) => state.pen = self.pen(&style),
            Command::Font(font) => state.font = font,
            Command::Dot(at) => {
                let at = self.place(at);
                self.dots.push(vertex(at, state.pen, 0));
            }
            Command::Line(a, b) => self.stroke(&self.places(&[a, b]), Curve::Straight, state),
            Command::Lines(points) => self.stroke(&self.places(&points), Curve::Straight, state),
            Command::Arc(arc) => {
                let (points, curve) = curves::arc(&arc);
                self.stroke(&self.places(&points), curve, state);
            }
            Command::Ellipse(ellipse) => self.stroke(&self.places(&curves::ellipse(&ellipse)), Curve::Smooth, state),
            Command::Polygon { filled: true, points } => self.fill(&[self.places(&points)], state.pen),
            Command::Polygon { filled: false, points } => {
                let mut points = self.places(&points);
                points.extend(points.first().copied());
                self.stroke(&points, Curve::Straight, state);
            }
            Command::BeginFill => state.area = Some(Vec::new()),
            Command::NextLoop => state.area.iter_mut().for_each(|area| area.push(Vec::new())),
            Command::EndFill => {
                let area = state.area.take().unwrap_or_default();
                self.fill(&area, state.pen);
            }
            Command::Text { at, text, widths } => self.text(self.place(at), &text, widths.as_deref(), state),
            Command::Symbol { at, angle, height, library, name, strokes } => {
                if strokes.len() > 0 {
                    let mut own = State { pen: state.pen, font: state.font.clone(), area: None };
                    self.run(strokes, &mut own);
                } else {
                    self.symbol(self.place(at), angle, height * MM, (&library, &name), state.pen);
                }
            }
            Command::Other => {}
        }
    }

    /// A line, or a part of the edge of a filled area.
    fn stroke(&mut self, points: &[P], curve: Curve, state: &mut State) {
        match &mut state.area {
            Some(area) => fill::join(area, points, 10.0 * SAME),
            None => self.line(points, curve, state.pen),
        }
    }

    // ── Lines and areas ──────────────────────────────────────────────────

    fn line(&mut self, points: &[P], curve: Curve, pen: Pen) {
        if points.len() < 2 || points.iter().flatten().any(|v| !v.is_finite()) {
            return;
        }
        self.lines += 1;
        let mut along = 0.0;
        let mut segment = Segment {
            start: points[0].map(|v| v as f32),
            end: [0.0; 2],
            dash: [0.0; 2],
            rgba: pen.rgba(),
            layer: pen.layer,
            pattern: pen.pattern,
            flags: pen.flags(),
            weight: pen.weight,
            bend: 0,
        };
        for (i, pair) in points.windows(2).enumerate() {
            let turn = match curve {
                Curve::Straight => 0.0,
                Curve::Even(turn) => turn,
                Curve::Smooth => curves::turn_over(points, i),
            };
            segment.bend = ((turn / FULL_TURN).clamp(-1.0, 1.0) * f64::from(i16::MAX)) as i16;
            segment.end = pair[1].map(|v| v as f32);
            if pen.pattern > 0 {
                along += length(pair[0], pair[1]) / DASH_UNIT;
                segment.dash[1] = along as f32;
            }
            self.segments.push(segment);
            segment.start = segment.end;
            segment.dash[0] = segment.dash[1];
        }
    }

    fn fill(&mut self, area: &[Vec<P>], pen: Pen) {
        self.fills.extend(fill::triangles(area).into_iter().map(|p| vertex(p, pen, FLAG_LINEWORK)));
    }

    /// The parts in a view that was saved shaded.
    pub fn shade(&mut self, shaded: Shaded) {
        let pen = self.kind("Visible", 1);
        if let Some(Painted { corners: [x0, y0, x1, y1], file }) = shaded.picture {
            let [x, y] = self.middle.map(|v| v * MM);
            self.pictures.push(([x0 - x, y0 - y, x1 - x, y1 - y].map(|v| v as f32), file));
        }
        self.fills.extend(shaded.triangles.into_iter().flatten().map(|Corner { at, rgba }| {
            let at = [at[0] - self.middle[0] * MM, at[1] - self.middle[1] * MM];
            let [r, g, b, _] = rgba;
            Vertex { rgba, ..vertex(at, Pen { rgb: [r, g, b], ..pen }, 0) }
        }));
        for line in shaded.lines {
            let points: Vec<P> = line.iter().map(|p| [p[0] - self.middle[0] * MM, p[1] - self.middle[1] * MM]).collect();
            // A chain of edges goes around corners, and the triangles below are
            // not round either.
            self.line(&points, Curve::Straight, pen);
        }
    }

    /// An embedded table in its rectangle: left, bottom, right and top in metres.
    pub fn table(&mut self, table: &Table, [x0, y0, x1, y1]: [f64; 4]) {
        let (across, up) = ((x1 - x0) * MM / table.width, (y1 - y0) * MM / table.height);
        let [left, top] = self.place([x0, y1, 0.0]);
        let place = |[x, y]: P| [left + x * across, top - y * up];
        let layer = self.no_layer;
        let pen = |rgb: [u8; 3], width: f64| Pen { rgb, layer, pattern: 0, weight: (width * up * 100.0).clamp(1.0, 255.0) as u8 };
        for ([x0, y0, x1, y1], rgb) in &table.fills {
            let [a, b, c, d] = [[*x0, *y0], [*x1, *y0], [*x1, *y1], [*x0, *y1]].map(|p| vertex(place(p), pen(*rgb, 1.0), 0));
            self.fills.extend([a, b, c, a, c, d]);
        }
        for Stroke { from, to, width, rgb } in &table.lines {
            self.line(&[place(*from), place(*to)], Curve::Straight, pen(*rgb, *width));
        }
        for Text { text, font, size, bold, at, side, angle, rgb, underline } in &table.texts {
            let em = size * up;
            if let Some(width) = underline {
                let start = match side {
                    Side::Left => 0.0,
                    Side::Middle => width / 2.0,
                    Side::Right => *width,
                };
                let ends = [-start, width - start].map(|x| place([at[0] + x, at[1] + 0.12 * size]));
                self.line(&ends, Curve::Straight, pen(*rgb, 0.05 * size));
            }
            self.labels.push(Label {
                text: text.clone(),
                font: font.clone(),
                bold: *bold,
                at: place(*at),
                side: *side,
                angle: *angle,
                em,
                width: Width::Factor(across / up),
                rgb: *rgb,
                layer,
            });
        }
    }

    /// The edges of the parts in a view.
    pub fn edges(&mut self, data: &[u8], head: Head, version: u32, view: &View) {
        let visible = self.kind("Visible", 1);
        let tangents = match head.tangents {
            Tangents::Styled => Some([self.kind("TanVisible", 0), self.kind("TanHidden", 0)]),
            Tangents::Solid => Some([visible, self.kind("TanHidden", 0)]),
            Tangents::Removed => None,
        };
        let [hidden, hatch, border, explode] = ["Hidden", "Crosshatch", "Detail", "Explodelines"].map(|name| self.kind(name, 0));
        let mut points: Vec<P> = Vec::new();
        each_edge(data, head, version, |kind, line| {
            // The edges of a shaded view come with it: these are also there
            // where they cannot be seen.
            if view.model.is_some() && !matches!(kind, Edge::SectionHatch | Edge::DetailBorder | Edge::Explode) {
                return;
            }
            // A shaded detail ends without a line.
            if view.clip.is_some() && kind == Edge::DetailBorder {
                return;
            }
            // Nothing shows through a shaded part, also when only its lines are known.
            if view.is_shaded && matches!(kind, Edge::Hidden | Edge::HiddenTangent) {
                return;
            }
            let pen = match (kind, tangents) {
                (Edge::Visible, _) => visible,
                (Edge::Hidden, _) => hidden,
                (Edge::SectionHatch, _) => hatch,
                (Edge::DetailBorder, _) => border,
                (Edge::Explode, _) => explode,
                (Edge::Tangent, Some([seen, _])) => seen,
                (Edge::HiddenTangent, Some([_, hidden])) => hidden,
                (Edge::Tangent | Edge::HiddenTangent, None) => return,
            };
            let pen = match &line.look {
                Some(own) => Pen {
                    rgb: own.color.unwrap_or(pen.rgb),
                    layer: self.layer(own.layer),
                    pattern: if own.style.is_empty() { pen.pattern } else { self.pattern(&own.style) },
                    weight: if own.weight == u16::MAX { pen.weight } else { weight(own.weight) },
                },
                None => pen,
            };
            points.clear();
            for point in line.points() {
                let point = if head.is_flat { point } else { view.to_view.apply(point) };
                let point = self.place(view.to_sheet.apply(point));
                if points.last().is_none_or(|last| length(*last, point) > SAME) {
                    points.push(point);
                }
            }
            self.line(&points, if line.is_straight { Curve::Straight } else { Curve::Smooth }, pen);
        });
    }

    /// The pen for a kind of line, with the number of its weight if the file does not say it.
    fn kind(&mut self, name: &str, usual: u16) -> Pen {
        let (style, number) = match self.document.line_fonts.get(name) {
            Some(font) => (font.style.clone(), font.weight),
            None => (if name.contains("Hidden") { "HIDDEN" } else { "CONTINUOUS" }.to_owned(), usual),
        };
        Pen { rgb: [0; 3], layer: self.no_layer, pattern: self.pattern(&style), weight: weight(number) }
    }

    // ── Text and symbols ─────────────────────────────────────────────────

    /// Text whose box has its lower left corner at `corner`.
    fn text(&mut self, corner: P, text: &str, widths: Option<&[f32]>, state: &State) {
        let (font, pen) = (&state.font, state.pen);
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let em = if font.height >= 0.0 { font.height * MM * EM } else { f64::from(font.points) * INCH / 72.0 };
        if text.trim().is_empty() || !em.is_finite() || em <= 0.0 {
            return;
        }
        let face = Face::of(&font.name);
        let (sin, cos) = font.angle.sin_cos();
        let below = face.descent() * em;
        let start = [corner[0] - sin * below, corner[1] + cos * below];
        let on_line = |x: f64, y: f64| [start[0] + x * cos - y * sin, start[1] + x * sin + y * cos];

        let bold = font.flags & 8 != 0;
        // A stroke is as wide as those of the font would be.
        let thin = Pen { pattern: 0, weight: (em * if bold { 7.0 } else { 3.5 }).clamp(5.0, 200.0) as u8, ..pen };
        let letters = match face {
            Face::Angular | Face::WideAngular => Some(self.angular.get_or_insert_with(Letters::angular)),
            Face::Round => Some(self.round.get_or_insert_with(Letters::round)),
            Face::Serif | Face::Other => None,
        };
        let shapes: Option<Vec<Letter>> = letters.and_then(|letters| text.chars().map(|c| letters.get(c)).collect());
        let mut width = widths.map_or(0.0, |widths| widths.iter().map(|width| f64::from(*width) * MM).sum());
        if let Some(shapes) = shapes {
            let unit = face.capital() * em / CAPITAL;
            // The space is around the letters, and not only after them.
            let before = if face == Face::WideAngular { 0.0 } else { SPACE / 2.0 };
            let mut x = 0.0;
            for (i, shape) in shapes.iter().enumerate() {
                let cells = shape.width + SPACE;
                let advance = match widths.and_then(|widths| widths.get(i)) {
                    Some(width) => f64::from(*width) * MM,
                    // As narrow as the letters of the fonts.
                    None => cells * unit * 0.8 * font.width,
                };
                for stroke in &shape.strokes {
                    let points: Vec<P> = stroke.iter().map(|[u, v]| on_line(x + (before + u) * advance / cells, v * unit)).collect();
                    self.line(&points, Curve::Straight, thin);
                }
                x += advance;
            }
            width = x;
        } else {
            self.labels.push(Label {
                text,
                font: font.name.trim_start_matches('@').to_owned(),
                bold,
                at: start,
                side: Side::Left,
                angle: font.angle,
                em,
                width: if width > 0.0 { Width::Fit(width) } else { Width::Factor(font.width) },
                rgb: pen.rgb,
                layer: pen.layer,
            });
        }
        let is_underlined = font.flags & 2 != 0;
        if is_underlined && width > 0.0 {
            self.line(&[on_line(0.0, -0.12 * em), on_line(width, -0.12 * em)], Curve::Straight, thin);
        }
    }

    /// A symbol of an old file, which only has its name. A height below zero
    /// turns it upside down.
    fn symbol(&mut self, at: P, angle: f64, height: f64, (library, name): (&str, &str), pen: Pen) {
        const PARTS: usize = 18;
        let Some(symbol) = symbols::symbol(library, name) else {
            self.skipped += 1;
            return;
        };
        let (sin, cos) = angle.sin_cos();
        let place = |[x, y]: P| {
            let (x, y) = (x * height.abs(), y * height);
            [at[0] + x * cos - y * sin, at[1] + x * sin + y * cos]
        };
        let pen = Pen { pattern: 0, ..pen };
        for line in lines_of(symbol.lines) {
            let points: Vec<P> = line.into_iter().map(place).collect();
            self.line(&points, Curve::Straight, pen);
        }
        for [x, y, radius] in symbol.circles {
            let turn = std::f64::consts::TAU / PARTS as f64;
            let on = |i: usize| (turn * i as f64).sin_cos();
            let points: Vec<P> = (0..=PARTS).map(on).map(|(sin, cos)| place([x + radius * cos, y + radius * sin])).collect();
            self.line(&points, Curve::Even(turn * height.signum()), pen);
        }
        if let Some(number) = symbols::number_in_flag(library, name) {
            let font = Font { height: 0.52 * height / MM, angle, ..usual_font() };
            self.text(place([0.42, 0.1]), number, None, &State { pen, font, area: None });
        }
    }
}

/// The font of text before the first one.
fn usual_font() -> Font {
    Font { height: -1.0, points: USUAL_POINTS, angle: 0.0, flags: 0, name: "Arial".into(), width: 1.0 }
}

fn vertex(at: P, pen: Pen, flags: u8) -> Vertex {
    Vertex { position: at.map(|v| v as f32), rgba: pen.rgba(), layer: pen.layer, flags: pen.flags() | flags, padding: 0 }
}

fn weight(number: u16) -> u8 {
    WEIGHTS.get(usize::from(number)).copied().unwrap_or(WEIGHTS[0])
}

/// The kinds of fonts, which differ in where their letters stand in their box.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Face {
    /// `txt` and its like.
    Angular,
    /// The wider one of SolidWorks.
    WideAngular,
    /// `romans`, `simplex` and their like.
    Round,
    Serif,
    Other,
}

impl Face {
    fn of(name: &str) -> Self {
        let name = name.trim_start_matches('@').to_ascii_lowercase();
        let starts = |names: &[&str]| names.iter().any(|start| name.starts_with(start));
        if starts(&["swtxt"]) {
            Self::WideAngular
        } else if name == "txt" || starts(&["txt_", "txt.", "monotxt", "swmono"]) {
            Self::Angular
        } else if starts(&["romans", "romand", "simplex", "isocp", "swisop", "swromns", "swromnd", "swsimp"]) {
            Self::Round
        } else if starts(&["times", "georgia", "garamond", "cambria"]) {
            Self::Serif
        } else {
            Self::Other
        }
    }

    /// How far the box goes below the base line, in sizes of the font.
    fn descent(self) -> f64 {
        match self {
            Self::Angular => 0.235,
            Self::WideAngular => 0.273,
            Self::Round => 0.225,
            Self::Serif => 0.237,
            Self::Other => 0.22,
        }
    }

    /// The height of a capital letter, in sizes of the font.
    fn capital(self) -> f64 {
        match self {
            Self::WideAngular => 0.75,
            _ => 0.81,
        }
    }
}
