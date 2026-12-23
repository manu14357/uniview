//! AutoCAD's compiled shape fonts (`.shx`).
//!
//! caddyrust draws the fonts it is given, but reads only a part of what real
//! files have: not the directory at the start of "shapes" files, nor the
//! lengths of slanted strokes, nor bulges. So a font is read here, drawn, and
//! written again as plain lines in the form caddyrust reads.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

pub type Point = [f64; 2];

/// What starts the data after the line that names the format.
const END_OF_HEADER: u8 = 0x1a;
/// More steps than this are a damaged shape that never ends.
const MOST_STEPS: usize = 20_000;
const MOST_NESTED: usize = 8;
/// A curve has a point every 15 degrees.
const CURVE_STEP: f64 = PI / 12.0;
/// The longest way a byte can say.
const LONGEST: i32 = 127;
/// Units for the height of a capital letter that are fine enough for curves.
const FINE: f64 = 250.0;

const DEGREE: u16 = 0x00b0;
const PLUS_MINUS: u16 = 0x00b1;
/// The sign for a diameter that `%%c` stands for, and how fonts number it.
const DIAMETER: u16 = 0x2300;
const DIAMETERS: [u16; 3] = [0x2205, 0x00d8, 129];

/// A letter or another shape, drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    pub name: String,
    pub strokes: Vec<Vec<Point>>,
    /// How far the next letter starts from this one.
    pub advance: f64,
}

#[derive(Debug, PartialEq)]
pub struct Font {
    /// The height of a capital letter.
    pub above: f64,
    pub shapes: BTreeMap<u16, Shape>,
}

/// A file whose shapes are not drawn yet: the name and the codes of each.
struct File<'a> {
    codes: HashMap<u16, (&'a [u8], &'a [u8])>,
    /// Numbers of shapes have two bytes.
    is_unicode: bool,
}

impl Font {
    /// `None` for other files, and for the fonts of Asian scripts, whose
    /// letters are not numbered as Unicode has them.
    pub fn read(data: &[u8]) -> Option<Self> {
        let end = data.iter().take(100).position(|byte| *byte == END_OF_HEADER)?;
        let header = std::str::from_utf8(&data[..end]).ok()?.to_ascii_lowercase();
        let is_unicode = header.contains("unifont");
        if !is_unicode && !header.contains("shapes") {
            return None;
        }
        let file = File::read(&data[end + 1..], is_unicode)?;
        // Shape 0 describes the font; a file of other shapes has none.
        let above = file
            .codes
            .get(&0)
            .and_then(|(_, codes)| codes.first())
            .map_or(0.0, |above| f64::from(*above));
        let numbers = file.codes.keys().filter(|number| **number != 0);
        let mut shapes: BTreeMap<u16, Shape> =
            numbers.map(|number| (*number, file.draw(*number))).collect();
        if above > 0.0 {
            let mut add = |number: u16, from: &[u16]| {
                if !shapes.contains_key(&number) {
                    let shape = from.iter().find_map(|from| shapes.get(from).cloned());
                    shapes.extend(shape.map(|shape| (number, shape)));
                }
            };
            add(DIAMETER, &DIAMETERS[..if is_unicode { 2 } else { 3 }]);
            if !is_unicode {
                add(DEGREE, &[127]);
                add(PLUS_MINUS, &[128]);
            }
        }
        Some(Self { above: above.max(1.0), shapes })
    }

    /// The blank space of a letter before and after what it draws, in units
    /// of the font. `None` for a letter that draws nothing.
    pub fn blank_sides(&self, letter: char) -> Option<[f64; 2]> {
        let shape = self.shapes.get(&u16::try_from(letter as u32).ok()?)?;
        let ends = shape.strokes.iter().flatten().map(|point| point[0]);
        let (first, last) = ends.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        (first <= last).then_some([first, shape.advance - last])
    }

    /// The font as caddyrust reads it.
    pub fn write(&self) -> Vec<u8> {
        // Whole numbers of units keep the places of straight lines exact.
        self.write_with((FINE / self.above).round().clamp(1.0, 127.0) as u8)
    }

    /// With so many steps to a unit of the font.
    pub fn write_with(&self, fine: u8) -> Vec<u8> {
        let mut out = b"AutoCAD-86 unifont 1.0\r\n\x1a".to_vec();
        out.extend((self.shapes.len() as u16 + 1).to_le_bytes());
        record(&mut out, 0, "", &[self.above.clamp(1.0, 255.0) as u8, 0, 0, 0]);
        for (number, shape) in &self.shapes {
            record(&mut out, *number, &shape.name, &codes(shape, fine));
        }
        out
    }
}

fn record(out: &mut Vec<u8>, number: u16, name: &str, codes: &[u8]) {
    // A shape with more lines than a record can have stays empty.
    let (name, codes) = match u16::try_from(name.len() + 1 + codes.len()) {
        Ok(_) => (name, codes),
        Err(_) => ("", &[0][..]),
    };
    out.extend(number.to_le_bytes());
    out.extend(((name.len() + 1 + codes.len()) as u16).to_le_bytes());
    out.extend(name.bytes().chain([0]));
    out.extend(codes);
}

/// The strokes as steps of the pen.
fn codes(shape: &Shape, fine: u8) -> Vec<u8> {
    let mut codes = vec![3, fine];
    let mut pen = [0i32; 2];
    let mut go = |codes: &mut Vec<u8>, to: Point| {
        let to = to.map(|v| (v * f64::from(fine)).round().clamp(-1e6, 1e6) as i32);
        let way = [to[0] - pen[0], to[1] - pen[1]];
        let longest = way[0].abs().max(way[1].abs());
        let steps = (longest + LONGEST - 1) / LONGEST;
        for step in 1..=steps {
            // A damaged font can have a line so long that this needs more than 32 bits.
            let left = way.map(|v| (i64::from(v) * i64::from(steps - step) / i64::from(steps)) as i32);
            let next = [0, 1].map(|i| to[i] - left[i]);
            codes.extend([8, (next[0] - pen[0]) as i8 as u8, (next[1] - pen[1]) as i8 as u8]);
            pen = next;
        }
    };
    for stroke in &shape.strokes {
        codes.push(2);
        go(&mut codes, stroke[0]);
        codes.push(1);
        stroke[1..].iter().for_each(|point| go(&mut codes, *point));
    }
    codes.push(2);
    go(&mut codes, [shape.advance, 0.0]);
    codes.push(0);
    codes
}

impl<'a> File<'a> {
    fn read(data: &'a [u8], is_unicode: bool) -> Option<Self> {
        let number = |at: usize| data.get(at..)?.first_chunk().map(|b| u16::from_le_bytes(*b));
        let mut codes = HashMap::new();
        let mut add = |number: u16, shape: &'a [u8]| {
            let end = shape.iter().position(|byte| *byte == 0).unwrap_or(shape.len());
            codes.insert(number, (&shape[..end], shape.get(end + 1..).unwrap_or_default()));
        };
        if is_unicode {
            // Each shape comes after its number and length.
            let mut at = 2;
            for _ in 0..number(0)? {
                let Some((shape, length)) = number(at).zip(number(at + 2)) else { break };
                let Some(bytes) = data.get(at + 4..at + 4 + usize::from(length)) else { break };
                add(shape, bytes);
                at += 4 + usize::from(length);
            }
        } else {
            // First the lowest and the highest number, then the numbers and
            // lengths of all shapes, and then the shapes.
            let count = usize::from(number(4)?);
            let mut at = 6 + 4 * count;
            for i in 0..count {
                let (shape, length) = number(6 + 4 * i).zip(number(8 + 4 * i))?;
                let Some(bytes) = data.get(at..at + usize::from(length)) else { break };
                add(shape, bytes);
                at += usize::from(length);
            }
        }
        (!codes.is_empty()).then_some(Self { codes, is_unicode })
    }

    fn draw(&self, number: u16) -> Shape {
        let mut pen = Pen {
            at: [0.0; 2],
            scale: 1.0,
            is_down: true,
            strokes: Vec::new(),
            saved: Vec::new(),
            steps: 0,
        };
        self.run(number, &mut pen, 0);
        pen.strokes.retain(|stroke| stroke.len() > 1);
        let name = self.codes.get(&number).map_or(&[][..], |(name, _)| name);
        // The names of the shapes in linetypes are ASCII.
        let name = std::str::from_utf8(name).ok().filter(|name| name.is_ascii());
        Shape {
            name: name.unwrap_or_default().to_owned(),
            strokes: pen.strokes,
            advance: pen.at[0],
        }
    }

    fn run(&self, number: u16, pen: &mut Pen, nested: usize) {
        let shape = self.codes.get(&number).filter(|_| nested <= MOST_NESTED);
        let Some((_, codes)) = shape else { return };
        let mut codes = codes.iter().copied();
        // Set before a command that only text from top to bottom has.
        let mut is_skipped = false;
        while let Some(code) = codes.next().filter(|code| *code != 0) {
            pen.steps += 1;
            if pen.steps > MOST_STEPS {
                return;
            }
            let skip = std::mem::take(&mut is_skipped);
            let mut byte = || codes.next().unwrap_or(0);
            match code {
                1 | 2 if !skip => pen.is_down = code == 1,
                3 | 4 => {
                    let factor = f64::from(byte());
                    if !skip && factor > 0.0 {
                        pen.scale *= if code == 3 { 1.0 / factor } else { factor };
                    }
                }
                5 if !skip => pen.saved.push(pen.at),
                6 if !skip => {
                    if let Some(at) = pen.saved.pop() {
                        pen.jump(at);
                    }
                }
                7 => {
                    let mut shape = u16::from(byte());
                    if self.is_unicode {
                        shape = shape << 8 | u16::from(byte());
                    }
                    if !skip {
                        self.run(shape, pen, nested + 1);
                    }
                }
                8 => {
                    let way = [byte(), byte()].map(signed);
                    if !skip {
                        pen.go(way);
                    }
                }
                9 => loop {
                    let way = [byte(), byte()].map(signed);
                    if way == [0.0; 2] {
                        break;
                    }
                    if !skip {
                        pen.go(way);
                    }
                },
                10 => {
                    let (radius, eighths) = (f64::from(byte()), byte());
                    if !skip {
                        pen.arc(radius, eighths, [0.0; 2]);
                    }
                }
                11 => {
                    let offsets = [byte(), byte()].map(|part| f64::from(part) / 256.0);
                    let radius = f64::from(u16::from_be_bytes([byte(), byte()]));
                    let eighths = byte();
                    if !skip {
                        pen.arc(radius, eighths, offsets);
                    }
                }
                12 => {
                    let [x, y, bulge] = [byte(), byte(), byte()].map(signed);
                    if !skip {
                        pen.bulge([x, y], bulge);
                    }
                }
                13 => loop {
                    let way = [byte(), byte()].map(signed);
                    if way == [0.0; 2] {
                        break;
                    }
                    let bulge = signed(byte());
                    if !skip {
                        pen.bulge(way, bulge);
                    }
                },
                14 => is_skipped = true,
                16.. if !skip => {
                    // Lengths count along the longer axis.
                    const WAYS: [Point; 4] = [[1.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0]];
                    let length = f64::from(code >> 4);
                    let [x, y] = WAYS[usize::from(code & 3)].map(|v| v * length);
                    // The other quarters are this one, turned.
                    pen.go(match code >> 2 & 3 {
                        0 => [x, y],
                        1 => [-y, x],
                        2 => [-x, -y],
                        _ => [y, -x],
                    });
                }
                _ => {}
            }
        }
    }
}

fn signed(byte: u8) -> f64 {
    f64::from(byte as i8)
}

struct Pen {
    at: Point,
    scale: f64,
    is_down: bool,
    strokes: Vec<Vec<Point>>,
    saved: Vec<Point>,
    steps: usize,
}

impl Pen {
    fn jump(&mut self, to: Point) {
        self.at = to;
        self.strokes.push(Vec::new());
    }

    fn line(&mut self, to: Point) {
        if !self.is_down {
            return self.jump(to);
        }
        match self.strokes.last_mut() {
            Some(stroke) if stroke.last() == Some(&self.at) => stroke.push(to),
            _ => self.strokes.push(vec![self.at, to]),
        }
        self.at = to;
    }

    fn go(&mut self, [x, y]: Point) {
        self.line([self.at[0] + x * self.scale, self.at[1] + y * self.scale]);
    }

    /// Along a circle, from one eighth of it over a number of them. A value
    /// below zero goes clockwise. The offsets move both ends, in eighths.
    fn arc(&mut self, radius: f64, eighths: u8, [first, last]: Point) {
        let value = (eighths as i8).unsigned_abs();
        let sign = if (eighths as i8) < 0 { -1.0 } else { 1.0 };
        let count = match value & 7 {
            0 => 8.0,
            count => f64::from(count),
        };
        // An offset at the end counts from the start of the last eighth.
        let end = if last > 0.0 { count - 1.0 + last } else { count };
        let from = (f64::from(value >> 4 & 7) + sign * first) * FRAC_PI_4;
        self.turn(radius * self.scale, from, sign * (end - first) * FRAC_PI_4);
    }

    /// To a place along an arc: 127 is half a circle, above zero to the left
    /// around its middle.
    fn bulge(&mut self, way: Point, bulge: f64) {
        let turn = 4.0 * (bulge / 127.0).atan();
        let length = way[0].hypot(way[1]) * self.scale;
        if turn.abs() < 1e-3 || length == 0.0 {
            return self.go(way);
        }
        let to = [self.at[0] + way[0] * self.scale, self.at[1] + way[1] * self.scale];
        let radius = length / (2.0 * (turn / 2.0).sin().abs());
        // At its start an arc goes off its chord by half of its turn.
        let heading = way[1].atan2(way[0]) - turn / 2.0;
        self.turn(radius, heading - turn.signum() * FRAC_PI_2, turn);
        // A sum of steps is not exactly there.
        let last = self.strokes.last_mut().and_then(|stroke| stroke.last_mut());
        if let Some(last) = last.filter(|_| self.is_down) {
            *last = to;
        }
        self.at = to;
    }

    /// Around a circle that the pen is on at the angle `from`.
    fn turn(&mut self, radius: f64, from: f64, turn: f64) {
        let centre = [self.at[0] - radius * from.cos(), self.at[1] - radius * from.sin()];
        let steps = (turn.abs() / CURVE_STEP - 1e-9).ceil().max(1.0);
        for step in 1..=steps as usize {
            let (sin, cos) = (from + turn * step as f64 / steps).sin_cos();
            self.line([centre[0] + radius * cos, centre[1] + radius * sin]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: &[Point], b: &[Point]) -> bool {
        let close = |(a, b): (&Point, &Point)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
        a.len() == b.len() && a.iter().zip(b).all(close)
    }

    /// A file with a directory, as most fonts are.
    fn shapes(shapes: &[(u16, &str, &[u8])]) -> Vec<u8> {
        let mut file = b"AutoCAD-86 shapes 1.0\r\n\x1a".to_vec();
        let numbers = [shapes[0].0, shapes[shapes.len() - 1].0, shapes.len() as u16];
        let lengths = shapes
            .iter()
            .flat_map(|(number, name, codes)| [*number, (name.len() + 1 + codes.len()) as u16]);
        file.extend(numbers.into_iter().chain(lengths).flat_map(u16::to_le_bytes));
        for (_, name, codes) in shapes {
            file.extend(name.bytes().chain([0]).chain(codes.iter().copied()));
        }
        file
    }

    fn draw(codes: &[u8]) -> Shape {
        let font = Font::read(&shapes(&[(0, "Test", &[6, 2, 2, 0]), (65, "", codes)])).unwrap();
        assert_eq!(font.above, 6.0);
        font.shapes[&65].clone()
    }

    #[test]
    fn draws_steps_in_all_directions() {
        // The pen is down at the start: up, slanted up and down, and down.
        // Then back up and across.
        let letter = draw(&[0x24, 0x43, 0x4d, 0x2c, 2, 0x24, 1, 0x48, 2, 8, 6, 0xfe, 0]);
        assert_eq!(letter.strokes.len(), 2);
        let roof = [[0.0, 0.0], [0.0, 2.0], [2.0, 6.0], [4.0, 2.0], [4.0, 0.0]];
        assert!(near(&letter.strokes[0], &roof));
        assert!(near(&letter.strokes[1], &[[4.0, 2.0], [0.0, 2.0]]));
        assert_eq!(letter.advance, 6.0);
        let around: Vec<u8> = (0..16).map(|way| 0x20 | way).chain([0]).collect();
        let round = &draw(&around).strokes[0];
        assert!(near(&round[16..], &[[0.0, 0.0]]) && near(&round[4..5], &[[7.0, 5.0]]), "{round:?}");
    }

    #[test]
    fn draws_curves() {
        // A circle of radius 2 from its right, and a quarter clockwise from its top.
        let circle = &draw(&[10, 2, 0x00, 0]).strokes[0];
        assert!(circle.iter().all(|[x, y]| ((x + 2.0).hypot(*y) - 2.0).abs() < 1e-9));
        assert_eq!(circle.len(), 25);
        assert!(near(&draw(&[10, 2, 0x22u8.wrapping_neg(), 0]).strokes[0][6..], &[[2.0, -2.0]]));
        // From 55 to 95 degrees on a radius of 3, the example of AutoCAD's manual.
        let part = &draw(&[11, 56, 28, 0, 3, 0x12, 0]).strokes[0];
        let on = |eighths: f64| [(eighths * FRAC_PI_4).cos() * 3.0, (eighths * FRAC_PI_4).sin() * 3.0];
        let (from, to) = (on(1.0 + 56.0 / 256.0), on(2.0 + 28.0 / 256.0));
        assert!(near(&part[part.len() - 1..], &[[to[0] - from[0], to[1] - from[1]]]));
        // Half a circle to the left, below its chord, then a flat line.
        let bulges = &draw(&[13, 4, 0, 127, 0, 4, 0, 0, 0, 0]).strokes[0];
        assert!(near(&bulges[6..7], &[[2.0, -2.0]]), "{bulges:?}");
        assert!(near(&bulges[12..], &[[4.0, 0.0], [4.0, 4.0]]), "{bulges:?}");
    }

    #[test]
    fn follows_scales_places_and_other_shapes() {
        let file = shapes(&[
            (0, "", &[6, 2, 0, 0]),
            (1, "", &[0x20, 0]),
            (65, "BOX", &[3, 2, 5, 0x44, 6, 4, 2, 7, 1, 14, 8, 9, 9, 2, 0x10, 0]),
            (127, "", &[0x10, 0]),
            (129, "", &[0x30, 0]),
        ]);
        let font = Font::read(&file).unwrap();
        let shape = &font.shapes[&65];
        assert!(near(&shape.strokes[0], &[[0.0, 0.0], [0.0, 2.0]]));
        assert!(near(&shape.strokes[1], &[[0.0, 0.0], [2.0, 0.0]]));
        assert_eq!((shape.advance, &*shape.name), (3.0, "BOX"));
        // The symbols of `%%d` and `%%c`.
        assert_eq!(font.shapes[&DEGREE].advance, 1.0);
        assert_eq!(font.shapes[&DIAMETER].advance, 3.0);
        assert!(!font.shapes.contains_key(&PLUS_MINUS));
    }

    #[test]
    fn what_it_writes_is_the_same_font() {
        let strokes = vec![vec![[0.0, 0.0], [2.0, 21.0], [40.0, -7.0]], vec![[1.0, 1.5], [3.0, 1.5]]];
        let shape = Shape { name: "X".into(), strokes, advance: 30.0 };
        let font = Font { above: 21.0, shapes: [(88, shape)].into() };
        let again = Font::read(&font.write()).unwrap();
        let (a, b) = (&font.shapes[&88], &again.shapes[&88]);
        assert_eq!((again.above, &a.name, b.strokes.len()), (21.0, &b.name, 2));
        assert!((a.advance - b.advance).abs() < 1e-9 && near(&a.strokes[1], &b.strokes[1]));
        // Long lines are in pieces, with the same corners.
        for corner in &a.strokes[0] {
            assert!(b.strokes[0].iter().any(|point| near(&[*point], &[*corner])), "{corner:?}");
        }
    }

    #[test]
    fn refuses_other_files_and_survives_damaged_ones() {
        assert_eq!(Font::read(b"AutoCAD-86 bigfont 1.0\r\n\x1a\x00\x01"), None);
        assert_eq!(Font::read(b"not a font"), None);
        let file = shapes(&[
            (0, "", &[6, 2, 0, 0]),
            (65, "", &[7, 66, 11, 1]),
            (66, "", &[7, 65, 9, 1, 1, 13, 2, 2]),
        ]);
        let try_it = |file: &[u8]| Font::read(file).map(|font| font.write());
        for end in 0..=file.len() {
            try_it(&file[..end]);
        }
        for at in 24..file.len() {
            for value in [0, 1, 13, 0x7f, 0xff] {
                let mut broken = file.clone();
                broken[at] = value;
                try_it(&broken);
            }
        }
    }
}
