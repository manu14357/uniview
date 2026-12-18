//! What an assembly keeps of its parts for its own display. Every use of a part
//! is there with its place and colour. The triangles of a part follow its first
//! use; since SolidWorks 2024 they are in streams of their own.

use std::borrow::Cow;
use std::collections::HashMap;

use uniview_model::Placement;

use crate::bytes::{f64_at, u16_at, u32_at, utf16, Reader};
use crate::faces::{self, Face};
use crate::looks::{self, Color, Looks, Objects};

const METRE: f64 = 1000.0;
/// The first version with the triangles in streams of their own.
pub const OWN_STREAMS: u32 = 16000;
const TEXT: [u8; 3] = [0xff, 0xfe, 0xff];
/// Longer texts are not the names of components.
const LONGEST_PATH: usize = 8192;

/// The faces of one part, body by body, and its colours.
#[derive(Default)]
pub struct Part<'a> {
    pub bodies: Vec<Vec<Face<'a>>>,
    pub looks: Vec<Looks>,
    pub color: Option<Color>,
}

/// One use of a part or assembly.
pub struct Use {
    /// The names of all it is in and of itself, like `A-1/B-2`.
    pub path: String,
    /// Its place in the whole assembly.
    pub placement: Placement,
    /// The colour it has here, whatever its part has.
    pub color: Option<Color>,
    /// The file name in lower case, and the configuration.
    pub file: (String, String),
    pub part: Option<usize>,
}

/// The uses in an assembly, and the parts with bodies.
#[derive(Default)]
pub struct Display<'a> {
    pub uses: Vec<Use>,
    pub parts: Vec<Part<'a>>,
    /// The bodies of the assembly itself, such as welds.
    pub own: Option<usize>,
}

impl<'a> Display<'a> {
    /// `streams` holds the triangles of newer versions.
    pub fn read(data: &'a [u8], version: u32, directory: &[u8], streams: &'a [Cow<[u8]>]) -> Self {
        let mut display = Self::default();
        let mut objects = Objects::default();
        let mut reader = Reader::new(data, 0);
        let mut is_first = true;
        while let Some(found) = next(&mut reader, version, &objects) {
            match found {
                Found::Use => {
                    let start = reader.at;
                    match one_use(&mut reader, &mut objects) {
                        Some(one) => display.uses.push(one),
                        None => reader.at = start + TEXT.len(),
                    }
                }
                Found::Nothing => objects.skip_part(false),
                Found::NoBodies => {
                    // After the bodies, other things look the same.
                    let Some(one) = display.uses.last_mut().filter(|one| one.part.is_none()) else { continue };
                    if looks::skip_empty(&mut reader, &mut objects).is_some() {
                        one.part = Some(display.parts.len());
                        display.parts.push(Part::default());
                    }
                }
                Found::Bodies(at) => {
                    let part = if version < OWN_STREAMS {
                        let Some(bodies) = faces::read(data, at) else {
                            reader.at += 1;
                            continue;
                        };
                        objects.skip_part(is_first);
                        reader.at = bodies.last().and_then(|faces| faces.last()).map_or(reader.at + 1, |face| face.end);
                        let (looks, color) = looks::read(data, &bodies, version, &mut objects, is_first);
                        Part { bodies, looks, color }
                    } else {
                        if display.uses.last().is_some_and(|one| one.part.is_some()) {
                            reader.at += 1;
                            continue;
                        }
                        let before = objects.clone();
                        objects.skip_part(is_first);
                        reader.at = at;
                        let (looks, color) = looks::read_listed(&mut reader, &mut objects);
                        if looks.is_empty() {
                            // Other lists look the same at first.
                            objects = before;
                            continue;
                        }
                        Part { bodies: Vec::new(), looks, color }
                    };
                    objects.learn_part(data, at);
                    is_first = false;
                    match display.uses.last_mut() {
                        Some(one) => one.part = Some(display.parts.len()),
                        None => display.own = Some(display.parts.len()),
                    }
                    display.parts.push(part);
                }
            }
        }
        if version >= OWN_STREAMS {
            display.fill(directory, streams);
        }
        display.share();
        display
    }

    pub fn has_bodies(&self, one: &Use) -> bool {
        one.part.is_some_and(|part| !self.parts[part].bodies.is_empty())
    }

    /// Gives the parts their triangles from the streams of newer versions.
    fn fill(&mut self, directory: &[u8], streams: &'a [Cow<[u8]>]) {
        let keys = keys(directory);
        let mut records: HashMap<[u8; 8], Vec<Face>> = HashMap::new();
        for stream in streams {
            faces::records(stream, &mut records);
        }
        let mut filled: HashMap<[u8; 8], usize> = HashMap::new();
        for one in &mut self.uses {
            let Some(key) = keys.get(&*one.path) else { continue };
            if let Some(part) = filled.get(key) {
                one.part = Some(*part);
                continue;
            }
            let Some(mut all) = records.remove(key) else { continue };
            let index = *one.part.get_or_insert(self.parts.len());
            if index == self.parts.len() {
                self.parts.push(Part::default());
            }
            let part = &mut self.parts[index];
            let counts = part.looks.iter().map(|looks| looks.faces.len());
            if counts.clone().sum::<usize>() == all.len() {
                for count in counts {
                    let rest = all.split_off(count);
                    part.bodies.push(std::mem::replace(&mut all, rest));
                }
            } else {
                part.looks = vec![Looks::default()];
                part.bodies = vec![all];
            }
            filled.insert(*key, index);
        }
    }

    /// Later uses of a part do not have its bodies again.
    fn share(&mut self) {
        let parts = &self.parts;
        let has_bodies = |one: &&Use| one.part.is_some_and(|part| !parts[part].bodies.is_empty());
        let known: HashMap<_, _> = self.uses.iter().rev().filter(has_bodies).map(|one| (one.file.clone(), one.part)).collect();
        for one in &mut self.uses {
            match one.part.map(|part| &parts[part]) {
                Some(part) if !part.bodies.is_empty() => {}
                part => {
                    // Without looks, it is known to have no bodies.
                    let own = one.part.filter(|_| part.is_some_and(|part| part.looks.is_empty()));
                    one.part = known.get(&one.file).copied().flatten().or(own);
                }
            }
        }
    }
}

enum Found {
    /// Text that can be the path of a use is at the place of the reader.
    Use,
    /// The count of the bodies of a part.
    Bodies(usize),
    /// The same where that is zero.
    NoBodies,
    /// A part that has nothing at all.
    Nothing,
}

fn next(reader: &mut Reader, version: u32, objects: &Objects) -> Option<Found> {
    let data = reader.data;
    // The tag of a part comes after zeros or the name of a display state.
    let mut text_end = 0;
    while let Some(&byte) = data.get(reader.at) {
        let at = reader.at;
        if byte == 0xff && data[at..].starts_with(&TEXT) {
            match reader.raw_text() {
                Some(text) if is_path(text) => {
                    reader.at = at;
                    return Some(Found::Use);
                }
                Some(_) => {
                    text_end = reader.at;
                    continue;
                }
                None => reader.at = at,
            }
        } else if byte == 0xff && version < OWN_STREAMS && data[at..].starts_with(faces::BODY_CLASS) {
            return Some(Found::Bodies(at - 2));
        } else if byte & 0x80 != 0
            && objects.is_part(data, at + 1)
            && looks::is_empty_part(data, at + 1)
            && (at == text_end + 1 || data[..at - 1].ends_with(&[0; 8]))
        {
            reader.at += 1;
            return Some(Found::NoBodies);
        } else if byte != 0 && data[..at].ends_with(&[0; 2]) && objects.is_nothing(data, at) {
            reader.at += 8;
            return Some(Found::Nothing);
        } else if version < OWN_STREAMS {
            if let Some(count) = (byte == 4).then(|| faces::count_before(data, at)).flatten() {
                return Some(Found::Bodies(count));
            }
        } else if looks::is_listed(data, at) && objects.is_part(data, at) {
            return Some(Found::Bodies(at));
        }
        reader.at += 1;
    }
    None
}

fn one_use(reader: &mut Reader, objects: &mut Objects) -> Option<Use> {
    let is_new_class = reader.at.checked_sub(2).and_then(|at| u16_at(reader.data, at)).is_some_and(|tag| tag & 0x8000 == 0);
    let path = path(&reader.text()?)?;
    let placement = placement(reader)?;
    reader.skip(81)?; // the box around it
    objects.skip_use(is_new_class);
    let color = objects.use_color(reader);
    let file = file_after(reader)?;
    Some(Use { path, placement, color, file, part: None })
}

/// The file of a use and its configuration, after an appearance that has texts
/// as well.
fn file_after(reader: &mut Reader) -> Option<(String, String)> {
    const FARTHEST: usize = 8192;
    let end = reader.at + FARTHEST;
    loop {
        reader.at = crate::bytes::find(reader.data, &TEXT, reader.at, end)?;
        let mut names = reader.clone();
        let file = (|| {
            let configuration = names.raw_text()?;
            names.skip(12)?;
            names.raw_text()?;
            let path = names.text().filter(|path| path.contains('.'))?;
            Some((file_name(&path).to_lowercase(), utf16(configuration)))
        })();
        if file.is_some() {
            reader.at = names.at;
            return file;
        }
        // The next use is too far.
        let text = reader.clone().raw_text().unwrap_or_default();
        if is_path(text) {
            return None;
        }
        reader.at += TEXT.len() + 1 + text.len();
    }
}

fn is_path(text: &[u8]) -> bool {
    text.len() < LONGEST_PATH && text.chunks_exact(2).any(|c| c == [b'@', 0])
}

/// `A-1@Top/B-2@A` without the names of what the components are in.
fn path(text: &str) -> Option<String> {
    let mut path = String::with_capacity(text.len());
    for part in text.split('/') {
        let (name, _) = part.rsplit_once('@')?;
        if !path.is_empty() {
            path.push('/');
        }
        path.push_str(name);
    }
    Some(path)
}

fn placement(reader: &mut Reader) -> Option<Placement> {
    let mut placement = uniview_model::IDENTITY;
    match reader.take(1)? {
        [0] => {}
        [1] => {
            let values = reader.take(72)?;
            for (column, value) in (0..9).map(|i| (i / 3, f64_at(values, i * 8))).enumerate().map(|(i, (column, value))| ((i % 3, column), value)) {
                placement[column.0][column.1] = value.filter(|value| value.abs() < 1.001)?;
            }
        }
        _ => return None,
    }
    let values = reader.take(32)?;
    for (i, row) in placement.iter_mut().enumerate() {
        row[3] = f64_at(values, i * 8).filter(|value| value.abs() < 1e6)? * METRE;
    }
    f64_at(values, 24).filter(|scale| (scale - 1.0).abs() < 1e-9).map(|_| placement)
}

/// The name of a file from its path on a computer with Windows.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Which record each use shows: the path of the use, some numbers, and then the
/// record it shares, if any, and its own.
fn keys(directory: &[u8]) -> HashMap<String, [u8; 8]> {
    let mut keys = HashMap::new();
    let mut reader = Reader::new(directory, 0);
    while let Some(at) = crate::bytes::find(directory, &TEXT, reader.at, directory.len()) {
        reader.at = at;
        let name = reader.text().and_then(|text| path(&text));
        let Some(name) = name else {
            reader.at = reader.at.max(at + 1);
            continue;
        };
        let key = |offset| directory.get(reader.at + offset..).and_then(|rest| rest.first_chunk::<8>()).copied();
        if let Some((shared, own)) = key(12).zip(key(20)) {
            keys.insert(name, if shared == [0; 8] { own } else { shared });
        }
    }
    keys
}

/// The numbers of the streams that the directory names.
pub fn stream_names(directory: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut reader = Reader::new(directory, 0);
    while let Some(at) = crate::bytes::find(directory, &TEXT, reader.at, directory.len()) {
        reader.at = at;
        match reader.text() {
            Some(name) if u32_at(directory, reader.at).is_some() && is_number(&name) && !names.contains(&name) => names.push(name),
            _ => {}
        }
        reader.at = reader.at.max(at + 1);
    }
    names
}

fn is_number(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
}
