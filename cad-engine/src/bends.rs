//! Which segments are chords of a curve, and how far the curve turns over them.
//!
//! The compiler hands out curves as chords. With the turn of each chord the
//! viewer draws the arc itself, round at every zoom.

use caddyrust::types::Vector3;

/// The largest turn a bend can hold, in radians.
const FULL: f64 = 0.5;
/// Turns of neighbouring chords of a curve, as tangents: 0.001 to 0.3 radians.
const SMOOTH: std::ops::Range<f64> = 0.001..0.309_336;

/// A chord: its direction and its squared length.
#[derive(Clone, Copy)]
struct Chord {
    x: f64,
    y: f64,
    squared: f64,
}

impl Chord {
    fn between(a: &Vector3, b: &Vector3) -> Self {
        let (x, y) = (b.x - a.x, b.y - a.y);
        Chord { x, y, squared: x * x + y * y }
    }
}

/// Tangent of the turn from one chord to the next, or infinity for a turn of a
/// quarter and more. A point that repeats is no turn.
fn tangent(a: Chord, b: Chord) -> f64 {
    let along = a.x * b.x + a.y * b.y;
    if along > 0.0 {
        (a.x * b.y - a.y * b.x) / along
    } else if a.squared == 0.0 || b.squared == 0.0 {
        0.0
    } else {
        f64::INFINITY
    }
}

/// The arc tangent within [`SMOOTH`]. This runs for every point of a drawing,
/// and the general function is slow in WebAssembly.
fn small_angle(tangent: f64) -> f64 {
    let square = tangent * tangent;
    tangent * (1.0 - square * (1.0 / 3.0 - square * (0.2 - square * (1.0 / 7.0 - square / 9.0))))
}

/// Whether two turns belong to the same arc.
fn same(a: f64, b: f64) -> bool {
    a != 0.0 && b != 0.0 && (a - b).abs() <= 0.05 * a.abs()
}

/// A turn as it is stored.
fn stored(turn: f64) -> i16 {
    ((turn / FULL).clamp(-1.0, 1.0) * f64::from(i16::MAX)) as i16
}

/// Scratch space, so that strokes do not allocate.
#[derive(Default)]
pub struct Bends {
    turns: Vec<f64>,
    bends: Vec<i16>,
}

impl Bends {
    /// The turn over each segment of a stroke as a share of 0.5 radians, left
    /// positive, 0 for a straight one. Empty when all are straight.
    ///
    /// Chords of equal length with equal turns between them are an arc,
    /// wherever they come from. Other smooth strokes only count as curves when
    /// `is_curve` says so.
    pub fn of(&mut self, points: &[Vector3], closed: bool, is_curve: impl FnOnce() -> bool) -> &[i16] {
        self.bends.clear();
        let count = if closed { points.len() } else { points.len() - 1 };
        if count < 3 {
            return &self.bends;
        }
        let chord = |i: usize| {
            Chord::between(&points[i], points.get(i + 1).unwrap_or(&points[0]))
        };
        // turns[i] is at the start of chord i; 0 where there is no curve.
        let (mut smooth, mut even) = (true, false);
        let mut add = |a: Chord, b: Chord| {
            let tangent = tangent(a, b);
            let size = tangent.abs();
            if size < SMOOTH.start {
                return 0.0;
            }
            if size >= SMOOTH.end {
                smooth = false;
                return 0.0;
            }
            if (a.squared - b.squared).abs() > 0.04 * a.squared.max(b.squared) {
                return 0.0;
            }
            even = true;
            small_angle(tangent)
        };
        let mut previous = chord(0);
        self.turns.clear();
        self.turns.push(if closed { add(chord(count - 1), previous) } else { 0.0 });
        self.turns.extend(points[1..].windows(2).map(|pair| {
            let next = Chord::between(&pair[0], &pair[1]);
            let turn = add(previous, next);
            previous = next;
            turn
        }));
        if closed {
            self.turns.push(add(previous, chord(count - 1)));
        }
        let round = even && self.arcs(closed);
        if !round && smooth && count >= 8 && is_curve() {
            self.curve(count, closed, chord);
        }
        &self.bends
    }

    /// Fill in the bends of the arcs in a stroke. True when it is all arcs.
    fn arcs(&mut self, closed: bool) -> bool {
        // A turn counts when the next or the previous one is the same; a chord
        // between two such turns takes their mean.
        let turns = &self.turns;
        let count = turns.len();
        let around = |i: usize| if closed { turns[i % count] } else { 0.0 };
        let (mut start, mut end) = (turns[0], turns[1]);
        let mut before = same(around(count - 1), start);
        let mut here = same(start, end);
        let (mut any, mut all) = (false, true);
        self.bends.extend((0..count).map(|i| {
            let next = if i + 2 < count { turns[i + 2] } else { around(i + 2) };
            let after = same(end, next);
            let bend = match (here, before, after) {
                (true, ..) => (start + end) * 0.5,
                (_, true, true) | (_, false, false) => 0.0,
                (_, true, _) => start,
                _ => end,
            };
            (start, end, before, here) = (end, next, here, after);
            any |= bend != 0.0;
            all &= bend != 0.0;
            stored(bend)
        }));
        if !any {
            self.bends.clear();
        }
        any && all
    }

    /// Bends of chords of unequal length, of an ellipse or a spline: each takes
    /// its share of the turns at its ends.
    fn curve(&mut self, count: usize, closed: bool, chord: impl Fn(usize) -> Chord) {
        self.bends.clear();
        // The turn between two chords, per length; unknown beside a repeated point.
        let turn = |a: Chord, b: Chord| {
            (a.squared > 0.0 && b.squared > 0.0)
                .then(|| small_angle(tangent(a, b)) * 2.0 / (a.squared.sqrt() + b.squared.sqrt()))
        };
        let mut current = chord(0);
        let mut start = if closed { turn(chord(count - 1), current) } else { None };
        self.bends.extend((1..=count).map(|i| {
            let next = if i < count { Some(chord(i)) } else if closed { Some(chord(0)) } else { None };
            let end = next.and_then(|next| turn(current, next));
            let length = current.squared.sqrt();
            let bend = match (start, end) {
                (Some(a), Some(b)) => (a + b) * 0.5,
                (a, b) => a.or(b).unwrap_or(0.0),
            };
            start = end;
            current = next.unwrap_or(current);
            stored(bend * length)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arc(from: f64, to: f64, steps: usize, (a, b): (f64, f64)) -> Vec<Vector3> {
        (0..=steps)
            .map(|i| (from + (to - from) * i as f64 / steps as f64).to_radians())
            .map(|angle| Vector3::new(a * angle.cos(), b * angle.sin(), 0.0))
            .collect()
    }

    fn turns(points: &[Vector3], closed: bool, is_curve: bool) -> Vec<f64> {
        let mut bends = Bends::default();
        let bends = bends.of(points, closed, || is_curve);
        bends.iter().map(|&b| (f64::from(b) / f64::from(i16::MAX) * FULL).to_degrees()).collect()
    }

    #[test]
    fn chords_of_a_circle_turn_by_their_angle() {
        let mut circle = arc(0.0, 360.0, 36, (5.0, 5.0));
        assert!(turns(&circle, false, false).iter().all(|turn| (turn - 10.0).abs() < 0.01));
        circle.pop();
        let closed = turns(&circle, true, false);
        assert!(closed.len() == 36 && closed.iter().all(|turn| (turn - 10.0).abs() < 0.01));
        let clockwise = turns(&arc(90.0, 0.0, 9, (2.0, 2.0)), false, false);
        assert!(clockwise.iter().all(|turn| (turn + 10.0).abs() < 0.01));
    }

    #[test]
    fn straight_sides_stay_straight() {
        let square = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, y)| Vector3::new(x, y, 0.0));
        assert!(turns(&square, true, true).is_empty());
        // A slot: the arcs at its ends are round, its sides are not.
        let mut slot = arc(-90.0, 90.0, 18, (1.0, 1.0));
        slot.extend(arc(90.0, 270.0, 18, (1.0, 1.0)).iter().map(|p| Vector3::new(p.x - 4.0, p.y, 0.0)));
        let bends = turns(&slot, true, false);
        assert_eq!(bends.iter().filter(|turn| **turn == 0.0).count(), 2, "{bends:?}");
        // A traced outline that bends a little is not a curve.
        let outline: Vec<_> = (0..20).map(|i| Vector3::new(i as f64 * (1.0 + 0.1 * (i % 3) as f64), (i as f64 * 0.3).sin(), 0.0)).collect();
        assert!(turns(&outline, false, false).is_empty());
    }

    #[test]
    fn a_point_that_repeats_does_not_break_a_curve() {
        let mut curve = arc(0.0, 180.0, 36, (2.0, 1.0));
        curve.insert(10, curve[10]);
        let total: f64 = turns(&curve, false, true).iter().sum();
        assert!((total - 180.0).abs() < 1.0, "{total}");
    }

    #[test]
    fn an_ellipse_turns_once_around() {
        let mut ellipse = arc(0.0, 360.0, 72, (2.0, 1.0));
        ellipse.pop();
        let total: f64 = turns(&ellipse, true, true).iter().sum();
        assert!((total - 360.0).abs() < 5.0, "{total}");
    }
}
