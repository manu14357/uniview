//! Turns the outlines of faces into the edges of a body.

const NONE: u32 = u32::MAX;

/// One side of a triangle that bounds its face: two vertices and the number
/// of the face.
pub type Side = ([u32; 2], u32);

/// Joins the outlines of the faces of a body into lines, each drawn once.
pub fn edges(positions: &[[f64; 3]], sides: &[Side]) -> Vec<Vec<[f64; 3]>> {
    let mut points = Points::new(sides.len() * 2);
    // Faces do not share vertices, so equal places get one number.
    let mut number = vec![NONE; positions.len()];
    let mut point = |i: u32| {
        let number = &mut number[i as usize];
        if *number == NONE {
            *number = points.number(positions[i as usize]);
        }
        *number
    };
    let mut sides: Vec<Side> = sides
        .iter()
        .map(|([a, b], face)| (point(*a), point(*b), *face))
        .filter(|(a, b, _)| a != b)
        .map(|(a, b, face)| ([a.min(b), a.max(b)], face))
        .collect();
    let points = points.places;
    sides.sort_unstable();
    let mut lines = Vec::new();
    let mut neighbours = vec![[NONE; 2]; points.len()];
    for same in sides.chunk_by(|a, b| a.0 == b.0) {
        // Twice in one face is its seam, where a cylinder closes.
        if same.windows(2).any(|pair| pair[0] == pair[1]) {
            continue;
        }
        let [a, b] = same[0].0;
        let free = |p: u32| neighbours[p as usize].iter().position(|n| *n == NONE);
        if let (Some(i), Some(k)) = (free(a), free(b)) {
            neighbours[a as usize][i] = b;
            neighbours[b as usize][k] = a;
        } else {
            lines.push(vec![points[a as usize], points[b as usize]]);
        }
    }

    // Open lines start at an end; what is left after them are rings.
    let ends = |p: &u32| neighbours[*p as usize][1] == NONE;
    let starts: Vec<u32> = (0..points.len() as u32).filter(ends).chain(0..points.len() as u32).collect();
    for start in starts {
        let mut line = vec![points[start as usize]];
        let mut at = start;
        while let Some(next) = neighbours[at as usize].iter().copied().find(|n| *n != NONE) {
            for (from, to) in [(at, next), (next, at)] {
                if let Some(side) = neighbours[from as usize].iter_mut().find(|n| **n == to) {
                    *side = NONE;
                }
            }
            line.push(points[next as usize]);
            at = next;
        }
        if line.len() > 1 {
            lines.push(line);
        }
    }
    lines
}

/// Numbers different places: a hash table of indices into `places`.
struct Points {
    places: Vec<[f64; 3]>,
    table: Vec<u32>,
}

impl Points {
    fn new(largest: usize) -> Self {
        Self { places: Vec::new(), table: vec![NONE; (largest * 2).next_power_of_two()] }
    }

    fn number(&mut self, place: [f64; 3]) -> u32 {
        let mix = |hash: u64, c: &f64| (hash.rotate_left(5) ^ (c + 0.0).to_bits()).wrapping_mul(0x517c_c1b7_2722_0a95);
        let mut slot = (place.iter().fold(0, mix) >> 32) as usize;
        loop {
            slot &= self.table.len() - 1;
            match self.table[slot] {
                NONE => {
                    self.table[slot] = self.places.len() as u32;
                    self.places.push(place);
                    return self.table[slot];
                }
                number if self.places[number as usize] == place => return number,
                _ => slot += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_shared_edge_once_and_no_seam() {
        // A strip of two squares as two faces, the second with a seam.
        let positions: Vec<[f64; 3]> =
            [[0, 0], [1, 0], [1, 1], [0, 1], [1, 0], [2, 0], [2, 1], [1, 1], [5, 5], [6, 6], [5, 5], [6, 6]]
                .map(|[x, y]: [i32; 2]| [f64::from(x), f64::from(y), 0.0])
                .to_vec();
        let ring = |base: u32, face: u32| (0..4).map(move |i| ([base + i, base + (i + 1) % 4], face));
        let mut sides: Vec<Side> = ring(0, 0).chain(ring(4, 1)).collect();
        sides.extend([([8, 9], 1), ([11, 10], 1)]);
        let lines = edges(&positions, &sides);
        assert_eq!(lines.iter().map(|line| line.len() - 1).sum::<usize>(), 7);
        assert!(lines.iter().flatten().all(|p| p[0] < 3.0), "{lines:?}");
    }
}
