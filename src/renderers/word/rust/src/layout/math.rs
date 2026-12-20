//! Sets equations: a simple form of the rules that TeX and Word use.

use crate::math::{FractionKind, Look, Math, Term};
use uniview_text::{FontId, Fonts};

/// A piece of an equation. Positions count from its start on the baseline, y downwards.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text {
        x: f32,
        y: f32,
        text: String,
        font: FontId,
        size: f32,
        width: f32,
        /// Stretched in width and height, for brackets around something high.
        stretch: (f32, f32),
    },
    Line {
        points: Vec<(f32, f32)>,
        width: f32,
    },
}

/// An equation, or a part of one, with everything in its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MathBox {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub parts: Vec<Part>,
}

/// Height of the middle of a plus sign or fraction bar.
const AXIS: f32 = 0.26;
/// Height of a bracket in its font, above and below the axis together.
const BRACKET: f32 = 0.96;

impl MathBox {
    /// Put `other` into this box with its start and baseline at (x, y).
    fn add(&mut self, other: MathBox, x: f32, y: f32) {
        self.width = self.width.max(x + other.width);
        self.ascent = self.ascent.max(other.ascent - y);
        self.descent = self.descent.max(other.descent + y);
        self.parts.extend(other.parts.into_iter().map(|part| part.moved(x, y)));
    }

    /// Put `other` behind what is there.
    fn append(&mut self, other: MathBox) {
        let x = self.width;
        self.add(other, x, 0.0);
    }

    fn line(&mut self, points: &[(f32, f32)], width: f32) {
        self.parts.push(Part::Line { points: points.to_vec(), width });
    }

    #[cfg(test)]
    fn height(&self) -> f32 {
        self.ascent + self.descent
    }
}

impl Part {
    fn moved(self, dx: f32, dy: f32) -> Part {
        match self {
            Part::Text { x, y, text, font, size, width, stretch } => {
                Part::Text { x: x + dx, y: y + dy, text, font, size, width, stretch }
            }
            Part::Line { points, width } => {
                Part::Line { points: points.into_iter().map(|(x, y)| (x + dx, y + dy)).collect(), width }
            }
        }
    }
}

pub fn lay_out(math: &Math, size: f32, fonts: &mut Fonts) -> MathBox {
    let mut setter = Setter { fonts, display: math.display, smallest: size * 0.5 };
    setter.row(&math.content, size)
}

struct Setter<'a> {
    fonts: &'a mut Fonts,
    display: bool,
    smallest: f32,
}

impl Setter<'_> {
    fn row(&mut self, terms: &[Term], size: f32) -> MathBox {
        let mut row = MathBox::default();
        for (i, term) in terms.iter().enumerate() {
            let next = self.term(term, size, i == 0);
            row.append(next);
        }
        if terms.is_empty() {
            (row.ascent, row.descent) = (size * 0.7, size * 0.2);
        }
        row
    }

    /// A smaller size for what is raised or lowered.
    fn small(&self, size: f32) -> f32 {
        (size * 0.72).max(self.smallest)
    }

    fn term(&mut self, term: &Term, size: f32, first: bool) -> MathBox {
        match term {
            Term::Text { text, look } => self.text(text, *look, size, first),
            Term::Fraction { above, below, kind: FractionKind::Linear } => {
                let mut all = self.row(above, size);
                all.append(self.sign('/', size));
                all.append(self.row(below, size));
                all
            }
            Term::Fraction { above, below, kind } => self.fraction(above, below, *kind, size),
            Term::Script { base, sub, sup, in_front } => {
                let base = self.row(base, size);
                let scripts = self.scripts(&base, sub, sup, size);
                let (mut first, second) = if *in_front { (scripts, base) } else { (base, scripts) };
                first.append(second);
                first
            }
            Term::Root { degree, body } => self.root(degree, body, size),
            Term::Big { sign, below, above, body, stacked } => self.big(*sign, below, above, body, *stacked, size),
            Term::Fence { open, between, close, items } => self.fence(*open, *between, *close, items, size),
            Term::Grid { rows, aligned } => self.grid(rows, *aligned, size),
            Term::Accent { base, sign, above, stretched } => {
                let base = self.row(base, size);
                self.accent(base, *sign, *above, *stretched, size)
            }
            Term::Limit { base, limit, above } => {
                let base = self.row(base, size);
                let limit = self.row(limit, self.small(size));
                let gap = size * 0.1;
                let width = base.width.max(limit.width);
                let y = if *above { -(base.ascent + limit.descent + gap) } else { base.descent + limit.ascent + gap };
                let mut all = MathBox::default();
                let x = (width - limit.width) / 2.0;
                all.add(limit, x, y);
                let x = (width - base.width) / 2.0;
                all.add(base, x, 0.0);
                all
            }
            Term::Boxed(body) => {
                let body = self.row(body, size);
                let gap = size * 0.2;
                let (w, top, bottom) = (body.width + 2.0 * gap, -(body.ascent + gap), body.descent + gap);
                let mut all = MathBox::default();
                all.add(body, gap, 0.0);
                all.line(&[(0.0, top), (w, top), (w, bottom), (0.0, bottom), (0.0, top)], size * 0.05);
                (all.width, all.ascent, all.descent) = (w, -top, bottom);
                all
            }
        }
    }

    /// Letters lean, digits and signs stand, and operators have room around them.
    fn text(&mut self, text: &str, look: Look, size: f32, first: bool) -> MathBox {
        let mut all = MathBox::default();
        let upright = self.fonts.font("Cambria Math", look.bold, false);
        let leaning = self.fonts.font("Cambria", look.bold, true);
        let mut run = String::new();
        let mut run_font = upright;
        for c in text.chars() {
            let font = if c.is_alphabetic() && !look.upright && !is_styled(c) { leaning } else { upright };
            let room = if look.normal { 0.0 } else { room_around(c) * size };
            let binary = matches!(c, '+' | '-' | '−' | '±' | '∓');
            // A sign at the start belongs to the number behind it.
            let room = if binary && first && all.width == 0.0 && run.is_empty() { 0.0 } else { room };
            if font != run_font || room > 0.0 {
                let done = self.run(&std::mem::take(&mut run), run_font, size);
                all.append(done);
            }
            run_font = font;
            let c = if c == '-' && !look.normal { '−' } else { c };
            if room > 0.0 {
                all.width += room;
                let sign = self.run(c.encode_utf8(&mut [0; 4]), font, size);
                all.append(sign);
                all.width += room;
            } else {
                run.push(c);
            }
        }
        let done = self.run(&run, run_font, size);
        all.append(done);
        all
    }

    fn run(&mut self, text: &str, font: FontId, size: f32) -> MathBox {
        if text.is_empty() {
            return MathBox::default();
        }
        let width = self.fonts.text_width(font, size, text);
        let part = Part::Text { x: 0.0, y: 0.0, text: text.into(), font, size, width, stretch: (1.0, 1.0) };
        MathBox { width, ascent: size * 0.75, descent: size * 0.22, parts: vec![part] }
    }

    fn sign(&mut self, sign: char, size: f32) -> MathBox {
        let font = self.fonts.font("Cambria Math", false, false);
        self.run(sign.encode_utf8(&mut [0; 4]), font, size)
    }

    fn fraction(&mut self, above: &[Term], below: &[Term], kind: FractionKind, size: f32) -> MathBox {
        let inner = if self.display { size } else { self.small(size) };
        // Only the outermost fraction of an equation has the full size.
        let display = std::mem::replace(&mut self.display, false);
        let (above, below) = (self.row(above, inner), self.row(below, inner));
        self.display = display;
        let (gap, bar) = (size * 0.14, size * 0.05);
        let width = above.width.max(below.width) + size * 0.2;
        let axis = size * AXIS;
        let mut all = MathBox { width, ..MathBox::default() };
        let x = (width - above.width) / 2.0;
        let y = -(axis + gap + above.descent);
        all.add(above, x, y);
        let x = (width - below.width) / 2.0;
        let y = -axis + gap + below.ascent;
        all.add(below, x, y);
        if kind == FractionKind::Bar {
            all.line(&[(size * 0.04, -axis), (width - size * 0.04, -axis)], bar);
        }
        all.width = width + size * 0.08;
        all
    }

    /// Raised and lowered text beside something as high as `base`.
    fn scripts(&mut self, base: &MathBox, sub: &[Term], sup: &[Term], size: f32) -> MathBox {
        let small = self.small(size);
        let mut all = MathBox::default();
        if !sup.is_empty() {
            let sup = self.row(sup, small);
            let y = -(base.ascent - small * 0.35).max(size * 0.36);
            all.add(sup, size * 0.03, y);
        }
        if !sub.is_empty() {
            let sub = self.row(sub, small);
            let y = (base.descent - small * 0.05).max(size * 0.18);
            all.add(sub, size * 0.03, y);
        }
        all
    }

    fn root(&mut self, degree: &[Term], body: &[Term], size: f32) -> MathBox {
        let body = self.row(body, size);
        let (gap, line) = (size * 0.12, size * 0.05);
        let (top, bottom) = (-(body.ascent + gap), body.descent);
        let mut all = MathBox::default();
        if !degree.is_empty() {
            let degree = self.row(degree, size * 0.55);
            let y = bottom - (bottom - top) * 0.5;
            all.add(degree, 0.0, y - size * 0.1);
            all.width -= size * 0.15;
        }
        let x = all.width.max(0.0);
        let hook = size * 0.5;
        let middle = bottom - (bottom - top) * 0.45;
        let right = x + hook + body.width + size * 0.08;
        all.line(&[(x + hook * 0.15, middle + size * 0.04), (x + hook * 0.35, middle)], line);
        all.line(&[(x + hook * 0.35, middle), (x + hook * 0.65, bottom)], line * 1.8);
        all.line(&[(x + hook * 0.65, bottom), (x + hook, top), (right, top)], line);
        all.add(body, x + hook + size * 0.04, 0.0);
        all.width = right + size * 0.04;
        all.ascent = all.ascent.max(line - top);
        all
    }

    fn big(&mut self, sign: char, below: &[Term], above: &[Term], body: &[Term], stacked: bool, size: f32) -> MathBox {
        let body = self.row(body, size);
        let integral = ('∫'..='∳').contains(&sign);
        let scale = if self.display { 1.5 } else { 1.15 };
        let mut big = self.sign(sign, size * scale);
        // The sign stands in the middle of the line.
        let shift = size * (scale - 1.0) * AXIS;
        big.parts = big.parts.into_iter().map(|part| part.moved(0.0, shift)).collect();
        big.ascent -= shift;
        big.descent += shift;
        let mut all = MathBox::default();
        if stacked {
            let small = self.small(size);
            let (low, high) = (self.row(below, small), self.row(above, small));
            let width = [&big, &low, &high].iter().fold(0.0f32, |w, b| w.max(b.width));
            let (top, bottom, gap) = (big.ascent, big.descent, size * 0.08);
            all.width = width;
            if !above.is_empty() {
                let (x, y) = ((width - high.width) / 2.0, -(top + gap + high.descent));
                all.add(high, x, y);
            }
            if !below.is_empty() {
                let (x, y) = ((width - low.width) / 2.0, bottom + gap + low.ascent);
                all.add(low, x, y);
            }
            let x = (width - big.width) / 2.0;
            all.add(big, x, 0.0);
        } else {
            let scripts = self.scripts(&big, below, above, size);
            all.append(big);
            if integral {
                all.width -= size * 0.05;
            }
            all.append(scripts);
        }
        all.width += size * 0.15;
        all.append(body);
        all
    }

    fn fence(&mut self, open: Option<char>, between: Option<char>, close: Option<char>, items: &[Vec<Term>], size: f32) -> MathBox {
        let items: Vec<MathBox> = items.iter().map(|item| self.row(item, size)).collect();
        let axis = size * AXIS;
        let half = items.iter().fold(size * 0.48, |h, b| h.max(b.ascent - axis).max(b.descent + axis));
        let mut all = MathBox::default();
        let bracket = |sign: Option<char>, setter: &mut Self, all: &mut MathBox| {
            if let Some(sign) = sign {
                let sign = setter.stretched(sign, half, size);
                all.append(sign);
            }
        };
        bracket(open, self, &mut all);
        for (i, item) in items.into_iter().enumerate() {
            if i > 0 {
                bracket(between, self, &mut all);
            }
            all.append(item);
        }
        bracket(close, self, &mut all);
        all
    }

    /// A bracket that reaches `half` above and below the middle of the line.
    fn stretched(&mut self, sign: char, half: f32, size: f32) -> MathBox {
        let mut plain = self.sign(sign, size);
        let scale = 2.0 * half / (size * BRACKET);
        if scale < 1.15 {
            return plain;
        }
        let axis = size * AXIS;
        if let Some(Part::Text { y, stretch, .. }) = plain.parts.first_mut() {
            stretch.1 = scale;
            *y = axis * (scale - 1.0);
        }
        (plain.ascent, plain.descent) = (half + axis, half - axis);
        plain
    }

    fn grid(&mut self, rows: &[Vec<Vec<Term>>], aligned: bool, size: f32) -> MathBox {
        let rows: Vec<Vec<MathBox>> =
            rows.iter().take(1000).map(|row| row.iter().take(200).map(|cell| self.row(cell, size)).collect()).collect();
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<f32> =
            (0..columns).map(|c| rows.iter().filter_map(|row| row.get(c)).fold(0.0f32, |w, b| w.max(b.width))).collect();
        let (gap_x, gap_y) = (size * 0.9, size * 0.3);
        let height = |row: &[MathBox]| {
            row.iter().fold((size * 0.7, size * 0.2), |(a, d), b| (b.ascent.max(a), b.descent.max(d)))
        };
        let total = rows.iter().map(|row| height(row)).fold(0.0, |sum, (a, d)| sum + a + d + gap_y) - gap_y;
        let mut y = -size * AXIS - total / 2.0;
        let mut all = MathBox::default();
        for row in rows {
            let (above, below) = height(&row);
            let mut x = 0.0;
            for (cell, width) in row.into_iter().zip(&widths) {
                let indent = if aligned { 0.0 } else { (width - cell.width) / 2.0 };
                all.add(cell, x + indent, y + above);
                x += width + gap_x;
            }
            y += above + below + gap_y;
        }
        all
    }

    fn accent(&mut self, base: MathBox, sign: char, above: bool, stretched: bool, size: f32) -> MathBox {
        let line = size * 0.05;
        let width = base.width;
        let y = if above { -(base.ascent + size * 0.02) } else { base.descent + size * 0.05 };
        let middle = width / 2.0;
        let up = if above { -1.0 } else { 1.0 };
        let mut all = base;
        let reach = (width / 2.0).min(size * 0.22);
        let step = size * 0.12;
        match sign {
            '\u{302}' | '\u{2c6}' | '^' => {
                all.line(&[(middle - reach, y), (middle, y - step), (middle + reach, y)], line);
            }
            '\u{30c}' => all.line(&[(middle - reach, y - step), (middle, y), (middle + reach, y - step)], line),
            '\u{303}' | '~' => {
                let wave = [(-1.0, 0.0), (-0.5, -1.0), (0.0, -0.5), (0.5, 0.0), (1.0, -1.0)];
                let points: Vec<_> = wave.iter().map(|(dx, dy)| (middle + dx * reach, y + dy * step * 0.7)).collect();
                all.line(&points, line);
            }
            '\u{20d7}' | '→' => {
                all.line(&[(0.0, y), (width, y)], line);
                all.line(&[(width - step, y - step * 0.6), (width, y), (width - step, y + step * 0.6)], line);
            }
            '\u{307}' | '\u{308}' | '\u{20db}' => {
                let dots: &[f32] = match sign {
                    '\u{307}' => &[0.0],
                    '\u{308}' => &[-0.1, 0.1],
                    _ => &[-0.18, 0.0, 0.18],
                };
                for dot in dots {
                    let x = middle + dot * size;
                    all.line(&[(x - line, y - step * 0.4), (x + line, y - step * 0.4)], line * 2.0);
                }
            }
            '⏞' | '⏟' | '⏜' | '⏝' => {
                let deep = y + up * size * 0.22;
                let half = y + up * size * 0.11;
                let round = (size * 0.12).min(width / 4.0);
                let shape = [
                    (0.0, y),
                    (round, half),
                    (middle - round, half),
                    (middle, deep),
                    (middle + round, half),
                    (width - round, half),
                    (width, y),
                ];
                all.line(&shape, line);
            }
            _ if stretched || matches!(sign, '\u{304}' | '\u{305}') => all.line(&[(0.0, y), (width, y)], line),
            _ => {
                let sign = self.sign(sign, size * 0.8);
                let x = (width - sign.width) / 2.0;
                let y = if above { y - size * 0.1 } else { y + size * 0.6 };
                all.add(sign, x, y);
            }
        }
        if above {
            all.ascent += size * 0.25;
        } else {
            all.descent += size * 0.3;
        }
        all.width = width.max(all.width);
        all
    }
}

/// Letters that have their style in Unicode already.
fn is_styled(c: char) -> bool {
    matches!(u32::from(c), 0x1d400..=0x1d7ff | 0x2100..=0x214f | 0x590..=0x8ff | 0x2e80..)
}

/// Space on both sides of an operator, in em.
fn room_around(c: char) -> f32 {
    match c {
        '+' | '-' | '−' | '±' | '∓' | '×' | '÷' | '⋅' | '∙' | '∗' | '∘' | '∩' | '∪' | '∧' | '∨' | '⊕' | '⊗' => 0.2,
        '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '≡' | '≅' | '∼' | '∈' | '∉' | '⊂' | '⊆' | '→' | '⇒' | '⇔' | '↔'
        | '∝' | '≪' | '≫' | '≔' => 0.28,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_text::FixedWidths;

    fn text(text: &str) -> Vec<Term> {
        vec![Term::Text { text: text.into(), look: Look::default() }]
    }

    fn lay(content: Vec<Term>, display: bool) -> MathBox {
        lay_out(&Math { content, display }, 10.0, &mut Fonts::new(Box::new(FixedWidths)))
    }

    #[test]
    fn a_fraction_is_higher_than_its_text() {
        let plain = lay(text("a"), true);
        let fraction = || vec![Term::Fraction { above: text("a+b"), below: text("c"), kind: FractionKind::Bar }];
        let large = lay(fraction(), true);
        assert!(large.height() > 2.0 * plain.height());
        assert!(lay(fraction(), false).height() < large.height());
        assert!(large.parts.iter().any(|part| matches!(part, Part::Line { .. })));
    }

    #[test]
    fn scripts_stand_above_and_below() {
        let all = lay(vec![Term::Script { base: text("x"), sub: text("i"), sup: text("2"), in_front: false }], false);
        let ys: Vec<f32> = all.parts.iter().map(|p| if let Part::Text { y, .. } = p { *y } else { 0.0 }).collect();
        assert!(ys[0] == 0.0 && ys[1] < 0.0 && ys[2] > 0.0, "{ys:?}");
    }

    #[test]
    fn brackets_grow() {
        let tall = Term::Fraction { above: text("a"), below: text("b"), kind: FractionKind::Bar };
        let fence = |items| vec![Term::Fence { open: Some('('), between: Some('|'), close: None, items }];
        let stretch = |math: &MathBox| match &math.parts[0] {
            Part::Text { stretch, .. } => stretch.1,
            _ => 0.0,
        };
        assert_eq!(stretch(&lay(fence(vec![text("a")]), true)), 1.0);
        assert!(stretch(&lay(fence(vec![vec![tall], text("c")]), true)) > 1.8);
    }

    #[test]
    fn every_term_has_a_size() {
        let terms = vec![
            Term::Root { degree: text("3"), body: text("x") },
            Term::Big { sign: '∑', below: text("i=0"), above: text("n"), body: text("i"), stacked: true },
            Term::Big { sign: '∫', below: text("0"), above: Vec::new(), body: text("x"), stacked: false },
            Term::Grid { rows: vec![vec![text("a"), text("b")], vec![text("c")]], aligned: false },
            Term::Limit { base: text("lim"), limit: text("x→0"), above: false },
            Term::Boxed(text("y")),
            Term::Accent { base: text("z"), sign: '⏟', above: false, stretched: true },
            Term::Grid { rows: Vec::new(), aligned: true },
        ];
        for term in terms {
            let shown = format!("{term:?}");
            let all = lay(vec![term], true);
            assert!(all.width.is_finite() && all.height().is_finite() && all.height() < 100.0, "{shown}");
        }
    }
}
