//! Shapes that the reader of another format found in a file, with what that
//! file says about them. It writes them as a [`Bundle`], which the viewer then
//! gives to this reader, so that the other one does not need to draw shapes.

use std::borrow::Cow;
use std::collections::HashMap;

use uniview_model::{Node, Placement, Scene};

use crate::{Exact, ReadError};

/// What a bundle starts with.
const MARK: &[u8] = b"UniView exact shapes 1\n";
/// What NX calls the attribute with the number of a body.
const NUMBER: &str = "body_id";

pub type Color = [u8; 4];

#[derive(Debug, Default, PartialEq)]
pub struct Bundle<'a> {
    /// The program that wrote the file.
    pub version: Cow<'a, str>,
    pub name: Cow<'a, str>,
    /// The bodies to draw; others in the files are left out.
    pub bodies: Vec<Body>,
    /// Uses of other files.
    pub parts: Vec<Part<'a>>,
    /// Parasolid files with the bodies.
    pub files: Vec<Cow<'a, [u8]>>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Body {
    /// Its number in the Parasolid files.
    pub number: u32,
    pub is_hidden: bool,
    pub color: Option<Color>,
    /// The colours of faces by their numbers, if they are not all the same.
    pub faces: Vec<(u32, Color)>,
}

#[derive(Debug, PartialEq)]
pub struct Part<'a> {
    pub name: Cow<'a, str>,
    pub file: Option<Cow<'a, str>>,
    pub placement: Placement,
}

impl Bundle<'_> {
    pub fn write(&self) -> Vec<u8> {
        let mut out = MARK.to_vec();
        let number = |out: &mut Vec<u8>, value: usize| out.extend((value as u64).to_le_bytes());
        let bytes = |out: &mut Vec<u8>, bytes: &[u8]| {
            number(out, bytes.len());
            out.extend(bytes);
        };
        bytes(&mut out, self.version.as_bytes());
        bytes(&mut out, self.name.as_bytes());
        number(&mut out, self.bodies.len());
        for body in &self.bodies {
            out.extend(body.number.to_le_bytes());
            out.extend([u8::from(body.is_hidden), u8::from(body.color.is_some())]);
            out.extend(body.color.unwrap_or_default());
            number(&mut out, body.faces.len());
            for (face, color) in &body.faces {
                out.extend(face.to_le_bytes());
                out.extend(color);
            }
        }
        number(&mut out, self.parts.len());
        for part in &self.parts {
            bytes(&mut out, part.name.as_bytes());
            out.push(u8::from(part.file.is_some()));
            bytes(&mut out, part.file.as_deref().unwrap_or_default().as_bytes());
            out.extend(part.placement.iter().flatten().flat_map(|value| value.to_le_bytes()));
        }
        number(&mut out, self.files.len());
        self.files.iter().for_each(|file| bytes(&mut out, file));
        out
    }
}

/// The rest of a bundle.
struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (taken, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*taken)
    }

    fn flag(&mut self) -> Option<bool> {
        self.take().map(|[flag]| flag != 0)
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = usize::try_from(u64::from_le_bytes(self.take()?)).ok()?;
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn text(&mut self) -> Option<Cow<'a, str>> {
        self.bytes().map(String::from_utf8_lossy)
    }

    fn list<T>(&mut self, read: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = u64::from_le_bytes(self.take()?);
        (0..count).map(|_| read(self)).collect()
    }
}

impl<'a> Bundle<'a> {
    /// `None` if the data is something else.
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let mut rest = Rest(data.strip_prefix(MARK)?);
        Some(Self {
            version: rest.text()?,
            name: rest.text()?,
            bodies: rest.list(|rest| {
                let number = u32::from_le_bytes(rest.take()?);
                let [is_hidden, has_color] = [rest.flag()?, rest.flag()?];
                let color = rest.take()?;
                let faces = rest.list(|rest| Some((u32::from_le_bytes(rest.take()?), rest.take()?)))?;
                Some(Body { number, is_hidden, color: has_color.then_some(color), faces })
            })?,
            parts: rest.list(|rest| {
                let (name, has_file, file) = (rest.text()?, rest.flag()?, rest.text()?);
                let mut placement = Placement::default();
                for value in placement.iter_mut().flatten() {
                    *value = f64::from_le_bytes(rest.take()?);
                }
                Some(Part { name, file: has_file.then_some(file), placement })
            })?,
            files: rest.list(|rest| rest.bytes().map(Cow::Borrowed))?,
        })
    }

    pub fn draw(self) -> Result<Scene, ReadError> {
        let mut scene = Scene { version: self.version.into_owned(), ..Scene::default() };
        scene.pack_early();
        let root = scene.add_node(Node::new(self.name.into_owned(), None));
        let mut waiting: Vec<&Body> = self.bodies.iter().collect();
        // A part with all of them hidden would be an empty picture.
        let all_hidden = self.bodies.iter().all(|body| body.is_hidden);
        let mut refused = 0;
        for file in &self.files {
            if waiting.is_empty() {
                break;
            }
            let Ok(exact) = Exact::read(file) else { continue };
            let numbers = exact.numbers(NUMBER);
            let mut wanted: HashMap<u32, (&Body, HashMap<u32, Color>)> = HashMap::new();
            let mut nodes = exact.bodies();
            nodes.retain(|node| {
                let Some(place) = waiting.iter().position(|body| numbers.get(node) == Some(&body.number)) else { return false };
                let body = waiting.swap_remove(place);
                wanted.insert(*node, (body, body.faces.iter().copied().collect()));
                true
            });
            let paint = |node: u32, face: u32| wanted.get(&node)?.1.get(&face).copied();
            exact.draw(&nodes, paint, |node, mesh, lacks| {
                let body = wanted[&node].0;
                refused += lacks;
                let index = match self.bodies.len() {
                    1 => root,
                    _ => scene.add_node(Node::new(format!("Body {}", scene.nodes.len()), Some(root))),
                };
                let mesh = scene.add_mesh(mesh);
                let node = &mut scene.nodes[index as usize];
                node.color = body.color;
                node.visible = all_hidden || !body.is_hidden;
                node.meshes.push(mesh);
                scene.look();
            });
        }
        for part in self.parts {
            let mut node = Node::new(part.name, Some(root));
            node.placement = part.placement;
            node.missing = part.file.map(Cow::into_owned);
            scene.add_node(node);
        }
        if scene.mesh_count() == 0 && scene.nodes.len() == 1 {
            return Err(ReadError("The shape in this file could not be read."));
        }
        match waiting.len() {
            0 => {}
            1 => scene.notes.push("1 body could not be read and is not shown.".into()),
            n => scene.notes.push(format!("{n} bodies could not be read and are not shown.")),
        }
        match refused {
            0 => {}
            1 => scene.notes.push("1 face could not be drawn.".into()),
            n => scene.notes.push(format!("{n} faces could not be drawn.")),
        }
        Ok(scene)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::holed_box;

    #[test]
    fn comes_back_as_it_was() {
        let bundle = Bundle {
            version: "Test 1".into(),
            name: "Top".into(),
            bodies: vec![
                Body { number: 7, is_hidden: true, color: Some([1, 2, 3, 255]), faces: Vec::new() },
                Body { number: 300, is_hidden: false, color: None, faces: vec![(5, [9, 8, 7, 255]), (6, [0; 4])] },
            ],
            parts: vec![
                Part { name: "B\u{f6}lt".into(), file: Some("B\u{f6}lt.prt".into()), placement: [[1.5; 4]; 3] },
                Part { name: "Part".into(), file: None, placement: uniview_model::IDENTITY },
            ],
            files: vec![holed_box().into_bytes().into(), b"PS".as_slice().into()],
        };
        let bytes = bundle.write();
        assert_eq!(Bundle::read(&bytes).as_ref(), Some(&bundle));
        for end in (0..bytes.len()).step_by(7) {
            assert_eq!(Bundle::read(&bytes[..end]), None);
        }
        // The box has no number, and so none of the bodies is it.
        let scene = crate::read(&bytes).unwrap();
        assert_eq!((scene.nodes.len(), scene.mesh_count()), (3, 0));
        assert_eq!(scene.notes, ["2 bodies could not be read and are not shown."]);
    }
}
