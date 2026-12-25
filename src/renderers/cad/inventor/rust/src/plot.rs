//! Turns what is on a sheet into the buffers of the viewer. Lengths are
//! millimetres from the middle of the sheet.

use crate::bytes::{f64_at, u32_at, Reader};
use crate::curves::{self, length, P};
use crate::dashes;
use crate::document::{Document, Font, Sheet};
use crate::letters::{lines_of, Letter, Letters, CAPITAL, SPACE};
use crate::nodes::{self, references, Line, Look, Matrix, Point, Shape};
use crate::pictures;
use crate::scene::{Label, Picture, Segment as Stroke, Vertex, FLAG_ADAPTIVE, FLAG_LINEWORK};
use crate::segment::{Kind, Segment};
use crate::symbols::{self, Glyph};

const SHEET: Kind = 0x48f9a2f4d111d27b;
const VIEW: Kind = 0x81136d8ad111566b;
const PICTURE: Kind = 0x2fc041576744221e;
/// How a section is hatched. The lines are among what its view shows.
const HATCHING: Kind = 0xd5016594d411b838;
/// A sketch on something else, such as a view.
const SKETCH: Kind = 0x81ad5ad4d4114d4d;
const SHADING: Kind = 0x2d87f802d6118b93;

/// Inventor stores centimetres.
const MM: f64 = 10.0;
/// What an `i16` turn of the largest size stands for, in radians.
const FULL_TURN: f64 = 0.5;
/// Points closer than this are one, in millimetres.
const SAME: f64 = 1e-4;
/// Groups are in each other at most this deep, and a damaged file could name
/// the same ones over and over.
const DEEPEST: usize = 40;
const MOST_NODES: usize = 5_000_000;
/// The weight of what is on no layer, in centimetres.
const USUAL_WEIGHT: f64 = 0.025;
/// The place of the lists in the records of the objects.
fn lists(segment: &Segment) -> usize {
    15 + 2 * nodes::gap(segment)
}

#[derive(Clone, Copy)]
struct Pen {
    rgb: [u8; 3],
    layer: u16,
    /// Hundredths of a millimetre.
    weight: u8,
}

pub struct Plot<'a> {
    document: &'a Document,
    sheet: &'a Sheet,
    files: &'a dyn Fn(u32) -> Option<Vec<u8>>,
    middle: P,
    nodes: usize,
    patterns: Vec<Vec<f64>>,
    angular: Option<Letters>,
    round: Option<Letters>,
    pub pattern_elements: Vec<f32>,
    pub pattern_offsets: Vec<u32>,
    pub strokes: Vec<Stroke>,
    pub fills: Vec<Vertex>,
    pub labels: Vec<Label>,
    pub pictures: Vec<Picture>,
    pub lines: usize,
    /// For pictures whose file is missing.
    searches: usize,
    /// What is not drawn because it is not known.
    pub skipped: usize,
}

/// Width and height of a sheet in millimetres.
pub fn size(sheet: &Sheet) -> Option<[f64; 2]> {
    const LARGEST: f64 = 100_000.0;
    let (_, record) = sheet.objects.records().find(|(kind, _)| *kind == SHEET)?;
    let side = |from_end: usize| f64_at(record, record.len().checked_sub(from_end)?).map(|v| v * MM);
    let size = [side(16)?, side(8)?];
    size.iter().all(|side| (1.0..LARGEST).contains(side)).then_some(size)
}

/// How many objects there are on a sheet.
pub fn count(sheet: &Sheet) -> usize {
    objects(&sheet.objects).len()
}

fn objects(segment: &Segment) -> Vec<u32> {
    let sheet = segment.records().find(|(kind, _)| *kind == SHEET);
    sheet.and_then(|(_, record)| references(&mut Reader::new(record, lists(segment)))).unwrap_or_default()
}

impl<'a> Plot<'a> {
    pub fn new(document: &'a Document, sheet: &'a Sheet, size: [f64; 2], files: &'a dyn Fn(u32) -> Option<Vec<u8>>) -> Self {
        Self {
            document,
            sheet,
            files,
            middle: size.map(|side| side / 2.0),
            nodes: 0,
            patterns: Vec::new(),
            angular: None,
            round: None,
            pattern_elements: Vec::new(),
            pattern_offsets: Vec::new(),
            strokes: Vec::new(),
            fills: Vec::new(),
            labels: Vec::new(),
            pictures: Vec::new(),
            lines: 0,
            searches: 0,
            skipped: 0,
        }
    }

    pub fn draw(&mut self) {
        let sheet = self.sheet;
        for object in objects(&sheet.objects) {
            if self.object(&sheet.objects, object).is_none() {
                self.skipped += 1;
            }
        }
    }

    /// A view, a dimension, the title block or something else on the sheet.
    fn object(&mut self, segment: &'a Segment, reference: u32) -> Option<()> {
        /// This bit says that the group is in the same segment, and not
        /// among what the views show.
        const OWN: u32 = 1 << 31;
        let (kind, record) = segment.record(reference)?;
        let gap = nodes::gap(segment);
        let mut reader = Reader::new(record, lists(segment));
        for part in references(&mut reader)? {
            match segment.record(part)? {
                (PICTURE, record) => self.picture(record, lists(segment))?,
                (HATCHING, _) => {}
                (SKETCH, _) => self.object(segment, part)?,
                _ => self.skipped += 1,
            }
        }
        reader.take(gap)?;
        let group = reader.u32()?;
        reader.take(gap)?;
        let (place, is_visible) = place_of(reader, record.len(), gap);
        let mut look = Look::default();
        look.read(segment, u32_at(record, 10 + gap)?);
        if !is_visible || look.is_hidden {
            return Some(());
        }
        if kind == VIEW && self.shading(segment, record, &place).is_none() {
            self.skipped += 1;
        }
        match group {
            0 => Some(()),
            own if own & OWN != 0 => self.node(segment, own, &place, &look, 0),
            other => {
                let link = segment.links.get(other as usize - 1)?;
                // What Inventor has not drawn yet, such as an empty title block.
                let views = &self.sheet.views;
                let group = (link.segment == views.id).then(|| self.sheet.groups.get(&link.record))??;
                self.node(views, *group, &place, &look, 0)
            }
        }
    }

    fn node(&mut self, segment: &'a Segment, reference: u32, place: &Matrix, look: &Look, depth: usize) -> Option<()> {
        self.nodes += 1;
        if depth > DEEPEST || self.nodes > MOST_NODES {
            return None;
        }
        let node = nodes::node(segment, reference)?;
        let mut look = look.clone();
        look.read(segment, node.look);
        let points = match node.shape {
            Shape::Group { children, place: own } => {
                let place = own.map_or(*place, |own| place.after(&own));
                for child in children.into_iter().filter(|child| *child != 0) {
                    if self.node(segment, child, &place, &look, depth + 1).is_none() {
                        self.skipped += 1;
                    }
                }
                return Some(());
            }
            _ if look.is_hidden || self.is_paper(&look) => return Some(()),
            Shape::Mark => return Some(()),
            Shape::Lines(points) => {
                self.line(segment, &points, false, place, &look);
                return Some(());
            }
            Shape::DashedLine { ends, dashes, start } => {
                look.line = Some(Line { kind: dashes::CONTINUOUS, dashes, start: Some(start) });
                self.line(segment, &ends, false, place, &look);
                return Some(());
            }
            Shape::Ellipse { middle, axes, angles } => curves::ellipse(middle, axes, angles),
            Shape::Spline(spline) => curves::spline(&spline),
            Shape::Triangles { points, corners } => {
                let pen = self.pen(segment, &look);
                for corner in corners {
                    let at = self.place(place.apply(*points.get(corner as usize)?));
                    self.fills.push(vertex(at, pen));
                }
                self.fills.truncate(self.fills.len() / 3 * 3);
                return Some(());
            }
            Shape::Text { text, at, direction, font } => {
                let pen = self.pen(segment, &look);
                // In a view from a corner, letters lean with the face they are on.
                let [x, y, _] = direction;
                let axes = [direction, [-y, x, 0.0]].map(|axis| place.turn(axis)).map(|[x, y, _]| [x, y]);
                let at = self.place(place.apply(at));
                let document = self.document;
                return self.text(&text, (at, axes), document.fonts.get(&font)?, pen);
            }
        };
        self.line(segment, &points, true, place, &look);
        Some(())
    }

    /// What has the colour of the sheet is there to not be seen. It would be on
    /// white paper. Black sheets are printed as white ones, with their lines.
    fn is_paper(&self, look: &Look) -> bool {
        look.rgb.is_some() && look.rgb == self.document.paper && look.rgb != Some([0; 3])
    }

    fn place(&self, p: Point) -> P {
        [p[0] * MM - self.middle[0], p[1] * MM - self.middle[1]]
    }

    fn pen(&self, segment: &Segment, look: &Look) -> Pen {
        let layer = look.layer.and_then(|number| self.document.layer(segment, number));
        let shared = layer.map(|i| &self.document.layers[i]);
        let weight = look.weight.or(shared.map(|layer| layer.weight)).unwrap_or(USUAL_WEIGHT);
        Pen {
            rgb: look.rgb.or(shared.map(|layer| layer.rgb)).unwrap_or_default(),
            layer: layer.unwrap_or(self.document.layers.len()) as u16,
            weight: (weight * MM * 100.0).round().clamp(1.0, 211.0) as u8,
        }
    }

    // ── Lines ────────────────────────────────────────────────────────────

    fn line(&mut self, segment: &Segment, points: &[Point], is_curve: bool, place: &Matrix, look: &Look) {
        let mut flat: Vec<P> = Vec::with_capacity(points.len());
        for point in points {
            let point = self.place(place.apply(*point));
            // A line that leads away from who looks at it is one point.
            if flat.last().is_none_or(|last| length(*last, point) > SAME) {
                flat.push(point);
            }
        }
        let pen = self.pen(segment, look);
        let (pattern, start, stretch) = self.pattern(segment, look, &flat);
        self.stroke(&flat, is_curve, pen, (pattern, start, stretch));
    }

    /// The row of the dashes in the pattern table, 0 for a solid line; where
    /// in it the line starts, and how much it is stretched.
    fn pattern(&mut self, segment: &Segment, look: &Look, points: &[P]) -> (u16, f64, f64) {
        const SOLID: (u16, f64, f64) = (0, 0.0, 1.0);
        let layer = look.layer.and_then(|number| self.document.layer(segment, number)).map(|i| &self.document.layers[i]);
        let width = match layer {
            Some(layer) if !layer.is_scaled => dashes::UNSCALED,
            _ => look.weight.or(layer.map(|layer| layer.weight)).unwrap_or(USUAL_WEIGHT),
        };
        let usual = |kind: u32| dashes::dashes(kind).iter().map(|dash| dash * width * MM).collect::<Vec<f64>>();
        let (pattern, start) = match (&look.line, layer) {
            (Some(line), _) if !line.dashes.is_empty() => (line.dashes.iter().map(|dash| dash * MM).collect(), line.start),
            (Some(line), _) => (usual(line.kind), None),
            (None, Some(layer)) => (usual(layer.line), None),
            (None, None) => return SOLID,
        };
        if !pattern.iter().any(|dash| *dash < 0.0) || pattern.iter().any(|dash| !dash.is_finite()) {
            return SOLID;
        }
        let whole = points.windows(2).map(|pair| length(pair[0], pair[1])).sum();
        let (start, stretch) = match start {
            Some(start) => (start * MM, 1.0),
            None => match dashes::fit(&pattern, whole) {
                Some(fit) => fit,
                None => return SOLID,
            },
        };
        let known = self.patterns.iter().position(|other| *other == pattern);
        let row = known.unwrap_or_else(|| {
            self.pattern_offsets.extend([self.pattern_elements.len() as u32, pattern.len() as u32]);
            self.pattern_elements.extend(pattern.iter().map(|dash| *dash as f32));
            self.patterns.push(pattern);
            self.patterns.len() - 1
        });
        u16::try_from(row + 1).map_or(SOLID, |row| (row, start, stretch))
    }

    fn stroke(&mut self, points: &[P], is_curve: bool, pen: Pen, (pattern, start, stretch): (u16, f64, f64)) {
        if points.len() < 2 || points.iter().flatten().any(|v| !v.is_finite()) {
            return;
        }
        self.lines += 1;
        let mut along = start;
        for (i, pair) in points.windows(2).enumerate() {
            let turn = if is_curve { curves::turn_over(points, i) } else { 0.0 };
            let next = along + length(pair[0], pair[1]) / stretch;
            self.strokes.push(Stroke {
                start: pair[0].map(|v| v as f32),
                end: pair[1].map(|v| v as f32),
                dash: if pattern > 0 { [along as f32, next as f32] } else { [0.0; 2] },
                rgba: rgba(pen),
                layer: pen.layer,
                pattern,
                flags: flags(pen),
                weight: pen.weight,
                bend: ((turn / FULL_TURN).clamp(-1.0, 1.0) * f64::from(i16::MAX)) as i16,
            });
            along = next;
        }
    }

    // ── Text ─────────────────────────────────────────────────────────────

    fn text(&mut self, text: &str, place: TextPlace, font: &Font, pen: Pen) -> Option<()> {
        let height = font.height * MM;
        let [along, up] = place.1.map(|[x, y]| x.hypot(y));
        // One that is seen from its side is not there.
        if along * up < 1e-9 {
            return Some(());
        }
        if !(height * along * up).is_finite() || height <= 0.0 {
            return None;
        }
        if font.name.eq_ignore_ascii_case(symbols::FONT) {
            return self.symbols(text, place, height, font.width, pen);
        }
        if text.trim().is_empty() {
            return Some(());
        }
        let thin = pen_of_letters(pen, height * up, font.bold);
        let strokes = strokes_of(&font.name);
        let letters = match strokes {
            Some(Strokes::Round) => Some(self.round.get_or_insert_with(Letters::round)),
            Some(_) => Some(self.angular.get_or_insert_with(Letters::angular)),
            None => None,
        };
        let shapes: Option<Vec<Letter>> = letters.and_then(|letters| text.chars().map(|c| letters.get(c)).collect());
        let Some(shapes) = shapes else {
            self.labels.push(Label {
                text: text.to_owned(),
                font: font.name.clone(),
                bold: font.bold,
                italic: font.italic,
                at: place.0,
                axes: [place.1[0].map(|v| v / along), place.1[1].map(|v| v / up)],
                height: height * up,
                em: height * up / capital(&font.name),
                width: font.width * along / up,
                rgb: pen.rgb,
                layer: pen.layer,
            });
            return Some(());
        };
        let unit = height / CAPITAL;
        let width = unit * font.width * if strokes == Some(Strokes::Round) { ROUND_WIDTH } else { 1.0 };
        let mut x = 0.0;
        for shape in shapes {
            for stroke in &shape.strokes {
                let points: Vec<P> = stroke.iter().map(|[u, v]| on_text(place, [(x + u) * width, v * unit])).collect();
                self.stroke(&points, false, thin, (0, 0.0, 1.0));
            }
            x += if strokes == Some(Strokes::Even) { CAPITAL } else { shape.width + SPACE };
        }
        Some(())
    }

    /// Letters of the font that has the symbols of dimensions and tolerances.
    fn symbols(&mut self, text: &str, whole: TextPlace, height: f64, width: f64, pen: Pen) -> Option<()> {
        let mut x = 0.0;
        let thin = pen_of_letters(pen, height * whole.1[1][0].hypot(whole.1[1][1]), false);
        for letter in text.chars().filter(|letter| !letter.is_control()) {
            let place = |[u, v]: P| on_text(whole, [(x + u * height) * width, v * height]);
            let (glyph, advance) = symbols::glyph(letter)?;
            match glyph {
                Glyph::Strokes { lines, circles } => {
                    for line in lines_of(lines) {
                        let points: Vec<P> = line.into_iter().map(place).collect();
                        self.stroke(&points, false, thin, (0, 0.0, 1.0));
                    }
                    for [u, v, radius] in circles {
                        let points = curves::ellipse([*u, *v, 0.0], [[*radius, 0.0, 0.0], [0.0, *radius, 0.0]], [0.0, std::f64::consts::TAU]);
                        let points: Vec<P> = points.into_iter().map(|[u, v, _]| place([u, v])).collect();
                        self.stroke(&points, true, thin, (0, 0.0, 1.0));
                    }
                }
                Glyph::Letter(letter) => {
                    let font = Font { name: "Arial".into(), bold: false, italic: false, height: height / MM, width };
                    self.text(&letter.to_string(), (place([0.0, 0.0]), whole.1), &font, pen)?;
                }
            }
            x += advance * height;
        }
        Some(())
    }

    // ── Pictures ─────────────────────────────────────────────────────────

    /// The shading of a view, which lies under its lines.
    fn shading(&mut self, segment: &Segment, record: &[u8], place: &Matrix) -> Option<()> {
        // The end of the record: which picture, how the view is drawn, the
        // corners of its content, and what was added in 2022, and gone in 2019.
        let rest = match segment.version {
            26.. => 16,
            23..=25 => 0,
            16..=22 => 2,
            _ => 1,
        };
        let start = record.len().checked_sub(4 + 4 + 48 + rest)?;
        let picture = match u32_at(record, start)? {
            0 => return Some(()), // only lines
            number => segment.record(number).filter(|(kind, _)| *kind == SHADING)?.1,
        };
        if !is_upright(place) {
            return None;
        }
        let mut reader = Reader::new(record, start + 8);
        let mut corner = || Some(place.apply([reader.f64()?, reader.f64()?, reader.f64()?]));
        let (a, b) = (corner()?, corner()?);
        self.show([self.place(a), self.place(b)], pictures::shading(picture)?);
        Some(())
    }

    /// A picture in the title block or a sketch. Its place is that of its upper left corner.
    fn picture(&mut self, record: &[u8], start: usize) -> Option<()> {
        let stored = Stored::read(record, start)?;
        let [height, width] = stored.size;
        let corners = [[0.0; 3], [width, -height, 0.0]].map(|corner| self.place(stored.place.apply(corner)));
        let file = (self.files)(stored.file).or_else(|| self.same_elsewhere(&stored, start));
        match file.filter(|file| is_upright(&stored.place) && pictures::is_known(file)) {
            Some(file) => self.show(corners, file),
            None => self.skipped += 1,
        }
        Some(())
    }

    /// Inventor may keep the logo of only one of several equal title blocks.
    fn same_elsewhere(&mut self, picture: &Stored, start: usize) -> Option<Vec<u8>> {
        /// Each search goes through the whole drawing.
        const MOST: usize = 100;
        self.searches += 1;
        if self.searches > MOST {
            return None;
        }
        let records = self.document.sheets.iter().flat_map(|sheet| sheet.objects.records());
        let others = records.filter(|(kind, _)| *kind == PICTURE).filter_map(|(_, record)| Stored::read(record, start));
        others.filter(|other| other.size == picture.size && other.place == picture.place).find_map(|other| (self.files)(other.file))
    }

    fn show(&mut self, [a, b]: [P; 2], file: Vec<u8>) {
        let corners = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])].map(|v| v as f32);
        if corners.iter().all(|v| v.is_finite()) && corners[2] > corners[0] && corners[3] > corners[1] {
            self.pictures.push(Picture { corners, file });
        } else {
            self.skipped += 1;
        }
    }
}

struct Stored {
    /// Height and width.
    size: [f64; 2],
    place: Matrix,
    file: u32,
}

impl Stored {
    fn read(record: &[u8], start: usize) -> Option<Self> {
        let mut reader = Reader::new(record, start);
        let size = [reader.f64()?, reader.f64()?];
        reader.u32()?;
        let place = Matrix::read(&mut reader)?;
        // The number of the file is the last; newer drawings have two others before it.
        let file = u32_at(record, record.len().checked_sub(4).filter(|at| *at >= reader.at)?)?;
        Some(Self { size, place, file })
    }
}

/// Where an object is, and whether it is visible. There are three ways to
/// store an object, which their lengths tell apart.
fn place_of(mut reader: Reader, end: usize, gap: usize) -> (Matrix, bool) {
    // The number of what the object stands for comes before both.
    let mut moved = reader.clone();
    let mut read = || {
        moved.take(5 + gap)?;
        let place = Matrix::read(&mut moved)?;
        // A sketch in space, as a part of a view has it, ends here.
        Some((place, moved.u8() != Some(0)))
    };
    if let Some(found) = read() {
        return found;
    }
    let number = match end.saturating_sub(reader.at + 2 * gap) {
        5 | 9 => 4,
        6 => 5,
        _ => return (Matrix::NONE, true),
    };
    let is_visible = reader.take(number).and_then(|_| reader.u8()) != Some(0);
    (Matrix::NONE, is_visible)
}

/// The viewer cannot turn pictures.
fn is_upright(place: &Matrix) -> bool {
    let [x, y, _] = place.0;
    x[0] > 0.0 && y[1] > 0.0 && x[1].abs() < 1e-6 * x[0]
}

/// Where a text starts, and where a length of 1 along it and up leads to.
type TextPlace = (P, [P; 2]);

fn on_text((at, [along, up]): TextPlace, [x, y]: P) -> P {
    [0, 1].map(|i| at[i] + x * along[i] + y * up[i])
}

fn flags(pen: Pen) -> u8 {
    u8::from(pen.rgb == [0; 3]) * FLAG_ADAPTIVE
}

fn rgba(pen: Pen) -> [u8; 4] {
    [pen.rgb[0], pen.rgb[1], pen.rgb[2], 255]
}

fn vertex(at: P, pen: Pen) -> Vertex {
    Vertex { position: at.map(|v| v as f32), rgba: rgba(pen), layer: pen.layer, flags: flags(pen) | FLAG_LINEWORK, padding: 0 }
}

/// A stroke is as wide as those of a font of this height would be.
fn pen_of_letters(pen: Pen, height: f64, bold: bool) -> Pen {
    Pen { weight: (height * if bold { 18.0 } else { 9.0 }).clamp(5.0, 200.0) as u8, ..pen }
}

/// Fonts of CAD programs with letters of single strokes.
#[derive(Clone, Copy, PartialEq)]
enum Strokes {
    /// `txt`.
    Angular,
    /// The same with letters that are all as wide.
    Even,
    /// `romans`, `isocpeur` and their like.
    Round,
}

/// How wide the letters of the round fonts are for those of `txt`.
const ROUND_WIDTH: f64 = 0.86;

/// `None` for a font that a browser can have.
fn strokes_of(font: &str) -> Option<Strokes> {
    let name = font.to_ascii_lowercase();
    let starts = |names: &[&str]| names.iter().any(|start| name.starts_with(start));
    if name == "txt" || starts(&["txt_"]) {
        Some(Strokes::Angular)
    } else if starts(&["monotxt"]) {
        Some(Strokes::Even)
    } else {
        starts(&["romans", "romand", "simplex", "isocp", "isoct"]).then_some(Strokes::Round)
    }
}

/// The height of a capital letter, in sizes of the font.
fn capital(font: &str) -> f64 {
    let name = font.to_ascii_lowercase();
    match name {
        name if name.starts_with("tahoma") || name.starts_with("verdana") => 0.727,
        name if name.starts_with("times") => 0.662,
        name if name.starts_with("calibri") => 0.644,
        name if name.starts_with("courier") => 0.571,
        _ => 0.716,
    }
}
