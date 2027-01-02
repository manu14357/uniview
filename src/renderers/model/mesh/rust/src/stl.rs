//! STL files, binary and text: triangles and nothing else. What is often added
//! to binary ones is a colour for each triangle, for which there are two ways.

use uniview_model::{Mesh, Node, Scene, DEFAULT_COLOR};

use crate::corners::Corners;
use crate::{ReadError, MANY_TRIANGLES};

const HEADER: usize = 80;
/// The header and the number of triangles.
const START: usize = HEADER + 4;
/// The direction of a triangle, its three corners and two more bytes.
const TRIANGLE: usize = 50;
/// A text file has its first triangle before this.
const TEXT_START: usize = 4096;
/// Larger coordinates are not from an STL file.
const LARGEST: f32 = 1e12;

const EMPTY: ReadError = ReadError("This STL file holds no triangles.");

fn count(bytes: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(*bytes.get(HEADER..)?.first_chunk()?) as usize)
}

/// Whether the size of the file is just what its number of triangles needs.
pub fn is_binary(bytes: &[u8]) -> bool {
    count(bytes).and_then(|count| count.checked_mul(TRIANGLE)?.checked_add(START)) == Some(bytes.len())
}

/// Binary files can start with the same word.
pub fn is_text(bytes: &[u8]) -> bool {
    let start = bytes[..bytes.len().min(TEXT_START)].trim_ascii_start();
    let has = |word: &[u8]| start.windows(word.len()).any(|part| part.eq_ignore_ascii_case(word));
    start.get(..5).is_some_and(|word| word.eq_ignore_ascii_case(b"solid")) && (has(b"facet") || has(b"endsolid"))
}

/// Whether it can be a binary file whose number of triangles is wrong.
pub fn is_damaged_binary(bytes: &[u8]) -> bool {
    const LOOKED_AT: usize = 20;
    let triangles = bytes.get(START..).unwrap_or_default().as_chunks().0.iter().take(LOOKED_AT);
    let is_good = |v: &f32| *v == 0.0 || (1e-12..LARGEST).contains(&v.abs());
    let triangles: Vec<[f32; 12]> = triangles.map(numbers).collect();
    triangles.iter().flatten().all(is_good) && triangles.iter().any(|t| t[3..6] != t[6..9] && t[6..9] != t[9..12])
}

/// The direction and the corners, one number after the other.
fn numbers(triangle: &[u8; TRIANGLE]) -> [f32; 12] {
    let (numbers, _) = triangle.as_chunks();
    std::array::from_fn(|i| f32::from_le_bytes(numbers[i]))
}

/// How the last two bytes of a triangle say its colour.
#[derive(Clone, Copy)]
enum Colors {
    /// The highest bit is set if there is a colour; red is in the higher bits.
    OfTriangles,
    /// As Magics writes it: the highest bit is set if the triangle has that of
    /// the whole part, which is in the header; red is in the lower bits.
    OfPart([u8; 4]),
}

impl Colors {
    fn read(bytes: &[u8]) -> Self {
        const MARK: &[u8] = b"COLOR=";
        let header = &bytes[..HEADER];
        let at = header.windows(MARK.len()).position(|part| part == MARK).map(|at| at + MARK.len());
        match at.and_then(|at| header.get(at..)?.first_chunk()) {
            // Programs that do not know better write no opacity.
            Some([r, g, b, a]) => Self::OfPart([*r, *g, *b, if *a == 0 { 255 } else { *a }]),
            None => Self::OfTriangles,
        }
    }

    fn of(self, value: u16) -> [u8; 4] {
        let part = |shift: u32| ((u32::from(value >> shift) & 31) * 255 / 31) as u8;
        let has_mark = value & 0x8000 != 0;
        match self {
            Self::OfTriangles if has_mark => [part(10), part(5), part(0), 255],
            Self::OfTriangles => DEFAULT_COLOR,
            // Programs that only write the header leave the rest empty.
            Self::OfPart(color) if has_mark || value == 0 => color,
            Self::OfPart(_) => [part(0), part(5), part(10), 255],
        }
    }
}

pub fn read_binary(bytes: &[u8]) -> Result<Scene, ReadError> {
    let data = bytes.get(START..).ok_or(EMPTY)?;
    let stored = data.len() / TRIANGLE;
    let named = count(bytes).unwrap_or(0);
    // Some programs never fill in the number.
    let count = if named == 0 { stored } else { named.min(stored) };
    let colors = Colors::read(bytes);
    let mut solid = Solid::new(count);
    for triangle in data.as_chunks().0.iter().take(count) {
        let [_, _, _, corners @ ..] = numbers(triangle);
        let (corners, _) = corners.as_chunks();
        solid.add([corners[0], corners[1], corners[2]], colors.of(u16::from_le_bytes([triangle[48], triangle[49]])));
    }
    let mut scene = new_scene();
    let root = scene.add_node(Node::new("Model", None));
    solid.finish(&mut scene, root).ok_or(EMPTY)?;
    if named > stored {
        scene.notes.push(format!("This file is incomplete: it has {stored} of {named} triangles."));
    }
    Ok(scene)
}

pub fn read_text(bytes: &[u8]) -> Result<Scene, ReadError> {
    /// A triangle takes about as many bytes.
    const LENGTH: usize = 250;
    let mut scene = new_scene();
    let root = scene.add_node(Node::new("Model", None));
    let mut solids: Vec<(String, Solid)> = Vec::new();
    let mut corners: Vec<[f32; 3]> = Vec::new();
    for line in bytes.split(|byte| matches!(byte, b'\n' | b'\r')) {
        let line = line.trim_ascii();
        let (word, rest) = line.split_at(line.iter().position(u8::is_ascii_whitespace).unwrap_or(line.len()));
        if word.eq_ignore_ascii_case(b"vertex") {
            // A wrong number leaves the corner out, and with it the triangle.
            corners.extend(crate::numbers(rest));
        } else if word.eq_ignore_ascii_case(b"endloop") || word.eq_ignore_ascii_case(b"endfacet") {
            if let (Some((_, solid)), [first, rest @ ..]) = (solids.last_mut(), &corners[..]) {
                rest.windows(2).for_each(|pair| solid.add([*first, pair[0], pair[1]], DEFAULT_COLOR));
            }
            corners.clear();
        } else if word.eq_ignore_ascii_case(b"solid") {
            let size = if solids.is_empty() { bytes.len() / LENGTH } else { 0 };
            solids.push((String::from_utf8_lossy(rest.trim_ascii()).into_owned(), Solid::new(size)));
        }
    }
    solids.retain(|(_, solid)| !solid.mesh.triangles.is_empty());
    let is_single = solids.len() == 1;
    for (i, (name, solid)) in solids.into_iter().enumerate() {
        let name = if name.is_empty() { format!("Solid {}", i + 1) } else { name };
        if is_single {
            solid.finish(&mut scene, root);
        } else {
            let node = scene.add_node(Node::new(name, Some(root)));
            solid.finish(&mut scene, node);
            scene.look();
        }
    }
    if scene.mesh_count() == 0 { Err(EMPTY) } else { Ok(scene) }
}

fn new_scene() -> Scene {
    let mut scene = Scene { version: "STL".into(), ..Scene::default() };
    scene.pack_early();
    scene
}

/// The triangles of one body.
struct Solid {
    mesh: Mesh,
    corners: Corners,
    has_colors: bool,
}

impl Solid {
    fn new(triangles: usize) -> Self {
        // A closed body has half as many corners as triangles.
        let count = triangles / 2 + 2;
        let mut mesh = Mesh::default();
        mesh.positions.reserve(count);
        mesh.triangles.reserve(triangles);
        Self { mesh, corners: Corners::new(count), has_colors: false }
    }

    fn add(&mut self, corners: [[f32; 3]; 3], color: [u8; 4]) {
        if corners.iter().flatten().any(|v| !v.is_finite() || v.abs() > LARGEST) {
            return;
        }
        if color != DEFAULT_COLOR && !self.has_colors {
            self.has_colors = true;
            self.mesh.colors = vec![DEFAULT_COLOR; self.mesh.positions.len()];
        }
        let triangle = corners.map(|corner| {
            // `+ 0.0` turns -0.0 into 0.0.
            let [x, y, z] = corner.map(|v| (v + 0.0).to_bits());
            let (number, is_new) = self.corners.number([x, y, z, u32::from_le_bytes(color)]);
            if is_new {
                self.mesh.positions.push(corner.map(f64::from));
                if self.has_colors {
                    self.mesh.colors.push(color);
                }
            }
            number
        });
        if triangle[0] != triangle[1] && triangle[1] != triangle[2] && triangle[0] != triangle[2] {
            self.mesh.triangles.push(triangle);
        }
    }

    /// Gives the mesh to a node. `None` if there is nothing in it.
    fn finish(mut self, scene: &mut Scene, node: u32) -> Option<()> {
        let first = *self.mesh.colors.first().unwrap_or(&DEFAULT_COLOR);
        if self.mesh.triangles.is_empty() {
            return None;
        }
        if self.mesh.colors.iter().all(|color| *color == first) {
            self.mesh.colors = Vec::new();
            scene.nodes[node as usize].color = Some(first).filter(|color| *color != DEFAULT_COLOR);
        }
        if self.mesh.triangles.len() > MANY_TRIANGLES {
            self.mesh.edges = Some(Vec::new());
        }
        drop(self.corners);
        let mesh = scene.add_mesh(self.mesh);
        scene.nodes[node as usize].meshes.push(mesh);
        Some(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::read;

    /// The corners of a cube of 10 mm, as triangles that look outwards.
    pub fn cube() -> Vec<[[f32; 3]; 3]> {
        let corner = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 1 { 10.0 } else { 0.0 });
        const SIDES: [[usize; 4]; 6] = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        SIDES.iter().flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]]).map(|t| t.map(corner)).collect()
    }

    pub fn binary(header: &[u8], triangles: &[[[f32; 3]; 3]], color: impl Fn(usize) -> u16) -> Vec<u8> {
        let mut bytes = header.to_vec();
        bytes.resize(HEADER, 0);
        bytes.extend((triangles.len() as u32).to_le_bytes());
        for (i, triangle) in triangles.iter().enumerate() {
            bytes.extend([0; 12]);
            triangle.iter().flatten().for_each(|v| bytes.extend(v.to_le_bytes()));
            bytes.extend(color(i).to_le_bytes());
        }
        bytes
    }

    fn text(name: &str, triangles: &[[[f32; 3]; 3]]) -> String {
        let facet = |t: &[[f32; 3]; 3]| {
            let corners: String = t.iter().map(|[x, y, z]| format!("      vertex {x:e} {y:e} {z:e}\r\n")).collect();
            format!("  facet normal 0 0 0\r\n    outer loop\r\n{corners}    endloop\r\n  endfacet\r\n")
        };
        format!("solid {name}\r\n{}endsolid {name}\r\n", triangles.iter().map(facet).collect::<String>())
    }

    #[test]
    fn reads_binary_and_text_alike() {
        // The word at the start does not make it a text file.
        for file in [binary(b"solid made by a program", &cube(), |_| 0), text("", &cube()).into_bytes()] {
            let scene = read(&file).unwrap();
            assert_eq!((scene.nodes.len(), scene.nodes[0].color, scene.notes.len()), (1, None, 0));
            let mesh = &scene.meshes[0];
            assert_eq!((mesh.positions.len(), mesh.triangles.len(), mesh.colors.len()), (8, 12, 0));
            assert!(mesh.edges.is_none());
        }
    }

    #[test]
    fn has_a_part_for_every_solid_of_a_text_file() {
        let file = [text("lid", &cube()), text("nothing", &[]), text("left side", &cube())].concat().to_uppercase();
        let scene = read(file.as_bytes()).unwrap();
        assert_eq!(scene.nodes.iter().map(|node| &*node.name).collect::<Vec<_>>(), ["Model", "LID", "LEFT SIDE"]);
        assert_eq!(read(b"solid nothing\nendsolid nothing\n").unwrap_err(), EMPTY);
    }

    #[test]
    fn knows_both_ways_to_store_colors() {
        // Red for the first side, nothing for the others.
        let scene = read(&binary(b"", &cube(), |i| if i < 2 { 0x8000 | 31 << 10 } else { 0 })).unwrap();
        let mesh = &scene.meshes[0];
        assert_eq!((mesh.positions.len(), mesh.colors.len()), (12, 12));
        assert_eq!(mesh.triangles[0].map(|i| mesh.colors[i as usize]), [[255, 0, 0, 255]; 3]);
        assert_eq!(mesh.triangles[2].map(|i| mesh.colors[i as usize]), [DEFAULT_COLOR; 3]);
        let header = b"COLOR=\x10\x20\x30\xff,MATERIAL=";
        let scene = read(&binary(header, &cube(), |i| if i < 2 { 31 } else { 0x8000 })).unwrap();
        let mesh = &scene.meshes[0];
        assert_eq!(mesh.triangles[0].map(|i| mesh.colors[i as usize]), [[255, 0, 0, 255]; 3]);
        assert_eq!(mesh.triangles[2].map(|i| mesh.colors[i as usize]), [[16, 32, 48, 255]; 3]);
        // One colour for all is that of the part.
        let scene = read(&binary(header, &cube(), |_| 0x8000)).unwrap();
        assert_eq!((scene.nodes[0].color, scene.meshes[0].colors.len()), (Some([16, 32, 48, 255]), 0));
    }

    #[test]
    fn reads_what_is_there_of_a_damaged_file() {
        let whole = binary(b"", &cube(), |_| 0);
        let scene = read(&whole[..whole.len() - 70]).unwrap();
        assert_eq!((scene.meshes[0].triangles.len(), &*scene.notes[0]), (10, "This file is incomplete: it has 10 of 12 triangles."));
        let mut uncounted = whole.clone();
        uncounted[HEADER..START].fill(0);
        assert_eq!(read(&uncounted).unwrap().meshes[0].triangles.len(), 12);
        let longer = [whole.clone(), vec![7; 33]].concat();
        assert_eq!(read(&longer).unwrap().meshes[0].triangles.len(), 12);
        for end in 0..whole.len() {
            let _ = read(&whole[..end]);
        }
        let mut wrong = cube();
        wrong[3][1][2] = f32::NAN;
        assert_eq!(read(&binary(b"", &wrong, |_| 0)).unwrap().meshes[0].triangles.len(), 11);
    }
}
