//! How exact the triangles of each body have to be.

use std::collections::HashMap;

use cadmpeg_ir::geometry::SolvedCurveGeometry;
use cadmpeg_ir::CadIr;

/// Distance a triangle may lie off its surface, as a share of the model's
/// size. With the whole model on screen this is less than a pixel.
const OF_MODEL: f64 = 1.0 / 2000.0;
/// The same for a single body, so that a bolt of a large machine is still
/// round when it is looked at from near.
const OF_BODY: f64 = 1.0 / 300.0;
/// And never finer than this share of the model.
const FINEST: f64 = 1.0 / 20_000.0;

struct Extent {
    min: [f64; 3],
    max: [f64; 3],
}

impl Extent {
    const NONE: Self = Self { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

    fn add(&mut self, p: [f64; 3], reach: f64) {
        for (k, v) in p.into_iter().enumerate() {
            self.min[k] = self.min[k].min(v - reach);
            self.max[k] = self.max[k].max(v + reach);
        }
    }

    fn join(&mut self, other: &Self) {
        for k in 0..3 {
            self.min[k] = self.min[k].min(other.min[k]);
            self.max[k] = self.max[k].max(other.max[k]);
        }
    }

    /// The diagonal, if anything was added.
    fn size(&self) -> Option<f64> {
        let squares: f64 = (0..3).map(|k| (self.max[k] - self.min[k]).powi(2)).sum();
        (squares.is_finite() && squares > 0.0).then(|| squares.sqrt())
    }
}

/// The largest distance between surface and triangles, per body id.
pub(crate) struct Chords<'a> {
    bodies: HashMap<&'a str, f64>,
    /// For a body whose size its edges do not tell.
    model: f64,
}

impl<'a> Chords<'a> {
    pub(crate) fn new(ir: &'a CadIr) -> Self {
        let geometry = &ir.geometry;
        let points: HashMap<&str, [f64; 3]> = geometry
            .points
            .iter()
            .map(|point| {
                let p = point.position().get();
                (point.id.as_str(), [p.x, p.y, p.z])
            })
            .collect();
        let vertices: HashMap<&str, [f64; 3]> =
            geometry.vertices.iter().filter_map(|v| Some((v.id.as_str(), *points.get(v.point.as_str())?))).collect();
        // Round edges reach beyond their vertices; of a disc they are all there is.
        let rounds: HashMap<&str, ([f64; 3], f64)> = geometry
            .curves
            .iter()
            .filter_map(|curve| {
                let (center, radius) = match curve.geometry.solved_cache()? {
                    SolvedCurveGeometry::Circle(c) => (c.center(), c.radius()),
                    SolvedCurveGeometry::Ellipse(e) => (e.center(), e.major_radius()),
                    _ => return None,
                };
                let c = center.get();
                Some((curve.id.as_str(), ([c.x, c.y, c.z], radius.get())))
            })
            .collect();
        let mut edges: HashMap<&str, Extent> = HashMap::with_capacity(geometry.edges.len());
        for edge in &geometry.edges {
            let mut extent = Extent::NONE;
            let mut length = f64::INFINITY;
            if let Some(ends) = &edge.ends {
                let ends = [&ends.start, &ends.end].map(|v| vertices.get(v.as_str()).copied());
                ends.iter().flatten().for_each(|p| extent.add(*p, 0.0));
                if ends[0] != ends[1] {
                    length = extent.size().unwrap_or(length);
                }
            }
            if let Some((center, radius)) = edge.curve().and_then(|curve| rounds.get(curve.as_str())) {
                // A short arc of a large circle is no larger than its ends are apart.
                extent.add(*center, radius.min(length));
            }
            edges.insert(edge.id.as_str(), extent);
        }
        let regions: HashMap<&str, &str> = geometry.regions.iter().map(|r| (r.id.as_str(), r.body.as_str())).collect();
        let shells: HashMap<&str, &str> =
            geometry.shells.iter().filter_map(|s| Some((s.id.as_str(), *regions.get(s.region.as_str())?))).collect();
        let faces: HashMap<&str, &str> =
            geometry.faces.iter().filter_map(|f| Some((f.id.as_str(), *shells.get(f.shell.as_str())?))).collect();
        let loops: HashMap<&str, &str> =
            geometry.loops.iter().filter_map(|l| Some((l.id.as_str(), *faces.get(l.face.as_str())?))).collect();
        let mut bodies: HashMap<&str, Extent> = HashMap::new();
        for coedge in &geometry.coedges {
            if let (Some(body), Some(edge)) = (loops.get(coedge.owner_loop.as_str()), edges.get(coedge.edge.as_str())) {
                bodies.entry(body).or_insert(Extent::NONE).join(edge);
            }
        }
        let mut all = Extent::NONE;
        bodies.values().for_each(|extent| all.join(extent));
        let size = all.size().unwrap_or(100.0);
        let model = (size * OF_MODEL).max(1e-4);
        let chord = |body: f64| (body * OF_BODY).clamp(size * FINEST, size * OF_MODEL).max(1e-4);
        Self { bodies: bodies.iter().filter_map(|(id, extent)| Some((*id, chord(extent.size()?)))).collect(), model }
    }

    pub(crate) fn of(&self, body: &str) -> f64 {
        self.bodies.get(body).copied().unwrap_or(self.model)
    }
}
