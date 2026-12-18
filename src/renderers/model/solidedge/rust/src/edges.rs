//! Finds the edges of a model in the triangles of its faces.

/// Places closer than this are the same, in metres.
const GRID: f64 = 1e-8;
/// A line goes on over a point when it turns by less than 40 degrees there.
const SMOOTH: f64 = 0.766;

/// Gives vertices at the same place the same number.
pub struct Weld {
    /// The number of every vertex.
    points: Vec<u32>,
    /// The place of every number, and a vertex there.
    places: Vec<([i64; 3], u32)>,
    /// A table of numbers by place.
    slots: Vec<u32>,
}

const FREE: u32 = u32::MAX;

impl Weld {
    pub fn new(count: usize) -> Self {
        let slots = vec![FREE; (count * 2).next_power_of_two()];
        Self { points: Vec::with_capacity(count), places: Vec::new(), slots }
    }

    pub fn add(&mut self, p: [f64; 3]) {
        let key = p.map(|c| (c / GRID).round() as i64);
        let mut hash = 0u64;
        for part in key {
            hash = (hash ^ part as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            hash ^= hash >> 32;
        }
        let mask = self.slots.len() - 1;
        let mut slot = hash as usize & mask;
        let point = loop {
            match self.slots[slot] {
                FREE => {
                    self.slots[slot] = self.places.len() as u32;
                    self.places.push((key, self.points.len() as u32));
                    break self.slots[slot];
                }
                point if self.places[point as usize].0 == key => break point,
                _ => slot = (slot + 1) & mask,
            }
        };
        self.points.push(point);
    }

    /// Counts a vertex that is not a place.
    pub fn skip(&mut self) {
        self.points.push(FREE);
    }

    pub fn is_skipped(&self, vertex: usize) -> bool {
        self.points[vertex] == FREE
    }

    pub fn point(&self, vertex: usize) -> u32 {
        self.points[vertex]
    }
}

/// The sides of triangles that no other triangle of the same face shares.
#[derive(Default)]
pub struct Edges {
    /// Both points of a side in one number, the lower one first.
    sides: Vec<u64>,
    /// Where the face begins that is being read.
    face: usize,
}

impl Edges {
    pub fn add(&mut self, a: u32, b: u32) {
        self.sides.push(u64::from(a.min(b)) << 32 | u64::from(a.max(b)));
    }

    pub fn end_face(&mut self) {
        let sides = &mut self.sides[self.face..];
        sides.sort_unstable();
        let mut kept = 0;
        let mut at = 0;
        while at < sides.len() {
            let same = sides[at..].iter().take_while(|side| **side == sides[at]).count();
            if same % 2 == 1 {
                sides[kept] = sides[at];
                kept += 1;
            }
            at += same;
        }
        self.sides.truncate(self.face + kept);
        self.face = self.sides.len();
    }

    /// The edges as lines that are as long as possible.
    pub fn lines(mut self, weld: &Weld, positions: &[[f64; 3]]) -> Vec<Vec<[f64; 3]>> {
        // Faces that meet have the same sides there.
        self.sides.sort_unstable();
        self.sides.dedup();
        let ends = |side: u64| [(side >> 32) as u32, side as u32];
        // The first two sides at every point, and how many there are.
        let mut around = vec![([FREE; 2], 0u32); weld.places.len()];
        for (index, side) in self.sides.iter().enumerate() {
            for end in ends(*side) {
                let (first, count) = &mut around[end as usize];
                if let Some(free) = first.get_mut(*count as usize) {
                    *free = index as u32;
                }
                *count += 1;
            }
        }
        let place = |point: u32| positions[weld.places[point as usize].1 as usize];
        let other = |side: u32, end: u32| {
            let [a, b] = ends(self.sides[side as usize]);
            if a == end { b } else { a }
        };
        // The side after `side` at a point where the line goes on smoothly.
        let next = |side: u32, at: u32| {
            let ([a, b], 2) = around[at as usize] else { return None };
            let next = if a == side { b } else { a };
            let [p, q, r] = [other(side, at), at, other(next, at)].map(place);
            let (d, e) = ([0, 1, 2].map(|k| q[k] - p[k]), [0, 1, 2].map(|k| r[k] - q[k]));
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            (dot(d, e) > SMOOTH * (dot(d, d) * dot(e, e)).sqrt()).then_some(next)
        };
        let mut is_used = vec![false; self.sides.len()];
        let mut lines = Vec::new();
        for start in 0..self.sides.len() as u32 {
            if is_used[start as usize] {
                continue;
            }
            is_used[start as usize] = true;
            let [a, b] = ends(self.sides[start as usize]);
            let mut line = vec![a, b];
            for _ in 0..2 {
                line.reverse();
                let mut side = start;
                let mut at = line[line.len() - 1];
                while let Some(after) = next(side, at).filter(|after| !is_used[*after as usize]) {
                    is_used[after as usize] = true;
                    (side, at) = (after, other(after, at));
                    line.push(at);
                }
            }
            lines.push(line.into_iter().map(place).collect());
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of two triangles next to a triangle, in a plane.
    #[test]
    fn finds_the_border_of_every_face() {
        let places = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [2.0, 0.0, 0.0], [1.0, 1e-12, -0.0]];
        let mut weld = Weld::new(places.len());
        places.iter().for_each(|p| weld.add(*p));
        weld.skip();
        assert!(weld.is_skipped(6) && !weld.is_skipped(5));
        let mut edges = Edges::default();
        for (a, b) in [(0, 1), (1, 2), (2, 0), (0, 2), (2, 3), (3, 0)] {
            edges.add(weld.point(a), weld.point(b));
        }
        edges.end_face();
        for (a, b) in [(5, 4), (4, 2), (2, 5)] {
            edges.add(weld.point(a), weld.point(b));
        }
        edges.end_face();
        let mut lines = edges.lines(&weld, &places);
        lines.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // Three lines meet in (1, 0) and in (1, 1); the corners end lines.
        assert_eq!(lines.len(), 6);
        assert!(lines.iter().all(|line| line.len() == 2));
    }

    #[test]
    fn joins_the_pieces_of_a_circle() {
        let places: Vec<_> = (0..16).map(|i| f64::from(i) * std::f64::consts::TAU / 16.0).map(|a| [a.cos(), a.sin(), 0.0]).collect();
        let mut weld = Weld::new(places.len());
        places.iter().for_each(|p| weld.add(*p));
        let mut edges = Edges::default();
        (0..16).for_each(|i| edges.add(i, (i + 1) % 16));
        edges.end_face();
        let lines = edges.lines(&weld, &places);
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].len(), lines[0][0]), (17, lines[0][16]));
    }
}
