//! The drawing state of Windows, which both kinds of metafiles change and use.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_text::{is_rtl, is_symbol_font, symbol_to_unicode, FixedWidths, Fonts};

use crate::color::Color;
use crate::geometry::{point, Matrix, Path, Point, Rect, Segment};
use crate::list::{Image, List, Rule};
use crate::media::Media;
use crate::paint::{Cap, Font, Join, Paint, PictureEffect, Place, Stroke, TextRun};

#[derive(Clone, Debug)]
pub struct Pen {
    /// Kind of line, ends and corners, as Windows numbers them.
    pub style: u32,
    pub width: f32,
    pub color: Color,
}

#[derive(Clone, Debug)]
pub struct Face {
    pub family: String,
    /// Of the letters if negative, or of a line of text.
    pub height: f32,
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Degrees against the clock.
    pub turn: f32,
    pub charset: u8,
}

#[derive(Clone, Debug)]
pub enum Object {
    Pen(Pen),
    /// `None` paints nothing.
    Brush(Option<Paint>),
    Font(Face),
    /// Takes a number, but is not drawn with.
    Other,
}

#[derive(Clone, Debug)]
struct State {
    pen: Pen,
    brush: Option<Paint>,
    font: Face,
    text_color: Color,
    back_color: Color,
    opaque: bool,
    rule: Rule,
    align: u32,
    map_mode: u32,
    /// Start and size.
    window: (Point, Point),
    viewport: (Point, Point),
    world: Matrix,
    at: Point,
    clip: Rc<Vec<Path>>,
    invisible: bool,
}

/// Parts of an ellipse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arc {
    Open,
    Chord,
    Pie,
    /// Joined to the current point.
    Joined,
}

pub struct Gdi<'m> {
    pub list: List,
    media: &'m Media,
    fonts: Fonts,
    state: State,
    saved: Vec<State>,
    objects: HashMap<u32, Object>,
    /// From device units to the page.
    base: Matrix,
    /// Device units in a millimetre.
    per_mm: Point,
    /// The path between "begin" and "end", in units of the page.
    open_path: Option<Path>,
    path: Path,
    /// What the list is clipped to at the moment.
    clipped: Rc<Vec<Path>>,
    pub clockwise: bool,
}

/// Windows colours are stored as blue, green, red from the top byte down.
pub fn color(value: u32) -> Color {
    Color::rgb(value as u8, (value >> 8) as u8, (value >> 16) as u8)
}

/// The dots of the six hatches, and their colour.
pub fn hatch(kind: u32, front: Color) -> Paint {
    let rows = match kind {
        0 => [0, 0, 0, 0xFF, 0, 0, 0, 0],
        1 => [0x10; 8],
        2 => [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01],
        3 => [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80],
        4 => [0x10, 0x10, 0x10, 0xFF, 0x10, 0x10, 0x10, 0x10],
        _ => [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81],
    };
    Paint::Pattern { rows, front, back: Color::CLEAR }
}

const MOST_SAVED: usize = 1000;

impl<'m> Gdi<'m> {
    pub fn new(media: &'m Media, base: Matrix, per_mm: Point) -> Self {
        let state = State {
            pen: Pen { style: 0, width: 0.0, color: Color::BLACK },
            brush: Some(Color::WHITE.into()),
            font: Face {
                family: "Arial".into(),
                height: 16.0,
                weight: 400,
                italic: false,
                underline: false,
                strike: false,
                turn: 0.0,
                charset: 0,
            },
            text_color: Color::BLACK,
            back_color: Color::WHITE,
            opaque: true,
            rule: Rule::EvenOdd,
            align: 0,
            map_mode: 1,
            window: (Point::default(), point(1.0, 1.0)),
            viewport: (Point::default(), point(1.0, 1.0)),
            world: Matrix::IDENTITY,
            at: Point::default(),
            clip: Rc::default(),
            invisible: false,
        };
        Self {
            list: List::new(),
            media,
            fonts: Fonts::new(Box::new(FixedWidths)),
            state,
            saved: Vec::new(),
            objects: HashMap::new(),
            base,
            per_mm,
            open_path: None,
            path: Path::default(),
            clipped: Rc::default(),
            clockwise: false,
        }
    }

    pub fn finish(mut self) -> List {
        if !self.clipped.is_empty() {
            self.list.restore();
        }
        self.list
    }

    // ---------- Coordinates ----------

    fn page(&self) -> Matrix {
        let (window, viewport) = (self.state.window, self.state.viewport);
        let metric = |units: f32| point(self.per_mm.x * units, -self.per_mm.y * units);
        let scale = match self.state.map_mode {
            2 => metric(0.1),
            3 => metric(0.01),
            4 => metric(0.254),
            5 => metric(0.0254),
            6 => metric(25.4 / 1440.0),
            7 | 8 => {
                let side = |window: f32, viewport: f32| if window == 0.0 { 1.0 } else { viewport / window };
                let (x, y) = (side(window.1.x, viewport.1.x), side(window.1.y, viewport.1.y));
                let least = x.abs().min(y.abs());
                if self.state.map_mode == 7 { point(least.copysign(x), least.copysign(y)) } else { point(x, y) }
            }
            _ => point(1.0, 1.0),
        };
        Matrix::translate(-window.0.x, -window.0.y)
            .then(Matrix::scale(scale.x, scale.y))
            .then(Matrix::translate(viewport.0.x, viewport.0.y))
    }

    /// From the coordinates of the commands to the page.
    fn matrix(&self) -> Matrix {
        self.state.world.then(self.page()).then(self.base)
    }

    pub fn set_map_mode(&mut self, mode: u32) {
        self.state.map_mode = mode;
    }

    pub fn set_window_start(&mut self, at: Point) {
        self.state.window.0 = at;
    }

    pub fn move_window(&mut self, by: Point) {
        let start = self.state.window.0;
        self.state.window.0 = point(start.x + by.x, start.y + by.y);
    }

    pub fn set_window_size(&mut self, size: Point) {
        self.state.window.1 = size;
    }

    pub fn scale_window(&mut self, x: f32, y: f32) {
        let size = self.state.window.1;
        self.state.window.1 = point(size.x * x, size.y * y);
    }

    pub fn set_viewport_start(&mut self, at: Point) {
        self.state.viewport.0 = at;
    }

    pub fn set_viewport_size(&mut self, size: Point) {
        self.state.viewport.1 = size;
    }

    pub fn scale_viewport(&mut self, x: f32, y: f32) {
        let size = self.state.viewport.1;
        self.state.viewport.1 = point(size.x * x, size.y * y);
    }

    pub fn set_world(&mut self, world: Matrix) {
        self.state.world = world;
    }

    /// 1: none, 2: before the one there is, 3: after it.
    pub fn change_world(&mut self, change: Matrix, how: u32) {
        self.state.world = match how {
            1 => Matrix::IDENTITY,
            2 => change.then(self.state.world),
            3 => self.state.world.then(change),
            _ => change,
        };
    }

    // ---------- State and objects ----------

    pub fn save(&mut self) {
        if self.saved.len() < MOST_SAVED {
            self.saved.push(self.state.clone());
        }
    }

    /// Back by `level` if it is negative, or to the state with this number.
    pub fn restore(&mut self, level: i32) {
        let left = if level < 0 { self.saved.len() as i64 + i64::from(level) } else { i64::from(level) - 1 };
        if let Ok(left) = usize::try_from(left) {
            if left < self.saved.len() {
                self.state = self.saved.swap_remove(left);
                self.saved.truncate(left);
            }
        }
    }

    pub fn set_object(&mut self, number: u32, object: Object) {
        self.objects.insert(number, object);
    }

    /// The lowest number that no object has, as WMF files give them out.
    pub fn add_object(&mut self, object: Object) {
        let free = (0..=self.objects.len() as u32).find(|number| !self.objects.contains_key(number));
        self.objects.insert(free.unwrap_or(0), object);
    }

    pub fn delete_object(&mut self, number: u32) {
        self.objects.remove(&number);
    }

    pub fn select(&mut self, number: u32) {
        let pen = |style, color| Some(Object::Pen(Pen { style, width: 0.0, color }));
        let gray = |level| Some(Object::Brush(Some(Color::rgb(level, level, level).into())));
        let object = match number {
            0x8000_0000 => gray(255),
            0x8000_0001 => gray(192),
            0x8000_0002 => gray(128),
            0x8000_0003 => gray(64),
            0x8000_0004 => gray(0),
            0x8000_0005 => Some(Object::Brush(None)),
            0x8000_0006 => pen(0, Color::WHITE),
            0x8000_0007 => pen(0, Color::BLACK),
            0x8000_0008 => pen(5, Color::BLACK),
            _ => self.objects.get(&number).cloned(),
        };
        match object {
            Some(Object::Pen(pen)) => self.state.pen = pen,
            Some(Object::Brush(brush)) => self.state.brush = brush,
            Some(Object::Font(font)) => self.state.font = font,
            Some(Object::Other) | None => {}
        }
    }

    /// A brush that repeats a bitmap.
    pub fn tile(&self, file: Vec<u8>, (width, height): (f32, f32)) -> Paint {
        let matrix = Matrix::scale(width.max(1.0), height.max(1.0)).then(self.base);
        Paint::Picture { picture: self.media.bytes(file), matrix, tile: true, opacity: 1.0, effects: Vec::new() }
    }

    pub fn set_text_color(&mut self, color: Color) {
        self.state.text_color = color;
    }

    pub fn set_back_color(&mut self, color: Color) {
        self.state.back_color = color;
    }

    pub fn set_back_mode(&mut self, mode: u32) {
        self.state.opaque = mode == 2;
    }

    pub fn set_align(&mut self, align: u32) {
        self.state.align = align;
    }

    pub fn set_fill_mode(&mut self, mode: u32) {
        self.state.rule = if mode == 2 { Rule::NonZero } else { Rule::EvenOdd };
    }

    /// How new colours are mixed with those below. Only "leave it" matters here.
    pub fn set_mix(&mut self, mode: u32) {
        self.state.invisible = mode == 11;
    }

    pub fn charset(&self) -> u8 {
        self.state.font.charset
    }

    // ---------- Clipping ----------

    /// Make the clip of the list the one that is wanted now.
    fn update_clip(&mut self) {
        if Rc::ptr_eq(&self.clipped, &self.state.clip) || self.clipped.is_empty() && self.state.clip.is_empty() {
            return;
        }
        if !self.clipped.is_empty() {
            self.list.restore();
        }
        self.clipped = self.state.clip.clone();
        if !self.clipped.is_empty() {
            self.list.save();
            self.clipped.iter().for_each(|path| self.list.clip(path, Rule::EvenOdd));
        }
    }

    pub fn clip_everything(&mut self) {
        self.state.clip = Rc::default();
    }

    fn clip_to(&mut self, path: Path, replace: bool) {
        let mut clips = if replace { Vec::new() } else { self.state.clip.to_vec() };
        // Rectangles in each other, as programs like to write them, are one.
        let as_rect = |path: &Path| (Path::rect(path.bounds()).segments == path.segments).then(|| path.bounds());
        if let (Some(a), Some(b)) = (clips.last().and_then(as_rect), as_rect(&path)) {
            let (x, y) = (a.x.max(b.x), a.y.max(b.y));
            let (width, height) = (a.right().min(b.right()) - x, a.bottom().min(b.bottom()) - y);
            clips.pop();
            clips.push(Path::rect(Rect::new(x, y, width.max(0.0), height.max(0.0))));
        } else if clips.len() < 16 {
            clips.push(path);
        }
        self.state.clip = Rc::new(clips);
    }

    /// Clip to a rectangle as well.
    pub fn clip_rect(&mut self, rect: Rect) {
        let path = Path::rect(rect).transformed(&self.matrix());
        self.clip_to(path, false);
    }

    /// Clip to rectangles in device units. `how`: 1 as well, 5 instead.
    pub fn clip_region(&mut self, rects: &[Rect], how: u32) {
        let mut path = Path::default();
        for rect in rects {
            path.add_rect(*rect);
        }
        if matches!(how, 1 | 5) {
            self.clip_to(path.transformed(&self.base), how == 5);
        }
    }

    pub fn clip_path(&mut self, how: u32) {
        let path = std::mem::take(&mut self.path);
        if matches!(how, 1 | 5) && !path.is_empty() {
            self.clip_to(path, how == 5);
        }
    }

    // ---------- Shapes ----------

    pub fn begin_path(&mut self) {
        self.open_path = Some(Path::default());
    }

    pub fn end_path(&mut self) {
        self.path = self.open_path.take().unwrap_or_default();
    }

    pub fn close_figure(&mut self) {
        if let Some(path) = &mut self.open_path {
            if !path.is_empty() {
                path.close();
            }
        }
    }

    pub fn paint_path(&mut self, fill: bool, stroke: bool) {
        let path = std::mem::take(&mut self.path);
        self.paint(&path, fill, stroke);
    }

    pub fn move_to(&mut self, at: Point) {
        self.state.at = at;
        let at = self.matrix().apply(at);
        if let Some(path) = &mut self.open_path {
            path.move_to(at.x, at.y);
        }
    }

    /// Lines or curves that begin at the current point and move it.
    pub fn go_on(&mut self, points: &[Point], curved: bool) {
        let Some(last) = points.last() else { return };
        let from = self.state.at;
        let mut all = vec![from];
        all.extend(points);
        self.state.at = *last;
        let line = trace(&all, curved, false).transformed(&self.matrix());
        match &mut self.open_path {
            Some(path) if path.is_empty() => *path = line,
            // Without the jump to where the path already is.
            Some(path) => path.segments.extend(line.segments.into_iter().skip(1)),
            None => self.paint(&line, false, true),
        }
    }

    /// A shape in the coordinates of the commands, painted or added to the path.
    pub fn shape(&mut self, path: &Path, fill: bool) {
        let path = path.transformed(&self.matrix());
        self.add(path, fill);
    }

    pub fn lines(&mut self, points: &[Point], curved: bool, closed: bool) {
        if points.len() > 1 {
            self.shape(&trace(points, curved, closed), closed);
        }
    }

    fn add(&mut self, path: Path, fill: bool) {
        match &mut self.open_path {
            Some(open) => {
                open.extend(&path);
            }
            None => self.paint(&path, fill, true),
        }
    }

    /// A part of the ellipse in `rect`, between the directions of two points.
    pub fn arc(&mut self, rect: Rect, start: Point, end: Point, kind: Arc) {
        let matrix = self.matrix();
        let rect = matrix.apply_rect(rect);
        let (middle, rx, ry) = (rect.center(), (rect.width / 2.0).max(1e-3), (rect.height / 2.0).max(1e-3));
        let angle = |p: Point| {
            let p = matrix.apply(p);
            ((p.y - middle.y) / ry).atan2((p.x - middle.x) / rx).to_degrees()
        };
        let (from, to) = (angle(start), angle(end));
        let sweep = if self.clockwise { (to - from).rem_euclid(360.0) } else { -(from - to).rem_euclid(360.0) };
        let sweep = if sweep == 0.0 { 360.0 } else { sweep };
        let at = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            point(middle.x + rx * cos, middle.y + ry * sin)
        };
        let first = at(from);
        let mut path = Path::default();
        if kind == Arc::Joined {
            let here = matrix.apply(self.state.at);
            path.move_to(here.x, here.y).line_to(first.x, first.y);
            self.state.at = end;
        } else {
            path.move_to(first.x, first.y);
        }
        path.arc(rx, ry, from, sweep);
        if kind == Arc::Pie {
            path.line_to(middle.x, middle.y);
        }
        if matches!(kind, Arc::Pie | Arc::Chord) {
            path.close();
        }
        self.add(path, matches!(kind, Arc::Pie | Arc::Chord));
    }

    /// Fill with a brush that is not the selected one.
    pub fn fill_with(&mut self, path: &Path, paint: &Paint) {
        self.update_clip();
        self.list.fill(&path.transformed(&self.matrix()), paint, self.state.rule);
    }

    /// Fill a rectangle with a paint made for the places of two points on the page.
    pub fn gradient(&mut self, rect: Rect, from: Point, to: Point, paint: impl FnOnce(Point, Point) -> Paint) {
        let matrix = self.matrix();
        self.fill_with(&Path::rect(rect), &paint(matrix.apply(from), matrix.apply(to)));
    }

    /// Fill rectangles in device units with an object.
    pub fn fill_region(&mut self, rects: &[Rect], brush: u32) {
        let Some(Object::Brush(Some(paint))) = self.objects.get(&brush).cloned() else { return };
        self.update_clip();
        for rect in rects {
            self.list.fill(&Path::rect(*rect).transformed(&self.base), &paint, Rule::NonZero);
        }
    }

    fn paint(&mut self, path: &Path, fill: bool, stroke: bool) {
        if self.state.invisible || path.is_empty() {
            return;
        }
        self.update_clip();
        if let (true, Some(brush)) = (fill, &self.state.brush) {
            if let (Paint::Pattern { .. }, true) = (brush, self.state.opaque) {
                self.list.fill(path, &self.state.back_color.into(), self.state.rule);
            }
            self.list.fill(path, brush, self.state.rule);
        }
        if let (true, Some(line)) = (stroke, self.stroke()) {
            self.list.stroke(path, &line);
        }
    }

    fn stroke(&self) -> Option<Stroke> {
        let Pen { style, width, color } = self.state.pen;
        let kind = style & 0xF;
        if kind == 5 {
            return None;
        }
        // The thinnest line is one dot of the device, however large that is.
        let thinnest = self.base.mean_scale().clamp(0.25, 1.0);
        let width = (width * self.state.world.then(self.page()).then(self.base).mean_scale()).max(thinnest);
        let dashes: &[f32] = match kind {
            1 => &[3.0, 1.0],
            2 => &[1.0, 1.0],
            3 => &[3.0, 1.0, 1.0, 1.0],
            4 => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            _ => &[],
        };
        // Thin dashes are counted in longer steps.
        let unit = width.max(thinnest * 3.0);
        let dashes = dashes.iter().map(|dash| dash * unit).collect();
        let cap = match style & 0xF00 {
            _ if kind != 0 && kind != 6 => Cap::Flat,
            0x100 => Cap::Square,
            0x200 => Cap::Flat,
            _ => Cap::Round,
        };
        let join = match style & 0xF000 {
            0x1000 => Join::Bevel,
            0x2000 => Join::Miter,
            _ => Join::Round,
        };
        Some(Stroke { paint: color.into(), width, cap, join, dashes })
    }

    // ---------- Pictures ----------

    /// Paint a bitmap. `part` is in shares of it; `mix` says how Windows
    /// combines it with what is below.
    pub fn picture(&mut self, file: Vec<u8>, part: Rect, to: Rect, mix: u32, opacity: f32) {
        // Cut-outs are drawn in two steps: black where the picture goes, then
        // the picture with black around it.
        let effects = match mix {
            0x0088_00C6 => vec![PictureEffect::Replace(Color::WHITE, Color::CLEAR)],
            0x00EE_0086 | 0x0066_0046 => vec![PictureEffect::Replace(Color::BLACK, Color::CLEAR)],
            0x0033_0008 => vec![PictureEffect::Invert],
            _ => Vec::new(),
        };
        self.transparent_picture(file, part, to, opacity, effects);
    }

    pub fn transparent_picture(&mut self, file: Vec<u8>, part: Rect, to: Rect, opacity: f32, effects: Vec<PictureEffect>) {
        if to.width == 0.0 || to.height == 0.0 || self.state.invisible {
            return;
        }
        self.update_clip();
        let place = Matrix::scale(to.width, to.height).then(Matrix::translate(to.x, to.y)).then(self.matrix());
        let picture = self.media.bytes(file);
        self.list.scope(|list| {
            list.transform(place);
            list.image(&Image { picture, part, to: Rect::new(0.0, 0.0, 1.0, 1.0), opacity, effects });
        });
    }

    /// Fill a rectangle without a bitmap: with the brush, black or white.
    pub fn pattern(&mut self, to: Rect, mix: u32) {
        let paint = match mix {
            0x0000_0042 => Some(Color::BLACK.into()),
            0x00FF_0062 => Some(Color::WHITE.into()),
            0x00F0_0021 => self.state.brush.clone(),
            _ => None,
        };
        if let Some(paint) = paint {
            self.fill_with(&Path::rect(to), &paint);
        }
    }

    // ---------- Text ----------

    /// Write a text at `at`, or at the current point if the alignment says so.
    /// `steps` are the distances from letter to letter.
    pub fn text(&mut self, at: Point, text: &str, steps: &[f32]) {
        let state = self.state.clone();
        let matrix = self.matrix();
        let (across, down) = (matrix.a.hypot(matrix.b), matrix.c.hypot(matrix.d));
        let follows = state.align & 1 != 0;
        let at = if follows { state.at } else { at };
        let height = state.font.height;
        // A line is about a sixth higher than its letters.
        let size = down * if height < 0.0 { -height } else { height * 0.86 };
        let size = if size > 0.0 { size } else { 16.0 };
        if !(0.01..1e5).contains(&size) || state.invisible {
            return;
        }
        let symbols = is_symbol_font(&state.font.family);
        let text: String = text.chars().map(|c| if symbols { symbol_to_unicode(&state.font.family, c).unwrap_or(c) } else { c }).collect();
        let text = text.trim_end_matches(['\0', '\r', '\n']);
        if text.is_empty() {
            return;
        }
        let known = self.fonts.font(&state.font.family, state.font.weight >= 600, state.font.italic);
        let units = text.encode_utf16().count();
        let mut places = Vec::with_capacity(units);
        let mut width = 0.0;
        if steps.len() >= units {
            for step in &steps[..units] {
                places.push(width);
                width += step * across;
            }
        } else {
            width = self.fonts.text_width(known, size, text);
        }
        let start = match state.align & 6 {
            2 => -width,
            6 => -width / 2.0,
            _ => 0.0,
        };
        let drop = match state.align & 24 {
            24 => 0.0,
            8 => -size * 0.21,
            _ => size * 0.91,
        };
        let from = matrix.apply(at);
        let turn = state.world.b.atan2(state.world.a).to_degrees() - state.font.turn;
        self.update_clip();
        let font = Font { families: self.fonts.get(known).css.to_string(), weight: state.font.weight.clamp(100, 900), italic: state.font.italic };
        let rtl = text.chars().any(is_rtl);
        let run = TextRun {
            text,
            font: &font,
            size,
            x: from.x + start,
            baseline: from.y + drop,
            width: width.max(0.0),
            rtl,
            place: if places.is_empty() || rtl || width <= 0.0 { Place::Fit } else { Place::Each(&places) },
        };
        self.list.scope(|list| {
            if turn != 0.0 {
                list.transform(Matrix::turned(from, turn, false, false));
            }
            if state.opaque {
                list.fill_rect(Rect::new(run.x, run.baseline - size * 0.91, run.width, size * 1.12), state.back_color);
            }
            list.text(&run, &state.text_color.into());
            for (wanted, raise) in [(state.font.underline, -0.1), (state.font.strike, 0.28)] {
                if wanted {
                    let y = run.baseline - size * raise;
                    list.line(point(run.x, y), point(run.x + run.width, y), size * 0.06, state.text_color, &[]);
                }
            }
        });
        if follows {
            let moved = if across > 0.0 { width / across } else { 0.0 };
            self.state.at = point(at.x + moved, at.y);
        }
    }

    /// The background of a text, as wide as the command says.
    pub fn text_box(&mut self, rect: Rect) {
        let color = self.state.back_color;
        self.fill_with(&Path::rect(rect), &color.into());
    }
}

fn trace(points: &[Point], curved: bool, closed: bool) -> Path {
    let mut path = Path::default();
    if !curved {
        path.polygon(points, closed);
        return path;
    }
    let Some((first, rest)) = points.split_first() else { return path };
    path.move_to(first.x, first.y);
    path.segments.extend(rest.chunks_exact(3).map(|p| Segment::Cubic(p[0], p[1], p[2])));
    path
}
