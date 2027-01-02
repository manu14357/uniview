//! Polygon meshes: points and corners as the file has them, put into the
//! viewer's form.

use uniview_model::Mesh;

use crate::layer::{Field, Real};
use crate::material::encoded;
use crate::polygon::cut;
use crate::skin::Turn;
use crate::stage::{Stage, Value};
use crate::subdivide;

/// Copies of a point with different normals or colours that are compared.
const MOST_COPIES: usize = 32;

/// With fewer triangles than this, the ends of leaves are worth a line. With
/// more than the second number it takes too long to tell.
const LEAVES: std::ops::Range<usize> = 2000..400_000;

/// The colours of a mesh: one for all faces, and others for some of them.
#[derive(Clone, Default)]
pub struct Paint<'p, 'a> {
    /// `None` leaves the colour to the mesh.
    pub whole: Option<[u8; 4]>,
    pub opacity: f64,
    pub parts: Vec<(Value<'p, 'a>, Option<[u8; 4]>)>,
}

/// How values spread over a mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Per {
    Mesh,
    Face,
    Point,
    Corner,
}

struct Counts {
    faces: usize,
    points: usize,
    corners: usize,
}

struct Spread<T> {
    values: Vec<T>,
    indices: Option<Vec<i32>>,
    per: Per,
}

impl<T: Copy> Spread<T> {
    fn new(values: Vec<T>, indices: Option<Vec<i32>>, stated: Option<&str>, counts: &Counts) -> Option<Self> {
        let count = indices.as_ref().map_or(values.len(), Vec::len);
        let fits = |per| match per {
            Per::Mesh => count >= 1,
            Per::Face => count == counts.faces,
            Per::Point => count == counts.points,
            Per::Corner => count == counts.corners,
        };
        let stated = match stated {
            Some("constant") => Some(Per::Mesh),
            Some("uniform") => Some(Per::Face),
            Some("vertex" | "varying") => Some(Per::Point),
            Some("faceVarying") => Some(Per::Corner),
            _ => None,
        };
        // Files that state nothing or something wrong are told by the count.
        let per = stated.filter(|per| fits(*per)).or_else(|| match count {
            0 => None,
            1 => Some(Per::Mesh),
            _ => [Per::Point, Per::Corner, Per::Face].into_iter().find(|per| fits(*per)),
        })?;
        Some(Self { values, indices, per })
    }

    fn get(&self, face: usize, point: usize, corner: usize) -> Option<T> {
        let at = match self.per {
            Per::Mesh => 0,
            Per::Face => face,
            Per::Point => point,
            Per::Corner => corner,
        };
        match &self.indices {
            Some(indices) => self.values.get(usize::try_from(*indices.get(at)?).ok()?).copied(),
            None => self.values.get(at).copied(),
        }
    }
}

/// A primvar's values, its indices, and how they spread.
fn primvar<T: Real, const N: usize>(stage: &Stage, prim: u32, name: &str, counts: &Counts) -> Option<Spread<[T; N]>> {
    let values = stage.value(prim, name)?.reals()?;
    let indices = stage.value(prim, &format!("{name}:indices")).and_then(|v| v.integers());
    Spread::new(values, indices, stage.about(prim, name, Field::Interpolation).as_deref(), counts)
}

/// Everything that decides what a mesh looks like: two meshes with the same
/// key are one.
pub fn key(stage: &Stage, prim: u32, paint: &Paint) -> Vec<u64> {
    const NAMES: [&str; 19] = [
        "points",
        "faceVertexCounts",
        "faceVertexIndices",
        "surfaceFaceVertexIndices",
        "tetVertexIndices",
        "holeIndices",
        "orientation",
        "normals",
        "primvars:normals",
        "primvars:normals:indices",
        "subdivisionScheme",
        "creaseIndices",
        "creaseLengths",
        "cornerIndices",
        "interpolateBoundary",
        "primvars:displayColor",
        "primvars:displayColor:indices",
        "primvars:displayOpacity",
        "primvars:displayOpacity:indices",
    ];
    let color = |c: Option<[u8; 4]>| c.map_or(0, u32::from_le_bytes);
    let mut key = Vec::with_capacity(44);
    let mut push = |value: Option<Value>| {
        let (entry, raw) = value.map_or((u32::MAX, 0), |v| v.key());
        key.extend([u64::from(entry), raw]);
    };
    // With a colour from a material that of the mesh does not matter.
    let used = if paint.whole.is_some() { NAMES.len() - 4 } else { NAMES.len() };
    NAMES[..used].iter().for_each(|name| push(stage.value(prim, name)));
    for name in ["normals", "primvars:normals", "primvars:displayColor"] {
        let word = stage.about(prim, name, Field::Interpolation).unwrap_or_default();
        key.push(u64::from(word.bytes().next().unwrap_or_default()) << 8 | word.len() as u64);
    }
    if !paint.parts.is_empty() {
        key.push(u64::from(color(paint.whole)));
        for (faces, c) in &paint.parts {
            let (entry, raw) = faces.key();
            key.extend([u64::from(entry), raw, u64::from(color(*c))]);
        }
    }
    key
}

/// What a mesh is made of after checking it.
pub struct Polygons {
    pub points: Vec<[f64; 3]>,
    /// Per face its first corner, and the end of the last one.
    pub starts: Vec<u32>,
    pub corners: Vec<u32>,
    /// Faces of the file that the ones here are parts of.
    pub origin: Vec<u32>,
}

impl Polygons {
    pub fn faces(&self) -> impl Iterator<Item = (usize, std::ops::Range<usize>)> + '_ {
        self.starts.windows(2).enumerate().map(|(face, ends)| (face, ends[0] as usize..ends[1] as usize))
    }
}

/// Whether a mesh is mostly ends, as grass and leaves are: with a line along
/// each of them it would be all black. `points` is how many the file has.
fn is_foliage(mesh: &Mesh, points: usize) -> bool {
    // Faces that hang together share most of their points, and files in which
    // no face shares any say nothing: a leaf has four points for two triangles.
    if points < mesh.triangles.len() || points * 10 > mesh.triangles.len() * 21 {
        return false;
    }
    let mix = |hash: u64, value: u64| (hash ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    let positions = &mesh.positions;
    let same_place = |a: u32, b: u32| positions[a as usize] == positions[b as usize];
    let mut places = Numbers::new(positions.len());
    let welded: Vec<u32> = (0..positions.len() as u32)
        .map(|i| {
            let hash = positions[i as usize].iter().fold(0, |hash, c| mix(hash, c.to_bits()));
            places.first(hash, i, |other| same_place(i, other))
        })
        .collect();
    // Each side is there once for each triangle that has it.
    let side = |i: u32| {
        let triangle = mesh.triangles[i as usize / 3];
        let [a, b] = [i as usize % 3, (i as usize + 1) % 3].map(|k| welded[triangle[k] as usize]);
        (a.min(b), a.max(b))
    };
    let count = mesh.triangles.len() * 3;
    let mut sides = Numbers::new(count);
    let mut times = vec![0u8; count];
    for i in 0..count as u32 {
        let (a, b) = side(i);
        let first = sides.first(mix(mix(0, u64::from(a)), u64::from(b)), i, |other| side(other) == (a, b));
        times[first as usize] = times[first as usize].saturating_add(1);
    }
    times.iter().filter(|times| **times == 1).count() * 2 > mesh.triangles.len()
}

/// Numbers of things, found by what they are.
struct Numbers {
    table: Vec<u32>,
}

impl Numbers {
    fn new(count: usize) -> Self {
        Self { table: vec![u32::MAX; (count * 2).next_power_of_two()] }
    }

    /// The first of those that are the same as `number`, which may be itself.
    fn first(&mut self, hash: u64, number: u32, is_same: impl Fn(u32) -> bool) -> u32 {
        let last = self.table.len() - 1;
        let mut at = hash as usize & last;
        loop {
            match self.table[at] {
                u32::MAX => {
                    self.table[at] = number;
                    return number;
                }
                other if is_same(other) => return other,
                _ => at = (at + 1) & last,
            }
        }
    }
}

/// The triangles that only one of the tetrahedra has.
fn outside(solids: &[[f64; 4]]) -> Option<Vec<i32>> {
    let mut faces: Vec<([i32; 3], [i32; 3])> = Vec::with_capacity(solids.len() * 4);
    for solid in solids {
        let [a, b, c, d] = solid.map(|i| i as i32);
        for face in [[a, c, b], [a, b, d], [b, c, d], [a, d, c]] {
            let mut key = face;
            key.sort_unstable();
            faces.push((key, face));
        }
    }
    faces.sort_unstable();
    let alone = faces.chunk_by(|a, b| a.0 == b.0).filter(|same| same.len() == 1);
    Some(alone.flat_map(|same| same[0].1).collect::<Vec<_>>()).filter(|corners| !corners.is_empty())
}

/// The points of a mesh in millimetres. `None` for a mesh without any.
pub fn points(stage: &Stage, prim: u32, unit: f64) -> Option<Vec<[f64; 3]>> {
    let mut points: Vec<[f64; 3]> = stage.value(prim, "points")?.reals()?;
    for point in &mut points {
        *point = point.map(|c| if c.is_finite() { c * unit } else { 0.0 });
    }
    (!points.is_empty()).then_some(points)
}

/// Builds a mesh from its points, and where bones moved those from the turn of
/// each. `refine` is how many corners meshes may still
/// get to make them smooth. Sets `lost` if faces had to be left out.
pub fn build(
    stage: &Stage,
    prim: u32,
    points: Vec<[f64; 3]>,
    turns: &[Turn],
    paint: &Paint,
    refine: &mut usize,
    lost: &mut bool,
) -> Option<Mesh> {
    let corners = stage.value(prim, "faceVertexIndices").and_then(|v| v.integers());
    let (corners, sizes) = match corners {
        Some(corners) => (corners, stage.value(prim, "faceVertexCounts")?.integers()?),
        // A body of tetrahedra may state the triangles on its outside.
        None => {
            let stated = stage.value(prim, "surfaceFaceVertexIndices").and_then(|v| v.integers()).filter(|c| !c.is_empty());
            let corners = stated.or_else(|| outside(&stage.value(prim, "tetVertexIndices")?.reals()?))?;
            let sizes = vec![3; corners.len() / 3];
            (corners, sizes)
        }
    };
    let counts = Counts { faces: sizes.len(), points: points.len(), corners: corners.len() };
    let mut holes = stage.value(prim, "holeIndices").and_then(|v| v.integers()).unwrap_or_default();
    holes.sort_unstable();
    let mut polygons = Polygons { points, starts: vec![0], corners: Vec::with_capacity(corners.len()), origin: Vec::with_capacity(sizes.len()) };
    // Where each corner is in the file, once faces are left out.
    let mut moved: Option<Vec<u32>> = None;
    let mut at = 0usize;
    for (face, size) in sizes.iter().enumerate() {
        let end = at.saturating_add(usize::try_from(*size).unwrap_or(0));
        let Some(face_corners) = corners.get(at..end) else {
            *lost = true;
            break;
        };
        let good = face_corners.iter().all(|c| (*c as u32 as usize) < counts.points);
        *lost |= !good;
        if good && face_corners.len() > 2 && (holes.is_empty() || holes.binary_search(&(face as i32)).is_err()) {
            if let Some(moved) = &mut moved {
                moved.extend(at as u32..end as u32);
            }
            polygons.corners.extend(face_corners.iter().map(|c| *c as u32));
            polygons.starts.push(polygons.corners.len() as u32);
            polygons.origin.push(face as u32);
        } else if moved.is_none() {
            moved = Some((0..at as u32).collect());
        }
        at = end;
    }
    if polygons.origin.is_empty() {
        return None;
    }

    let mut normals = primvar::<f32, 3>(stage, prim, "primvars:normals", &counts);
    if normals.is_none() {
        normals = stage.value(prim, "normals").and_then(|v| v.reals()).and_then(|values| {
            let stated = stage.about(prim, "normals", Field::Interpolation);
            Spread::new(values, None, stated.as_deref().or(Some("vertex")), &counts)
        });
    }
    let colors = colors(stage, prim, paint, &counts);

    let scheme = stage.value(prim, "subdivisionScheme").and_then(|v| v.word());
    let mut rounded = matches!(scheme.as_deref(), Some("catmullClark" | "loop")) && normals.is_none();
    if rounded {
        let creases = subdivide::Creases::read(stage, prim, polygons.points.len());
        rounded = creases.is_empty();
        let plain = colors.as_ref().is_none_or(|c| matches!(c.per, Per::Mesh | Per::Face));
        if plain && scheme.as_deref() == Some("catmullClark") {
            subdivide::refine(&mut polygons, creases, refine);
            moved = None;
        }
    }
    let turned = stage.value(prim, "orientation").and_then(|v| v.word()).is_some_and(|w| w == "leftHanded");
    let normals = normals.map(|n| Normals { of: n, turns });
    let mut mesh = assemble(&polygons, moved.as_deref(), normals.as_ref(), colors.as_ref(), turned);
    if rounded {
        // The real surface has no edges but its ends.
        mesh.edges = Some(subdivide::ends(&polygons));
        mesh.normals = subdivide::normals(&mesh);
    } else if LEAVES.contains(&mesh.triangles.len()) && is_foliage(&mesh, polygons.points.len()) {
        mesh.edges = Some(Vec::new());
    }
    Some(mesh)
}

fn colors(stage: &Stage, prim: u32, paint: &Paint, counts: &Counts) -> Option<Spread<[u8; 4]>> {
    let open = uniview_model::DEFAULT_COLOR;
    if !paint.parts.is_empty() {
        let mut faces = vec![paint.whole.unwrap_or(open); counts.faces];
        for (list, color) in &paint.parts {
            for face in list.integers().unwrap_or_default() {
                if let Some(face) = usize::try_from(face).ok().and_then(|f| faces.get_mut(f)) {
                    *face = color.unwrap_or(open);
                }
            }
        }
        return Some(Spread { values: faces, indices: None, per: Per::Face });
    }
    if paint.whole.is_some() {
        return None;
    }
    let colors = primvar::<f64, 3>(stage, prim, "primvars:displayColor", counts).filter(|c| c.per != Per::Mesh)?;
    let opacity = primvar::<f64, 1>(stage, prim, "primvars:displayOpacity", counts);
    let encode = |[r, g, b]: [f64; 3], a: f64| encoded([r, g, b], a * paint.opacity);
    match opacity {
        Some(o) if o.per == Per::Mesh => {
            let o = o.get(0, 0, 0).map_or(1.0, |[o]| o);
            Some(Spread { values: colors.values.iter().map(|c| encode(*c, o)).collect(), indices: colors.indices, per: colors.per })
        }
        Some(o) if o.per == colors.per => {
            let count = colors.indices.as_ref().map_or(colors.values.len(), Vec::len);
            let one = |i: usize| encode(colors.get(i, i, i).unwrap_or_default(), o.get(i, i, i).map_or(1.0, |[o]| o));
            Some(Spread { values: (0..count).map(one).collect(), indices: None, per: colors.per })
        }
        _ => Some(Spread { values: colors.values.iter().map(|c| encode(*c, 1.0)).collect(), indices: colors.indices, per: colors.per }),
    }
}

/// The colour of each of the points of a cloud, if they have several.
pub fn point_colors(stage: &Stage, prim: u32, paint: &Paint, count: usize) -> Option<Vec<[u8; 4]>> {
    let colors = colors(stage, prim, paint, &Counts { faces: 0, points: count, corners: 0 })?;
    (0..count).map(|i| colors.get(0, i, 0)).collect()
}

struct Normals<'t> {
    of: Spread<[f32; 3]>,
    turns: &'t [Turn],
}

impl Normals<'_> {
    /// The normal as the file has it, for comparing.
    fn stated(&self, face: usize, point: usize, corner: usize) -> [f32; 3] {
        self.of.get(face, point, corner).unwrap_or_default()
    }

    /// Follows the bones and gives it length 1.
    fn finish(&self, n: [f32; 3], point: usize) -> [f32; 3] {
        let n = self.turns.get(point).map_or(n, |turn| turn.map(|row| row[0] * n[0] + row[1] * n[1] + row[2] * n[2]));
        let length = n.iter().map(|c| c * c).sum::<f32>().sqrt();
        // A normal without length would leave its faces black.
        if length > 1e-12 && length.is_finite() { n.map(|c| c / length) } else { [0.0, 0.0, 1.0] }
    }
}

/// Triangles with one vertex for each different pair of normal and colour at
/// a point.
fn assemble(
    polygons: &Polygons,
    moved: Option<&[u32]>,
    normals: Option<&Normals>,
    colors: Option<&Spread<[u8; 4]>>,
    turned: bool,
) -> Mesh {
    const NONE: u32 = u32::MAX;
    let Polygons { points, corners, origin, .. } = polygons;
    let mut mesh = Mesh::default();
    mesh.triangles.reserve(corners.len().saturating_sub(2 * origin.len()));
    let in_file = |corner: usize| moved.map_or(corner, |m| m[corner] as usize);
    // Per corner its vertex, or nothing if the vertices are the points.
    let mut vertices: Vec<u32> = Vec::new();
    let by_point = |per: Option<Per>| matches!(per, None | Some(Per::Point | Per::Mesh));
    if by_point(normals.map(|n| n.of.per)) && by_point(colors.map(|c| c.per)) {
        let mut used = vec![false; points.len()];
        corners.iter().for_each(|c| used[*c as usize] = true);
        let mut place = Vec::new();
        if used.iter().all(|u| *u) {
            mesh.positions.clone_from(points);
        } else {
            place = vec![NONE; points.len()];
            for (point, _) in used.iter().enumerate().filter(|(_, u)| **u) {
                place[point] = mesh.positions.len() as u32;
                mesh.positions.push(points[point]);
            }
            vertices = corners.iter().map(|c| place[*c as usize]).collect();
        }
        let each = || (0..points.len()).filter(|p| place.is_empty() || place[*p] != NONE);
        if let Some(normals) = normals {
            mesh.normals = each().map(|p| normals.finish(normals.stated(0, p, 0), p)).collect();
        }
        if let Some(colors) = colors {
            mesh.colors = each().map(|p| colors.get(0, p, 0).unwrap_or_default()).collect();
        }
    } else {
        // The vertices of a point hang together in a list.
        let mut first = vec![NONE; points.len()];
        let mut next: Vec<u32> = Vec::with_capacity(points.len());
        let mut owners: Vec<u32> = Vec::with_capacity(points.len());
        vertices.reserve(corners.len());
        for (face, range) in polygons.faces() {
            let face = origin[face] as usize;
            for corner in range {
                let point = corners[corner] as usize;
                let normal = normals.map(|n| n.stated(face, point, in_file(corner)));
                let color = colors.map(|c| c.get(face, point, in_file(corner)).unwrap_or_default());
                let same = |v: usize| normal.is_none_or(|n| mesh.normals[v] == n) && color.is_none_or(|c| mesh.colors[v] == c);
                let mut at = first[point];
                for _ in 0..MOST_COPIES {
                    if at == NONE || same(at as usize) {
                        break;
                    }
                    at = next[at as usize];
                }
                if at == NONE || !same(at as usize) {
                    at = owners.len() as u32;
                    next.push(std::mem::replace(&mut first[point], at));
                    owners.push(point as u32);
                    mesh.normals.extend(normal);
                    mesh.colors.extend(color);
                }
                vertices.push(at);
            }
        }
        mesh.positions = owners.iter().map(|p| points[*p as usize]).collect();
        if let Some(normals) = normals {
            mesh.normals.iter_mut().zip(&owners).for_each(|(n, p)| *n = normals.finish(*n, *p as usize));
        }
    }
    let vertices = if vertices.is_empty() { corners } else { &vertices };
    let mut shape = Vec::new();
    for (_, range) in polygons.faces() {
        let face = &vertices[range.clone()];
        let mut put = |[a, b, c]: [usize; 3]| mesh.triangles.push(if turned { [face[a], face[c], face[b]] } else { [face[a], face[b], face[c]] });
        if face.len() == 3 {
            put([0, 1, 2]);
        } else {
            shape.clear();
            shape.extend(corners[range].iter().map(|c| points[*c as usize]));
            cut(&shape, put);
        }
    }
    mesh
}
