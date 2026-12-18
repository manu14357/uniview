//! Placements, with lengths already in millimetres.

use uniview_model::{Placement, IDENTITY};

/// From the 16 numbers of a USD matrix, which multiplies points from their
/// right; `unit` is the length of one unit of the scene.
pub fn from_numbers(m: &[f64; 16], unit: f64) -> Placement {
    [0, 1, 2].map(|row| [m[row], m[4 + row], m[8 + row], m[12 + row] * unit])
}

/// A rotation given as a quaternion with its real part first.
pub fn from_quaternion(q: [f64; 4]) -> Placement {
    let length = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    let [w, x, y, z] = if length > 0.0 { q.map(|v| v / length) } else { [1.0, 0.0, 0.0, 0.0] };
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w), 0.0],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w), 0.0],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y), 0.0],
    ]
}

/// A turn about one of the axes, in degrees.
pub fn turn(axis: usize, degrees: f64) -> Placement {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut result = IDENTITY;
    (result[a][a], result[a][b], result[b][a], result[b][b]) = (cos, -sin, sin, cos);
    result
}

pub fn scale(by: [f64; 3]) -> Placement {
    let mut result = IDENTITY;
    (0..3).for_each(|k| result[k][k] = by[k]);
    result
}

pub fn shift(by: [f64; 3]) -> Placement {
    let mut result = IDENTITY;
    (0..3).for_each(|k| result[k][3] = by[k]);
    result
}

/// `outer` after `inner`.
pub fn compose(outer: &Placement, inner: &Placement) -> Placement {
    outer.map(|row| {
        let mut result = [0, 1, 2, 3].map(|k| row[0] * inner[0][k] + row[1] * inner[1][k] + row[2] * inner[2][k]);
        result[3] += row[3];
        result
    })
}

pub fn apply(m: &Placement, p: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3])
}

/// The matrix that turns normals: the cofactors of the 3x3 part.
pub fn cofactors(m: &Placement) -> [[f64; 3]; 3] {
    [0, 1, 2].map(|row| {
        let (a, b) = (&m[(row + 1) % 3], &m[(row + 2) % 3]);
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    })
}

/// `None` for a matrix that flattens everything.
pub fn inverse(m: &Placement) -> Option<Placement> {
    let c = cofactors(m);
    let determinant = m[0][0] * c[0][0] + m[0][1] * c[0][1] + m[0][2] * c[0][2];
    if !determinant.is_normal() {
        return None;
    }
    let mut result = IDENTITY;
    for row in 0..3 {
        for column in 0..3 {
            result[row][column] = c[column][row] / determinant;
        }
        result[row][3] = -(0..3).map(|k| result[row][k] * m[k][3]).sum::<f64>();
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inverse_undoes_its_matrix() {
        let m = compose(&shift([1.0, -2.0, 3.0]), &compose(&from_quaternion([0.8, 0.5, 0.1, -0.3]), &scale([2.0, 0.5, -1.5])));
        let both = compose(&inverse(&m).unwrap(), &m);
        for (row, expected) in both.iter().zip(IDENTITY) {
            assert!(row.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9), "{both:?}");
        }
        assert!(inverse(&scale([1.0, 0.0, 1.0])).is_none());
    }

    #[test]
    fn turns_the_same_way_in_every_form() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        for (axis, from, to) in [(0, 1, 2), (1, 2, 0), (2, 0, 1)] {
            let mut q = [half, 0.0, 0.0, 0.0];
            q[axis + 1] = half;
            let mut p = [0.0; 3];
            p[from] = 1.0;
            for m in [turn(axis, 90.0), from_quaternion(q)] {
                let p = apply(&m, p);
                assert!((p[to] - 1.0).abs() < 1e-12 && p[from].abs() < 1e-12, "{axis} {p:?}");
            }
        }
    }
}
