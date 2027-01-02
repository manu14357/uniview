//! Cuts a polygon into triangles.

type Point = [f64; 3];

/// Larger polygons are cut from their first corner: looking for the best cuts
/// would take too long.
const LARGEST: usize = 2000;

/// The triangles by the numbers of the corners, which go around the polygon.
pub fn triangles(points: &[Point]) -> Vec<[usize; 3]> {
    let count = points.len();
    let fan = |start: usize| (1..count - 1).map(move |i| [start, (start + i) % count, (start + i + 1) % count]).collect();
    if count < 3 {
        return Vec::new();
    }
    if count == 3 || count > LARGEST {
        return fan(0);
    }
    // The sum of the corners is the direction that the polygon looks in.
    let normal = (0..count).fold([0.0; 3], |sum, i| add(sum, cross(sub(points[i], points[0]), sub(points[(i + 1) % count], points[0]))));
    let turns = |a: usize, b: usize, c: usize| dot(cross(sub(points[b], points[a]), sub(points[c], points[b])), normal);
    let limit = 1e-9 * dot(normal, normal);
    let bent: Vec<usize> = (0..count).filter(|i| turns((i + count - 1) % count, *i, (i + 1) % count) < -limit).collect();
    match bent[..] {
        [] => return fan(0),
        // From the only corner that bends inwards, all others can be seen.
        [only] if count == 4 => return fan(only),
        _ => {}
    }
    let mut left: Vec<usize> = (0..count).collect();
    let mut found = Vec::with_capacity(count - 2);
    while left.len() > 3 {
        let size = left.len();
        let corner = |i: usize| [left[(i + size - 1) % size], left[i], left[(i + 1) % size]];
        // A corner can be cut off if it bends outwards and no other one is in it.
        let is_free = |[a, b, c]: [usize; 3]| {
            let holds = |p: usize| [(a, b), (b, c), (c, a)].iter().all(|(from, to)| turns(*from, *to, p) > -limit);
            turns(a, b, c) > limit && !bent.iter().any(|p| ![a, b, c].contains(p) && holds(*p))
        };
        let ear = (0..size).find(|i| is_free(corner(*i))).unwrap_or(0);
        found.push(corner(ear));
        left.remove(ear);
    }
    found.push([left[0], left[1], left[2]]);
    found
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The area of the triangles that look the same way as the polygon, less
    /// that of the others, and the sum of both.
    fn areas(points: &[[f64; 2]]) -> (f64, f64) {
        let points: Vec<Point> = points.iter().map(|[x, y]| [*x, 1.0, *y]).collect();
        let areas = triangles(&points).into_iter().map(|t| {
            let [a, b, c] = t.map(|i| points[i]);
            -cross(sub(b, a), sub(c, a))[1] / 2.0
        });
        areas.fold((0.0, 0.0), |sum, area| (sum.0 + area, sum.1 + area.abs()))
    }

    #[test]
    fn covers_polygons_that_bend_inwards() {
        assert_eq!(areas(&[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]), (4.0, 4.0));
        // An arrow, a letter L and a comb with many teeth.
        assert_eq!(areas(&[[0.0, 0.0], [2.0, -1.0], [0.0, 3.0], [-2.0, -1.0]]), (6.0, 6.0));
        assert_eq!(areas(&[[0.0, 0.0], [3.0, 0.0], [3.0, 1.0], [1.0, 1.0], [1.0, 3.0], [0.0, 3.0]]), (5.0, 5.0));
        let teeth = (0..50).rev().flat_map(|i| [[f64::from(i) + 0.5, 1.0], [f64::from(i), 5.0]]);
        let comb: Vec<[f64; 2]> = [[0.0, 0.0], [50.0, 0.0]].into_iter().chain(teeth).collect();
        let (area, all) = areas(&comb);
        assert!((area - all).abs() < 1e-9 && area > 100.0);
    }

    #[test]
    fn ends_with_points_on_a_line() {
        for count in 0..9 {
            let line: Vec<[f64; 2]> = (0..count).map(|i| [f64::from(i), 0.0]).collect();
            assert_eq!(areas(&line), (0.0, 0.0));
        }
    }
}
