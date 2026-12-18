//! Cuts polygons into triangles.

type Point = [f64; 3];

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// More corners than this are cut as if there were no notches: looking for
/// them takes time that grows with the square.
const MOST_CORNERS: usize = 4000;

/// Calls `put` with the triangles of a polygon, as places in `corners`.
pub fn cut(corners: &[Point], mut put: impl FnMut([usize; 3])) {
    let count = corners.len();
    match count {
        0..=2 => {}
        3 => put([0, 1, 2]),
        4 => {
            let [a, b, c, d] = [corners[0], corners[1], corners[2], corners[3]];
            let side = |p: Point, q: Point, r: Point| cross(sub(q, p), sub(r, p));
            // Cut from the corner that points inwards, if there is one.
            if dot(side(a, b, c), side(a, c, d)) >= 0.0 {
                put([0, 1, 2]);
                put([0, 2, 3]);
            } else {
                put([1, 2, 3]);
                put([1, 3, 0]);
            }
        }
        _ => {
            let normal = corners.iter().enumerate().fold([0.0; 3], |sum: Point, (i, p)| {
                let n = cross(sub(*p, corners[0]), sub(corners[(i + 1) % count], corners[0]));
                [sum[0] + n[0], sum[1] + n[1], sum[2] + n[2]]
            });
            let turns = |p: usize, q: usize, r: usize| dot(cross(sub(corners[q], corners[p]), sub(corners[r], corners[q])), normal);
            let round = (0..count).all(|i| turns(i, (i + 1) % count, (i + 2) % count) >= 0.0);
            if round || count > MOST_CORNERS {
                (1..count - 1).for_each(|i| put([0, i, i + 1]));
                return;
            }
            let inside = |t: [usize; 3], p: usize| (0..3).all(|k| turns_to(corners[t[k]], corners[t[(k + 1) % 3]], corners[p], normal) >= 0.0);
            let mut left: Vec<usize> = (0..count).collect();
            let mut at = 0;
            let mut tried = 0;
            while left.len() > 3 {
                let n = left.len();
                let ear = [left[at % n], left[(at + 1) % n], left[(at + 2) % n]];
                let free = turns(ear[0], ear[1], ear[2]) > 0.0
                    && !left.iter().any(|p| !ear.contains(p) && !ear.iter().any(|e| corners[*e] == corners[*p]) && inside(ear, *p));
                // A polygon that crosses itself runs out of ears.
                if free || tried > n {
                    put(ear);
                    left.remove((at + 1) % n);
                    tried = 0;
                } else {
                    at += 1;
                    tried += 1;
                }
                at %= left.len();
            }
            put([left[0], left[1], left[2]]);
        }
    }
}

fn turns_to(from: Point, to: Point, p: Point, normal: Point) -> f64 {
    dot(cross(sub(to, from), sub(p, from)), normal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(corners: &[Point]) -> (f64, usize) {
        let (mut area, mut count) = (0.0, 0);
        cut(corners, |[a, b, c]| {
            let n = cross(sub(corners[b], corners[a]), sub(corners[c], corners[a]));
            assert!(n[2] >= 0.0, "turned over");
            (area, count) = (area + n[2] / 2.0, count + 1);
        });
        (area, count)
    }

    #[test]
    fn keeps_to_the_notches() {
        let flat = |p: &[[f64; 2]]| p.iter().map(|p| [p[0], p[1], 0.0]).collect::<Vec<_>>();
        assert_eq!(area(&flat(&[[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]])), (2.0, 2));
        for turn in 0..4 {
            let mut arrow = flat(&[[0.0, 0.0], [4.0, 2.0], [0.0, 4.0], [1.0, 2.0]]);
            arrow.rotate_left(turn);
            assert_eq!(area(&arrow), (6.0, 2), "{turn}");
        }
        let mut comb = flat(&[[0.0, 0.0], [5.0, 0.0], [5.0, 3.0], [4.0, 3.0], [4.0, 1.0], [3.0, 1.0], [3.0, 3.0], [2.0, 3.0], [2.0, 1.0], [0.0, 1.0]]);
        for _ in 0..10 {
            comb.rotate_left(1);
            assert_eq!(area(&comb), (9.0, 8));
        }
    }

    #[test]
    fn ends_on_polygons_without_a_shape() {
        cut(&[[0.0; 3]; 9], |_| {});
        cut(&[[0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [f64::NAN; 3]], |_| {});
    }
}
