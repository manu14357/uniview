//! Cuts filled areas into triangles.

use crate::curves::{length, P};

/// Above this the area is left empty: it takes too long to cut.
const MOST_LINES: usize = 20_000;

/// Triangles (three points each) that cover the area within the closed lines.
/// A line within another one is the edge of a hole.
pub fn triangles(loops: &[Vec<P>]) -> Vec<P> {
    match loops {
        [only] if only.len() == 3 => only.clone(),
        [only] if is_convex(only) => (1..only.len() - 1).flat_map(|i| [only[0], only[i], only[i + 1]]).collect(),
        _ => strips(loops),
    }
}

fn is_convex(points: &[P]) -> bool {
    let count = points.len();
    let turn = |i: usize| {
        let (a, b, c) = (points[i], points[(i + 1) % count], points[(i + 2) % count]);
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
    };
    count > 3 && count < 6 && ((0..count).all(|i| turn(i) > 0.0) || (0..count).all(|i| turn(i) < 0.0))
}

/// Cut at the height of every corner. Between two of these heights the lines do
/// not end, and the area is between the first and the second, the third and the
/// fourth, and so on.
fn strips(loops: &[Vec<P>]) -> Vec<P> {
    let mut lines: Vec<(P, P)> = Vec::new();
    for points in loops.iter().filter(|points| points.len() > 2) {
        for (i, &a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if a[1] != b[1] && a.iter().chain(&b).all(|v| v.is_finite()) {
                lines.push(if a[1] < b[1] { (a, b) } else { (b, a) });
            }
        }
    }
    if lines.len() > MOST_LINES {
        return Vec::new();
    }
    let mut heights: Vec<f64> = lines.iter().flat_map(|(a, b)| [a[1], b[1]]).collect();
    heights.sort_unstable_by(f64::total_cmp);
    heights.dedup();
    lines.sort_unstable_by(|a, b| a.0[1].total_cmp(&b.0[1]));

    let mut triangles = Vec::new();
    let mut crossing: Vec<(P, P)> = Vec::new();
    let mut next = lines.iter().peekable();
    for pair in heights.windows(2) {
        let [bottom, top] = [pair[0], pair[1]];
        crossing.retain(|line| line.1[1] > bottom);
        while let Some(line) = next.next_if(|line| line.0[1] <= bottom) {
            crossing.push(*line);
        }
        let at = |(a, b): &(P, P), y: f64| if y == b[1] { b[0] } else { a[0] + (b[0] - a[0]) * ((y - a[1]) / (b[1] - a[1])) };
        let mut sides: Vec<[f64; 2]> = crossing.iter().map(|line| [at(line, bottom), at(line, top)]).collect();
        sides.sort_unstable_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])));
        for side in sides.chunks_exact(2) {
            let [a, b, c, d] = [[side[0][0], bottom], [side[1][0], bottom], [side[1][1], top], [side[0][1], top]];
            if a != b {
                triangles.extend([a, b, c]);
            }
            if c != d {
                triangles.extend([a, c, d]);
            }
        }
    }
    triangles
}

/// Add a line to the area it goes around. The lines come one after the other,
/// but not all of them in the same direction. Ends closer than `same` meet.
pub fn join(area: &mut Vec<Vec<P>>, points: &[P], same: f64) {
    let (Some(&start), Some(&end)) = (points.first(), points.last()) else { return };
    let meets = |a: P, b: P| length(a, b) < same;
    let Some(line) = area.last_mut() else { return area.push(points.to_vec()) };
    let Some(&first) = line.first() else { return line.extend(points) };
    let is_at = |place: P| meets(place, start) || meets(place, end);
    if !is_at(line[line.len() - 1]) && is_at(first) {
        line.reverse();
    }
    let last = line[line.len() - 1];
    if meets(last, start) {
        line.extend(&points[1..]);
    } else if meets(last, end) {
        line.extend(points.iter().rev().skip(1));
    } else {
        area.push(points.to_vec());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(triangles: &[P]) -> f64 {
        let one = |t: &[P]| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0])).abs() / 2.0;
        triangles.chunks_exact(3).map(one).sum()
    }

    fn square(from: f64, to: f64) -> Vec<P> {
        vec![[from, from], [to, from], [to, to], [from, to]]
    }

    #[test]
    fn fills_around_holes() {
        assert_eq!(area(&triangles(&[square(0.0, 4.0)])), 16.0);
        assert_eq!(area(&triangles(&[square(0.0, 4.0), square(1.0, 2.0)])), 15.0);
        let bent = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [2.0, 1.0], [0.0, 4.0]];
        assert!((area(&triangles(&[bent])) - 10.0).abs() < 1e-9);
        assert!(triangles(&[vec![[0.0, 0.0], [1.0, 1.0]]]).is_empty());
    }

    #[test]
    fn joins_lines_in_any_direction() {
        let [a, b, c, d] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [5.0, 5.0]];
        let mut area = Vec::new();
        for line in [[b, a], [b, c], [a, c], [d, a]] {
            join(&mut area, &line, 1e-3);
        }
        assert_eq!(area, [vec![a, b, c, a, d]]);
        join(&mut area, &[b, c], 1e-3);
        assert_eq!(area.len(), 2);
    }
}
