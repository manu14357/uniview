//! What an assembly keeps of its parts for its own display. Every use of a part
//! is there with its place and colour. The triangles of a part follow its first
//! use; since SolidWorks 2024 they are in streams of their own.

use std::collections::{HashMap, HashSet};

use uniview_model::{Node, Placement, Scene};

use crate::bytes::{self, f64_at, u16_at, u32_at, utf16, Reader};
use crate::container::Container;
use crate::faces::{self, Bodies, Face};
use crate::looks::{self, Color, Looks, Objects};
use crate::window::Window;

const METRE: f64 = 1000.0;
/// The first version with the triangles in streams of their own.
const OWN_STREAMS: u32 = 16000;
const TEXT: [u8; 3] = [0xff, 0xfe, 0xff];
/// Longer texts are not the names of components.
const LONGEST_PATH: usize = 8192;
/// Parts whose data is larger are read in several steps.
const LARGE_PART: usize = 32 << 20;

/// A mesh in the scene, and its colour where it does not have that itself.
pub type Placed = (u32, Option<Color>);

/// What an assembly has of one part.
#[derive(Default)]
pub struct Part {
    pub has_bodies: bool,
    /// Those of its bodies. `None` when they cannot be read.
    pub meshes: Option<Vec<Placed>>,
    /// Kept for the triangles, where those are in streams of their own.
    looks: Vec<Looks>,
    color: Option<Color>,
}

impl Part {
    /// Makes the meshes of the bodies, so that the data of their faces can go.
    fn new(scene: &mut Scene, bodies: &[Vec<Face>], looks: &[Looks], color: Option<Color>) -> Self {
        Self { has_bodies: !bodies.is_empty(), meshes: meshes(scene, bodies, looks, color), looks: Vec::new(), color }
    }
}

fn meshes(scene: &mut Scene, bodies: &[Vec<Face>], looks: &[Looks], color: Option<Color>) -> Option<Vec<Placed>> {
    let bodies = bodies.iter().zip(looks).filter(|(faces, _)| !faces.is_empty());
    let mut bodies: Vec<_> = bodies.map(|(faces, looks)| crate::mesh(faces, looks, color)).collect::<Option<_>>()?;
    let color = bodies.first().and_then(|(_, color)| *color);
    // A component has one colour; with others, the meshes have them.
    if bodies.iter().any(|(mesh, own)| !mesh.colors.is_empty() || *own != color) {
        for (mesh, own) in &mut bodies {
            if let Some(color) = own.take() {
                mesh.colors = vec![color; mesh.positions.len()];
            }
        }
    }
    Some(bodies.into_iter().map(|(mesh, color)| (scene.add_mesh(mesh), color)).collect())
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
pub struct Display {
    pub uses: Vec<Use>,
    pub parts: Vec<Part>,
    /// The bodies of the assembly itself, such as welds.
    pub own: Option<usize>,
}

/// What is at one place of the data.
enum Step<'a> {
    Use(Use),
    /// A part without bodies.
    Empty,
    Part(Vec<Vec<Face<'a>>>, Vec<Looks>, Option<Color>),
    /// Some bodies of a part that is too large to be read at once.
    Bodies(Vec<Vec<Face<'a>>>, Vec<Looks>, Open),
    /// The last of them, and the colour of the part.
    LastBodies(Vec<Vec<Face<'a>>>, Vec<Looks>, Option<Color>),
    /// Nothing that is needed.
    Other,
    End,
}

/// A part of which some bodies are still to come.
#[derive(Clone, Copy)]
struct Open {
    left: usize,
    is_new_class: bool,
}

/// The bodies so far of a part that is read in several steps.
#[derive(Default)]
struct Large {
    /// The meshes, their colours, and whether their faces have others.
    bodies: Vec<(u32, Option<Color>, bool)>,
    is_unreadable: bool,
}

impl Large {
    fn add(&mut self, scene: &mut Scene, bodies: &[Vec<Face>], looks: &[Looks]) {
        for (faces, looks) in bodies.iter().zip(looks).filter(|(faces, _)| !faces.is_empty()) {
            let Some((mut mesh, own)) = crate::mesh(faces, looks, None) else {
                self.is_unreadable = true;
                continue;
            };
            let has_colors = !mesh.colors.is_empty();
            // Other bodies can have other colours.
            if let Some(color) = own {
                mesh.colors = vec![color; mesh.positions.len()];
            }
            self.bodies.push((scene.add_mesh(mesh), own, has_colors));
        }
    }

    /// `color` is that of the part, for all that has none of its own.
    fn finish(self, scene: &mut Scene, color: Option<Color>) -> Part {
        let first = self.bodies.first().and_then(|(_, own, _)| own.or(color));
        let is_one_color = self.bodies.iter().all(|(_, own, has_colors)| !has_colors && own.or(color) == first);
        if let Some(color) = color.filter(|_| !is_one_color) {
            self.bodies.iter().filter(|(_, own, _)| own.is_none()).for_each(|(mesh, ..)| scene.fill_colors(*mesh, color));
        }
        let meshes = self.bodies.into_iter().map(|(mesh, ..)| (mesh, first.filter(|_| is_one_color))).collect();
        Part { has_bodies: true, meshes: (!self.is_unreadable).then_some(meshes), ..Part::default() }
    }
}

/// Shows the parts where they are used while the rest is read.
struct Draft<'a> {
    /// The paths of the uses that can be seen, if they are known.
    shown: Option<&'a HashSet<&'a str>>,
    /// The parts so far, by their files.
    parts: HashMap<(String, String), usize>,
}

impl Draft<'_> {
    /// Shows a use of a part that has bodies.
    fn place(&mut self, scene: &mut Scene, one: &Use, part: usize, parts: &[Part]) {
        let Some(meshes) = parts[part].meshes.as_ref().filter(|meshes| !meshes.is_empty()) else { return };
        self.parts.entry(one.file.clone()).or_insert(part);
        if self.shown.is_some_and(|shown| !shown.contains(&*one.path)) {
            return;
        }
        let name = one.path.rsplit('/').next().unwrap_or_default();
        scene.add_node(Node {
            placement: one.placement,
            meshes: meshes.iter().map(|(mesh, _)| *mesh).collect(),
            color: one.color.or(meshes[0].1),
            ..Node::new(name, None)
        });
        scene.look();
    }
}

impl Display {
    /// Reads the display data in `window` and adds the meshes of the parts to
    /// `scene`. In newer versions, `file` has the triangles in other streams;
    /// without it they are taken from `window` as well.
    /// Until all is read, `scene` has the uses in `shown` as nodes.
    pub fn read(file: Option<&Container>, window: Window, version: u32, scene: &mut Scene, shown: Option<&HashSet<&str>>) -> Self {
        Self::read_next(file, window, version, scene, shown, &mut Objects::default())
    }

    /// The same, when the data comes after that with these objects.
    pub fn read_next(
        file: Option<&Container>,
        window: Window,
        version: u32,
        scene: &mut Scene,
        shown: Option<&HashSet<&str>>,
        objects: &mut Objects,
    ) -> Self {
        let mut draft = Draft { shown, parts: HashMap::new() };
        scene.is_draft = true;
        let display = Self::read_all(file, window, version, scene, &mut draft, objects);
        scene.start_nodes_again();
        display
    }

    fn read_all(file: Option<&Container>, mut window: Window, version: u32, scene: &mut Scene, draft: &mut Draft, objects: &mut Objects) -> Self {
        // How it is kept does not differ otherwise.
        let version = if file.is_none() { version.min(OWN_STREAMS - 1) } else { version };
        let mut display = Self::default();
        let (mut at, mut text_end) = (0, 0);
        let (mut open, mut large) = (None, Large::default());
        loop {
            let (before, text_before) = (objects.now(), text_end);
            bytes::start();
            let mut reader = Reader::new(window.data(), at);
            let step = match open {
                Some(open) => next_bodies(&mut reader, &window, open, version, objects),
                None => display.step(&mut reader, &window, &mut text_end, version, objects),
            };
            let next = reader.at;
            let is_end = matches!(step, Step::End);
            if window.is_short() || !is_end && next > window.end() {
                // It is read again when more of the data is there.
                drop(step);
                objects.go_back(before);
                text_end = text_before.saturating_sub(window.go_on(&mut at));
                continue;
            }
            at = next;
            open = None;
            match step {
                Step::Bodies(bodies, looks, rest) => {
                    large.add(scene, &bodies, &looks);
                    open = Some(rest);
                }
                Step::LastBodies(bodies, looks, color) => {
                    large.add(scene, &bodies, &looks);
                    let part = std::mem::take(&mut large).finish(scene, color);
                    display.add(part, scene, draft);
                }
                Step::Use(one) => {
                    // Most come without a part when that was there before.
                    if let Some(part) = draft.parts.get(&one.file) {
                        draft.place(scene, &one, *part, &display.parts);
                    }
                    display.uses.push(one);
                }
                Step::Empty => display.add(Part::default(), scene, draft),
                Step::Part(bodies, looks, color) => {
                    let part = match version {
                        ..OWN_STREAMS => Part::new(scene, &bodies, &looks, color),
                        _ => Part { looks, color, ..Part::default() },
                    };
                    display.add(part, scene, draft);
                }
                Step::Other => {}
                Step::End if window.is_whole() => break,
                Step::End => {
                    text_end = text_end.saturating_sub(window.go_on(&mut at));
                    continue;
                }
            }
            text_end = 0;
        }
        if window.is_damaged() {
            return Self::default();
        }
        if let Some(file) = file.filter(|_| version >= OWN_STREAMS) {
            display.fill(file, scene, draft);
        }
        display.share();
        display
    }

    fn step<'a>(&self, reader: &mut Reader<'a>, window: &Window, text_end: &mut usize, version: u32, objects: &mut Objects) -> Step<'a> {
        let data = reader.data;
        let is_first = !objects.knows_bodies();
        match next(reader, window.end(), text_end, version, objects) {
            None => Step::End,
            Some(Found::Use) => {
                let start = reader.at;
                one_use(reader, objects).map_or_else(
                    || {
                        reader.at = start + TEXT.len();
                        Step::Other
                    },
                    Step::Use,
                )
            }
            Some(Found::Nothing) => {
                objects.skip_part(false);
                Step::Other
            }
            Some(Found::NoBodies) => {
                // After the bodies, other things look the same.
                let is_wanted = self.uses.last().is_some_and(|one| one.part.is_none());
                match is_wanted.then(|| looks::skip_empty(reader, objects)).flatten() {
                    Some(()) => Step::Empty,
                    None => Step::Other,
                }
            }
            Some(Found::Bodies(at)) if version < OWN_STREAMS => {
                let Bodies { faces: bodies, is_all, .. } = faces::read_from(data, at + 2, u16_at(data, at).unwrap_or(0).into());
                // Where the count is wrong, the part has the bodies before the next use.
                if !is_all && (window.is_short() || bodies.iter().all(Vec::is_empty)) {
                    if window.is_short() && data.len() - at > LARGE_PART {
                        reader.at = at + 2;
                        let open = Open { left: u16_at(data, at).unwrap_or(0).into(), is_new_class: is_first };
                        objects.skip_part(is_first);
                        let step = next_bodies(reader, window, open, version, objects);
                        objects.learn_part(data, at);
                        return step;
                    }
                    reader.at += 1;
                    return Step::Other;
                }
                objects.skip_part(is_first);
                reader.at = bodies.last().and_then(|faces| faces.last()).map_or(reader.at + 1, |face| face.end);
                let (looks, color) = looks::read(data, at + 2, &bodies, version, objects, is_first);
                objects.learn_part(data, at);
                Step::Part(bodies, looks, color)
            }
            Some(Found::Bodies(at)) => {
                if self.uses.last().is_some_and(|one| one.part.is_some()) {
                    reader.at += 1;
                    return Step::Other;
                }
                let before = objects.now();
                objects.skip_part(is_first);
                reader.at = at;
                let (looks, color) = looks::read_listed(reader, objects);
                if looks.is_empty() {
                    // Other lists look the same at first.
                    objects.go_back(before);
                    return Step::Other;
                }
                objects.learn_part(data, at);
                Step::Part(Vec::new(), looks, color)
            }
        }
    }

    /// Adds the part of the last use, or of the assembly itself.
    fn add(&mut self, part: Part, scene: &mut Scene, draft: &mut Draft) {
        let index = self.parts.len();
        self.parts.push(part);
        let Some(one) = self.uses.last_mut() else {
            self.own = Some(index);
            return;
        };
        one.part = Some(index);
        // With another part for the same file, it is there already.
        if !draft.parts.contains_key(&one.file) {
            draft.place(scene, one, index, &self.parts);
        }
    }

    pub fn has_bodies(&self, one: &Use) -> bool {
        one.part.is_some_and(|part| self.parts[part].has_bodies)
    }

    /// Gives the parts their triangles from the streams of newer versions.
    fn fill(&mut self, file: &Container, scene: &mut Scene, draft: &mut Draft) {
        const FOLDER: &str = "FaceTessellations";
        let directory = file.stream(FOLDER, "Directory").unwrap_or_default();
        let keys = keys(&directory);
        let mut uses: HashMap<[u8; 8], Vec<usize>> = HashMap::new();
        for (i, key) in self.uses.iter().enumerate().filter_map(|(i, one)| Some((i, keys.get(&*one.path)?))) {
            uses.entry(*key).or_default().push(i);
        }
        let mut filled: HashMap<[u8; 8], usize> = HashMap::new();
        // What is there twice is the same or newer in the later stream.
        for name in stream_names(&directory).iter().rev() {
            let Some(mut window) = file.packed(FOLDER, name).map(Window::new) else { continue };
            let mut at = 0;
            loop {
                bytes::start();
                let record = faces::record(window.data(), at);
                if window.is_short() {
                    drop(record);
                    window.go_on(&mut at);
                    continue;
                }
                let Some((key, faces)) = record else { break };
                at = faces.last().map_or(at, |face| face.end);
                if let Some(uses) = uses.get(&key).filter(|_| !filled.contains_key(&key)) {
                    let part = self.fill_part(uses[0], faces, scene);
                    filled.insert(key, part);
                    uses.iter().for_each(|one| draft.place(scene, &self.uses[*one], part, &self.parts));
                }
            }
        }
        for one in &mut self.uses {
            if let Some(part) = keys.get(&*one.path).and_then(|key| filled.get(key)) {
                one.part = Some(*part);
            }
        }
    }

    /// Makes the meshes of the part of a use, and gives its number.
    fn fill_part(&mut self, one: usize, mut all: Vec<Face>, scene: &mut Scene) -> usize {
        let index = self.uses[one].part.unwrap_or(self.parts.len());
        if index == self.parts.len() {
            self.parts.push(Part::default());
        }
        let Part { looks, color, .. } = std::mem::take(&mut self.parts[index]);
        let counts = looks.iter().map(|looks| looks.faces.len());
        self.parts[index] = if counts.clone().sum::<usize>() == all.len() {
            let bodies: Vec<_> = counts
                .map(|count| {
                    let rest = all.split_off(count);
                    std::mem::replace(&mut all, rest)
                })
                .collect();
            Part::new(scene, &bodies, &looks, color)
        } else {
            Part::new(scene, &[all], &[Looks::default()], color)
        };
        index
    }

    /// Later uses of a part do not have its bodies again.
    fn share(&mut self) {
        let parts = &self.parts;
        let has_bodies = |one: &&Use| one.part.is_some_and(|part| parts[part].has_bodies);
        let known: HashMap<_, _> = self.uses.iter().rev().filter(has_bodies).map(|one| (one.file.clone(), one.part)).collect();
        for one in &mut self.uses {
            match one.part.map(|part| &parts[part]) {
                Some(part) if part.has_bodies => {}
                part => {
                    // Without looks, it is known to have no bodies.
                    let own = one.part.filter(|_| part.is_some_and(|part| part.looks.is_empty()));
                    one.part = known.get(&one.file).copied().flatten().or(own);
                }
            }
        }
    }
}

/// Reads bodies of a large part up to one that is only there in part, or to the
/// last one. The reader is after their count or at the start of a body.
fn next_bodies<'a>(reader: &mut Reader<'a>, window: &Window, open: Open, version: u32, objects: &mut Objects) -> Step<'a> {
    let (data, at) = (reader.data, reader.at);
    let Bodies { faces: mut bodies, starts, is_all } = faces::read_from(data, at, open.left);
    let mut is_new_class = open.is_new_class;
    // Where the count is wrong, the part has those that are there.
    if is_all || !window.is_short() {
        reader.at = bodies.last().and_then(|faces| faces.last()).map_or(reader.at, |face| face.end);
        let (looks, color) = looks::read_first(data, at, &bodies, bodies.len(), version, objects, &mut is_new_class);
        return Step::LastBodies(bodies, looks, color);
    }
    let Some((count, start)) = starts.into_iter().rev().find(|(index, start)| *index > 0 && *start <= window.end()) else {
        return Step::Other; // with more data
    };
    bytes::start(); // what is used of it was all there
    let (looks, _) = looks::read_first(data, at, &bodies, count, version, objects, &mut is_new_class);
    bodies.truncate(count);
    reader.at = start;
    Step::Bodies(bodies, looks, Open { left: open.left - count, is_new_class })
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

/// What comes next, if it starts before `end`. `text_end` is where the last text
/// ended that was passed on the way.
fn next(reader: &mut Reader, end: usize, text_end: &mut usize, version: u32, objects: &Objects) -> Option<Found> {
    let data = reader.data;
    while let Some(&byte) = data[..end].get(reader.at) {
        let at = reader.at;
        if byte == 0xff && data[at..].starts_with(&TEXT) {
            match reader.raw_text() {
                // Such a path can also be the name of a display state.
                Some(text) if is_path(text) && placement(&mut reader.clone()).is_some() => {
                    reader.at = at;
                    return Some(Found::Use);
                }
                Some(_) => {
                    *text_end = reader.at;
                    continue;
                }
                None => reader.at = at,
            }
        } else if byte == 0xff && version < OWN_STREAMS && data[at..].starts_with(faces::BODY_CLASS) {
            return Some(Found::Bodies(at - 2));
        } else if byte & 0x80 != 0 && version < OWN_STREAMS && objects.is_known_part(data, at + 1) && faces::starts_hidden(data, at + 1, objects.body_tag()) {
            return Some(Found::Bodies(at + 1));
        } else if byte & 0x80 != 0
            && objects.is_part(data, at + 1)
            && looks::is_empty_part(data, at + 1)
            // The tag of a part comes after zeros or the name of a display state.
            && (at == *text_end + 1 || data[..at - 1].ends_with(&[0; 8]))
        {
            reader.at += 1;
            return Some(Found::NoBodies);
        } else if byte != 0 && (at == *text_end || data[..at].ends_with(&[0; 2])) && objects.is_nothing(data, at) {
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

/// The first place from `at` on, but before `end`, where a use of a part starts.
pub fn find_use(data: &[u8], mut at: usize, end: usize) -> Option<usize> {
    loop {
        at = bytes::find(data, &TEXT, at, end)?;
        let mut reader = Reader::new(data, at);
        let is_use = reader.raw_text().is_some_and(|text| is_path(text) && path(&utf16(text)).is_some()) && placement(&mut reader).is_some();
        if is_use {
            return Some(at);
        }
        at += 1;
    }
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
fn stream_names(directory: &[u8]) -> Vec<String> {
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
