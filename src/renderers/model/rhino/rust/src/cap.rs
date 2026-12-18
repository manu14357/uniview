//! Fills a flat outline that may have holes.

use crate::curve::Point;

/// Tests of a corner against a vertex before the rest is cut without them.
const PATIENCE: usize = 20_000_000;

/// Triangles between the points of all loops, counted one after the other.
/// The first loop is the outline and runs against the clock, the others are
/// holes and run with it.
pub fn triangulate(loops: &[Vec<Point>]) -> Vec<[u32; 3]> {
    let points: Vec<Point> = loops.iter().flatten().copied().collect();
    let mut starts = loops.iter().scan(0u32, |sum, l| {
        let start = *sum;
        *sum += l.len() as u32;
        Some(start..*sum)
    });
    let Some(outline) = starts.next() else { return Vec::new() };
    let mut ring: Vec<u32> = outline.collect();
    let mut holes: Vec<Vec<u32>> = starts.filter(|h| h.len() > 2).map(Iterator::collect).collect();
    let right = |hole: &Vec<u32>| hole.iter().map(|i| points[*i as usize][0]).fold(f64::MIN, f64::max);
    holes.sort_by(|a, b| right(b).total_cmp(&right(a)));
    for hole in holes {
        join(&points, &mut ring, &hole);
    }
    clip(&points, &ring)
}

/// Twice the area of a triangle, positive against the clock.
fn turn(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
}

fn inside(p: Point, [a, b, c]: [Point; 3]) -> bool {
    turn(a, b, p) >= 0.0 && turn(b, c, p) >= 0.0 && turn(c, a, p) >= 0.0
}

/// Ties a hole to the ring around it with a cut, there and back.
fn join(points: &[Point], ring: &mut Vec<u32>, hole: &[u32]) {
    let at = |i: u32| points[i as usize];
    let Some(start) = (0..hole.len()).max_by(|a, b| at(hole[*a])[0].total_cmp(&at(hole[*b])[0])) else { return };
    let from = at(hole[start]);
    // The nearest side of the ring to the right of the hole's last point.
    let mut nearest = f64::INFINITY;
    let mut target = None;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        let (a, b) = (at(ring[i]), at(ring[j]));
        // Inside the ring only sides that run upwards are seen from the left.
        if a[1] <= from[1] && from[1] < b[1] {
            let x = a[0] + (from[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x >= from[0] && x < nearest {
                nearest = x;
                target = Some(if a[0] > b[0] { i } else { j });
            }
        }
    }
    let Some(mut target) = target else { return };
    // Another corner may stand in the way: then the one seen at the flattest
    // angle is in sight for sure.
    let seen = [from, [nearest, from[1]], at(ring[target])];
    let seen = if turn(seen[0], seen[1], seen[2]) < 0.0 { [seen[0], seen[2], seen[1]] } else { seen };
    let slope = |p: Point| (p[1] - from[1]).abs() / (p[0] - from[0]).max(f64::MIN_POSITIVE);
    let mut flattest = slope(at(ring[target]));
    let end = at(ring[target]);
    for (i, corner) in ring.iter().enumerate() {
        let p = at(*corner);
        // After a cut the ring passes a point twice: only one of the two faces here.
        let (before, after) = (at(ring[(i + ring.len() - 1) % ring.len()]), at(ring[(i + 1) % ring.len()]));
        let sides = [turn(before, p, from) > 0.0, turn(p, after, from) > 0.0];
        let faces = if turn(before, p, after) > 0.0 { sides == [true; 2] } else { sides != [false; 2] };
        if p != end && p[0] > from[0] && inside(p, seen) && faces && slope(p) < flattest {
            flattest = slope(p);
            target = i;
        }
    }
    let back = ring[target];
    let cut: Vec<u32> = hole[start..].iter().chain(&hole[..=start]).copied().chain([back]).collect();
    ring.splice(target + 1..target + 1, cut);
}

/// Cuts off corner after corner.
fn clip(points: &[Point], ring: &[u32]) -> Vec<[u32; 3]> {
    let count = ring.len();
    if count < 3 {
        return Vec::new();
    }
    let at = |i: usize| points[ring[i] as usize];
    let mut next: Vec<usize> = (1..count).chain([0]).collect();
    let mut last: Vec<usize> = [count - 1].into_iter().chain(0..count - 1).collect();
    // Only corners that point inwards can lie in another one.
    let mut inward: Vec<usize> = (0..count).filter(|i| turn(at(last[*i]), at(*i), at(next[*i])) <= 0.0).collect();
    let mut gone = vec![false; count];
    let mut triangles = Vec::with_capacity(count);
    let (mut left, mut corner, mut failed, mut tests) = (count, 0, 0, 0);
    while left > 3 {
        let (a, c) = (last[corner], next[corner]);
        let ear = [at(a), at(corner), at(c)];
        let size = turn(ear[0], ear[1], ear[2]);
        let free = || inward.iter().all(|i| gone[*i] || ear.contains(&at(*i)) || !inside(at(*i), ear));
        let stuck = failed > left || tests > PATIENCE;
        if size == 0.0 || stuck || (size > 0.0 && free()) {
            if size > 0.0 {
                triangles.push([a, corner, c].map(|i| ring[i]));
            }
            (next[a], last[c], gone[corner]) = (c, a, true);
            left -= 1;
            failed = 0;
            // Neighbours may have become ears.
            inward.retain(|i| !gone[*i] && (![a, c].contains(i) || turn(at(last[*i]), at(*i), at(next[*i])) <= 0.0));
            corner = next[c];
        } else {
            failed += 1;
            corner = c;
        }
        tests += inward.len();
    }
    let end = [last[corner], corner, next[corner]];
    if turn(at(end[0]), at(end[1]), at(end[2])) > 0.0 {
        triangles.push(end.map(|i| ring[i]));
    }
    triangles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(loops: &[Vec<Point>]) -> f64 {
        let points: Vec<Point> = loops.concat();
        triangulate(loops).iter().map(|t| t.map(|i| points[i as usize])).map(|[a, b, c]| turn(a, b, c) / 2.0).sum()
    }

    fn circle(x: f64, y: f64, radius: f64, steps: i32) -> Vec<Point> {
        let angle = |i| f64::from(i) * std::f64::consts::TAU / f64::from(steps);
        (0..steps.abs()).map(|i| [x + radius * angle(i).cos(), y + radius * angle(i).sin()]).collect()
    }

    #[test]
    fn fills_a_bent_outline() {
        let ell = vec![[0.0, 0.0], [3.0, 0.0], [3.0, 1.0], [1.0, 1.0], [1.0, 3.0], [0.0, 3.0]];
        assert!((area(&[ell]) - 5.0).abs() < 1e-12);
    }

    #[test]
    fn leaves_holes_open() {
        // Holes side by side, so that one cut has to go around another.
        let outline = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [0.0, 4.0]];
        let holes = [2.0, 5.0, 8.0].map(|x| circle(x, 2.0, 1.0, -40));
        let one = 40.0 / 2.0 * (std::f64::consts::TAU / 40.0).sin();
        let loops = [&[outline][..], &holes].concat();
        assert!((area(&loops) - (40.0 - 3.0 * one)).abs() < 1e-9);
    }

    #[test]
    fn ends_on_a_crossed_outline() {
        let crossed = vec![[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0], [1.0, 1.0]];
        assert!(triangulate(&[crossed]).len() < 6);
        assert!(triangulate(&[vec![[0.0; 2]; 5]]).is_empty());
    }
}
