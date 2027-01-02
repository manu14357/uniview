//! OBJ files: lines of text with points, and faces and lines between them.

use std::collections::HashMap;

use uniview_model::{Mesh, Node, Scene, DEFAULT_COLOR};

use crate::corners::Corners;
use crate::{number, numbers, polygon, ReadError, MANY_TRIANGLES};

const EMPTY: ReadError = ReadError("This OBJ file holds no faces and no lines.");
/// What tells an OBJ file is before this.
const START: usize = 64 * 1024;
/// More parts than this are shown as one: no tree can show them.
const MOST_PARTS: usize = 20_000;
/// Stands for a corner without a direction.
const NONE: u32 = u32::MAX;

/// Whether the text has lines with points.
pub fn is_obj(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(START)];
    !start.contains(&0) && start.split(|byte| *byte == b'\n').any(|line| {
        let line = line.trim_ascii_start();
        line.starts_with(b"mtllib ") || line.strip_prefix(b"v").is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_whitespace) && numbers(rest).is_some())
    })
}

/// A part of the model, by the name that the file gives to its faces.
struct Part {
    name: String,
    mesh: Mesh,
    corners: Corners,
    lines: Vec<Vec<[f64; 3]>>,
    /// Whether all corners have a direction.
    has_normals: bool,
}

#[derive(Default)]
struct Parts {
    list: Vec<Part>,
    by_name: HashMap<Vec<u8>, usize>,
    current: usize,
}

impl Parts {
    /// From here on, faces are of the part with this name.
    fn select(&mut self, name: &[u8]) {
        if let Some(known) = self.by_name.get(name) {
            self.current = *known;
        } else if self.list.len() < MOST_PARTS {
            self.current = self.list.len();
            self.by_name.insert(name.to_vec(), self.current);
            let name = String::from_utf8_lossy(name).into_owned();
            self.list.push(Part { name, mesh: Mesh::default(), corners: Corners::new(0), lines: Vec::new(), has_normals: true });
        }
    }

    fn get(&mut self) -> &mut Part {
        if self.list.is_empty() {
            self.select(b"");
        }
        &mut self.list[self.current]
    }
}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let (mut points, mut colors, mut normals) = (Vec::<[f64; 3]>::new(), Vec::<[u8; 4]>::new(), Vec::<[f32; 3]>::new());
    let mut parts = Parts::default();
    // Groups are parts only where the file does not name objects.
    let mut has_objects = false;
    let mut materials = None;
    let mut corners: Vec<(u32, u32)> = Vec::new();
    let mut joined = Vec::new();
    for line in bytes.split(|byte| matches!(byte, b'\n' | b'\r')) {
        // A line can go on in the next one.
        if let Some(start) = line.strip_suffix(b"\\") {
            joined.extend_from_slice(start);
            joined.push(b' ');
            continue;
        }
        let whole;
        let line = if joined.is_empty() {
            line
        } else {
            joined.extend_from_slice(line);
            whole = std::mem::take(&mut joined);
            &whole
        };
        let line = line.trim_ascii();
        let (word, rest) = line.split_at(line.iter().position(u8::is_ascii_whitespace).unwrap_or(line.len()));
        match word {
            b"v" => {
                // A point that cannot be read still counts.
                points.push(numbers(rest).filter(|p| p.iter().all(|v| v.is_finite())).unwrap_or_default().map(f64::from));
                let color = color(rest);
                if color.is_some() || !colors.is_empty() {
                    colors.resize(points.len() - 1, DEFAULT_COLOR);
                    colors.push(color.unwrap_or(DEFAULT_COLOR));
                }
            }
            b"vn" => normals.push(numbers(rest).unwrap_or_default()),
            b"f" => {
                corners.clear();
                corners.extend(words(rest).filter_map(|word| corner(word, points.len(), normals.len())));
                parts.get().add(&corners, &points, &colors, &normals);
            }
            b"l" => {
                let line: Vec<[f64; 3]> = words(rest).filter_map(|word| corner(word, points.len(), 0)).map(|(point, _)| points[point as usize]).collect();
                if line.len() > 1 {
                    parts.get().lines.push(line);
                }
            }
            b"o" => {
                has_objects = true;
                parts.select(rest.trim_ascii());
            }
            b"g" if !has_objects => parts.select(rest.trim_ascii()),
            b"mtllib" => materials = Some(String::from_utf8_lossy(rest.trim_ascii()).into_owned()),
            _ => {}
        }
    }
    let mut scene = Scene { version: "OBJ".into(), y_up: true, ..Scene::default() };
    scene.pack_early();
    let root = scene.add_node(Node::new("Model", None));
    parts.list.retain(|part| !part.mesh.triangles.is_empty() || !part.lines.is_empty());
    let is_single = parts.list.len() == 1;
    let has_many = parts.list.iter().map(|part| part.mesh.triangles.len()).sum::<usize>() > MANY_TRIANGLES;
    for (i, part) in parts.list.into_iter().enumerate() {
        let node = match &*part.name {
            _ if is_single => root,
            "" => scene.add_node(Node::new(format!("Part {}", i + 1), Some(root))),
            name => scene.add_node(Node::new(name, Some(root))),
        };
        let mesh = scene.add_mesh(part.finish(has_many));
        scene.nodes[node as usize].meshes.push(mesh);
        scene.look();
    }
    if scene.mesh_count() == 0 {
        return Err(EMPTY);
    }
    if let Some(materials) = materials.filter(|_| colors.is_empty()) {
        let name = materials.rsplit(['/', '\\']).next().unwrap_or_default();
        scene.notes.push(format!("The colours of this model are in another file, {name}, and are not shown."));
    }
    Ok(scene)
}

fn words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty())
}

/// Some programs write red, green and blue after the place of a point.
fn color(rest: &[u8]) -> Option<[u8; 4]> {
    let mut words = words(rest).skip(3);
    let mut next = || number(words.next()?).filter(|v| (0.0..=1.0).contains(v)).map(|v| (v * 255.0).round() as u8);
    Some([next()?, next()?, next()?, 255])
}

/// The numbers of the point and of the direction of a corner such as `3/1/2`,
/// counted from 0.
fn corner(word: &[u8], points: usize, normals: usize) -> Option<(u32, u32)> {
    let mut parts = word.split(|byte| *byte == b'/');
    // Below zero they count back from the last one.
    let index = |part: &[u8], count: usize| {
        let number: i64 = std::str::from_utf8(part).ok()?.parse().ok()?;
        let index = if number < 0 { number + count as i64 } else { number - 1 };
        u32::try_from(index).ok().filter(|index| (*index as usize) < count)
    };
    let point = index(parts.next()?, points)?;
    Some((point, parts.nth(1).and_then(|part| index(part, normals)).unwrap_or(NONE)))
}

impl Part {
    fn add(&mut self, corners: &[(u32, u32)], points: &[[f64; 3]], colors: &[[u8; 4]], normals: &[[f32; 3]]) {
        if corners.len() < 3 {
            return;
        }
        if !colors.is_empty() && self.mesh.colors.is_empty() {
            self.mesh.colors.resize(self.mesh.positions.len(), DEFAULT_COLOR);
        }
        let mut number = |(point, normal): (u32, u32)| {
            let (number, is_new) = self.corners.number([point, normal, 0, 0]);
            if is_new {
                self.mesh.positions.push(points[point as usize]);
                self.mesh.normals.push(normals.get(normal as usize).copied().unwrap_or_default());
                self.has_normals &= normal != NONE;
                if !colors.is_empty() {
                    self.mesh.colors.push(colors.get(point as usize).copied().unwrap_or(DEFAULT_COLOR));
                }
            }
            number
        };
        let mut triangles = |t: [usize; 3]| {
            let triangle = t.map(|i| number(corners[i]));
            self.mesh.triangles.push(triangle);
        };
        match corners.len() {
            3 => triangles([0, 1, 2]),
            _ => {
                let around: Vec<[f64; 3]> = corners.iter().map(|(point, _)| points[*point as usize]).collect();
                polygon::triangles(&around).into_iter().for_each(&mut triangles);
            }
        }
    }

    fn finish(self, without_edges: bool) -> Mesh {
        let Self { mut mesh, lines, has_normals, .. } = self;
        if !has_normals {
            mesh.normals = Vec::new();
        }
        if mesh.triangles.is_empty() || without_edges {
            mesh.edges = Some(lines);
        }
        mesh
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A cube with a side each way to write a face.
    pub const CUBE: &str = "# A cube\nmtllib cube.mtl\nv 0 0 0\nv 10 0 0\nv 0 10 0\nv 10 10 0\nv 0 0 10\nv 10 0 10\nv 0 10 10\nv 10 10 10\n\
        g box\nusemtl red\nf 1 3 4 2\nf 5/1 6/1 8/1 7/1\nf 1 2 6 5\ng box lid\nf -6 -2 -1 -5\nf 1 5 7 \\\n3\nf 2 4 8 6\n";

    fn names(scene: &Scene) -> Vec<&str> {
        scene.nodes.iter().map(|node| &*node.name).collect()
    }

    #[test]
    fn reads_faces_in_groups() {
        let scene = read(CUBE.as_bytes()).unwrap();
        assert_eq!((names(&scene), scene.y_up), (vec!["Model", "box", "box lid"], true));
        assert_eq!(scene.meshes.iter().map(|mesh| (mesh.positions.len(), mesh.triangles.len())).collect::<Vec<_>>(), [(8, 6), (8, 6)]);
        assert_eq!(scene.notes, ["The colours of this model are in another file, cube.mtl, and are not shown."]);
        // With objects, groups are not parts.
        let scene = read(CUBE.replace("# A cube", "o cube").as_bytes()).unwrap();
        assert_eq!((names(&scene), scene.meshes[0].triangles.len(), scene.meshes[0].edges.is_none()), (vec!["Model"], 12, true));
    }

    #[test]
    fn keeps_directions_colors_and_lines() {
        let scene = read(b"v 0 0 0 1 0 0\nv 1 0 0 0 0.5 0\nv 0 1 0\nvn 0 0 1\nvn 0 1 0\nf 1//1 2//1 3//2\r\nl 1 2 3\n").unwrap();
        let mesh = &scene.meshes[0];
        assert_eq!(mesh.normals, [[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]]);
        assert_eq!(mesh.colors, [[255, 0, 0, 255], [0, 128, 0, 255], DEFAULT_COLOR]);
        let scene = read(b"v 0 0 0\nv 1 0 0\nl 1 2\n").unwrap();
        assert_eq!(scene.meshes[0].edges, Some(vec![vec![[0.0; 3], [1.0, 0.0, 0.0]]]));
    }

    #[test]
    fn survives_wrong_numbers() {
        assert_eq!(read(b"v 0 0 0\nf 1 2 3\nf 0 0 0\nf\nl 1\n").unwrap_err(), EMPTY);
        let scene = read(b"v 0 0 0\nv 1 0 0\nv x 1 nan\nv 0 1 0\nf 1 2 4 99999999999999999999 -77\nf 1 2 3\n").unwrap();
        assert_eq!(scene.meshes[0].triangles.len(), 2);
        for end in 0..CUBE.len() {
            let _ = crate::read(&CUBE.as_bytes()[..end]);
        }
    }
}
