//! The surfaces an edge lies on: how far a point is from one, and which way
//! the surface faces there.

use std::cell::Cell;

use cadmpeg_ir::eval::admission::EvaluationAdmission;
use cadmpeg_ir::eval::{nurbs_surface_parameter_near_point, ModelSurfaceEvaluator};
use cadmpeg_ir::geometry::nurbs::NurbsSurface;
use cadmpeg_ir::geometry::SolvedSurfaceGeometry;
use cadmpeg_ir::ids::SurfaceId;
use cadmpeg_ir::index::ModelIndex;
use cadmpeg_ir::math::{Point2, Point3};

pub type V3 = [f64; 3];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `a + s * b`
pub fn along(a: V3, b: V3, s: f64) -> V3 {
    [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2]]
}

pub fn scaled(a: V3, s: f64) -> V3 {
    a.map(|v| v * s)
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub fn distance(a: V3, b: V3) -> f64 {
    norm(sub(a, b))
}

pub fn unit(a: V3) -> Option<V3> {
    let length = norm(a);
    (length > 1e-12 && length.is_finite()).then(|| scaled(a, 1.0 / length))
}

/// A surface as seen from a point near it.
#[derive(Clone, Copy)]
pub struct Touch {
    /// Signed distance along `normal`.
    pub gap: f64,
    /// Distance to the nearest point. Larger than `gap` beyond the border of
    /// a bounded surface.
    pub off: f64,
    pub normal: V3,
}

enum Shape<'a> {
    Plane { origin: V3, normal: V3 },
    Cylinder { origin: V3, axis: V3, radius: f64 },
    Cone { origin: V3, axis: V3, radius: f64, sin: f64, cos: f64 },
    Sphere { center: V3, radius: f64 },
    Torus { center: V3, axis: V3, major: f64, minor: f64 },
    Nurbs { surface: &'a NurbsSurface, evaluator: ModelSurfaceEvaluator<'a, 'a>, seed: Cell<Option<Point2>> },
}

pub struct Support<'a>(Shape<'a>);

impl<'a> Support<'a> {
    /// `None` for a surface whose shape the file does not say.
    pub fn new(index: &'a ModelIndex<'a>, id: &'a SurfaceId) -> Option<Self> {
        let evaluator = ModelSurfaceEvaluator::new(index, id)?;
        Some(Self(match evaluator.surface().geometry.solved()? {
            SolvedSurfaceGeometry::Plane(s) => {
                Shape::Plane { origin: s.origin().get().into(), normal: (*s.frame().axis().as_raw()).into() }
            }
            SolvedSurfaceGeometry::Cylinder(s) => Shape::Cylinder {
                origin: s.origin().get().into(),
                axis: (*s.frame().axis().as_raw()).into(),
                radius: s.radius().get(),
            },
            SolvedSurfaceGeometry::Cone(s) if (s.ratio().get() - 1.0).abs() < 1e-9 => {
                let (sin, cos) = s.half_angle().get().sin_cos();
                Shape::Cone {
                    origin: s.origin().get().into(),
                    axis: (*s.frame().axis().as_raw()).into(),
                    radius: s.radius().get(),
                    sin,
                    cos,
                }
            }
            SolvedSurfaceGeometry::Sphere(s) => {
                Shape::Sphere { center: s.center().get().into(), radius: s.radius().get().abs() }
            }
            SolvedSurfaceGeometry::Torus(s) => Shape::Torus {
                center: s.center().get().into(),
                axis: (*s.frame().axis().as_raw()).into(),
                major: s.major_radius().get(),
                minor: s.minor_radius().get().abs(),
            },
            SolvedSurfaceGeometry::Nurbs(surface) => Shape::Nurbs { surface, evaluator, seed: Cell::new(None) },
            _ => return None,
        }))
    }

    /// Forgets where the last point lay, before a jump to another place.
    pub fn restart(&self) {
        if let Shape::Nurbs { seed, .. } = &self.0 {
            seed.set(None);
        }
    }

    /// Origin, axis and radius of a cylinder.
    pub fn cylinder(&self) -> Option<(V3, V3, f64)> {
        match &self.0 {
            Shape::Cylinder { origin, axis, radius } => Some((*origin, *axis, *radius)),
            _ => None,
        }
    }

    /// A point on the axis the surface turns around, and its direction.
    pub fn axis(&self) -> Option<(V3, V3)> {
        match &self.0 {
            Shape::Cylinder { origin, axis, .. } | Shape::Cone { origin, axis, .. } => Some((*origin, *axis)),
            Shape::Torus { center, axis, .. } => Some((*center, *axis)),
            _ => None,
        }
    }

    /// Distance from `point` to the surface, also where it has no normal, as
    /// at the tip of a cone.
    pub fn off(&self, point: V3) -> Option<f64> {
        if let Some(touch) = self.touch(point) {
            return Some(touch.off);
        }
        match &self.0 {
            Shape::Cone { origin, axis, radius, sin, cos } => {
                let height = dot(sub(point, *origin), *axis);
                Some((radius + height * sin / cos).abs() * cos)
            }
            _ => None,
        }
    }

    /// `None` where the surface has no normal, as on an axis or a tip.
    pub fn touch(&self, point: V3) -> Option<Touch> {
        let at = |gap: f64, normal: V3| Some(Touch { gap, off: gap.abs(), normal });
        match &self.0 {
            Shape::Plane { origin, normal } => at(dot(sub(point, *origin), *normal), *normal),
            Shape::Cylinder { origin, axis, radius } => {
                let (_, distance, out) = around(point, *origin, *axis)?;
                at(distance - radius, out)
            }
            Shape::Cone { origin, axis, radius, sin, cos } => {
                let (height, distance, out) = around(point, *origin, *axis)?;
                let here = radius + height * sin / cos;
                let normal = along(scaled(out, *cos), *axis, -sin * here.signum());
                at((distance - here.abs()) * cos, normal)
            }
            Shape::Sphere { center, radius } => {
                let out = sub(point, *center);
                at(norm(out) - radius, unit(out)?)
            }
            Shape::Torus { center, axis, major, minor } => {
                let (height, distance, out) = around(point, *center, *axis)?;
                let tube = |from: f64| along(scaled(out, from), *axis, height);
                let outer = tube(distance - major);
                let inner = tube(-distance - major);
                // Only a torus that cuts itself has an inner side to be near.
                let inside = minor > major && (norm(inner) - minor).abs() < (norm(outer) - minor).abs();
                let spoke = if inside { along(scaled(out, distance + major), *axis, height) } else { outer };
                at(norm(spoke) - minor, unit(spoke)?)
            }
            Shape::Nurbs { surface, evaluator, seed } => {
                let place = Point3::from(point);
                let standard = EvaluationAdmission::Standard;
                let uv = nurbs_surface_parameter_near_point(standard, surface, place, seed.get()).ok()??.get();
                let partials = evaluator.partials(standard, uv.u, uv.v).ok()?.into_raw();
                let normal = unit(cross(partials.du.into(), partials.dv.into()))?;
                let away = sub(point, partials.point.into());
                seed.set(Some(uv));
                Some(Touch { gap: dot(away, normal), off: norm(away), normal })
            }
        }
    }
}

/// Height of `point` along an axis, its distance from it and the way out.
fn around(point: V3, origin: V3, axis: V3) -> Option<(f64, f64, V3)> {
    let from = sub(point, origin);
    let height = dot(from, axis);
    let out = along(from, axis, -height);
    Some((height, norm(out), unit(out)?))
}
