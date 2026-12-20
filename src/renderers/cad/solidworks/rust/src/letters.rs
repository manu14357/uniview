//! Letters of single strokes, for the fonts of CAD programs that a browser
//! does not have.

use std::collections::HashMap;

/// The letters as text; what it looks like is written at its start.
pub const SOURCE: &str = include_str!("letters.txt");

/// The height of a capital letter, and the space after every letter.
pub const CAPITAL: f64 = 6.0;
pub const SPACE: f64 = 2.0;
/// The width of a blank.
const BLANK: f64 = 4.0;
/// How much of the lines at a corner its curve takes, and its steps.
const ROUNDING: f64 = 0.45;
const STEPS: usize = 4;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Letter {
    pub width: f64,
    pub strokes: Vec<Vec<[f64; 2]>>,
}

/// One look of the letters.
pub struct Letters {
    letters: HashMap<char, Letter>,
}

impl Letters {
    /// The angular letters of `txt` and its like.
    pub fn angular() -> Self {
        let letters = lines().filter(|line| !line.1).filter_map(|(letter, _, rest)| Some((letter, read(rest)?)));
        Self { letters: letters.collect() }
    }

    /// The letters of `romans`, `simplex` and their like.
    pub fn round() -> Self {
        let mut letters = Self::angular().letters;
        letters.extend(lines().filter(|line| line.1).filter_map(|(letter, _, rest)| Some((letter, read(rest)?))));
        for letter in letters.values_mut() {
            letter.strokes.iter_mut().for_each(|stroke| *stroke = rounded(stroke));
        }
        Self { letters }
    }

    /// `None` for what this font does not have.
    pub fn get(&self, letter: char) -> Option<Letter> {
        let plain = match letter {
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
            '\u{201c}' | '\u{201d}' | '\u{2033}' => '"',
            '\u{2300}' | '\u{2205}' => 'Ø',
            '\u{3bc}' => 'µ',
            '\u{2126}' => 'Ω',
            '\u{2206}' => 'Δ',
            'º' | '\u{2da}' => '°',
            space if space.is_whitespace() || space.is_control() => return Some(Letter { width: BLANK, strokes: Vec::new() }),
            other => other,
        };
        self.letters.get(&plain).cloned()
    }
}

/// Each letter, whether this is its round shape, and the rest of the line.
fn lines() -> impl Iterator<Item = (char, bool, &'static str)> {
    SOURCE.lines().skip_while(|line| line.starts_with("# ") || *line == "#").filter_map(|line| {
        let (name, rest) = line.split_once(' ')?;
        let mut name = name.chars();
        Some((name.next()?, name.next() == Some('~'), rest))
    })
}

fn read(line: &str) -> Option<Letter> {
    let (width, strokes) = line.split_once(' ')?;
    Some(Letter { width: width.parse().ok()?, strokes: lines_of(strokes) })
}

/// Points such as `0,0 4,6; 0,6 4,0`.
pub fn lines_of(strokes: &str) -> Vec<Vec<[f64; 2]>> {
    let point = |text: &str| text.split_once(',').and_then(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?]));
    strokes.split(';').map(|stroke| stroke.split_whitespace().filter_map(point).collect()).collect()
}

/// The stroke with curves at its blunt corners.
fn rounded(stroke: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let closed = stroke.len() > 3 && stroke.first() == stroke.last();
    let count = if closed { stroke.len() - 1 } else { stroke.len() };
    let mut out = Vec::with_capacity(stroke.len() * STEPS);
    for (i, &corner) in stroke[..count].iter().enumerate() {
        if !closed && (i == 0 || i + 1 == count) {
            out.push(corner);
            continue;
        }
        let (before, after) = (stroke[(i + count - 1) % count], stroke[(i + 1) % count]);
        let (a, b) = ([corner[0] - before[0], corner[1] - before[1]], [after[0] - corner[0], after[1] - corner[1]]);
        let turn = (a[0] * b[0] + a[1] * b[1]) / (a[0].hypot(a[1]) * b[0].hypot(b[1]));
        // Only turns of about 45 degrees and less.
        if turn < 0.6 {
            out.push(corner);
            continue;
        }
        for step in 0..=STEPS {
            let t = step as f64 / STEPS as f64;
            let (from, to) = (ROUNDING * (1.0 - t) * (1.0 - t), ROUNDING * t * t);
            out.push([0, 1].map(|k| corner[k] - a[k] * from + b[k] * to));
        }
    }
    if closed {
        out.push(out[0]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_every_letter_of_a_keyboard() {
        for letters in [Letters::angular(), Letters::round()] {
            for letter in ('!'..='~').chain("°±×Ø–“".chars()) {
                let shape = letters.get(letter).unwrap_or_else(|| panic!("no {letter}"));
                assert!(shape.strokes.iter().all(|stroke| stroke.len() > 1), "{letter}");
                for [x, y] in shape.strokes.iter().flatten() {
                    assert!((0.0..=shape.width).contains(x) && (-2.0..=7.0).contains(y), "{letter}: {x},{y}");
                }
            }
            assert_eq!(letters.get(' ').map(|blank| blank.strokes.len()), Some(0));
            assert_eq!(letters.get('漢'), None);
        }
    }

    #[test]
    fn rounds_only_blunt_corners() {
        let (angular, round) = (Letters::angular(), Letters::round());
        assert_eq!(angular.get('L'), round.get('L'));
        let points = |letters: &Letters| letters.get('C').unwrap().strokes[0].len();
        assert!(points(&round) > 2 * points(&angular));
        let ring = &round.get('O').unwrap().strokes[0];
        assert_eq!(ring.first(), ring.last());
    }
}
