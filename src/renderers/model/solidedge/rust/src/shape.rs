//! The triangles Solid Edge keeps of every body for its own display.
//!
//! `Display/Cache<body>` is a compound file of its own. Its streams `L0-T1`,
//! `L1-T1` and `L2-T1` hold the faces of the body from fine to coarse. A face
//! is a record with its style and a record of triangle strips in metres, with
//! an end mark between two strips.

use uniview_model::Mesh;

use crate::bytes::{f64_at, u32_at};
use crate::container::Container;
use crate::edges::{Edges, Weld};

const METRE: f64 = 1000.0;
/// Ends every record.
const END: u8 = 0xed;
/// The largest number stands between two strips in place of a position.
const SEPARATOR: f64 = 1e300;
/// A byte of packed data never unpacks to more than about this many.
const MOST_PACKED: usize = 1032;

/// The strips of one face.
pub struct Face<'a> {
    /// The numbers of its styles, where 0 is none: that of the body, and one
    /// of its own.
    pub styles: [u32; 2],
    pub count: usize,
    positions: &'a [u8],
    normals: &'a [u8],
}

/// The unpacked faces of a body in the finest steps there are.
pub fn unpacked(cache: &[u8]) -> Option<Vec<u8>> {
    let cache = Container::open(cache)?;
    ["L0-T1", "L1-T1", "L2-T1"].into_iter().find_map(|level| {
        let faces = unpack(&cache.stream(level)?)?;
        is_start(&faces).then_some(faces)
    })
}

/// A list of packed pieces, each with its length before and after, up to one
/// without a length.
pub fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    let mut at = 0;
    while let (Some(length), Some(packed)) = (u32_at(data, at), u32_at(data, at + 4)) {
        let (length, packed) = (length as usize, packed as usize);
        if length == 0 || packed == 0 {
            break;
        }
        let piece = data.get(at + 8..)?.get(..packed)?;
        if length > packed.saturating_mul(MOST_PACKED) {
            return None;
        }
        let from = all.len();
        all.resize(from + length, 0);
        let flags = miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER
            | miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        let (status, _, written) =
            miniz_oxide::inflate::core::decompress(&mut Default::default(), piece, &mut all[from..], 0, flags);
        if status != miniz_oxide::inflate::TINFLStatus::Done || written != length {
            return None;
        }
        at += 8 + packed;
    }
    Some(all)
}

fn is_start(faces: &[u8]) -> bool {
    u32_at(faces, 0).is_some_and(|tag| tag >> 16 == 0x0202 || tag >> 16 == 0x0201) && faces.get(4).is_some_and(|b| *b != END)
}

/// The faces up to the end, or `None` when the records make no sense.
pub fn faces(data: &[u8]) -> Option<Vec<Face<'_>>> {
    const FACE: u16 = 3;
    const BOX: usize = 6 * 8;
    let mut faces = Vec::new();
    let mut at = 4;
    while *data.get(at)? != END {
        let (tag, size) = (u32_at(data, at)?, u32_at(data, at + 4)? as usize);
        let numbers = size.checked_sub(BOX + 1)?;
        if tag as u16 != FACE || numbers < 12 {
            return None;
        }
        // Two numbers that are not needed, the styles there are, and the body.
        let style = |i: usize| if 8 + 4 * i + 4 < numbers { u32_at(data, at + 16 + 4 * i) } else { Some(0) };
        let styles = [style(0)?, style(1)?];
        at += 7 + size;
        while *data.get(at)? != END {
            let (face, next) = strips(data, at, styles)?;
            faces.extend(face);
            at = next;
        }
        at += 1;
    }
    Some(faces)
}

/// The strips at `at`, unless they are only lines, and where they end.
fn strips(data: &[u8], at: usize, styles: [u32; 2]) -> Option<(Option<Face<'_>>, usize)> {
    const OLD: u32 = 0x0201_0002;
    const NEW: u32 = 0x0203_0002;
    const NORMALS: u32 = 0x10;
    const PLACES: u32 = 0x40;
    const SIDES: u32 = 0x2;
    const HEADER: usize = 20;
    let (tag, size) = (u32_at(data, at)?, u32_at(data, at + 4)? as usize);
    let count = u32_at(data, at + 8)? as usize;
    let flags = u32_at(data, at + 16)?;
    let has = |flag: u32| usize::from(flags & flag != 0);
    let mut end = at.checked_add(8 + size)?;
    let positions = data.get(at + HEADER..)?.get(..count.checked_mul(24)?)?;
    let normals = data.get(at + HEADER + positions.len()..)?.get(..count * 12 * has(NORMALS))?;
    match tag {
        NEW => {}
        // The length that older versions state is sometimes wrong.
        OLD => end = at + HEADER + count * (24 + 12 * has(NORMALS) + 8 * has(PLACES) + has(SIDES)) + 1,
        _ => return None,
    }
    (*data.get(end.checked_sub(1)?)? == END && end > at + HEADER + positions.len()).then_some(())?;
    Some(((!normals.is_empty()).then_some(Face { styles, count, positions, normals }), end))
}

/// Whether all faces lie in one plane. Solid Edge keeps the areas between the
/// lines of a sketch like bodies, too.
pub fn is_flat(faces: &[Face]) -> bool {
    let mut normals = faces.iter().flat_map(|face| points(face.positions).zip(vectors(face.normals)));
    let mut normals = normals.by_ref().filter(|(p, _)| p[0] < SEPARATOR).map(|(_, normal)| normal);
    let Some(first) = normals.next() else { return true };
    normals.all(|n| n.iter().zip(first).all(|(a, b)| (a - b).abs() < 1e-5))
}

fn points(data: &[u8]) -> impl Iterator<Item = [f64; 3]> + '_ {
    data.as_chunks::<24>().0.iter().map(|b| [0, 8, 16].map(|at| f64_at(b, at).unwrap_or_default()))
}

fn vectors(data: &[u8]) -> impl Iterator<Item = [f32; 3]> + '_ {
    data.as_chunks::<12>().0.iter().map(|b| [0, 4, 8].map(|at| f32::from_bits(u32_at(b, at).unwrap_or_default())))
}

/// One mesh of all faces. The vertices of a face follow those of the one
/// before; [`Face::count`] says how many they are.
pub fn mesh(faces: &[Face]) -> Mesh {
    let count = faces.iter().map(|face| face.count).sum();
    let mut mesh = Mesh::default();
    mesh.positions.reserve_exact(count);
    mesh.normals.reserve_exact(count);
    mesh.triangles.reserve_exact(count);
    let mut weld = Weld::new(count);
    let mut edges = Edges::default();
    for face in faces {
        let mut normal = [0.0; 3];
        for (p, n) in points(face.positions).zip(vectors(face.normals)) {
            let at = mesh.positions.len();
            if p.iter().all(|c| c.abs() < SEPARATOR) {
                mesh.positions.push(p.map(|c| c * METRE));
                weld.add(p);
                normal = n;
            } else {
                // Vertices keep their numbers, so the mark becomes one that
                // nothing uses, at a place that makes the model no larger.
                mesh.positions.push(at.checked_sub(1).map_or([0.0; 3], |last| mesh.positions[last]));
                weld.skip();
            }
            mesh.normals.push(normal);
        }
    }
    let mut first = 0;
    for face in faces {
        let end = first + face.count;
        let mut start = first;
        for at in first..=end {
            if at == end || weld.is_skipped(at) {
                strip(start..at, &weld, &mut mesh.triangles, &mut edges);
                start = at + 1;
            }
        }
        edges.end_face();
        first = end;
    }
    mesh.edges = Some(edges.lines(&weld, &mesh.positions));
    mesh
}

fn strip(range: std::ops::Range<usize>, weld: &Weld, triangles: &mut Vec<[u32; 3]>, edges: &mut Edges) {
    // Every triangle after the first shares a side with the one before, so
    // only the others can be on the border of the face.
    let mut shared = None;
    for i in range.start..range.end.saturating_sub(2) {
        let [a, b, c] = [0, 1, 2].map(|k| weld.point(i + k));
        if a == b || b == c || a == c {
            if let Some((a, b)) = shared.take() {
                edges.add(a, b);
            }
            continue;
        }
        let [x, y, z] = [0, 1, 2].map(|k| (i + k) as u32);
        triangles.push(if (i - range.start).is_multiple_of(2) { [x, y, z] } else { [y, x, z] });
        if shared.take().is_none() {
            edges.add(a, b);
        }
        edges.add(a, c);
        shared = Some((b, c));
    }
    if let Some((a, b)) = shared {
        edges.add(a, b);
    }
}
