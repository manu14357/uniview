//! Writes a drawing of its own, the way Inventor keeps one: a bracket in four
//! views on one sheet, and a detail of it on another. It is the sample of the
//! demo and what the tests read. Lengths are centimetres, as in the files.

use std::f64::consts::{PI, TAU};

use crate::support::{compound, list, numbers, text, u32s, Segment};

/// Inventor 2024.
pub const VERSION: u8 = 28;
pub const SHEETS: [[f64; 2]; 2] = [[42.0, 29.7], [29.7, 21.0]];
pub const LAYERS: [(&str, f64, u32, [f32; 3]); 7] = [
    ("Visible (ISO)", 0.05, 28100, UNSET),
    ("Hidden (ISO)", 0.035, 28101, UNSET),
    ("Centerline (ISO)", 0.025, 28107, UNSET),
    ("Dimension (ISO)", 0.025, 28100, [0.145, 0.388, 0.922]),
    ("Border (ISO)", 0.07, 28100, UNSET),
    ("Title (ISO)", 0.05, 28100, UNSET),
    ("Sketch Geometry (ISO)", 0.025, 28100, UNSET),
];
/// What stands for no colour.
const UNSET: [f32; 3] = [-2.0; 3];
/// The layers by their place in the list.
const VISIBLE: u32 = 1;
const HIDDEN: u32 = 2;
const CENTRE: u32 = 3;
const DIMENSION: u32 = 4;
const BORDER: u32 = 5;
const TITLE: u32 = 6;
const SKETCH: u32 = 7;
pub const PAPER: [f32; 3] = [0.921_568_6, 0.917_647_1, 0.858_823_5];

/// Numbers of the fonts.
const TEXT: u32 = 1;
const LARGE: u32 = 2;
const SYMBOL: u32 = 3;
const STROKES: u32 = 4;
pub const HEIGHT: f64 = 0.35;

/// The segments that others know by a number.
const SETTINGS: u8 = 1;
const VIEWS: u8 = 2;

const GROUP: &str = "cfac9ea7d11181c2";
const LINE: &str = "c7ac9ea7d11181c2";
const POLYLINE: &str = "cbac9ea7d11181c2";
const ARC: &str = "ccac9ea7d11181c2";
const CIRCLE: &str = "cdac9ea7d11181c2";
const ELLIPSE: &str = "ebced5afd11171e0";
const FLAT_ELLIPSE: &str = "56dc574bd2116f25";
const SPLINE: &str = "0257a5d3d111bbeb";
const LETTERS: &str = "d5ac9ea7d11181c2";
const TRIANGLES: &str = "d2ac9ea7d11181c2";
const LOOKS: &str = "0786eb48d2110c07";
const LAYER: &str = "5d35fbf2d442c807";
const VISIBILITY: &str = "a3f62bb3d211f409";
const LINE_LOOK: &str = "acf62bb3d211f409";
const COLOR: &str = "0886eb48d2110c07";
const SHEET: &str = "48f9a2f4d111d27b";
const VIEW: &str = "81136d8ad111566b";
const TITLE_BLOCK: &str = "423d3082d1112bc0";
const OBJECT: &str = "c7864e5ed0113ffe";
const PICTURE: &str = "2fc041576744221e";
const SHADING: &str = "2d87f802d6118b93";

pub type P = [f64; 3];
/// Three rows of a matrix.
type Rows = [[f64; 4]; 3];
pub const IN_PLACE: Rows = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

pub fn f64s(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn f32s(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn matrix(rows: Rows) -> Vec<u8> {
    let (mut ones, mut known, mut values) = (0x8000u16, 0x7000u16, Vec::new());
    for (i, value) in rows.iter().flatten().enumerate() {
        match *value {
            0.0 => known |= 1 << i,
            1.0 => ones |= 1 << i,
            -1.0 => (known, ones) = (known | 1 << i, ones | 1 << i),
            value => values.push(value),
        }
    }
    [&ones.to_le_bytes()[..], &known.to_le_bytes(), &f64s(&values)].concat()
}

/// To a place on the sheet, at a scale.
fn moved(x: f64, y: f64, scale: f64) -> Rows {
    [[scale, 0.0, 0.0, x], [0.0, scale, 0.0, y], [0.0, 0.0, scale, 0.0]]
}

fn gap(is_wide: bool) -> Vec<u8> {
    if is_wide { vec![0x1e, 0, 0, 0] } else { Vec::new() }
}

/// The nodes of a segment in the making.
pub struct Nodes(pub Segment);

impl Nodes {
    /// With links to all layers.
    fn new(name: &'static str, version: u8) -> Self {
        let mut segment = Segment::new(name, version);
        segment.links = (1..=LAYERS.len() as u16).map(|layer| (SETTINGS, layer)).collect();
        Self(segment)
    }

    /// The place of a value, which the oldest files have in front of it.
    fn gap(&self) -> Vec<u8> {
        gap(self.0.is_wide())
    }

    /// `look` is the number of a list.
    pub fn node(&mut self, kind: &'static str, look: u32, rest: Vec<u8>) -> u32 {
        let number = (self.0.len() as u16 + 1).to_le_bytes();
        let gap = self.gap();
        self.0.add(kind, [&[0; 4][..], &number, &gap, &u32s(&[0, look, 0, 0, 0]), &gap, &rest].concat())
    }

    pub fn looks(&mut self, items: &[(&'static str, Vec<u8>)]) -> u32 {
        let gap = self.gap();
        let items = items.iter().map(|(kind, record)| {
            let (first, rest) = record.split_at(4);
            let (rest, end) = rest.split_at(if *kind == LINE_LOOK { rest.len() - 8 } else { rest.len() });
            let start = vec![0; gap.len()];
            self.0.add(kind, [&start[..], first, &gap, rest, if end.is_empty() { &[] } else { &gap }, end].concat())
        });
        let items: Vec<u32> = items.collect();
        self.0.add(LOOKS, [vec![0; gap.len()], numbers(&items)].concat())
    }

    pub fn layer(&mut self, layer: u32) -> u32 {
        self.looks(&[(LAYER, layer_look(layer))])
    }

    pub fn group(&mut self, look: u32, children: &[u32], place: Option<Rows>) -> u32 {
        let children: Vec<u32> = children.iter().map(|child| child | 1 << 31).collect();
        let place = place.map_or(vec![0], |rows| [vec![1], matrix(rows)].concat());
        self.node(GROUP, look, [numbers(&children), place].concat())
    }

    /// The lines of a layer.
    fn lines(&mut self, layer: u32, lines: &[[P; 2]]) -> u32 {
        let lines: Vec<u32> = lines.iter().map(|ends| self.node(LINE, 0, f64s(&ends.concat()))).collect();
        let look = self.layer(layer);
        self.group(look, &lines, None)
    }

    pub fn polyline(&mut self, look: u32, points: &[P]) -> u32 {
        let gap = self.gap();
        let items = points.iter().flat_map(|p| [f32s(&p.map(|v| v as f32)), gap.clone()].concat()).collect();
        self.node(POLYLINE, look, [list(points.len(), items), vec![0]].concat())
    }

    pub fn circle(&mut self, look: u32, middle: P, normal: P, radius: f64) -> u32 {
        self.node(CIRCLE, look, [f64s(&[&middle[..], &normal, &[radius]].concat()), vec![0]].concat())
    }

    pub fn arc(&mut self, look: u32, middle: P, [normal, along]: [P; 2], [radius, from, to]: [f64; 3]) -> u32 {
        self.node(ARC, look, [f64s(&[&middle[..], &normal, &along, &[radius, from, to]].concat()), vec![0]].concat())
    }

    pub fn ellipse(&mut self, look: u32, middle: P, radii: [f64; 2], angles: [f64; 2]) -> u32 {
        let numbers = [&middle[..], &radii, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0], &angles].concat();
        self.node(ELLIPSE, look, [f64s(&numbers), vec![0]].concat())
    }

    pub fn flat_ellipse(&mut self, look: u32, [x, y]: [f64; 2], radii: [f64; 2], angles: [f64; 2]) -> u32 {
        let numbers = [&[x, y, radii[1], radii[0]][..], &[0.0, 1.0, 1.0, 0.0], &angles].concat();
        self.node(FLAT_ELLIPSE, look, f64s(&numbers))
    }

    pub fn spline(&mut self, look: u32, degree: u32, knots: &[f64], weights: &[f64], points: &[P]) -> u32 {
        let values = |count: usize, values: &[f64]| [u32s(&[count as u32, count as u32, 8]), f64s(values)].concat();
        let head = [u32s(&[1, 0, degree]), f64s(&[1e-9])].concat();
        let lists = [values(knots.len(), knots), values(weights.len(), weights), values(points.len(), &points.concat())];
        self.node(SPLINE, look, [head, lists.concat(), f64s(&[0.0])].concat())
    }

    pub fn text(&mut self, look: u32, words: &str, [x, y]: [f64; 2], angle: f64, font: u32) -> u32 {
        let place = f64s(&[x, y, 0.0, angle.cos(), angle.sin(), 0.0]);
        self.node(LETTERS, look, [&text(words)[..], &place, &[9, 0], &u32s(&[font]), &[0]].concat())
    }

    pub fn triangle(&mut self, look: u32, corners: [P; 3]) -> u32 {
        let gap = self.gap();
        let points = corners.iter().flat_map(|p| [f32s(&p.map(|v| v as f32)), gap.clone()].concat()).collect();
        let rest = [list(0, Vec::new()), list(0, Vec::new()), vec![0; 4]].concat();
        self.node(TRIANGLES, look, [list(3, points), numbers(&[0, 1, 2]), rest].concat())
    }

    /// A length between two places beside each other or above each other.
    fn dimension(&mut self, [a, b]: [[f64; 2]; 2], at: f64, words: &str) -> u32 {
        const ARROW: [f64; 2] = [0.25, 0.05];
        const OVER: f64 = 0.15;
        /// A digit of the font, in heights.
        const DIGIT: f64 = 0.75;
        let is_upright = a[0] == b[0];
        // Along the dimension and across it.
        let place = |u: f64, v: f64| if is_upright { [v, u, 0.0] } else { [u, v, 0.0] };
        let (from, to) = if is_upright { ([a[1], b[1]], [a[0], b[0]]) } else { ([a[0], b[0]], [a[1], b[1]]) };
        let past = |v: f64| at + OVER * (at - v).signum();
        let mut nodes = Vec::new();
        for i in [0, 1] {
            nodes.push(self.node(LINE, 0, f64s(&[place(from[i], to[i]), place(from[i], past(to[i]))].concat())));
            let inward = if i == 0 { ARROW[0] } else { -ARROW[0] };
            let corner = |side: f64| place(from[i] + inward, at + side * ARROW[1]);
            nodes.push(self.triangle(0, [place(from[i], at), corner(1.0), corner(-1.0)]));
        }
        nodes.push(self.node(LINE, 0, f64s(&[place(from[0], at), place(from[1], at)].concat())));
        let half = words.chars().count() as f64 * DIGIT * HEIGHT / 2.0;
        let middle = (from[0] + from[1]) / 2.0 - half;
        let [x, y, _] = place(middle, at + if is_upright { -0.1 } else { 0.1 });
        nodes.push(self.text(0, words, [x, y], if is_upright { PI / 2.0 } else { 0.0 }, TEXT));
        let look = self.layer(DIMENSION);
        self.group(look, &nodes, None)
    }
}

pub fn layer_look(layer: u32) -> Vec<u8> {
    [&u32s(&[1, layer, u32::MAX])[..], &f32s(&[1.0]), &[0]].concat()
}

/// `reason` says why, such as a view that leaves out the hidden lines of a part.
pub fn visibility(reason: u32, is_visible: bool) -> (&'static str, Vec<u8>) {
    (VISIBILITY, [&u32s(&[reason])[..], &[u8::from(is_visible)]].concat())
}

pub fn color(rgb: [f32; 3]) -> (&'static str, Vec<u8>) {
    (COLOR, [&u32s(&[8])[..], &f32s(&rgb), &f32s(&[1.0; 14]), &[1]].concat())
}

/// A weight and dashes; `start` is where they start.
pub fn line_look(weight: f32, kind: u32, dashes: &[f64], start: f32) -> (&'static str, Vec<u8>) {
    let head = [&u32s(&[8])[..], &[0, 0], &f32s(&[weight]), &[1, 0, 0, 0, 0, 2, 0], &(dashes.len() as u16).to_le_bytes()].concat();
    (LINE_LOOK, [head, f64s(dashes), f32s(&[start, 1.0, 0.0]), u32s(&[kind, 3])].concat())
}

/// The objects of a sheet, and what its views show.
pub struct Page {
    pub objects: Nodes,
    pub views: Nodes,
    listed: Vec<u32>,
    size: [f64; 2],
    version: u8,
}

impl Page {
    pub fn new(names: [&'static str; 2], version: u8, size: [f64; 2]) -> Self {
        let [objects, mut views] = names.map(|name| Nodes::new(name, version));
        views.0.id = VIEWS;
        Self { objects, views, listed: Vec::new(), size, version }
    }

    /// An object that shows a group: one of its own, or one of the views.
    /// Without a place it is drawn where its lines are.
    pub fn object(&mut self, kind: &'static str, group: Result<u32, u32>, place: Option<Rows>, is_visible: bool, end: Vec<u8>) -> u32 {
        self.object_with(kind, &[], group, place, is_visible, end)
    }

    pub fn object_with(
        &mut self,
        kind: &'static str,
        parts: &[u32],
        group: Result<u32, u32>,
        place: Option<Rows>,
        is_visible: bool,
        end: Vec<u8>,
    ) -> u32 {
        let group = match group {
            Ok(own) => own | 1 << 31,
            Err(other) => {
                self.objects.0.links.push((VIEWS, other as u16));
                self.objects.0.links.len() as u32
            }
        };
        let own = u32s(&[1]);
        let gap = self.objects.gap();
        let end = if place.is_none() { [gap.repeat(2), end].concat() } else { end };
        let place = place.map_or(own.clone(), |rows| [&[1][..], &gap, &own, &matrix(rows)].concat());
        let number = (self.objects.0.len() as u16 + 1).to_le_bytes();
        let head = [&[0; 4][..], &number, &gap, &[0; 8], &[1], &gap, &numbers(parts), &gap, &u32s(&[group]), &gap].concat();
        let object = self.objects.0.add(kind, [head, place, vec![is_visible.into()], end].concat());
        self.listed.push(object);
        object
    }

    /// A view of edges in space, with a picture of its faces.
    pub fn view(&mut self, name: &str, nodes: &[u32], turn: Rows, [x, y, scale]: [f64; 3], shading: Option<(Vec<u8>, [f64; 2])>) {
        let turned = self.views.group(0, nodes, Some(turn));
        let group = self.views.group(0, &[turned], None);
        let (shading, half) = match shading {
            Some((picture, half)) => (self.objects.0.add(SHADING, picture) | 1 << 31, half),
            None => (0, [f64::MAX; 2]),
        };
        let corners = [half[0], half[1], 1.0].map(|v| [-v, v]);
        let corners = [0, 1].map(|i| corners.map(|side| side[i])).concat();
        let end = [&u32s(&[1, 0])[..], &list(0, Vec::new()), &list(0, Vec::new()), &text(name)].concat();
        // Newer files have an identifier as well, and older ones marks.
        let rest = match self.version {
            26.. => vec![7; 16],
            23.. => Vec::new(),
            16.. => vec![0; 2],
            _ => vec![0; 1],
        };
        let end = [end, u32s(&[shading, 2]), f64s(&corners), rest].concat();
        self.object(VIEW, Err(group), Some(moved(x, y, scale)), true, end);
    }

    /// `file` is the number of what it shows.
    pub fn picture(&mut self, size: [f64; 2], [x, y]: [f64; 2], file: u32) -> u32 {
        let more: &[u8] = if self.version > 20 { &[0, 0, 0, 0, 2] } else { &[] };
        let picture = [&[0; 4][..], &[9; 10], &[1], &f64s(&size), &u32s(&[11]), &matrix(moved(x, y, 1.0)), more, &u32s(&[file])];
        self.objects.0.add(PICTURE, picture.concat())
    }

    /// Lines and texts on the sheet itself.
    pub fn note(&mut self, group: u32) {
        self.object(OBJECT, Ok(group), None, true, Vec::new());
    }

    pub fn segments(mut self) -> [Segment; 2] {
        let gap = self.objects.gap();
        let head = [&[0; 6][..], &gap, &[0; 8], &[1], &gap, &numbers(&self.listed), &gap, &u32s(&[1])].concat();
        self.objects.0.add(SHEET, [head, f64s(&self.size)].concat());
        [self.objects.0, self.views.0]
    }
}

/// The layers, whose numbers are their places.
pub fn settings(version: u8) -> Segment {
    settings_with(version, true)
}

/// `is_scaled` says whether heavier lines have longer dashes.
pub fn settings_with(version: u8, is_scaled: bool) -> Segment {
    let mut segment = Segment::new("DlAppSegment", version);
    segment.id = SETTINGS;
    for (i, (name, weight, line, rgb)) in LAYERS.iter().enumerate() {
        // Newer files have two bytes more, and the oldest the places of values.
        let gap = gap(segment.is_wide());
        let rest = 19 + if version > 24 { 2 } else { gap.len() };
        let head = [&[0; 4][..], &(i as u16 + 1).to_le_bytes(), &vec![0; rest]].concat();
        let alpha = if *rgb == UNSET { rgb[0] } else { 1.0 };
        let end = [&gap[..], &f64s(&[*weight]), &u32s(&[*line]), &f32s(rgb), &f32s(&[alpha]), &gap, &[1], &f64s(&[1.0]), &[is_scaled.into(), 1, 0]].concat();
        segment.add("dd98abc1d84e1f5d", [head, text(name), text(""), vec![0; 2], text(&format!("1:{name}\n")), end].concat());
    }
    segment
}

pub fn fonts(version: u8) -> Segment {
    let mut segment = Segment::new("DlDirectorySegment", version);
    let fonts: [(&str, f64, u16, f32); 4] =
        [("Tahoma", HEIGHT, 400, 1.0), ("Tahoma", 0.5, 700, 1.0), ("AIGDT", HEIGHT, 400, 0.0), ("txt", 0.25, 400, 0.8)];
    let gap = gap(segment.is_wide());
    let mut record = [&[0; 6][..], &gap, &u32s(&[0x3000_0002, fonts.len() as u32, 9, 9])].concat();
    for (i, (name, height, weight, width)) in fonts.into_iter().enumerate() {
        record.extend(u32s(&[i as u32 + 1]));
        record.extend([4, weight, 0].map(u16::to_le_bytes).concat());
        record.extend(f32s(&[height as f32, width]));
        record.extend([&text(name)[..], &u32s(&[0]), &f32s(&[1.0]), &vec![0; if version > 24 { 4 } else { 3 }], &gap, &gap].concat());
    }
    record.extend(u32s(&[fonts.len() as u32 + 1]));
    segment.add("0e419f3ed2118164", record);
    segment
}

/// The document with its sheets, listed in another order than they are stored in.
pub fn document(version: u8, sheets: &[(&str, &str)]) -> Segment {
    let mut segment = Segment::new("DlDocDCSegment", version);
    let mut records: Vec<u32> = Vec::new();
    for (name, title) in sheets.iter().rev() {
        let names = ["DC", "DL", "SM"].map(|end| text(&format!("{name}{end}Segment"))).concat();
        let after = vec![0; if version > 24 { 8 } else { 4 }];
        records.push(segment.add("76fb00a2d1110761", [vec![0; 30], names, vec![0; 60], text(title), after].concat()));
    }
    records.reverse();
    segment.add("cb907cd3d01116fa", [vec![0; 22], text("Drawing"), numbers(&records), vec![0; 12]].concat());
    let colors = [&f32s(&PAPER)[..], &f32s(&[1.0]), &[0; 40]].concat();
    segment.add("6f2cf24622462994", [vec![0; 6], gap(segment.is_wide()), text("Sheet"), vec![0; 8], colors].concat());
    segment
}

/// A file with these segments, and pictures by their number.
pub fn file(segments: &[Segment], pictures: &[(&'static str, Vec<u8>)]) -> Vec<u8> {
    const NAMES: [[&str; 2]; 7] = [["Ma", "Ba"], ["Mb", "Bb"], ["Mc", "Bc"], ["Md", "Bd"], ["Me", "Be"], ["Mf", "Bf"], ["Mg", "Bg"]];
    let mut streams: Vec<_> = segments.iter().zip(NAMES).flat_map(|(segment, names)| segment.streams(names, false)).collect();
    streams.extend(pictures.iter().cloned());
    compound(&streams)
}

// ── The bracket ──────────────────────────────────────────────────────────

const LENGTH: f64 = 8.0;
/// Across and up, from the front of the base around the end of the bracket.
const PROFILE: [[f64; 2]; 6] = [[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [4.2, 5.0], [4.2, 0.8], [0.0, 0.8]];
const HOLES: [f64; 2] = [1.5, 6.5];
const HOLE: f64 = 0.45;
const BORE: f64 = 1.0;

/// Seen from the front, from above, from the right and from a corner.
const FRONT: Rows = [[1.0, 0.0, 0.0, -4.0], [0.0, 0.0, 1.0, -2.5], [0.0, -1.0, 0.0, 0.0]];
const TOP: Rows = [[1.0, 0.0, 0.0, -4.0], [0.0, 1.0, 0.0, -2.5], [0.0, 0.0, 1.0, 0.0]];
const SIDE: Rows = [[0.0, 1.0, 0.0, -2.5], [0.0, 0.0, 1.0, -2.5], [1.0, 0.0, 0.0, 0.0]];

fn corner_view() -> Rows {
    let (a, b, c) = (0.5f64.sqrt(), 1.0 / 6f64.sqrt(), 1.0 / 3f64.sqrt());
    let rows = [[a, a, 0.0], [-b, b, 2.0 * b], [c, -c, c]];
    // The middle of the bracket in the middle of the view.
    rows.map(|[x, y, z]| [x, y, z, -(x * LENGTH / 2.0 + (y + z) * 2.5)])
}

const Z: P = [0.0, 0.0, 1.0];
const Y: P = [0.0, 1.0, 0.0];

fn all_edges() -> Vec<[P; 2]> {
    let ends = [0.0, LENGTH].into_iter().flat_map(|x| {
        (0..PROFILE.len()).map(move |i| [PROFILE[i], PROFILE[(i + 1) % PROFILE.len()]].map(|[y, z]| [x, y, z]))
    });
    let along = PROFILE.map(|[y, z]| [[0.0, y, z], [LENGTH, y, z]]);
    ends.chain(along).collect()
}

/// The lines of a view; some of them are hidden behind the bracket.
fn edges(nodes: &mut Nodes, is_shown: impl Fn(&[P; 2]) -> bool, hidden: &[[P; 2]], holes: [bool; 2]) -> Vec<u32> {
    let shown: Vec<[P; 2]> = all_edges().into_iter().filter(is_shown).collect();
    let mut groups = vec![nodes.lines(VISIBLE, &shown), nodes.lines(HIDDEN, hidden)];
    let look = nodes.layer(VISIBLE);
    if holes[0] {
        groups.extend(HOLES.map(|x| nodes.circle(look, [x, 2.0, 0.8], Z, HOLE)));
    }
    if holes[1] {
        groups.push(nodes.arc(look, [LENGTH / 2.0, 4.2, 3.0], [Y, [1.0, 0.0, 0.0]], [BORE, 0.0, TAU]));
    }
    groups
}

/// The faces that are seen from the corner, with colours by how they face the light.
fn shading(turn: Rows) -> (Vec<u8>, [f64; 2]) {
    const HALF: [f64; 2] = [5.0, 5.0];
    const SIZE: usize = 140;
    let along = |a: [f64; 2], b: [f64; 2]| [[0.0, a[0], a[1]], [LENGTH, a[0], a[1]], [LENGTH, b[0], b[1]], [0.0, b[0], b[1]]].to_vec();
    let faces = [
        (PROFILE.map(|[y, z]| [LENGTH, y, z]).to_vec(), 150),
        (along(PROFILE[0], PROFILE[5]), 180),
        (along(PROFILE[5], PROFILE[4]), 215),
        (along(PROFILE[4], PROFILE[3]), 180),
        (along(PROFILE[3], PROFILE[2]), 215),
    ];
    let flat = |p: &P| [0, 1].map(|i| turn[i][0] * p[0] + turn[i][1] * p[1] + turn[i][2] * p[2] + turn[i][3]);
    let mut pixels = vec![0; 4 * SIZE * SIZE];
    for (points, grey) in faces {
        let points: Vec<[f64; 2]> = points.iter().map(flat).collect();
        for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let place = |i: usize, half: f64| ((i as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * half;
            let (x, y) = (place(i % SIZE, HALF[0]), place(i / SIZE, HALF[1]));
            let crosses = |(a, b): (&[f64; 2], &[f64; 2])| (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0];
            if points.iter().zip(points.iter().cycle().skip(1)).filter(|pair| crosses(*pair)).count() % 2 == 1 {
                pixel.copy_from_slice(&[grey - 15, grey, grey + 15, 255]);
            }
        }
    }
    let size = SIZE as u32;
    ([&[0; 8][..], &u32s(&[size, size]), &[0], &pixels, &[0; 5]].concat(), HALF)
}

/// The frame and the title block, which are among what the views show.
fn frame(page: &mut Page, [width, height]: [f64; 2], title: &str, scale: &str) {
    const BLOCK: [f64; 2] = [16.0, 3.0];
    let views = &mut page.views;
    let look = views.layer(BORDER);
    let border = [[1.0, 1.0], [width - 1.0, 1.0], [width - 1.0, height - 1.0], [1.0, height - 1.0], [1.0, 1.0]];
    let border = views.polyline(look, &border.map(|[x, y]| [x, y, 0.0]));
    let border = views.group(0, &[border], None);
    page.object("a8e6a862d1114bad", Err(border), Some(moved(0.0, 0.0, 1.0)), true, Vec::new());

    let views = &mut page.views;
    let [w, h] = BLOCK;
    let line = |a: [f64; 2], b: [f64; 2]| [[a[0], a[1], 0.0], [b[0], b[1], 0.0]];
    let mut nodes = vec![views.lines(
        TITLE,
        &[line([0.0, 0.0], [0.0, h]), line([0.0, h], [w, h]), line([0.0, 1.2], [w, 1.2]), line([5.0, 0.0], [5.0, 1.2]), line([11.0, 0.0], [11.0, h])],
    )];
    let look = views.layer(TITLE);
    nodes.push(views.text(look, title, [0.4, 1.8], 0.0, LARGE));
    for (words, x) in [("Drawn: UniView", 0.4), ("Inventor 2024", 5.4), (scale, 11.4)] {
        nodes.push(views.text(look, words, [x, 0.4], 0.0, TEXT));
    }
    nodes.push(views.text(look, "THIRD ANGLE", [11.4, 1.4], 0.0, STROKES));
    let block = views.group(0, &nodes, None);
    // The logo is on the sheet, and not in the block. How the oldest files
    // have pictures is not known.
    let is_known = !page.objects.0.is_wide();
    let logo = if is_known { vec![page.picture([1.1, 2.4], [width - 3.6, 3.8], 1)] } else { Vec::new() };
    let place = moved(width - 1.0 - w, 1.0, 1.0);
    page.object_with(TITLE_BLOCK, &logo, Err(block), Some(place), true, Vec::new());
}

fn bracket(version: u8) -> [Segment; 2] {
    let mut page = Page::new(["DLSheet1SMSegment", "DLSheet1DLSegment"], version, SHEETS[0]);
    frame(&mut page, SHEETS[0], "BRACKET", "1 : 1");
    let line = |a: P, b: P| [a, b];
    let sides = HOLES.into_iter().flat_map(|x| [x - HOLE, x + HOLE]);
    let through: Vec<[P; 2]> = sides.map(|x| line([x, 2.0, 0.0], [x, 2.0, 0.8])).collect();
    let bore = [-BORE, BORE].map(|x| line([4.0 + x, 4.2, 3.0], [4.0 + x, 5.0, 3.0]));
    let in_side = [2.0 - HOLE, 2.0 + HOLE].map(|y| line([1.5, y, 0.0], [1.5, y, 0.8])).into_iter();
    let in_side = in_side.chain([3.0 - BORE, 3.0 + BORE].map(|z| line([4.0, 4.2, z], [4.0, 5.0, z]))).collect::<Vec<_>>();

    // Each line once: those at the front, on top and at the right.
    let from = |axis: usize, at: f64| move |edge: &[P; 2]| edge.iter().all(|p| p[axis] == at);
    let views = &mut page.views;
    let front = edges(views, |edge| from(1, 0.0)(edge) || edge.iter().all(|p| p[1] == 5.0 && p[2] > 0.0) || edge[0][1] == 5.0 && edge[0][0] == edge[1][0], &through, [false, true]);
    let top = edges(views, |edge| edge.iter().all(|p| p[2] > 0.0) && edge[0][2] == edge[1][2], &bore, [true, false]);
    let side = edges(views, from(0, LENGTH), &in_side, [false; 2]);
    let is_behind = |edge: &[P; 2]| edge.iter().all(|p| p[1] == 5.0 && (p[0] == 0.0 || p[2] == 0.0)) || edge.iter().all(|p| p[0] == 0.0 && p[2] == 0.0);
    let corner = edges(views, |edge| !is_behind(edge), &[], [true; 2]);
    let turn = corner_view();
    page.view("VIEW1", &front, FRONT, [11.0, 18.0, 1.0], None);
    page.view("VIEW2", &top, TOP, [11.0, 8.5, 1.0], None);
    page.view("VIEW3", &side, SIDE, [21.0, 18.0, 1.0], None);
    page.view("VIEW4", &corner, turn, [32.0, 19.0, 1.0], (version > 14).then(|| shading(turn)));

    let objects = &mut page.objects;
    let mut notes = vec![
        objects.dimension([[7.0, 20.5], [15.0, 20.5]], 22.0, "80"),
        objects.dimension([[7.0, 15.5], [7.0, 20.5]], 5.5, "50"),
        objects.dimension([[8.5, 8.0], [13.5, 8.0]], 4.8, "50"),
        objects.dimension([[18.5, 15.5], [23.5, 15.5]], 14.0, "50"),
        objects.dimension([[23.5, 15.5], [23.5, 16.3]], 25.0, "8"),
    ];
    let look = objects.layer(CENTRE);
    let centres = [([10.0, 18.5], [12.0, 18.5]), ([11.0, 17.2], [11.0, 19.8]), ([7.7, 8.0], [9.3, 8.0]), ([12.7, 8.0], [14.3, 8.0])];
    let centres: Vec<u32> = centres.into_iter().map(|(a, b)| objects.node(LINE, 0, f64s(&[a[0], a[1], 0.0, b[0], b[1], 0.0]))).collect();
    notes.push(objects.group(look, &centres, None));
    let look = objects.layer(DIMENSION);
    let leader = objects.polyline(0, &[[8.8, 8.35, 0.0], [10.2, 12.0, 0.0], [10.9, 12.0, 0.0]]);
    let words = [objects.text(0, "2x ", [11.0, 11.85], 0.0, TEXT), objects.text(0, "n", [11.7, 11.85], 0.0, SYMBOL), objects.text(0, "9 THRU", [12.1, 11.85], 0.0, TEXT)];
    notes.push(objects.group(look, &[&[leader][..], &words].concat(), None));
    let look = objects.layer(SKETCH);
    let lines = ["NOTES", "All dimensions in millimetres.", "Break sharp edges."];
    let lines: Vec<u32> = (0..).zip(lines).map(|(i, words)| objects.text(look, words, [2.0, 3.6 - 0.65 * f64::from(i)], 0.0, TEXT)).collect();
    notes.push(objects.group(0, &lines, None));
    notes.into_iter().for_each(|note| page.note(note));
    page.segments()
}

fn detail(version: u8) -> [Segment; 2] {
    let mut page = Page::new(["DLSheet2SMSegment", "DLSheet2DLSegment"], version, SHEETS[1]);
    frame(&mut page, SHEETS[1], "BRACKET, END", "2 : 1");
    let views = &mut page.views;
    let end = edges(views, |edge| edge.iter().all(|p| p[0] == LENGTH), &[], [false; 2]);
    page.view("A", &end, SIDE, [13.0, 12.5, 2.0], None);
    let objects = &mut page.objects;
    let height = objects.dimension([[8.0, 7.5], [8.0, 17.5]], 6.5, "50");
    let look = objects.layer(SKETCH);
    let title = objects.text(look, "VIEW A ( 2 : 1 )", [10.8, 5.6], 0.0, TEXT);
    let title = objects.group(0, &[title], None);
    [height, title].into_iter().for_each(|note| page.note(note));
    page.segments()
}

/// A logo as a bitmap file: letters of large dots.
fn logo() -> Vec<u8> {
    const ROWS: [&str; 7] = ["#  # #  # ###", "#  # #  #  # ", "#  # ## #  # ", "#  # # ##  # ", "#  # #  #  # ", "#  # #  #  # ", " ##  #  # ###"];
    const DOT: usize = 6;
    let (width, height) = ((ROWS[0].len() + 2) * DOT, (ROWS.len() + 2) * DOT);
    let row = (3 * width).next_multiple_of(4);
    let mut pixels = vec![0; row * height];
    for y in 0..height {
        for x in 0..width {
            let letter = (y / DOT).checked_sub(1).zip((x / DOT).checked_sub(1)).and_then(|(y, x)| ROWS.get(y)?.as_bytes().get(x));
            let color = if letter == Some(&b'#') { [255; 3] } else { [0xeb, 0x63, 0x25] };
            // From the bottom up.
            pixels[(height - 1 - y) * row + 3 * x..][..3].copy_from_slice(&color);
        }
    }
    let size = pixels.len() as u32;
    let head = [&b"BM"[..], &u32s(&[54 + size, 0, 54, 40, width as u32, height as u32, 1 | 24 << 16, 0, size, 0, 0, 0, 0])].concat();
    [head, pixels].concat()
}

pub fn drawing(version: u8) -> Vec<u8> {
    let [one, one_views] = bracket(version);
    let [two, two_views] = detail(version);
    let sheets = document(version, &[("DLSheet1", "Sheet"), ("DLSheet2", "Sheet")]);
    file(&[settings(version), fonts(version), sheets, one, one_views, two, two_views], &[("RefdFiles/RefdFile_1", logo())])
}
