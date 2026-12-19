//! Enhanced metafiles (EMF). Files that also hold commands of GDI+ repeat
//! their content in plain ones, which are read here.

use super::gdi::{color, hatch, Arc, Face, Gdi, Object, Pen};
use super::{dib, Data, Metafile, MOST_RECORDS};
use crate::color::Color;
use crate::geometry::{point, Matrix, Path, Point, Rect};
use crate::media::Media;
use crate::paint::{GradientStop, Paint, PictureEffect};

/// " EMF"
pub const SIGNATURE: u32 = 0x464D_4520;

/// More points than this are not in one command.
const MOST_POINTS: usize = 1 << 22;

fn rect(data: Data, at: usize) -> Rect {
    let [x, y, right, bottom] = [0, 4, 8, 12].map(|i| data.i32(at + i) as f32);
    Rect::new(x, y, right - x, bottom - y)
}

fn place(data: Data, at: usize) -> Point {
    point(data.i32(at) as f32, data.i32(at + 4) as f32)
}

fn matrix(data: Data, at: usize) -> Matrix {
    let [a, b, c, d, e, f] = [0, 4, 8, 12, 16, 20].map(|i| data.f32(at + i));
    Matrix::new(a, b, c, d, e, f)
}

/// `count` points, as many as there are in the command.
fn points(data: Data, at: usize, count: usize, short: bool) -> Vec<Point> {
    let size = if short { 4 } else { 8 };
    let count = count.min(data.len().saturating_sub(at) / size).min(MOST_POINTS);
    let read = |i: usize| {
        let at = at + i * size;
        if short { point(f32::from(data.i16(at)), f32::from(data.i16(at + 2))) } else { place(data, at) }
    };
    (0..count).map(read).collect()
}

pub fn read(data: Data, media: &Media) -> Option<Metafile> {
    let (bounds, frame) = (rect(data, 8), rect(data, 24));
    let device = point(data.i32(72) as f32, data.i32(76) as f32);
    let size = point(data.i32(80) as f32, data.i32(84) as f32);
    let sane = |device: f32, size: f32| if device > 0.0 && size > 0.0 { device / size } else { 96.0 / 25.4 };
    let per_mm = point(sane(device.x, size.x), sane(device.y, size.y));
    // The frame is the picture; it is given in hundredths of a millimetre.
    let (from, width, height) = if frame.width > 0.0 && frame.height > 0.0 {
        let from = Rect::new(frame.x * per_mm.x, frame.y * per_mm.y, frame.width * per_mm.x, frame.height * per_mm.y);
        let from = Rect::new(from.x / 100.0, from.y / 100.0, from.width / 100.0, from.height / 100.0);
        (from, frame.width / 100.0 * 96.0 / 25.4, frame.height / 100.0 * 96.0 / 25.4)
    } else if bounds.width > 0.0 && bounds.height > 0.0 {
        (bounds, bounds.width, bounds.height)
    } else {
        return None;
    };
    let mut reader = Reader { gdi: Gdi::new(media, Matrix::fit(from, Rect::new(0.0, 0.0, width, height)), per_mm) };
    let mut at = data.u32(4) as usize;
    for _ in 0..MOST_RECORDS {
        let (kind, length) = (data.u32(at), data.u32(at + 4) as usize);
        if length < 8 || kind == 14 || at >= data.len() {
            break;
        }
        reader.command(kind, Data(data.part(at, length)));
        at = at.saturating_add(length);
    }
    Some(Metafile { list: reader.gdi.finish(), width, height })
}

struct Reader<'m> {
    gdi: Gdi<'m>,
}

impl Reader<'_> {
    /// `data` starts with the number and length of the command.
    fn command(&mut self, kind: u32, data: Data) {
        let gdi = &mut self.gdi;
        let number = data.u32(8);
        match kind {
            2..=6 | 85..=89 => {
                let points = points(data, 28, data.u32(24) as usize, kind > 80);
                match if kind > 80 { kind - 83 } else { kind } {
                    2 => gdi.lines(&points, true, false),
                    3 => gdi.lines(&points, false, true),
                    4 => gdi.lines(&points, false, false),
                    5 => gdi.go_on(&points, true),
                    _ => gdi.go_on(&points, false),
                }
            }
            7 | 8 | 90 | 91 => self.many(data, matches!(kind, 8 | 91), kind > 80),
            9 => gdi.set_window_size(place(data, 8)),
            10 => gdi.set_window_start(place(data, 8)),
            11 => gdi.set_viewport_size(place(data, 8)),
            12 => gdi.set_viewport_start(place(data, 8)),
            15 => {
                let at = place(data, 8);
                gdi.fill_with(&Path::rect(Rect::new(at.x, at.y, 1.0, 1.0)), &color(data.u32(16)).into());
            }
            17 => gdi.set_map_mode(number),
            18 => gdi.set_back_mode(number),
            19 => gdi.set_fill_mode(number),
            20 => gdi.set_mix(number),
            22 => gdi.set_align(number),
            24 => gdi.set_text_color(color(number)),
            25 => gdi.set_back_color(color(number)),
            27 => gdi.move_to(place(data, 8)),
            30 => gdi.clip_rect(rect(data, 8)),
            31 | 32 => {
                let [x1, x2, y1, y2] = [8, 12, 16, 20].map(|at| data.i32(at) as f32);
                if x2 != 0.0 && y2 != 0.0 {
                    if kind == 31 { gdi.scale_viewport(x1 / x2, y1 / y2) } else { gdi.scale_window(x1 / x2, y1 / y2) }
                }
            }
            33 => gdi.save(),
            34 => gdi.restore(data.i32(8)),
            35 => gdi.set_world(matrix(data, 8)),
            36 => gdi.change_world(matrix(data, 8), data.u32(32)),
            37 => gdi.select(number),
            38 => gdi.set_object(number, Object::Pen(Pen { style: data.u32(12), width: data.i32(16) as f32, color: color(data.u32(24)) })),
            39 => {
                let (style, shade) = (data.u32(12), color(data.u32(16)));
                let brush = match style {
                    1 => None,
                    2 => Some(hatch(data.u32(20), shade)),
                    _ => Some(shade.into()),
                };
                gdi.set_object(number, Object::Brush(brush));
            }
            40 => gdi.delete_object(number),
            41 => self.angle_arc(data),
            42 => gdi.shape(&Path::ellipse(rect(data, 8)), true),
            43 => gdi.shape(&Path::rect(rect(data, 8)), true),
            44 => {
                let corner = data.i32(24).unsigned_abs().min(data.i32(28).unsigned_abs());
                gdi.shape(&Path::round_rect(rect(data, 8), corner as f32 / 2.0), true);
            }
            45..=47 | 55 => {
                let part = [Arc::Open, Arc::Chord, Arc::Pie].get(kind as usize - 45).copied().unwrap_or(Arc::Joined);
                gdi.arc(rect(data, 8), place(data, 24), place(data, 32), part);
            }
            54 => gdi.go_on(&[place(data, 8)], false),
            56 | 92 => self.poly_draw(data, kind == 92),
            57 => gdi.clockwise = number == 2,
            59 => gdi.begin_path(),
            60 => gdi.end_path(),
            61 => gdi.close_figure(),
            62 => gdi.paint_path(true, false),
            63 => gdi.paint_path(true, true),
            64 => gdi.paint_path(false, true),
            67 => gdi.clip_path(number),
            68 => {
                gdi.begin_path();
                gdi.end_path();
            }
            71 => {
                let rects = region(data, 32, data.u32(24) as usize);
                gdi.fill_region(&rects, data.u32(28));
            }
            75 => match (data.u32(8) as usize, data.u32(12)) {
                (0, _) => gdi.clip_everything(),
                (length, how) => gdi.clip_region(&region(data, 16, length), how),
            },
            76..=78 | 114 | 116 => self.blit(kind, data),
            80 => {
                let source = Source { part: rect_of(data, 32, 40), head: 48, rows: 56 };
                let to = place(data, 24);
                self.bitmap(data, &source, Rect::new(to.x, to.y, source.part.width, source.part.height), Mix::Plain(0));
            }
            81 => {
                let source = Source { part: rect_of(data, 32, 40), head: 48, rows: 56 };
                self.bitmap(data, &source, rect_of(data, 24, 72), Mix::Plain(data.u32(68)));
            }
            82 => {
                let font = font(data);
                gdi.set_object(number, Object::Font(font));
            }
            83 | 84 => self.text(data, 36, kind == 84),
            94 => {
                let (head, rows) = (data.part(data.u32(16) as usize, data.u32(20) as usize), data.part(data.u32(24) as usize, data.u32(28) as usize));
                let paint = dib::file(head, rows, false).map(|file| gdi.tile(file, dib::size(head)));
                gdi.set_object(number, Object::Brush(paint));
            }
            95 => {
                let (style, shade) = (data.u32(28), color(data.u32(40)));
                // Cosmetic pens are one dot wide.
                let width = if style & 0xF_0000 == 0 { 0.0 } else { data.u32(32) as f32 };
                gdi.set_object(number, Object::Pen(Pen { style, width, color: shade }));
            }
            96 | 97 => {
                let texts = (data.u32(36) as usize).min(data.len() / 40);
                (0..texts).for_each(|i| self.text(data, 40 + i * 40, kind == 97));
            }
            108 => self.small_text(data),
            118 => self.gradient(data),
            _ => {}
        }
    }

    /// Several lines or shapes in one command.
    fn many(&mut self, data: Data, closed: bool, short: bool) {
        let parts = (data.u32(24) as usize).min(data.len() / 4);
        let all = points(data, 32 + parts * 4, data.u32(28) as usize, short);
        let (mut path, mut rest) = (Path::default(), all.as_slice());
        for i in 0..parts {
            let (part, after) = rest.split_at((data.u32(32 + i * 4) as usize).min(rest.len()));
            rest = after;
            if part.len() > 1 {
                path.polygon(part, closed);
            }
        }
        self.gdi.shape(&path, closed);
    }

    fn poly_draw(&mut self, data: Data, short: bool) {
        let count = data.u32(24) as usize;
        let points = points(data, 28, count, short);
        let kinds = data.part(28 + count.min(MOST_POINTS) * if short { 4 } else { 8 }, points.len());
        let mut i = 0;
        while let (Some(to), Some(kind)) = (points.get(i), kinds.get(i)) {
            let mut used = 1;
            match kind & 6 {
                6 => self.gdi.move_to(*to),
                4 => {
                    used = 3;
                    let Some(curve) = points.get(i..i + 3) else { break };
                    self.gdi.go_on(curve, true);
                }
                _ => self.gdi.go_on(&[*to], false),
            }
            i += used;
            if kinds.get(i - 1).is_some_and(|kind| kind & 1 != 0) {
                self.gdi.close_figure();
            }
        }
    }

    fn angle_arc(&mut self, data: Data) {
        let (middle, radius) = (place(data, 8), data.u32(16) as f32);
        let (start, sweep) = (data.f32(20), data.f32(24).clamp(-360.0, 360.0));
        let at = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            point(middle.x + radius * cos, middle.y - radius * sin)
        };
        let first = at(start);
        self.gdi.go_on(&[first], false);
        let mut path = Path::default();
        path.move_to(first.x, first.y).arc(radius, radius, -start, -sweep);
        self.gdi.shape(&path, false);
        let last = at(start + sweep);
        self.gdi.move_to(last);
    }

    fn text(&mut self, data: Data, at: usize, wide: bool) {
        let options = data.u32(at + 16);
        let count = (data.u32(at + 8) as usize).min(data.len());
        if options & 2 != 0 {
            self.gdi.text_box(rect(data, at + 20));
        }
        // Numbers of letters in the font of another computer say nothing here.
        if options & 0x10 != 0 || count == 0 {
            return;
        }
        let text = self.decode(data.part(data.u32(at + 12) as usize, if wide { count * 2 } else { count }), wide);
        let steps = data.u32(at + 36) as usize;
        // In pairs if there are steps down as well.
        let stride = if options & 0x2000 != 0 { 8 } else { 4 };
        let steps: Vec<f32> = if steps == 0 || steps + count * stride > data.len() {
            Vec::new()
        } else {
            (0..count).map(|i| data.i32(steps + i * stride) as f32).collect()
        };
        self.gdi.text(place(data, at), &text, &steps);
    }

    fn small_text(&mut self, data: Data) {
        let (count, options) = ((data.u32(16) as usize).min(data.len()), data.u32(20));
        // Without a rectangle, and in bytes if it has no wide letters.
        let start = if options & 0x100 != 0 { 36 } else { 52 };
        let wide = options & 0x200 == 0;
        let text = self.decode(data.part(start, if wide { count * 2 } else { count }), wide);
        self.gdi.text(place(data, 8), &text, &[]);
    }

    fn decode(&self, bytes: &[u8], wide: bool) -> String {
        if wide {
            let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            return String::from_utf16_lossy(&units);
        }
        super::wmf::decode(bytes, self.gdi.charset())
    }

    /// Commands that copy a bitmap, or only fill a rectangle.
    fn blit(&mut self, kind: u32, data: Data) {
        let to = rect_of(data, 24, 32);
        let (mix, start) = (data.u32(40), point(data.i32(44) as f32, data.i32(48) as f32));
        if data.u32(84 + 4) == 0 || data.u32(84 + 12) == 0 {
            self.gdi.pattern(to, mix);
            return;
        }
        // Only the stretching commands say how large the part is.
        let stretched = matches!(kind, 77 | 114 | 116);
        let size = if stretched { place(data, 100) } else { point(to.width, to.height) };
        let source = Source { part: Rect::new(start.x, start.y, size.x, size.y), head: 84, rows: 92 };
        let mix = match kind {
            114 => Mix::Blend { opacity: f32::from((mix >> 16) as u8) / 255.0, per_pixel: mix >> 24 & 1 != 0 },
            116 => Mix::Without(color(mix)),
            _ => Mix::Plain(mix),
        };
        self.bitmap(data, &source, to, mix);
    }

    fn bitmap(&mut self, data: Data, source: &Source, to: Rect, mix: Mix) {
        let piece = |at: usize| data.part(data.u32(at) as usize, data.u32(at + 4) as usize);
        let (head, rows) = (piece(source.head), piece(source.rows));
        let (width, height) = dib::size(head);
        let Some(file) = dib::file(head, rows, matches!(mix, Mix::Blend { per_pixel: true, .. })) else { return };
        let part = share(source.part, width, height);
        match mix {
            Mix::Plain(mix) => self.gdi.picture(file, part, to, mix, 1.0),
            Mix::Blend { opacity, .. } => self.gdi.picture(file, part, to, 0, opacity),
            Mix::Without(hole) => {
                let effects = vec![PictureEffect::Replace(hole, Color::CLEAR)];
                self.gdi.transparent_picture(file, part, to, 1.0, effects);
            }
        }
    }

    /// Rectangles that fade from one corner to the opposite one.
    fn gradient(&mut self, data: Data) {
        let (corners, meshes, mode) = (data.u32(24) as usize, data.u32(28) as usize, data.u32(32));
        let start = 36 + corners.min(data.len()) * 16;
        let corner = |i: u32| {
            let at = 36 + i as usize * 16;
            let shade = Color::rgb(data.u8(at + 9), data.u8(at + 11), data.u8(at + 13));
            ((i as usize) < corners).then(|| (place(data, at), shade))
        };
        if mode > 1 {
            return; // triangles, which nobody writes
        }
        for i in 0..meshes.min(data.len() / 8) {
            let (a, b) = (corner(data.u32(start + i * 8)), corner(data.u32(start + i * 8 + 4)));
            let (Some((from, first)), Some((to, last))) = (a, b) else { continue };
            let end = if mode == 0 { point(to.x, from.y) } else { point(from.x, to.y) };
            let stops = vec![GradientStop { offset: 0.0, color: first }, GradientStop { offset: 1.0, color: last }];
            self.gdi.gradient(Rect::around(from, to), from, end, |from, to| Paint::Linear { from, to, stops });
        }
    }
}

/// Where a command says a bitmap is.
struct Source {
    part: Rect,
    /// Where the places and lengths of header and rows are.
    head: usize,
    rows: usize,
}

enum Mix {
    Plain(u32),
    Blend { opacity: f32, per_pixel: bool },
    /// This colour is not painted.
    Without(Color),
}

fn rect_of(data: Data, at: usize, size: usize) -> Rect {
    let (at, size) = (place(data, at), place(data, size));
    Rect::new(at.x, at.y, size.x, size.y)
}

/// A part of a bitmap in shares of its size.
pub fn share(part: Rect, width: f32, height: f32) -> Rect {
    if part.width <= 0.0 || part.height <= 0.0 || width <= 0.0 || height <= 0.0 {
        return Rect::new(0.0, 0.0, 1.0, 1.0);
    }
    let (x, y) = ((part.x / width).clamp(0.0, 1.0), (part.y / height).clamp(0.0, 1.0));
    let (right, bottom) = ((part.right() / width).clamp(x, 1.0), (part.bottom() / height).clamp(y, 1.0));
    Rect::new(x, y, right - x, bottom - y)
}

/// The rectangles of a region, after its own header.
fn region(data: Data, at: usize, length: usize) -> Vec<Rect> {
    let count = (data.u32(at + 8) as usize).min(length.min(data.len()) / 16);
    (0..count).map(|i| rect(data, at + 32 + i * 16)).collect()
}

fn font(data: Data) -> Face {
    let name: Vec<u16> = (0..32).map(|i| data.u16(40 + i * 2)).take_while(|unit| *unit != 0).collect();
    Face {
        family: String::from_utf16_lossy(&name),
        height: data.i32(12) as f32,
        weight: data.u32(28).clamp(0, 900) as u16,
        italic: data.u8(32) != 0,
        underline: data.u8(33) != 0,
        strike: data.u8(34) != 0,
        turn: data.i32(20) as f32 / 10.0,
        charset: data.u8(35),
    }
}
