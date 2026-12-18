//! Edges of Rhino 1 files.
//!
//! Rhino 1 marks a curve with weights as one whose points are multiplied by
//! them, but stores the plain points all the same. The shared reader believes
//! the mark and divides, which turns every circle into a star.

use cadmpeg_ir::geometry::pcurve::PcurveGeometry;
use cadmpeg_ir::geometry::{CurveGeometry, SolvedCurveGeometry};
use cadmpeg_ir::math::{Point2, Point3};
use cadmpeg_ir::units::{FinitePoint2, FinitePoint3};
use cadmpeg_ir::CadIr;

pub fn restore_points(ir: &mut CadIr) {
    let geometry = &mut ir.geometry;
    for curve in geometry.curves.iter_mut().filter(|c| c.id.as_str().contains("legacy-")) {
        let CurveGeometry::Solved(SolvedCurveGeometry::Nurbs(curve)) = &mut curve.geometry else { continue };
        let Some(weights) = curve.weights() else { continue };
        // A curve with a point beyond all numbers stays as it was.
        let _ = curve.try_map_control_points(|i, p| {
            let (p, w) = (p.get(), weights[i].get());
            FinitePoint3::new(Point3::new(p.x * w, p.y * w, p.z * w)).ok_or(())
        });
    }
    for curve in geometry.pcurves.iter_mut().filter(|c| c.id.as_str().contains("legacy-")) {
        let PcurveGeometry::Nurbs { nurbs } = &mut curve.geometry else { continue };
        let Some(weights) = nurbs.weights() else { continue };
        let mut weights = weights.into_iter();
        let _ = nurbs.try_map_control_points_in_place(|p| {
            let (p, w) = (p.get(), weights.next().ok_or(())?.get());
            FinitePoint2::new(Point2::new(p.u * w, p.v * w)).ok_or(())
        });
    }
}
