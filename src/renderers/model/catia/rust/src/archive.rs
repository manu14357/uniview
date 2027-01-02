//! Display files (`.cgr`) in the general archive of CATIA, which older
//! releases wrote: objects in objects, each with the number of its class. A
//! class has its name in front where it comes for the first time.

use uniview_model::Mesh;

use crate::bytes::{find_all, Reader};
use crate::display::{number, Builder, Face, Table, STYLE};
use crate::tree::Tree;

const MAGIC: &[u8] = b"U\0\0\0\x11DASSAULT-SYSTEMES";
/// The name of the first object.
const FIRST: &[u8] = b"CATDescribeCgr";
const MAX_DEPTH: usize = 64;

pub fn starts(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

pub fn read(data: &[u8]) -> Option<Tree> {
    let first = find_all(data, FIRST).next()?;
    let mut archive = Archive { reader: Reader::new(data, first.checked_sub(2)?), classes: Vec::new(), name: &[] };
    let mut tree = Tree::default();
    // A file that ends too early still shows what came before.
    while let Some(token) = archive.next() {
        if let Token::Object(class) = token {
            if archive.read_object(class, &mut tree, 0).is_none() {
                break;
            }
        }
    }
    (!tree.bodies.is_empty() || tree.damaged > 0).then_some(tree)
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Shape,
    Face,
    Edge,
    Placement,
    /// What stands for an object that is not there.
    Nothing,
    Other,
}

impl Class {
    fn of(name: &[u8]) -> Self {
        match name {
            b"CATSurfacicRep" => Self::Shape,
            b"CAT3DFaceGP" | b"CAT3DPlanarFaceGP" => Self::Face,
            b"CAT3DEdgeGP" => Self::Edge,
            b"CAT4x4Matrix" => Self::Placement,
            b"__NULL_POINTER" => Self::Nothing,
            _ => Self::Other,
        }
    }
}

enum Token<'a> {
    /// The bytes of a whole number.
    Number(&'a [u8]),
    /// Another single number, or a text.
    Other,
    Bytes(&'a [u8]),
    Floats(&'a [u8]),
    Object(Class),
    End,
}

/// A face, or nothing if it is only a mention of one from before.
#[derive(Default)]
struct RawFace<'a> {
    normal: &'a [u8],
    numbers: Vec<u32>,
    /// A list of one is only a number.
    lists: Vec<&'a [u8]>,
}

/// How many numbers a face has before its lists: two that are not needed,
/// and then those of its triangles, strips and fans.
const FACE_NUMBERS: usize = 5;

#[derive(Default)]
struct Shape<'a> {
    faces: Vec<RawFace<'a>>,
    styles: Vec<&'a [u8]>,
    edges: Vec<&'a [u8]>,
    /// The points, and then the normals.
    tables: Vec<&'a [u8]>,
}

struct Archive<'a> {
    reader: Reader<'a>,
    classes: Vec<Class>,
    /// The last text, which is the name of the class if a new one follows.
    name: &'a [u8],
}

impl<'a> Archive<'a> {
    fn next(&mut self) -> Option<Token<'a>> {
        let reader = &mut self.reader;
        let mut kind = reader.byte()?;
        while kind == 0 {
            // In front of the name of a class.
            kind = reader.byte()?;
        }
        Some(match kind {
            0x20 | 0x34 => {
                let length = if kind == 0x20 { 8 } else { reader.byte()? };
                self.name = reader.take(usize::from(length))?;
                Token::Other
            }
            0x22 => Token::Number(reader.take(4)?),
            0x25 => reader.take(4).map(|_| Token::Other)?,
            // Lists with lengths of one, two and four bytes.
            0x36 | 0x49 | 0x03 | 0x39 | 0x4c | 0x06 => {
                let size = match kind {
                    0x36 | 0x39 => 1,
                    0x49 | 0x4c => 2,
                    _ => 4,
                };
                let length = number(reader.take(size)?);
                let list = reader.take(length)?;
                if matches!(kind, 0x36 | 0x49 | 0x03) { Token::Bytes(list) } else { Token::Floats(list) }
            }
            0x9f => Token::End,
            0x80 | 0xa0 | 0xc0 | 0xe0 => {
                let number = usize::from(reader.byte()?);
                let _identity = reader.take(4)?;
                if number > self.classes.len() {
                    self.classes.push(Class::of(self.name));
                }
                Token::Object(*self.classes.get(number.checked_sub(1)?)?)
            }
            _ => return None,
        })
    }

    /// Goes through an object of any class, to its end.
    fn read_object(&mut self, class: Class, tree: &mut Tree, depth: usize) -> Option<()> {
        if class == Class::Nothing {
            return Some(());
        }
        if depth > MAX_DEPTH {
            return None;
        }
        let mut shape = Shape::default();
        loop {
            match self.next()? {
                Token::End => break,
                // Coarser meshes of the same shape come behind the points and normals.
                Token::Object(Class::Face) if class == Class::Shape => {
                    let face = self.read_face()?;
                    if shape.tables.len() < 2 {
                        shape.faces.push(face);
                    }
                }
                Token::Object(Class::Edge) if class == Class::Shape => shape.edges.push(self.read_face()?.lists.pop().unwrap_or_default()),
                Token::Object(inner) => self.read_object(inner, tree, depth + 1)?,
                Token::Bytes(style) if style.len() == STYLE && shape.styles.len() < shape.faces.len() => shape.styles.push(style),
                // All files known have parts that are where they belong.
                Token::Floats(placement) if class == Class::Placement && !is_identity(placement) => return None,
                Token::Floats(values) => shape.tables.push(values),
                _ => {}
            }
        }
        if class == Class::Shape {
            tree.add_body(shape.build(), None);
        }
        Some(())
    }

    /// Reads a face, or an edge, which has the faces on its two sides in front
    /// of its points.
    fn read_face(&mut self) -> Option<RawFace<'a>> {
        let mut face = RawFace::default();
        // A flat face has what all faces have in an object of its own.
        let mut depth = 0;
        loop {
            match self.next()? {
                Token::End if depth == 0 => return Some(face),
                Token::End => depth -= 1,
                Token::Object(Class::Nothing) => {}
                Token::Object(_) => depth += 1,
                Token::Number(bytes) if face.numbers.len() < FACE_NUMBERS => face.numbers.push(number(bytes) as u32),
                Token::Number(list) | Token::Bytes(list) => face.lists.push(list),
                Token::Floats(normal) => face.normal = normal,
                Token::Other => {}
            }
        }
    }
}

fn is_identity(placement: &[u8]) -> bool {
    placement.chunks_exact(4).enumerate().all(|(i, value)| float(value) == if i % 5 == 0 { 1.0 } else { 0.0 })
}

fn float(bytes: &[u8]) -> f32 {
    f32::from_bits(number(bytes) as u32)
}

fn vectors(list: &[u8]) -> Vec<[f32; 3]> {
    list.chunks_exact(12).map(|vector| [0, 4, 8].map(|at| float(&vector[at..at + 4]))).collect()
}

impl Shape<'_> {
    fn build(&self) -> Option<Mesh> {
        let table = Table {
            points: self.tables.first().map(|list| vectors(list)).unwrap_or_default(),
            normals: self.tables.get(1).map(|list| vectors(list)).unwrap_or_default(),
        };
        if self.styles.len() != self.faces.len() || table.points.iter().flatten().any(|number| !number.is_finite()) {
            return None;
        }
        let mut builder = Builder::new(&table);
        for (face, style) in self.faces.iter().zip(&self.styles) {
            // Here the bytes of a style are in groups of four that are turned round.
            let style = [3, 2, 1, 0, 7, 6, 5, 4].map(|at| style[at]);
            builder.add_faces(&[to_face(face)?], &style)?;
        }
        let mut mesh = builder.finish();
        let point = |place: &[u8]| table.points.get(number(place) / 3).map(|point| point.map(f64::from));
        let lines = self.edges.iter().filter_map(|edge| edge.chunks_exact(4).map(point).collect());
        mesh.edges = (!self.edges.is_empty()).then(|| lines.collect());
        Some(mesh)
    }
}

fn to_face(raw: &RawFace) -> Option<Face<'static>> {
    let [_, _, triangles, strips, fans] = *raw.numbers.as_slice() else { return None };
    let mut lists = raw.lists.iter();
    let mut points = Vec::new();
    let mut lengths = Vec::new();
    for (i, count) in [triangles, strips, fans].into_iter().enumerate().filter(|(_, count)| *count > 0) {
        let mut sum = count as usize * 3;
        if i > 0 {
            let first = lengths.len();
            lengths.extend(lists.next()?.chunks_exact(4).map(number));
            if lengths.len() - first != count as usize {
                return None;
            }
            sum = lengths[first..].iter().try_fold(0usize, |sum, length| sum.checked_add(*length))?;
        }
        // Places in the list of numbers, which has three for a point.
        let list = lists.next()?.chunks_exact(4);
        if list.len() != sum {
            return None;
        }
        points.extend(list.flat_map(|place| (number(place) as u32 / 3).to_be_bytes()));
    }
    let normal = vectors(raw.normal).first().copied();
    Some(Face { normal, triangles: triangles as usize, strips: strips as usize, lengths, points: points.into(), size: 4 })
}
