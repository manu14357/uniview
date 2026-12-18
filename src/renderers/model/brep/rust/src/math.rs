//! Points, directions and placements.

pub type Point = [f64; 3];
/// A place in the parameter space of a surface.
pub type Uv = [f64; 2];

pub fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: Point, by: f64) -> Point {
    [a[0] * by, a[1] * by, a[2] * by]
}

/// `a + b * by`
pub fn along(a: Point, b: Point, by: f64) -> Point {
    [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by]
}

pub fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}

pub fn distance(a: Point, b: Point) -> f64 {
    length(sub(a, b))
}

/// `None` for a vector without a direction.
pub fn unit(a: Point) -> Option<Point> {
    let length = length(a);
    (length > 1e-300 && length.is_finite()).then(|| scale(a, 1.0 / length))
}

/// Some direction at a right angle to a unit vector.
pub fn across(z: Point) -> Point {
    let pick = if z[0].abs() < 0.7 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    unit(cross(pick, z)).unwrap_or([1.0, 0.0, 0.0])
}

/// The angle between two directions, also exact when it is small.
pub fn angle(a: Point, b: Point) -> f64 {
    length(cross(a, b)).atan2(dot(a, b))
}

/// A right-handed placement; `x`, `y` and `z` are unit vectors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub origin: Point,
    pub x: Point,
    pub y: Point,
    pub z: Point,
}

impl Frame {
    pub const WORLD: Self = Self { origin: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };

    /// `axis` becomes Z; X is the part of `reference` at a right angle to it.
    /// Both may have any length, and directions that do not work are replaced.
    pub fn new(origin: Point, axis: Point, reference: Point) -> Self {
        let z = unit(axis).unwrap_or([0.0, 0.0, 1.0]);
        let flat = along(reference, z, -dot(reference, z));
        let x = if dot(flat, flat) > 1e-18 * dot(reference, reference) { unit(flat) } else { None };
        let x = x.unwrap_or_else(|| across(z));
        Self { origin, x, y: cross(z, x), z }
    }

    pub fn at(&self, x: f64, y: f64, z: f64) -> Point {
        let o = self.origin;
        [0, 1, 2].map(|k| o[k] + self.x[k] * x + self.y[k] * y + self.z[k] * z)
    }

    pub fn direction(&self, x: f64, y: f64, z: f64) -> Point {
        [0, 1, 2].map(|k| self.x[k] * x + self.y[k] * y + self.z[k] * z)
    }

    /// Coordinates of a point in this frame.
    pub fn local(&self, p: Point) -> Point {
        let d = sub(p, self.origin);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }
}
