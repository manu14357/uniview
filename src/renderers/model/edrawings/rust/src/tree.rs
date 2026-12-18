//! The tree of segments the records of a stream build up.
//!
//! A segment is a named group of shapes with a matrix, colours and visibility.
//! eDrawings keeps every body once, in segments under `include library`, and
//! includes it wherever a component shows it.

use std::collections::HashMap;

use hsf_core::{HsfDocument, Record, SourceSpan};
use uniview_model::Placement;

use crate::options::{diffuse, pairs, text};
use crate::place::chain;
use crate::shell::{point, unit};
use crate::ReadError;

pub const ROOT: u32 = 0;
const MAX_DEPTH: u32 = 1000;
const MAX_SEGMENTS: usize = 4_000_000;
/// The bit for faces in the masks that say what an attribute applies to.
const FACES: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Item {
    Segment(u32),
    Include(u32),
    Shape(u32),
}

/// Triangles in a segment. The records that hold them often come at the end of
/// the stream, so that a reader can show the structure first.
#[derive(Debug, Clone, Copy, Default)]
struct Shape {
    /// Index of the record with the triangles.
    record: Option<u32>,
    /// Another shape that this one shows, moved by the matrix.
    copy_of: Option<(u32, Placement)>,
}

/// Colour attributes. What a segment does not state comes from its parent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Paint {
    pub color: Option<[u8; 3]>,
    pub alpha: Option<u8>,
}

#[derive(Debug, Default)]
pub struct Segment {
    pub name: String,
    pub parent: u32,
    pub depth: u32,
    pub items: Vec<Item>,
    pub matrix: Option<Placement>,
    pub paint: Paint,
    /// The colours hold for everything below.
    pub locked: bool,
    /// Whether its faces show. The file is saved with the hidden components of
    /// the display state in use hidden this way.
    pub visible: Option<bool>,
    /// What eDrawings calls the component or body.
    pub label: Option<(u8, String)>,
    /// Name of the file the model was made from.
    pub file: Option<String>,
    /// The text in the segment, where that is a name.
    text: Option<String>,
    pub has_curves: bool,
    /// Holds dimensions and notes, or is below such a segment.
    pub flat: bool,
}

#[derive(Default)]
pub struct Tree {
    pub segments: Vec<Segment>,
    shapes: Vec<Shape>,
    /// The root of this file, which can be deep in the tree of its writer.
    pub top: u32,
    /// Millimetres per unit of the file, if it states them.
    pub unit: Option<f64>,
    /// The view the file opens with: where it looks, and what is up in it.
    pub view: Option<[[f32; 3]; 2]>,
    pub has_notes: bool,
    pub has_textures: bool,
    /// Holds lines of a drawing or of dimensions.
    pub has_drawing: bool,
    children: HashMap<(u32, String), u32>,
}

#[derive(Clone, Copy)]
enum Tagged {
    Segment(u32),
    Shape(u32),
    Other,
}

impl Tree {
    pub fn read(stream: &HsfDocument, mount: Option<&str>) -> Result<Self, ReadError> {
        let mut tree = Self { segments: vec![Segment::default()], ..Self::default() };
        tree.top = tree.open(ROOT, mount.unwrap_or("/"))?;
        let mut stack = vec![tree.top];
        let mut tags: Vec<Tagged> = Vec::new();
        let mut last = Tagged::Other;
        let mut in_attributes = false;
        for (index, record) in stream.records.iter().enumerate() {
            let here = *stack.last().unwrap_or(&tree.top);
            let payload = || bytes(stream, record.payload.as_ref());
            let segment = &mut tree.segments[here as usize];
            match record.opcode {
                // Attributes of a single shape; eDrawings colours segments.
                b':' => in_attributes = true,
                0 => in_attributes = false,
                _ if in_attributes => {}
                b'(' => {
                    let opened = tree.open(here, &String::from_utf8_lossy(payload()))?;
                    stack.push(opened);
                    last = Tagged::Segment(opened);
                }
                b')' => last = stack.pop().map_or(Tagged::Other, Tagged::Segment),
                b's' => {
                    let opened = match tagged(&tags, record.value) {
                        Tagged::Segment(segment) => segment,
                        _ => tree.add(ROOT, String::new())?,
                    };
                    stack.push(opened);
                    last = Tagged::Segment(opened);
                }
                b'q' => {
                    if record.value.is_some_and(|tag| tag as usize == tags.len()) {
                        tags.push(last);
                    }
                }
                b'<' if record.condition.is_none() => {
                    // The target may be filled in further on.
                    let target = tree.open(here, &String::from_utf8_lossy(payload()))?;
                    tree.include(here, target);
                    last = Tagged::Other;
                }
                b'r' => {
                    match tagged(&tags, record.value) {
                        Tagged::Segment(target) => tree.include(here, target),
                        Tagged::Shape(shape) => segment.items.push(Item::Shape(shape)),
                        Tagged::Other => {}
                    }
                    last = Tagged::Other;
                }
                b'S' => {
                    let Some(shell) = record.shell() else { continue };
                    if let Some(tag) = shell.refinement_index.filter(|_| !shell.null) {
                        if let (Tagged::Shape(shape), 0) = (tagged(&tags, Some(tag)), shell.lod) {
                            tree.shapes[shape as usize].record.get_or_insert(index as u32);
                        }
                    } else if shell.lod == 0 {
                        let shape = Shape { record: (!shell.null).then_some(index as u32), copy_of: None };
                        last = Tagged::Shape(tree.add_shape(here, shape));
                    }
                }
                b'M' => last = Tagged::Shape(tree.add_shape(here, Shape { record: Some(index as u32), copy_of: None })),
                b'&' => last = tree.copy_shape(here, &tags, payload()),
                b'%' => segment.matrix = matrix(payload()),
                b'~' | b'"' => {
                    if record.opcode == b'~' && record.value.is_some_and(|mask| mask & FACES != 0) {
                        segment.paint.color = payload().try_into().ok();
                    }
                    if let Some(channels) = record.rendering().filter(|r| r.mask & u64::from(FACES) != 0) {
                        for field in &channels.fields {
                            let value = bytes(stream, Some(&field.source));
                            match (&*field.name, <[u8; 3]>::try_from(value).ok().filter(|_| &*field.encoding == "rgb8")) {
                                ("diffuse", Some(color)) => segment.paint.color = Some(color),
                                ("diffuse", None) => {
                                    let value = text(value, None);
                                    tree.has_textures |= value.contains("texture");
                                    segment.paint.color = diffuse(&value).or(segment.paint.color);
                                }
                                // How much light passes: black is none.
                                ("transmission", Some(c)) => {
                                    segment.paint.alpha = Some(255 - (c.iter().map(|c| u16::from(*c)).sum::<u16>() / 3) as u8);
                                }
                                _ => {}
                            }
                        }
                    }
                }
                b'R' => segment.locked |= locks_faces(stream, record),
                b'V' => {
                    if let Some(visibility) = record.visibility().filter(|v| v.mask & FACES != 0) {
                        segment.visible = Some(visibility.value & FACES != 0);
                    }
                }
                b'U' => tree.read_options(here, &text(payload(), None)),
                0x16 => tree.read_options(here, &text(payload(), Some(5))),
                b'm' => {
                    let name = i32::from_le_bytes(*b"name");
                    let entries = record.user_index_data().map_or(&[][..], |data| &data.entries);
                    if let Some(entry) = entries.iter().find(|entry| entry.index == name) {
                        segment.set_label(3, &text(bytes(stream, Some(&entry.data)), None));
                    }
                }
                b'x' | b'T' => {
                    if segment.flat {
                        tree.has_notes = true;
                    } else if let Some(primitive) = record.primitive() {
                        if matches!(&*segment.name, "name" | "refname") {
                            segment.text = Some(text(bytes(stream, primitive.text.as_ref()), primitive.encoding));
                        }
                    }
                    last = Tagged::Other;
                }
                b'l' | b'L' | 0x10 | b'N' | b'C' | b'c' | b'E' | b'e' => {
                    tree.has_drawing |= segment.flat;
                    segment.has_curves = true;
                    last = Tagged::Other;
                }
                b'}' if tree.view.is_none() => {
                    tree.view = record.view().and_then(|view| looks(bytes(stream, Some(&view.camera))));
                    last = Tagged::Other;
                }
                b'X' | b'G' | b'i' | b't' | b'd' | b'{' | b'}' | b'[' | 0xe0 => last = Tagged::Other,
                _ => {}
            }
        }
        tree.name_segments();
        Ok(tree)
    }

    /// Older versions write names as texts in segments of their own.
    fn name_segments(&mut self) {
        for i in 0..self.segments.len() {
            let Some(text) = self.segments[i].text.take().filter(|text| !text.is_empty()) else { continue };
            let parent = self.segments[i].parent as usize;
            if self.segments[i].name == "name" {
                self.segments[parent].set_label(2, &text);
            } else {
                self.segments[parent].file.get_or_insert(text);
            }
        }
    }

    pub fn segment(&self, index: u32) -> &Segment {
        &self.segments[index as usize]
    }

    fn read_options(&mut self, here: u32, list: &str) {
        let segment = &mut self.segments[here as usize];
        for (name, value) in pairs(list) {
            match name {
                "name" => segment.set_label(0, value),
                // The path to the component, as `Pump-1@Plant/Lid-2@Pump`.
                "mbd_comp_name" => {
                    let last = value.rsplit('/').next().unwrap_or(value);
                    segment.set_label(1, last.split('@').next().unwrap_or(last));
                }
                "refname" if !value.is_empty() => segment.file = Some(value.to_owned()),
                "model_units" => self.unit = self.unit.or(value.parse().ok().filter(|unit: &f64| *unit > 1e-9 && *unit < 1e9)),
                _ => {}
            }
        }
    }

    fn add(&mut self, parent: u32, name: String) -> Result<u32, ReadError> {
        let above = &self.segments[parent as usize];
        let segment = Segment {
            parent,
            depth: above.depth + 1,
            flat: above.flat || name == "2dmodel",
            name,
            ..Segment::default()
        };
        if segment.depth > MAX_DEPTH || self.segments.len() >= MAX_SEGMENTS {
            return Err(ReadError::new("This eDrawings file has too many parts inside each other to show."));
        }
        self.segments.push(segment);
        Ok(self.segments.len() as u32 - 1)
    }

    fn add_child(&mut self, parent: u32, name: String) -> Result<u32, ReadError> {
        let child = self.add(parent, name)?;
        self.segments[parent as usize].items.push(Item::Segment(child));
        Ok(child)
    }

    /// The segment at a path, and those on the way to it, created if needed.
    fn open(&mut self, from: u32, path: &str) -> Result<u32, ReadError> {
        if path.trim().is_empty() {
            return self.add_child(from, String::new());
        }
        let (mut at, steps) = self.start(from, path);
        for step in steps {
            at = match step {
                Step::Up => self.segments[at as usize].parent,
                Step::Into(name) => {
                    let key = (at, name);
                    match self.children.get(&key) {
                        Some(child) => *child,
                        None => {
                            let child = self.add_child(at, key.1.clone())?;
                            self.children.insert(key, child);
                            child
                        }
                    }
                }
            };
        }
        Ok(at)
    }

    pub fn find(&self, from: u32, path: &str) -> Option<u32> {
        let (at, mut steps) = self.start(from, path);
        steps.try_fold(at, |at, step| match step {
            Step::Up => Some(self.segments[at as usize].parent),
            Step::Into(name) => self.children.get(&(at, name)).copied(),
        })
    }

    /// Where a path starts, and its steps.
    fn start<'a>(&self, from: u32, path: &'a str) -> (u32, impl Iterator<Item = Step> + 'a) {
        // `?Include Library` stands for `/include library`.
        let path = path.trim_start();
        let rest = path.strip_prefix('?');
        let absolute = rest.is_some() || path.starts_with('/');
        let steps = rest.unwrap_or(path).split('/').filter_map(|part| match part.trim() {
            "" | "." => None,
            ".." | "^" => Some(Step::Up),
            name => Some(Step::Into(plain(name))),
        });
        (if absolute { ROOT } else { from }, steps)
    }

    fn include(&mut self, here: u32, target: u32) {
        self.segments[here as usize].items.push(Item::Include(target));
    }

    fn add_shape(&mut self, here: u32, shape: Shape) -> u32 {
        self.shapes.push(shape);
        let index = self.shapes.len() as u32 - 1;
        self.segments[here as usize].items.push(Item::Shape(index));
        index
    }

    /// A record that shows a shape once more. The target is an empty shape that
    /// is already in the tree, or -1 for a new one in this segment.
    fn copy_shape(&mut self, here: u32, tags: &[Tagged], payload: &[u8]) -> Tagged {
        let number = |at: usize| i32::from_le_bytes([0, 1, 2, 3].map(|i| payload.get(at + i).copied().unwrap_or(0xff)));
        let (source, target) = (number(0), number(8));
        let (Ok(source), Some(matrix)) = (u32::try_from(source), matrix(payload.get(17..).unwrap_or_default())) else {
            return Tagged::Other;
        };
        let Tagged::Shape(source) = tagged(tags, Some(source)) else { return Tagged::Other };
        let copy = Shape { record: None, copy_of: Some((source, matrix)) };
        let Ok(target) = u32::try_from(target) else { return Tagged::Shape(self.add_shape(here, copy)) };
        let Tagged::Shape(target) = tagged(tags, Some(target)) else { return Tagged::Other };
        let shape = &mut self.shapes[target as usize];
        if shape.record.is_none() && shape.copy_of.is_none() {
            *shape = copy;
        }
        Tagged::Shape(target)
    }

    /// The record that holds a shape's triangles, and where they go.
    pub fn resolve(&self, mut shape: u32) -> Option<(u32, Option<Placement>)> {
        let mut placement: Option<Placement> = None;
        for _ in 0..64 {
            let Shape { record, copy_of } = self.shapes[shape as usize];
            if let Some(record) = record {
                return Some((record, placement));
            }
            let (source, matrix) = copy_of?;
            placement = chain(placement, Some(matrix));
            shape = source;
        }
        None
    }
}

enum Step {
    Up,
    Into(String),
}

impl Segment {
    fn set_label(&mut self, rank: u8, label: &str) {
        let label = label.trim();
        if !label.is_empty() && self.label.as_ref().is_none_or(|(taken, _)| rank < *taken) {
            self.label = Some((rank, label.to_owned()));
        }
    }
}

/// The name of a segment as HOOPS compares them.
fn plain(name: &str) -> String {
    if name.starts_with('`') {
        return name.trim_matches('`').to_ascii_lowercase();
    }
    let mut plain = String::with_capacity(name.len());
    for word in name.split(' ').filter(|word| !word.is_empty()) {
        if !plain.is_empty() {
            plain.push(' ');
        }
        plain.push_str(word);
    }
    plain.make_ascii_lowercase();
    plain
}

fn tagged(tags: &[Tagged], tag: Option<u32>) -> Tagged {
    tag.and_then(|tag| tags.get(tag as usize).copied()).unwrap_or(Tagged::Other)
}

pub fn bytes<'a>(stream: &'a HsfDocument, span: Option<&SourceSpan>) -> &'a [u8] {
    span.and_then(|span| stream.source_bytes(span)).unwrap_or_default()
}

/// Twelve numbers for a point times a matrix. [`Placement`] is the transpose.
fn matrix(bytes: &[u8]) -> Option<Placement> {
    let mut placement = [[0.0; 4]; 3];
    for (i, b) in bytes.get(..48)?.chunks_exact(4).enumerate() {
        let value = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !value.is_finite() {
            return None;
        }
        placement[i % 3][i / 3] = f64::from(value);
    }
    Some(placement)
}

/// The direction a camera looks in, and its up, both of length one.
fn looks(camera: &[u8]) -> Option<[[f32; 3]; 2]> {
    let vector = |at: usize| Some(point(camera.get(at * 12..at * 12 + 12)?));
    let (position, target, up) = (vector(0)?, vector(1)?, vector(2)?);
    Some([unit([0, 1, 2].map(|k| target[k] - position[k])), unit(up)])
}

/// Whether rendering options keep the colours below from applying. This is how
/// an assembly gives a component a colour of its own.
fn locks_faces(stream: &HsfDocument, record: &Record) -> bool {
    let number = |name: &str| {
        let field = record.rendering()?.fields.iter().find(|field| field.name == name)?;
        Some(bytes(stream, Some(&field.source)).iter().rev().fold(0u32, |n, b| n << 8 | u32::from(*b)))
    };
    let on = |mask: &str, value: &str| number(mask).zip(number(value)).map(|(mask, value)| mask & value);
    // Bit 4 is the lock on colours; the first channel is the diffuse colour.
    on("lock_mask", "lock_value").is_some_and(|locks| locks & 4 != 0)
        && on("color_lock_mask", "color_lock_value").is_some_and(|kinds| kinds & FACES != 0)
        && on("face_lock_mask", "face_lock_value").is_none_or(|channels| channels & 1 != 0)
}
