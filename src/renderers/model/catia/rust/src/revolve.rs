//! Rebuilds turned surfaces that a CATIA file leaves out.
//!
//! A few faces have all their edges in the document but no surface. Where two
//! of the edges are the same profile at two angles around an axis and all
//! others are arcs around it, only one surface fits: the profile turned around
//! the axis.

use std::f64::consts::{FRAC_PI_2, TAU};

use cadmpeg_ir::geometry::nurbs::{NurbsPoleGrid, NurbsSurface, NurbsSurfaceAxis};
use cadmpeg_ir::geometry::{SolvedCurveGeometry, SolvedSurfaceGeometry, SurfaceGeometry};
use cadmpeg_ir::index::ModelIndex;
use cadmpeg_ir::math::Point3;
use cadmpeg_ir::CadIr;

use crate::borders::{drawn, Borders};
use crate::support::{along, cross, dot, norm, sub, unit, Support, V3};
use crate::trace::LOOSE;

pub fn rebuild_turned(ir: &mut CadIr, borders: &Borders) {
    let model = &ir.geometry;
    let unknown = |at: usize| {
        matches!(model.surfaces[at].geometry.solved(), None | Some(SolvedSurfaceGeometry::Unknown { .. }))
    };
    let missing: Vec<(usize, usize)> = borders
        .surfaces
        .iter()
        .enumerate()
        .filter_map(|(face, surface)| Some((face, (*surface).filter(|at| unknown(*at))?)))
        .collect();
    if missing.is_empty() {
        return;
    }
    let mut found = Vec::new();
    {
        let index = ModelIndex::new_model_only(ir);
        for (face, surface) in &missing {
            // A surface of several faces cannot be made for one of them.
            if missing.iter().filter(|(_, other)| other == surface).count() > 1 {
                continue;
            }
            let [ring] = &borders.loops[*face][..] else { continue };
            let Some(paths) = ring
                .iter()
                .map(|(edge, reversed)| {
                    let mut path = drawn(&index, &model.edges[*edge], borders.ends[*edge], 16)?;
                    if *reversed {
                        path.reverse();
                    }
                    Some(path)
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let curve = |at: usize| model.curves[borders.curves[ring[at].0]?].geometry.solved();
            // The axis is that of a face next to this one.
            let solved = ring.iter().flat_map(|(edge, _)| &borders.faces[*edge]).find_map(|other| {
                let (origin, axis) = Support::new(&index, &model.faces[*other].surface)?.axis()?;
                turned(&paths, curve, origin, axis)
            });
            found.extend(solved.map(|solved| (*surface, solved)));
        }
    }
    for (at, surface) in found {
        ir.geometry.surfaces[at].geometry = SurfaceGeometry::Solved(SolvedSurfaceGeometry::Nurbs(surface));
    }
}

/// Height and radius of `point` as seen from an axis, and the way out to it.
fn seen(point: V3, origin: V3, axis: V3) -> (f64, f64, V3) {
    let from = sub(point, origin);
    let height = dot(from, axis);
    let out = along(from, axis, -height);
    (height, norm(out), out)
}

/// The surface within `paths`, the edges as the boundary runs through them.
fn turned<'a>(
    paths: &[Vec<V3>],
    curve: impl Fn(usize) -> Option<&'a SolvedCurveGeometry>,
    origin: V3,
    axis: V3,
) -> Option<NurbsSurface> {
    let places: Vec<Vec<(f64, f64, V3)>> =
        paths.iter().map(|path| path.iter().map(|p| seen(*p, origin, axis)).collect()).collect();
    let arc = |side: &[(f64, f64, V3)]| {
        side.iter().all(|p| (p.0 - side[0].0).abs() <= LOOSE && (p.1 - side[0].1).abs() <= LOOSE)
    };
    let profiles: Vec<usize> = (0..paths.len()).filter(|at| !arc(&places[*at])).collect();
    let [first, second] = profiles[..] else { return None };
    // Both profiles, seen from the side, must be one line.
    let (a, b) = (&places[first], &places[second]);
    if a.len() != b.len() || a.iter().zip(b.iter().rev()).any(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) > LOOSE) {
        return None;
    }
    let away = |side: &[(f64, f64, V3)]| {
        let widest = side.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let out = unit(widest.2).filter(|_| widest.1 > LOOSE)?;
        // All of it in one half plane.
        side.iter().all(|p| norm(sub(p.2, out.map(|v| v * p.1))) <= LOOSE).then_some(out)
    };
    let (from, to) = (away(a)?, away(b)?);
    let angle = |from: V3, to: V3| dot(cross(from, to), axis).atan2(dot(from, to));
    // How far round the arcs go, from the first profile to the second and back.
    let sweep = |range: std::ops::Range<usize>| -> f64 {
        range
            .flat_map(|at| places[at % paths.len()].windows(2))
            .map(|w| angle(w[0].2, w[1].2))
            .sum()
    };
    let whole = sweep(first + 1..second);
    let back = sweep(second + 1..first + paths.len());
    let turns = (whole - angle(from, to)) / TAU;
    let part = (1e-2..TAU * 0.999).contains(&whole.abs());
    if !part || (whole + back).abs() > 1e-2 || (turns - turns.round()).abs() > 1e-3 {
        return None;
    }
    let SolvedCurveGeometry::Nurbs(profile) = curve(first)? else { return None };

    // A rational curve of second degree for the arcs.
    let spans = (whole.abs() / FRAC_PI_2 - 1e-9).ceil().max(1.0) as usize;
    let half = whole / spans as f64 / 2.0;
    let poles = profile.control_points();
    let weights = profile.weights();
    let mut grid = Vec::with_capacity(poles.len());
    let mut shares = Vec::with_capacity(poles.len());
    for (at, pole) in poles.iter().enumerate() {
        let (height, _, out) = seen(pole.get().into(), origin, axis);
        let foot = along(origin, axis, height);
        let side = cross(axis, out);
        let weight = weights.as_ref().map_or(1.0, |w| w[at].get());
        let (row, share): (Vec<Point3>, Vec<f64>) = (0..=2 * spans)
            .map(|k| {
                let (sin, cos) = (half * k as f64).sin_cos();
                let reach = if k % 2 == 1 { 1.0 / half.cos() } else { 1.0 };
                let point = along(along(foot, out, cos * reach), side, sin * reach);
                (Point3::from(point), weight / reach)
            })
            .unzip();
        grid.push(row);
        shares.push(share);
    }
    let mut knots = vec![0.0; 3];
    for span in 1..spans {
        knots.extend([span as f64; 2]);
    }
    knots.extend([spans as f64; 3]);

    NurbsSurface::new(
        NurbsSurfaceAxis::new(profile.degree(), profile.knots().as_slice().to_vec(), false),
        NurbsSurfaceAxis::new(2, knots, false),
        NurbsPoleGrid::from_lanes(grid, Some(shares)).ok()?,
        false,
    )
    .ok()
}
