//! Writes a drawing of its own, the way SolidWorks keeps one: a plate in three
//! views on one sheet, and a section of it on another. It is the sample of the
//! demo and what the tests read.

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, TAU};

use crate::commands::{Point, WITH_SYMBOL_STROKES, WITH_THICKNESS};
use crate::document::{WITH_MORE_COMMANDS, WITH_OUTLINES_APART};
use crate::outlines::WITH_DOUBLES;
use crate::testing::{block_file, compound, Bytes};

/// SolidWorks 2018.
pub const VERSION: u32 = 11000;
pub const SHEET: [f64; 2] = [420.0, 297.0];
pub const LAYERS: [&str; 4] = ["Format", "Dimensions", "Centre lines", "Construction"];
/// Places in the list of layers.
const FORMAT: u32 = 0;
const DIMENSIONS: u32 = 1;
const CENTRES: u32 = 2;
const CONSTRUCTION: u32 = 3;

const BLACK: [u8; 3] = [0; 3];
const BLUE: [u8; 3] = [0x25, 0x63, 0xeb];
const GREY: [u8; 3] = [0x80; 3];

/// Half the length and half the width of the plate, and its height.
const PLATE: [f64; 3] = [80.0, 45.0, 12.0];
const CORNER: f64 = 10.0;
const HOLES: [f64; 3] = [65.0, 30.0, 4.5];
const BORE: f64 = 20.0;
const RECESS: f64 = 28.0;
const FLOOR: f64 = 8.0;

/// On the sheet, in the newer versions.
pub const BEND: [P; 2] = [[60.0, 170.0], [190.0, 170.0]];

/// Parts of a full circle.
const PARTS: usize = 48;
const TEXT: f64 = 3.5;

pub type P = [f64; 2];

fn metres(p: Point) -> Point {
    p.map(|v| v / 1000.0)
}

/// How many bytes that are not used an edge ends with.
fn after_edge(version: u32, has_ends: bool) -> usize {
    match (version, has_ends) {
        (..5000, _) => 12,
        (5000..10000, _) => 16,
        (10000..11000, _) => 20,
        (11000..13000, _) => 40,
        (13000..14000, false) => 4,
        (13000..14000, true) => 104,
        (14000..15000, true) => 118,
        (14000..17000, false) => 36,
        (15000..17000, true) => 119,
        (_, false) => 52,
        (_, true) => 135,
    }
}

/// Drawing commands. Places are in millimetres on the sheet.
#[derive(Clone)]
struct Commands {
    version: u32,
    count: u16,
    bytes: Bytes,
}

impl Commands {
    fn new(version: u32) -> Self {
        Self { version, count: 0, bytes: Bytes::default() }
    }

    fn add(mut self, kind: u32, write: impl FnOnce(Bytes) -> Bytes) -> Self {
        self.count += 1;
        self.bytes = write(self.bytes.u32s(&[64, kind]));
        self
    }

    fn all<T>(self, items: impl IntoIterator<Item = T>, draw: impl Fn(Self, T) -> Self) -> Self {
        items.into_iter().fold(self, draw)
    }

    fn pen(self, [r, g, b]: [u8; 3], weight: u16, layer: u32, line: &str) -> Self {
        let thickness = if self.version < WITH_THICKNESS { 2 } else { 4 };
        self.add(12, |bytes| bytes.raw(&[r, g, b, 0]).u16(weight).zeros(thickness).u32s(&[layer, 0]).text(line))
    }

    fn font(self, height: f64, angle: f64) -> Self {
        self.add(10, |b| b.f64s(&[height / 1000.0]).u32s(&[0]).f64s(&[angle]).zeros(8).u32s(&[0]).text("Arial").f64s(&[1.0]).zeros(8))
    }

    fn line(self, a: P, b: P) -> Self {
        self.add(4, |bytes| bytes.f64s(&metres([a[0], a[1], 0.0])).f64s(&metres([b[0], b[1], 0.0])).zeros(1))
    }

    fn rectangle(self, [x0, y0]: P, [x1, y1]: P) -> Self {
        let corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        self.polygon(false, &corners)
    }

    fn polygon(self, filled: bool, corners: &[P]) -> Self {
        self.add(6, |bytes| {
            let bytes = bytes.u32s(&[filled.into(), corners.len() as u32]);
            corners.iter().fold(bytes, |bytes, [x, y]| bytes.f64s(&metres([*x, *y, 0.0])))
        })
    }

    fn circle(self, [x, y]: P, radius: f64) -> Self {
        let start = metres([x + radius, y, 0.0]);
        self.add(2, |bytes| bytes.f64s(&start).f64s(&start).f64s(&metres([x, y, 0.0])).f64s(&[0.0, 0.0, 1.0]).zeros(4))
    }

    /// Text with the lower left corner of its box at a place.
    fn text(self, [x, y]: P, text: &str) -> Self {
        let after = match self.version {
            ..8000 => 0,
            8000..10000 => 4,
            _ => 12,
        };
        self.add(18, |bytes| bytes.f64s(&metres([x, y, 0.0])).zeros(16).text(text).u16(0).zeros(after))
    }

    /// What is in the files but draws nothing.
    fn others(self) -> Self {
        let version = self.version;
        let attribute = match version {
            ..4100 => 28,
            4100..7000 => 30,
            _ => 34,
        };
        let commands = self.add(9, |bytes| bytes.zeros(attribute)).add(11, |bytes| bytes.text("https://example.com"));
        commands.add(32, |bytes| bytes.zeros(36)).add(23, |bytes| {
            let bytes = if version < 4400 { bytes } else { bytes.zeros(12) }.text("Table");
            match version {
                ..8000 => bytes,
                8000..10000 => bytes.zeros(4),
                10000..14000 => bytes.zeros(8),
                _ => bytes.zeros(8).text(""),
            }
        })
    }

    fn diameter(self, [x, y]: P, height: f64) -> Self {
        let strokes = (self.version >= WITH_SYMBOL_STROKES).then(|| {
            let at = |u: f64, v: f64| [x + u * height, y + v * height];
            Self::new(self.version).line(at(0.34, 0.1), at(0.66, 0.9)).circle(at(0.5, 0.5), 0.28 * height)
        });
        self.add(19, |bytes| {
            let bytes = bytes.f64s(&metres([x, y, 0.0])).zeros(4).f64s(&[0.0, height / 1000.0]).text("AMOD").text("DIAM");
            match strokes {
                Some(strokes) => bytes.u32s(&[strokes.count.into()]).raw(&strokes.bytes.0),
                None => bytes,
            }
        })
    }

    /// An arrow head with its tip at a place.
    fn arrow(self, [x, y]: P, [u, v]: P) -> Self {
        let side = |s: f64| [x - 3.0 * u - 0.5 * s * v, y - 3.0 * v + 0.5 * s * u];
        self.polygon(true, &[[x, y], side(1.0), side(-1.0)])
    }

    /// The length between two places, with its line this far from them.
    fn length(self, a: P, b: P, off: f64, text: &str) -> Self {
        let is_level = a[1] == b[1];
        let shifted = |p: P, by: f64| if is_level { [p[0], p[1] + by] } else { [p[0] + by, p[1]] };
        let (c, d) = (shifted(a, off), shifted([b[0], b[1]], off));
        let along = if is_level { [1.0, 0.0] } else { [0.0, 1.0] };
        let sign = off.signum();
        let half = text.len() as f64 * 0.28 * TEXT * 4.0 / 3.0;
        let middle = [(c[0] + d[0]) / 2.0, (c[1] + d[1]) / 2.0];
        let corner = if is_level { [middle[0] - half, middle[1] + 0.5] } else { [middle[0] - 0.5, middle[1] - half] };
        self.line(shifted(a, sign), shifted(c, sign * 1.5))
            .line(shifted(b, sign), shifted(d, sign * 1.5))
            .line(c, d)
            .arrow(c, along.map(|v: f64| -v))
            .arrow(d, along)
            .font(TEXT, if is_level { 0.0 } else { FRAC_PI_2 })
            .text(corner, text)
            .font(TEXT, 0.0)
    }

    fn list(self) -> Bytes {
        Bytes::default().u16(self.count).raw(&self.bytes.0)
    }
}

/// From the model to a view, or from there to the sheet, in millimetres.
fn transform(bytes: Bytes, axes: Option<[Point; 3]>, offset: Point, scale: f64) -> Bytes {
    let bytes = match axes {
        Some(axes) => axes.iter().fold(bytes.raw(&[1]), |bytes, axis| bytes.f64s(axis)),
        None => bytes.raw(&[0]),
    };
    bytes.f64s(&metres(offset)).f64s(&[scale]).zeros(1)
}

// ── The plate ────────────────────────────────────────────────────────────

/// Edges with the number of their list, and whether they are straight.
type Edges = Vec<(usize, Vec<Point>, bool)>;

const VISIBLE: usize = 1;
const HIDDEN: usize = 2;
const HATCH: usize = 5;
const TANGENT: usize = 7;

/// A part of a circle, between two angles in parts of it.
fn arc([x, y]: P, z: f64, radius: f64, from: usize, to: usize) -> Vec<Point> {
    let at = |i: usize| (TAU * i as f64 / PARTS as f64).sin_cos();
    (from..=to).map(at).map(|(sin, cos)| [x + radius * cos, y + radius * sin, z]).collect()
}

fn circle(at: P, z: f64, radius: f64) -> (usize, Vec<Point>, bool) {
    (VISIBLE, arc(at, z, radius, 0, PARTS), false)
}

fn upright(list: usize, x: f64, y: f64, z: [f64; 2]) -> (usize, Vec<Point>, bool) {
    (list, vec![[x, y, z[0]], [x, y, z[1]]], true)
}

/// The four holes at the corners.
fn holes() -> impl Iterator<Item = P> {
    [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]].into_iter().map(|[x, y]| [x * HOLES[0], y * HOLES[1]])
}

/// The edge around the plate, seen from above and starting on the right.
fn outline(z: f64) -> Edges {
    let [x, y] = [PLATE[0] - CORNER, PLATE[1] - CORNER];
    let corners = [[x, y], [-x, y], [-x, -y], [x, -y]];
    let quarter = PARTS / 4;
    let round = |i: usize| arc(corners[i], z, CORNER, i * quarter, (i + 1) * quarter);
    let sides = (0..4).map(|i| (VISIBLE, vec![round(i)[quarter], round((i + 1) % 4)[0]], true));
    (0..4).map(|i| (VISIBLE, round(i), false)).chain(sides).collect()
}

fn from_above() -> Edges {
    let top = PLATE[2];
    let mut edges = outline(top);
    edges.extend(holes().map(|at| circle(at, top, HOLES[2])));
    edges.extend([circle([0.0; 2], top, RECESS), circle([0.0; 2], FLOOR, BORE)]);
    edges
}

fn from_the_front() -> Edges {
    let [x, y, top] = PLATE;
    let level = |list: usize, half: f64, z: f64| (list, vec![[-half, -y, z], [half, -y, z]], true);
    let mut edges = vec![level(VISIBLE, x, 0.0), level(VISIBLE, x, top), level(HIDDEN, RECESS, FLOOR)];
    for side in [-1.0, 1.0] {
        edges.push(upright(VISIBLE, side * x, -y, [0.0, top]));
        edges.push(upright(TANGENT, side * (x - CORNER), -y, [0.0, top]));
        edges.push(upright(HIDDEN, side * (HOLES[0] - HOLES[2]), -y, [0.0, top]));
        edges.push(upright(HIDDEN, side * (HOLES[0] + HOLES[2]), -y, [0.0, top]));
        edges.push(upright(HIDDEN, side * RECESS, -y, [FLOOR, top]));
        edges.push(upright(HIDDEN, side * BORE, -y, [0.0, FLOOR]));
    }
    edges
}

/// From the right, the front and above.
fn isometric() -> Edges {
    let [x, y, top] = PLATE;
    let mut edges = outline(top);
    edges.extend(holes().map(|at| circle(at, top, HOLES[2])));
    edges.extend([circle([0.0; 2], top, RECESS), circle([0.0; 2], FLOOR, BORE)]);
    // Of the edges below, what can be seen through the openings above them.
    let seen = |z: f64, radius: f64, depth: f64| {
        let points = arc([0.0; 2], z, radius, 7 * PARTS / 8, 15 * PARTS / 8);
        let points = points.into_iter().filter(|p| (p[0] + depth).hypot(p[1] - depth) < radius).collect();
        (VISIBLE, points, false)
    };
    edges.extend([seen(FLOOR, RECESS, top - FLOOR), seen(0.0, BORE, FLOOR)]);
    let [cx, cy] = [x - CORNER, y - CORNER];
    let eighth = PARTS / 8;
    edges.extend([
        (VISIBLE, arc([-cx, -cy], 0.0, CORNER, 5 * eighth, 6 * eighth), false),
        (VISIBLE, vec![[-cx, -y, 0.0], [cx, -y, 0.0]], true),
        (VISIBLE, arc([cx, -cy], 0.0, CORNER, 6 * eighth, 8 * eighth), false),
        (VISIBLE, vec![[x, -cy, 0.0], [x, cy, 0.0]], true),
        (VISIBLE, arc([cx, cy], 0.0, CORNER, 0, eighth), false),
    ]);
    let round = CORNER * FRAC_1_SQRT_2;
    edges.push(upright(VISIBLE, -cx - round, -cy - round, [0.0, top]));
    edges.push(upright(VISIBLE, cx + round, cy + round, [0.0, top]));
    edges.extend([[-cx, -y], [cx, -y], [x, -cy], [x, cy]].map(|[x, y]| upright(TANGENT, x, y, [0.0, top])));
    edges
}

/// Cut along the middle.
fn section() -> Edges {
    let [x, _, top] = PLATE;
    let mut edges = Edges::new();
    for side in [-1.0, 1.0] {
        let cut = [[x, 0.0], [x, top], [RECESS, top], [RECESS, FLOOR], [BORE, FLOOR], [BORE, 0.0], [x, 0.0]];
        edges.extend(cut.windows(2).map(|pair| (VISIBLE, pair.iter().map(|[x, z]| [side * x, 0.0, *z]).collect(), true)));
        let strokes = (0..40).map(|i| -x - top + 4.2 * f64::from(i));
        for (from, (z0, inner)) in strokes.flat_map(|from| [(0.0, BORE), (FLOOR, RECESS)].map(|part| (from, part))) {
            let z1 = if z0 == 0.0 { FLOOR } else { top };
            let [left, right] = if side < 0.0 { [-x, -inner] } else { [inner, x] };
            let (start, end) = ((left - from).max(z0), (right - from).min(z1));
            if start < end {
                edges.push((HATCH, vec![[from + start, 0.0, start], [from + end, 0.0, end]], true));
            }
        }
    }
    for z in [0.0, FLOOR, top] {
        let half = if z == top { RECESS } else { BORE };
        edges.push((VISIBLE, vec![[-half, 0.0, z], [half, 0.0, z]], true));
    }
    edges
}

struct View {
    /// What the axes of the model are in the view.
    axes: [Point; 3],
    at: P,
    scale: f64,
    edges: Edges,
    commands: Commands,
}

impl View {
    /// The direction it is seen from.
    fn direction(&self) -> Point {
        self.axes.map(|axis| axis[2])
    }

    fn outlines(&self, bytes: Bytes, version: u32) -> Bytes {
        let mut bytes = bytes.f64s(&self.direction()).u32s(&[0, 0]).f64s(&[1.0 / self.scale]).u32s(&[25]);
        let lists = match version {
            ..4100 => 12,
            4100..4700 => 14,
            _ => 15,
        };
        for list in 0..lists {
            let edges = self.edges.iter().filter(|edge| edge.0 == list);
            bytes = bytes.u32s(&[edges.clone().count() as u32]);
            for (i, (_, points, is_straight)) in edges.enumerate() {
                let has_ends = version >= WITH_DOUBLES && i % 2 == 0;
                let bits = if version < 17000 { 0 } else { 0x301 | u32::from(has_ends) << 5 };
                bytes = bytes.zeros(8).u32s(&[bits, points.len() as u32]);
                for point in points {
                    bytes = match version >= WITH_DOUBLES {
                        true => bytes.f64s(&metres(*point)),
                        false => metres(*point).iter().fold(bytes, |bytes, v| bytes.raw(&(*v as f32).to_le_bytes())),
                    };
                }
                bytes = bytes.raw(&[0]).u32s(&[u32::from(!is_straight)]);
                if version < 17000 {
                    bytes = bytes.u32s(&[1]).zeros(8 + if *is_straight { 0 } else { 4 });
                } else if !is_straight {
                    bytes = bytes.u32s(&[1]).zeros(8);
                }
                if (WITH_DOUBLES..17000).contains(&version) {
                    bytes = bytes.zeros(if version < 14000 { 44 } else { 40 }).u32s(&[has_ends.into()]);
                }
                bytes = bytes.zeros(after_edge(version, has_ends));
            }
        }
        if version < WITH_OUTLINES_APART { bytes } else { bytes.u16(0) }
    }
}

// ── The sheets ───────────────────────────────────────────────────────────

const UPRIGHT: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const FRONT: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];

fn plate(version: u32) -> Vec<View> {
    let [x, y, top] = PLATE;
    let dimensions = || Commands::new(version).pen(BLACK, 0, DIMENSIONS, "CONTINUOUS").font(TEXT, 0.0);

    let [u, v] = [125.0, 195.0];
    let [hx, hy, _] = HOLES;
    let cross = |commands: Commands, [x, y]: P, size: f64| commands.line([x - size, y], [x + size, y]).line([x, y - size], [x, y + size]);
    let above = dimensions()
        .length([u - x, v + y], [u + x, v + y], 22.0, "160")
        .length([u - hx, v + hy], [u + hx, v + hy], 27.0, "130")
        .length([u - x, v - y], [u - x, v + y], -22.0, "90")
        .length([u - hx, v - hy], [u - hx, v + hy], -27.0, "60")
        .line([u + 20.0, v + 19.6], [u + 32.0, v + 36.0])
        .line([u + 32.0, v + 36.0], [u + 33.5, v + 36.0])
        .arrow([u + 20.0, v + 19.6], [-0.59, -0.81])
        .diameter([u + 33.0, v + 34.3], TEXT)
        .text([u + 37.0, v + 33.5], "56")
        .pen(GREY, 0, CENTRES, "CENTER")
        .line([u - x - 5.0, v], [u + x + 5.0, v])
        .line([u, v - y - 5.0], [u, v + y + 5.0])
        .all(holes(), |all, [x, y]| cross(all, [u + x, v + y], 7.0))
        .pen(BLUE, 0, CONSTRUCTION, "CENTER")
        .rectangle([u - hx, v - hy], [u + hx, v + hy]);

    let w = 95.0;
    let front = dimensions()
        .length([u + x, w], [u + x, w + top], 12.0, "12")
        .length([u - BORE, w], [u + BORE, w], -14.0, "40")
        .pen(GREY, 0, CENTRES, "CENTER")
        .all([-hx, 0.0, hx], |all, x| all.line([u + x, w - 4.0], [u + x, w + top + 4.0]));

    let (s, t) = (FRAC_1_SQRT_2, 1.0 / 6f64.sqrt());
    let r = 2.0 * t * s;
    let axes = [[s, -t, r], [s, t, -r], [0.0, 2.0 * t, r]];
    vec![
        View { axes: UPRIGHT, at: [u, v], scale: 1.0, edges: from_above(), commands: above },
        View { axes: FRONT, at: [u, w], scale: 1.0, edges: from_the_front(), commands: front },
        View { axes, at: [313.0, 190.0], scale: 1.0, edges: isometric(), commands: dimensions() },
    ]
}

fn cut(version: u32) -> View {
    let [u, v] = [210.0, 165.0];
    let commands = Commands::new(version)
        .pen(BLACK, 0, DIMENSIONS, "CONTINUOUS")
        .length([u - 2.0 * RECESS, v + 24.0], [u + 2.0 * RECESS, v + 24.0], 14.0, "56")
        .length([u - 2.0 * BORE, v], [u + 2.0 * BORE, v], -14.0, "40")
        .length([u + 160.0, v], [u + 160.0, v + 16.0], 14.0, "8")
        .pen(GREY, 0, CENTRES, "CENTER")
        .line([u, v - 6.0], [u, v + 30.0])
        .pen(BLACK, 0, DIMENSIONS, "CONTINUOUS")
        .font(5.0, 0.0)
        .text([u - 22.0, v - 32.0], "SECTION A-A")
        .font(TEXT, 0.0)
        .text([u - 12.0, v - 39.0], "SCALE 2 : 1");
    View { axes: FRONT, at: [u, v], scale: 2.0, edges: section(), commands }
}

/// The frame and the title block.
fn frame(version: u32, number: &str, scale: &str) -> Commands {
    let [width, height] = SHEET;
    let [left, right, low, high] = [230.0, width - 10.0, 10.0, 50.0];
    let cell = |all: Commands, (x, y, title, text): (f64, f64, &str, &str)| {
        all.pen(GREY, 0, FORMAT, "CONTINUOUS").font(1.8, 0.0).text([x + 1.5, y + 9.0], title).pen(BLACK, 0, FORMAT, "CONTINUOUS").font(3.5, 0.0).text([x + 1.5, y + 2.5], text)
    };
    let cells = [
        (left, low, "MATERIAL", "ALUMINIUM 6061"),
        (left + 60.0, low, "SCALE", scale),
        (left + 90.0, low, "SIZE", "A3"),
        (left + 120.0, low, "SHEET", number),
        (left, low + 13.0, "DRAWING NO.", "UV-0001"),
        (left + 60.0, low + 13.0, "UNITS", "MILLIMETRES"),
        (left + 120.0, low + 13.0, "REVISION", "A"),
    ];
    Commands::new(version)
        .pen(BLACK, 2, FORMAT, "CONTINUOUS")
        .rectangle([10.0, 10.0], [width - 10.0, height - 10.0])
        .rectangle([left, low], [right, high])
        .pen(BLACK, 0, FORMAT, "CONTINUOUS")
        .all([low + 13.0, low + 26.0], |all, y| all.line([left, y], [right, y]))
        .all([60.0, 120.0], |all, x| all.line([left + x, low], [left + x, low + 26.0]))
        .line([left + 90.0, low], [left + 90.0, low + 13.0])
        .font(7.0, 0.0)
        .text([left + 18.0, high - 11.5], "PLATE WITH RECESS")
        .others()
        .all(cells, cell)
}

/// A drawing as the display data of this version of SolidWorks has it.
pub fn drawing(version: u32) -> Vec<u8> {
    let pictures = (0..2).fold(Bytes::default().u32s(&[2]), |bytes, _| {
        let corners = [232.0, 48.5, 0.0, 243.0, 37.5, 0.0].map(|v| v / 1000.0);
        bytes.raw(&compound(&[("CONTENTS", "Picture", &logo())])).u16(0).f64s(&corners)
    });
    drawing_with(version, &[("Contents/OleItems", &pictures.0)])
}

/// The drawing without its logo, but with other streams.
pub fn drawing_with(version: u32, more: &[(&str, &[u8])]) -> Vec<u8> {
    let mut views = plate(version);
    views.push(cut(version));
    let sheets = [("Plate-Active", frame(version, "1 OF 2", "1 : 1")), ("Section", frame(version, "2 OF 2", "2 : 1"))];
    let mut outlines = Bytes::default().u32s(&[views.len() as u32]).class("uiViewBucket_c");
    for (i, view) in views.iter().enumerate() {
        outlines = view.outlines(if i > 0 { outlines.u16(0x8001) } else { outlines }, version);
    }
    let display = display(sheets, views, version);
    let version = |name: &str| format!("_{name}_VERSION_{version}/Stamp");
    let (model_version, display_version) = (version("MO"), version("DL"));
    let mut streams: Vec<(&str, &[u8])> = vec![
        (&model_version, &[0]),
        (&display_version, &[0]),
        ("DrawingViews/Stamp", &[0]),
        ("Contents/DisplayLists", &display.0),
        ("Contents/VBLists", &outlines.0),
    ];
    streams.extend(more);
    block_file(&streams)
}

fn display(sheets: [(&str, Commands); 2], views: Vec<View>, version: u32) -> Bytes {
    let styles: [(&str, &[f64]); 3] = [("CONTINUOUS", &[1.0]), ("HIDDEN", &[0.5, -0.25]), ("CENTER", &[2.0, -0.3, 0.4, -0.3])];
    let mut bytes = Bytes::default().zeros(16);
    for (i, (name, dashes)) in styles.into_iter().enumerate() {
        bytes = if i == 0 { bytes.class("moLineStyle_c") } else { bytes.u16(0x8001) };
        bytes = bytes.text(name).text("").u16(dashes.len() as u16).f64s(dashes).zeros(1);
    }
    let fonts = [("Visible", "CONTINUOUS", 2), ("Hidden", "HIDDEN", 0), ("Crosshatch", "CONTINUOUS", 0), ("TanVisible", "CONTINUOUS", 0)];
    bytes = bytes.u16(0).class("uiLineFontMgr_c").u16(fonts.len() as u16);
    for (kind, style, weight) in fonts {
        bytes = bytes.text(kind).u16(0x8002).text(style).u16(weight).zeros(6);
    }

    let numbered = || (0..).zip(LAYERS);
    let count = |bytes: Bytes| if version < 8000 { bytes.u16(LAYERS.len() as u16) } else { bytes.u32s(&[LAYERS.len() as u32]) };
    bytes = count(bytes.class("uiLayerMgr_c"));
    bytes = count(numbered().fold(bytes, |bytes, (i, name)| bytes.u32s(&[i]).text(name)));
    bytes = numbered().fold(bytes, |bytes, (i, _)| bytes.u32s(&[i, if i == CONSTRUCTION { 2 } else { 3 }])).u32s(&[0]);

    bytes = bytes.u32s(&[sheets.len() as u32]);
    for (name, commands) in sheets {
        bytes = bytes.raw(&commands.list().0).f64s(&[SHEET[1] / 1000.0, SHEET[0] / 1000.0]).text(name).zeros(8);
        if version >= WITH_OUTLINES_APART {
            bytes = transform(bytes, None, [0.0; 3], 1.0);
        }
    }
    let last = views.len() - 1;
    // One that waits beside the first sheet, which has nothing to draw.
    bytes = bytes.u32s(&[views.len() as u32 + 1]);
    let places = |bytes: Bytes, view: &View, sheet: u32| {
        let bytes = transform(bytes, Some(view.axes), [0.0; 3], 1.0);
        let bytes = transform(bytes, None, [view.at[0], view.at[1], 0.0], view.scale);
        bytes.u32s(&[u32::from(sheet == 0)]).zeros(64).u32s(&[sheet, 2])
    };
    let after = |bytes: Bytes| match version {
        ..4700 => bytes.f64s(&[1.0]).zeros(195 - 8),
        4700..=8000 => bytes.zeros(32).text("Default").u32s(&[0]),
        8001..WITH_MORE_COMMANDS => bytes.zeros(32).text("Default").u32s(&[0, 0, u32::MAX]),
        // A bend line in the sketches of the part.
        _ => {
            let bend = Commands::new(version).pen(GREY, 0, CENTRES, "HIDDEN").line(BEND[0], BEND[1]);
            bytes.zeros(32).text("Default").u32s(&[0, 0, u32::MAX]).raw(&bend.list().0)
        }
    };
    let is_old = version < WITH_OUTLINES_APART;
    bytes = after(places(if is_old { bytes.u16(0) } else { bytes.u32s(&[0]) }, &views[0], 0));
    for (i, view) in views.iter().enumerate() {
        bytes = match (is_old, i) {
            (true, 0) => view.outlines(bytes.class("uiViewBucket_c"), version),
            (true, _) => view.outlines(bytes.u16(0x801d), version),
            (false, _) => bytes.u32s(&[1]),
        };
        bytes = places(bytes.raw(&view.commands.clone().list().0), view, u32::from(i == last));
        // What comes after the last one is something else.
        bytes = if i < last { after(bytes) } else if version < WITH_MORE_COMMANDS { bytes.zeros(64) } else { after(bytes).zeros(64) };
    }
    bytes
}

/// A blue square with a white ring, as a Windows bitmap.
fn logo() -> Vec<u8> {
    const SIDE: u32 = 48;
    let header = Bytes::default().raw(b"BM").u32s(&[54 + SIDE * SIDE * 3, 0, 54, 40, SIDE, SIDE]).u16(1).u16(24).zeros(24);
    let middle = f64::from(SIDE - 1) / 2.0;
    let pixel = |i: u32| {
        let away = (f64::from(i % SIDE) - middle).hypot(f64::from(i / SIDE) - middle);
        let white = (1.0 - ((away - 13.0).abs() - 3.0)).clamp(0.0, 1.0);
        let [r, g, b] = BLUE.map(|v| (f64::from(v) + (255.0 - f64::from(v)) * white) as u8);
        [b, g, r]
    };
    header.raw(&(0..SIDE * SIDE).flat_map(pixel).collect::<Vec<_>>()).0
}
