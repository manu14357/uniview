//! Placements of glTF nodes, with lengths already in millimetres.

use uniview_model::{Placement, IDENTITY};

/// glTF lengths are metres.
pub const MILLIMETRES: f64 = 1000.0;

/// From the 16 numbers of a glTF matrix, column by column.
pub fn from_columns(m: &[f64; 16]) -> Placement {
    [0, 1, 2].map(|row| [m[row], m[4 + row], m[8 + row], m[12 + row] * MILLIMETRES])
}

pub fn from_parts(translation: [f64; 3], rotation: [f64; 4], scale: [f64; 3]) -> Placement {
    let length = rotation.iter().map(|v| v * v).sum::<f64>().sqrt();
    let [x, y, z, w] = if length > 0.0 { rotation.map(|v| v / length) } else { [0.0, 0.0, 0.0, 1.0] };
    let turn = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    [0, 1, 2].map(|row| {
        let [a, b, c] = turn[row];
        [a * scale[0], b * scale[1], c * scale[2], translation[row] * MILLIMETRES]
    })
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
        let m = from_parts([1.0, -2.0, 3.0], [0.5, 0.1, -0.3, 0.8], [2.0, 0.5, -1.5]);
        let both = compose(&inverse(&m).unwrap(), &m);
        for (row, expected) in both.iter().zip(IDENTITY) {
            assert!(row.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9), "{both:?}");
        }
        assert!(inverse(&from_parts([0.0; 3], [0.0; 4], [1.0, 0.0, 1.0])).is_none());
    }

    #[test]
    fn a_quarter_turn_about_z() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let m = from_parts([0.0, 0.0, 1.0], [0.0, 0.0, half, half], [1.0; 3]);
        let p = apply(&m, [1.0, 0.0, 0.0]);
        assert!((p[0]).abs() < 1e-12 && (p[1] - 1.0).abs() < 1e-12 && p[2] == 1000.0, "{p:?}");
    }
}
