//! Several JT documents in one file, as NX keeps and writes its display
//! models: a table in front says where the document of every body starts.

use uniview_model::{Mesh, Node, Scene};

use crate::bytes::{Reader, Result, CUT_SHORT};
use crate::file;
use crate::{read_document, Options};

/// The document of one body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// The number NX has given the body.
    pub number: u64,
    pub start: usize,
}

/// The table at the start of `data`, if one can be there.
pub fn entries(data: &[u8]) -> Option<Vec<Entry>> {
    table(data).ok()
}

fn table(data: &[u8]) -> Result<Vec<Entry>> {
    let mut reader = Reader::new(data);
    let version = reader.u32()?;
    let count = reader.u32()? as usize;
    if version >= 8 {
        reader.u32()?;
    }
    let wide = version >= 9;
    if count > reader.left() / if wide { 16 } else { 8 } {
        return Err(CUT_SHORT);
    }
    let number = |reader: &mut Reader| if wide { reader.u64() } else { reader.u32().map(u64::from) };
    (0..count)
        .map(|_| {
            let (number, start) = (number(&mut reader)?, number(&mut reader)?);
            Ok(Entry { number, start: usize::try_from(start).map_err(|_| CUT_SHORT)? })
        })
        .collect()
}

/// Whether `data` is such a file: its first document is where the table says.
pub fn is_at_start(data: &[u8]) -> bool {
    entries(data).is_some_and(|entries| entries.iter().any(|entry| data.get(entry.start..).is_some_and(|document| file::version(document).is_some())))
}

/// The bytes of every document.
pub fn documents<'a>(data: &'a [u8], entries: &[Entry]) -> Vec<(u64, &'a [u8])> {
    let end = |i: usize| entries.get(i + 1).map(|next: &Entry| next.start).filter(|end| *end > entries[i].start).unwrap_or(data.len());
    (0..entries.len()).filter_map(|i| data.get(entries[i].start..end(i)).map(|document| (entries[i].number, document))).filter(|(_, document)| !document.is_empty()).collect()
}

/// All documents as the parts of one scene.
pub fn read(data: &[u8]) -> Scene {
    let mut scene = Scene::default();
    let (mut bodies, mut damaged): (Vec<Body>, usize) = (Vec::new(), 0);
    for (number, document) in documents(data, &entries(data).unwrap_or_default()) {
        match read_document(document, Options { unit: crate::METRE, ..Options::default() }) {
            Ok((part, _)) => bodies.push(Body::new(number, part)),
            Err(_) => damaged += 1,
        }
    }
    let kept = without_copies(&bodies);
    for (body, keep) in bodies.into_iter().zip(kept) {
        if scene.version.is_empty() {
            scene.version.clone_from(&body.scene.version);
        }
        if keep {
            scene.append(body.scene);
        }
    }
    let unnamed = |node: &Node| node.name == crate::UNNAMED_BODY;
    if scene.nodes.iter().filter(|node| unnamed(node)).count() > 1 {
        scene.nodes.iter_mut().filter(|node| unnamed(node)).enumerate().for_each(|(i, node)| node.name = format!("{} {}", crate::UNNAMED_BODY, i + 1));
    }
    scene.notes.sort_unstable();
    scene.notes.dedup();
    match damaged {
        0 => {}
        1 => scene.notes.push("1 body could not be read and is not shown.".into()),
        n => scene.notes.push(format!("{n} bodies could not be read and are not shown.")),
    }
    scene
}

/// How many points of a body are compared with another.
const SAMPLES: usize = 64;
/// As many of them may be off.
const MISSES: usize = SAMPLES / 16;
/// How far triangles may be from a surface they show, as a part of the sizes of
/// the other body and of the own one.
const NEAR: [f64; 2] = [4e-4, 1e-2];
/// The boxes of two levels of a body differ by less than this part of its size.
const SAME_BOX: f64 = 1e-3;
const SAME_AREA: f64 = 0.03;
/// All comparisons together take about a second at the most.
const MOST_WORK: usize = 50_000_000;

struct Body {
    number: u64,
    scene: Scene,
    low: [f64; 3],
    high: [f64; 3],
    area: f64,
    triangles: usize,
}

impl Body {
    fn new(number: u64, scene: Scene) -> Self {
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for position in scene.meshes.iter().flat_map(|mesh| &mesh.positions) {
            for k in 0..3 {
                low[k] = low[k].min(position[k]);
                high[k] = high[k].max(position[k]);
            }
        }
        let triangles = scene.meshes.iter().map(|mesh| mesh.triangles.len()).sum();
        let area = corners(&scene.meshes).map(|[a, b, c]| length(cross(minus(b, a), minus(c, a))) / 2.0).sum();
        Self { number, scene, low, high, area, triangles }
    }

    fn size(&self) -> f64 {
        length(minus(self.high, self.low))
    }

    /// A body whose places are not simply those of its points cannot be compared.
    fn can_compare(&self) -> bool {
        self.triangles > 0 && self.scene.nodes.iter().filter(|node| !node.meshes.is_empty()).count() == 1 && self.scene.nodes.iter().all(|node| node.placement == uniview_model::IDENTITY && node.visible)
    }

    /// Whether `other` shows all there is of this body.
    fn is_in(&self, other: &Self, work: &mut usize) -> bool {
        let near = (NEAR[0] * other.size()).min(NEAR[1] * self.size());
        if (0..3).any(|k| self.low[k] < other.low[k] - near || self.high[k] > other.high[k] + near) {
            return false;
        }
        let same_box = SAME_BOX * self.size();
        let is_level = (0..3).all(|k| (self.low[k] - other.low[k]).abs() <= same_box && (self.high[k] - other.high[k]).abs() <= same_box)
            && (self.area - other.area).abs() <= SAME_AREA * other.area;
        // The middles of coarse triangles are beside a round surface.
        let allowed = if is_level { SAMPLES / 2 } else { MISSES };
        let step = (2 * self.triangles).div_ceil(SAMPLES);
        // A corner of every second triangle, and the middle of the others.
        let points = corners(&self.scene.meshes).flat_map(|[a, b, c]| [a, [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0)]);
        let (mut compared, mut missed) = (0, 0);
        for point in points.step_by(step | 1) {
            *work += other.triangles;
            if *work > MOST_WORK {
                return false;
            }
            compared += 1;
            if !corners(&other.scene.meshes).any(|triangle| is_near(point, triangle, near)) {
                missed += 1;
                if missed > allowed {
                    return false;
                }
            }
        }
        missed * SAMPLES <= allowed * compared
    }
}

/// Some files have a body several times: in two levels of detail, or also as it
/// was before others were joined to it. Which ones are to be shown.
fn without_copies(bodies: &[Body]) -> Vec<bool> {
    let mut kept = vec![true; bodies.len()];
    let mut order: Vec<usize> = (0..bodies.len()).filter(|i| bodies[*i].can_compare()).collect();
    // A body can only be part of one that is as large, and the finer one stays.
    order.sort_by(|a, b| bodies[*b].triangles.cmp(&bodies[*a].triangles));
    let mut work = 0;
    for (place, i) in order.iter().enumerate() {
        let body = &bodies[*i];
        kept[*i] = !order[..place].iter().filter(|other| kept[**other]).any(|other| bodies[*other].number == body.number || body.is_in(&bodies[*other], &mut work));
    }
    kept
}

type Point = [f64; 3];

fn corners(meshes: &[Mesh]) -> impl Iterator<Item = [Point; 3]> + '_ {
    meshes.iter().flat_map(|mesh| mesh.triangles.iter().map(|triangle| triangle.map(|i| mesh.positions[i as usize])))
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(v: Point) -> f64 {
    dot(v, v).sqrt()
}

fn is_near(point: Point, [a, b, c]: [Point; 3], near: f64) -> bool {
    // Most triangles are far off, and that is quick to see.
    if (0..3).any(|k| point[k] < a[k].min(b[k]).min(c[k]) - near || point[k] > a[k].max(b[k]).max(c[k]) + near) {
        return false;
    }
    let (u, v, w) = (minus(b, a), minus(c, a), minus(point, a));
    let normal = cross(u, v);
    let square = dot(normal, normal);
    if square > 0.0 && dot(w, normal).powi(2) <= near * near * square {
        let (x, y) = (dot(cross(w, v), normal), dot(cross(u, w), normal));
        if x >= 0.0 && y >= 0.0 && x + y <= square {
            return true;
        }
    }
    [(a, b), (b, c), (c, a)].into_iter().any(|(from, to)| {
        let (side, way) = (minus(to, from), minus(point, from));
        let part = dot(way, side) / dot(side, side).max(f64::MIN_POSITIVE);
        length(minus(way, side.map(|s| s * part.clamp(0.0, 1.0)))) <= near
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_documents() {
        let words = |words: &[u32]| words.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>();
        let old = words(&[7, 2, 501, 24, 502, 28, 1, 2]);
        assert_eq!(entries(&old).unwrap(), [Entry { number: 501, start: 24 }, Entry { number: 502, start: 28 }]);
        assert_eq!(documents(&old, &entries(&old).unwrap()), [(501, &old[24..28]), (502, &old[28..])]);
        assert_eq!(entries(&words(&[8, 1, 0, 501, 20])).unwrap(), [Entry { number: 501, start: 20 }]);
        assert_eq!(entries(&words(&[9, 1, 0, 501, 1, 28, 0])).unwrap(), [Entry { number: 501 + (1 << 32), start: 28 }]);
        assert!(entries(&words(&[8, 2, 0, 501, 20])).is_none() && entries(&words(&[8, u32::MAX, 0, 501, 20])).is_none());
        assert!(!is_at_start(&old));
    }

    #[test]
    fn knows_when_a_point_is_on_a_triangle() {
        let triangle = [[0.0; 3], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
        for (point, expected) in [([1.0, 1.0, 0.05], true), ([1.0, 1.0, 0.2], false), ([2.05, 2.0, 0.0], true), ([3.0, 3.0, 0.0], false), ([-0.05, 0.0, 0.0], true), ([-0.2, 0.0, 0.0], false)] {
            assert_eq!(is_near(point, triangle, 0.1), expected, "{point:?}");
        }
    }
}
