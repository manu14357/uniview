//! The colours of faces, bodies and parts, and the names of bodies.
//!
//! An appearance is written out where it is first used. From then on it is the
//! number of that object, and to know it all objects have to be counted: bodies,
//! faces, appearances, and the classes they are of.

use crate::bytes::{f64_at, find, u16_at, u32_at, Reader};
use crate::faces::{after_hidden, Face, BODY_CLASS, FACE_CLASS};

pub type Color = [u8; 4];

const PART_CLASS: &[u8] = b"uoTempPartTessData_c";
const PROPERTY_CLASS: &[u8] = b"\xff\xff\x01\x00\x10\x00uoBodyPropInfo_c";
/// The name of the appearance with the picture of a thread.
const THREAD: &[u8] = b"T\0h\0r\0e\0a\0d\0";
/// Marks a tag as one of a class, with a new object of it after that.
const NEW_OBJECT: u16 = 0x8000;
const NEW_CLASS: u16 = 0xffff;
/// Says that a number with four bytes follows.
const LARGE_NUMBER: u16 = 0x7fff;
/// The first version with one appearance per display state.
const DISPLAY_STATES: u32 = 4400;
/// How far apart two appearances in a list can be: a texture takes some bytes.
const APPEARANCE: usize = 4096;
/// An empty text, and the first of two flags after it.
const NO_TEXT: [u8; 8] = [0xff, 0xfe, 0xff, 0, 0, 0, 0, 0];
/// Kinds of surfaces, such as 4001 for a plane.
const SURFACES: std::ops::Range<u32> = 4001..4030;
const MOST_STATES: u32 = 1000;
/// More ends of edges than a surface has. A number that is larger is something else.
const MOST_ENDS: u32 = 1 << 15;
/// The size of a time and a number.
const TIME: usize = 12;
/// An empty text and a flag. One more flag says whether a picture follows.
const BEFORE_PICTURE: [u8; 8] = [0xff, 0xfe, 0xff, 0, 1, 0, 0, 0];

/// What a place for an appearance holds.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Slot {
    Empty,
    Color(Color),
    /// One that was written out earlier, but cannot be found.
    Unknown,
}

impl Slot {
    fn color(self) -> Option<Color> {
        match self {
            Slot::Color(color) => Some(color),
            _ => None,
        }
    }
}

/// The colours of one body.
#[derive(Default)]
pub struct Looks {
    pub name: Option<String>,
    pub color: Option<Color>,
    pub faces: Vec<Option<Color>>,
}

/// The appearances so far, with the numbers of their objects. Those count from
/// where the data starts to be read; what was before is only known once there is
/// the number of a class.
#[derive(Default)]
pub struct Objects {
    /// The number of the last object.
    last: u32,
    /// How many objects were before these.
    before: Option<u32>,
    appearances: Vec<(u32, Slot)>,
    /// The numbers of the classes of faces and of what bodies have.
    face_class: Option<u32>,
    property_class: Option<u32>,
    property_tag: Option<u16>,
    /// The tag of the objects that have the bodies of a part.
    part_tag: Option<u16>,
    /// Whether the last place for an appearance had a new one, which is only
    /// read up to its colour.
    ends_in_appearance: bool,
}

/// What [`Objects`] were at some time.
pub struct Before {
    last: u32,
    appearances: usize,
    numbers: [Option<u32>; 3],
    tags: [Option<u16>; 2],
    ends_in_appearance: bool,
}

impl Objects {
    pub fn now(&self) -> Before {
        Before {
            last: self.last,
            appearances: self.appearances.len(),
            numbers: [self.before, self.face_class, self.property_class],
            tags: [self.property_tag, self.part_tag],
            ends_in_appearance: self.ends_in_appearance,
        }
    }

    /// Forgets all that came since then.
    pub fn go_back(&mut self, before: Before) {
        self.appearances.truncate(before.appearances);
        (self.last, self.ends_in_appearance) = (before.last, before.ends_in_appearance);
        [self.before, self.face_class, self.property_class] = before.numbers;
        [self.property_tag, self.part_tag] = before.tags;
    }

    fn skip(&mut self, count: u32) {
        self.last = self.last.saturating_add(count);
    }

    /// Comes before the first body: the classes of bodies and faces are next,
    /// with an object of the first in between.
    fn start(&mut self) {
        self.face_class = Some(self.last.saturating_add(3));
    }

    /// Learns the numbers of all objects from the tag of a face, which is the
    /// number of its class.
    fn see_face(&mut self, tag: Option<u16>) {
        let tag = tag.filter(|tag| tag & NEW_OBJECT != 0 && *tag != NEW_CLASS);
        if let (None, Some(tag), Some(class)) = (self.before, tag, self.face_class) {
            self.before = u32::from(tag & !NEW_OBJECT).checked_sub(class);
        }
    }

    /// The tag of the objects of a class.
    fn tag(&self, class: u32) -> Option<u16> {
        u16::try_from(self.before?.saturating_add(class)).ok().map(|class| class | NEW_OBJECT)
    }

    /// That of the bodies. Their class comes before that of faces, with the first
    /// body in between.
    pub fn body_tag(&self) -> Option<u16> {
        self.tag(self.face_class?.checked_sub(2)?)
    }

    /// Whether the tag of a part is known, and is the one before `at`.
    pub fn is_known_part(&self, data: &[u8], at: usize) -> bool {
        self.part_tag.is_some() && self.is_part(data, at)
    }

    fn property_tag(&self) -> Option<u16> {
        self.property_tag.or_else(|| self.tag(self.property_class?))
    }

    /// Whether there were bodies. Their classes are written out only once.
    pub fn knows_bodies(&self) -> bool {
        self.face_class.is_some()
    }

    /// Counts what is before the next model of a drawing.
    pub fn skip_model(&mut self, lights: u16, is_assembly: bool) {
        self.skip(u32::from(lights) + 1 + u32::from(is_assembly));
    }

    /// Counts a use of a part, and its class where that is new.
    pub fn skip_use(&mut self, is_new_class: bool) {
        self.skip(if is_new_class { 2 } else { 1 });
    }

    /// Counts the object that has the bodies of a part.
    pub fn skip_part(&mut self, is_new_class: bool) {
        self.skip_use(is_new_class);
    }

    /// Learns the tag of the parts from the one before the count of bodies at
    /// `at`. A class that is written out there comes right before that of bodies.
    pub fn learn_part(&mut self, data: &[u8], at: usize) {
        if self.part_tag.is_some() {
            return;
        }
        let tag = || at.checked_sub(2).and_then(|at| u16_at(data, at));
        self.part_tag = match self.face_class.and_then(|class| self.tag(class)) {
            Some(face) if data[..at].ends_with(PART_CLASS) => (face & !NEW_OBJECT).checked_sub(4).map(|class| class | NEW_OBJECT),
            _ => tag().filter(|tag| tag & NEW_OBJECT != 0 && *tag != NEW_CLASS),
        };
    }

    /// Whether the tag before `at` can be that of a part.
    pub fn is_part(&self, data: &[u8], at: usize) -> bool {
        self.part_tag.is_none() || at.checked_sub(2).is_some_and(|at| u16_at(data, at) == self.part_tag)
    }

    /// Whether here is an object for a part that has nothing, not even looks:
    /// what a pattern has in its place.
    pub fn is_nothing(&self, data: &[u8], at: usize) -> bool {
        self.part_tag.is_some() && u16_at(data, at) == self.part_tag && data[at + 2..].starts_with(&[0; 6])
    }

    /// The colour of a use. The reader goes on to some place in its appearance.
    pub fn use_color(&mut self, reader: &mut Reader) -> Option<Color> {
        self.slot(reader)?.color()
    }

    fn get(&self, number: u32) -> Slot {
        match (&*self.appearances, self.before) {
            // With one only, its number is not needed.
            ([(_, slot)], None) => *slot,
            (_, None) => Slot::Unknown,
            (list, Some(before)) => {
                let find = |number| list.binary_search_by_key(&number, |(number, _)| *number).ok();
                number.checked_sub(before).and_then(find).map_or(Slot::Unknown, |i| list[i].1)
            }
        }
    }

    fn slot(&mut self, reader: &mut Reader) -> Option<Slot> {
        let tag = reader.u16()?;
        self.ends_in_appearance = tag & NEW_OBJECT != 0;
        Some(match tag {
            0 => Slot::Empty,
            LARGE_NUMBER => {
                let number = reader.u32()?;
                self.get(number)
            }
            NEW_CLASS => {
                let length = (reader.u16()?, reader.u16()?).1;
                reader.skip(length.into())?;
                self.skip(1);
                self.appearance(reader)?
            }
            tag if tag & NEW_OBJECT != 0 => self.appearance(reader)?,
            number => self.get(number.into()),
        })
    }

    fn appearance(&mut self, reader: &mut Reader) -> Option<Slot> {
        let slot = appearance(reader)?;
        self.skip(1);
        self.appearances.push((self.last, slot));
        Some(slot)
    }

    /// A list with an appearance for every display state; the first one is that
    /// the file was saved with.
    fn list(&mut self, reader: &mut Reader) -> Option<Slot> {
        let count = reader.u32().filter(|n| *n < MOST_STATES)?;
        if count == 0 {
            self.ends_in_appearance = false;
            return Some(Slot::Empty);
        }
        let mut first = None;
        for i in 0..count {
            let key = reader.u32()?;
            let slot = self.slot(reader)?;
            first.get_or_insert(slot);
            if i + 1 < count && !has_next(reader, key) {
                skip_appearance(reader)?;
                has_next(reader, key).then_some(())?;
            }
        }
        first
    }
}

/// Whether another display state comes next; the keys go up.
fn has_next(reader: &Reader, key: u32) -> bool {
    u32_at(reader.data, reader.at).is_some_and(|next| next > key && is_key(next))
}

/// Goes on to the end of an appearance, which has texts that are empty.
fn skip_appearance(reader: &mut Reader) -> Option<()> {
    let data = reader.data;
    let is_empty_text = |at: usize| data.get(at..at + 8) == Some(&NO_TEXT) && u32_at(data, at + 8).is_some_and(|flag| flag < 2);
    let mut at = reader.at;
    loop {
        at = find(data, &NO_TEXT, at, reader.at + APPEARANCE)?;
        if is_empty_text(at) && is_empty_text(at + 12) {
            break;
        }
        at += 1;
    }
    while is_empty_text(at) {
        at += 12;
    }
    let zeros = |at: usize| (0..3).take_while(|i| u32_at(data, at + 4 * i) == Some(0)).count();
    // A number, mostly the largest; newer versions have up to three zeros more.
    if u32_at(data, at) == Some(u32::MAX) || zeros(at + 4) > 1 {
        at += 4 + zeros(at + 4) * 4;
    }
    reader.at = at;
    Some(())
}

/// Whether this can be the key of a display state. With one state there is none.
fn is_key(key: u32) -> bool {
    matches!(key, 1..MOST_STATES | u32::MAX)
}

/// Reads an appearance up to where it can have a texture.
fn appearance(reader: &mut Reader) -> Option<Slot> {
    let [red, green, blue, 0..16] = *reader.take(4)? else { return None };
    reader.skip(8)?;
    // The names of the appearance and the material.
    let is_thread = reader.raw_text()? == THREAD;
    reader.raw_text()?;
    let shading = reader.take(48)?;
    let transparency = f64_at(shading, 32).filter(|share| (0.0..=1.0).contains(share))?;
    // What cannot be seen at all would look like something is missing.
    let alpha = ((1.0 - transparency.min(0.95)) * 255.0).round() as u8;
    let mut color = [red, green, blue];
    // The colour above is that of the material. What the user sees comes with
    // the name of the material's picture, after a texture.
    if let Some((at, [r, g, b])) = picture(reader) {
        reader.at = at;
        color = [r, g, b];
    } else if shading.iter().all(|byte| *byte == 0) {
        return Some(Slot::Empty);
    }
    // The picture of a thread is on the colour that is there without it.
    let [red, green, blue] = color;
    Some(if is_thread { Slot::Empty } else { Slot::Color([red, green, blue, alpha]) })
}

/// Where the picture of an appearance has its colour, and that.
fn picture(reader: &Reader) -> Option<(usize, [u8; 3])> {
    let (data, mut at, end) = (reader.data, reader.at, reader.at + APPEARANCE / 2);
    loop {
        at = find(data, &BEFORE_PICTURE, at, end)? + BEFORE_PICTURE.len();
        match u32_at(data, at)? {
            0 if [4, 8].iter().any(|after| Reader::new(data, at + after).raw_text().is_some()) => return None,
            1 => {
                let mut picture = Reader::new(data, at + 12);
                if let Some([_, r, g, b, 0..16]) = picture.raw_text().and_then(|_| picture.take(5)) {
                    return Some((picture.at, [*r, *g, *b]));
                }
            }
            _ => {}
        }
    }
}

/// Reads the colours and names of the bodies, and the colour of their part.
/// `bodies` has their faces. `is_new_class` tells whether the classes are new here.
/// They start at `at`.
pub fn read(data: &[u8], at: usize, bodies: &[Vec<Face>], version: u32, objects: &mut Objects, mut is_new_class: bool) -> (Vec<Looks>, Option<Color>) {
    read_first(data, at, bodies, bodies.len(), version, objects, &mut is_new_class)
}

/// The same for the first `count` of the bodies, where the part has more. Its
/// colour comes after the last one.
pub fn read_first(
    data: &[u8],
    at: usize,
    bodies: &[Vec<Face>],
    count: usize,
    version: u32,
    objects: &mut Objects,
    is_new_class: &mut bool,
) -> (Vec<Looks>, Option<Color>) {
    if *is_new_class {
        objects.start();
    }
    let later_face = bodies.iter().flatten().nth(usize::from(*is_new_class));
    objects.see_face(later_face.and_then(|face| u16_at(data, face.start.checked_sub(2)?)));
    let (mut part, mut end) = (None, at);
    let mut all = Vec::with_capacity(count);
    for (i, faces) in bodies.iter().enumerate().take(count) {
        objects.skip(if *is_new_class { 2 } else { 1 });
        let mut looks = Looks { faces: Vec::with_capacity(faces.len()), ..Looks::default() };
        let next = bodies.get(i + 1).and_then(|faces| faces.first()).map_or(usize::MAX, |face| face.start);
        let mut reader = Reader::new(data, end);
        let mut is_clear = true;
        if faces.is_empty() {
            let tag = objects.body_tag();
            let after = (end..next.min(end + APPEARANCE)).find_map(|at| after_hidden(data, at, tag));
            is_clear = after.is_some();
            reader.at = after.unwrap_or(end);
        }
        for face in faces {
            objects.skip(if *is_new_class { 2 } else { 1 });
            *is_new_class = false;
            reader.at = face.end;
            let slot = face_slot(&mut reader, version, objects);
            is_clear = slot.is_some();
            looks.faces.push(slot.and_then(Slot::color));
        }
        let mut rest = || if version < DISPLAY_STATES { old_body(&mut reader, objects) } else { body(&mut reader, next, objects) };
        if let Some((name, slot)) = is_clear.then(|| rest()).flatten() {
            looks.name = name;
            looks.color = slot.color();
            if i + 1 == bodies.len() {
                part = part_slot(&mut reader, version, slot, objects).and_then(Slot::color);
            }
        }
        end = reader.at;
        all.push(looks);
    }
    (all, part)
}

/// Whether here is a count of no bodies and then the appearance of a part.
pub fn is_empty_part(data: &[u8], at: usize) -> bool {
    u16_at(data, at) == Some(0) && is_list(data, at + 2)
}

/// Reads the appearance of a part without bodies, after its tag. It comes after
/// their count.
pub fn skip_empty(reader: &mut Reader, objects: &mut Objects) -> Option<()> {
    let mut ahead = reader.clone();
    if ahead.u16()? != 0 || !is_list(ahead.data, ahead.at) {
        return None;
    }
    let before = objects.last;
    objects.skip(1);
    let Some(_) = objects.list(&mut ahead) else {
        objects.last = before;
        return None;
    };
    reader.at = ahead.at;
    Some(())
}

/// Whether here is the count of the bodies of a part without triangles.
pub fn is_listed(data: &[u8], at: usize) -> bool {
    let Some(tag) = u16_at(data, at + 2).filter(|tag| tag & NEW_OBJECT != 0) else { return false };
    if tag == NEW_CLASS {
        return data[at + 2..].starts_with(BODY_CLASS);
    }
    u16_at(data, at).is_some_and(|count| count != 0)
        && u16_at(data, at + 4).is_some_and(|count| count != 0)
        && u16_at(data, at + 6).is_some_and(|face| face > tag && face != NEW_CLASS)
        && is_list(data, at + 8)
}

/// Reads the colours of the bodies of a part that are listed without triangles.
pub fn read_listed(reader: &mut Reader, objects: &mut Objects) -> (Vec<Looks>, Option<Color>) {
    let (start, mut all) = (reader.at, Vec::new());
    let part = listed(reader, objects, &mut all);
    if part.is_none() {
        // What comes next cannot be far from where this was clear.
        reader.at = start + 8;
    }
    (all, part.flatten().and_then(Slot::color))
}

fn listed(reader: &mut Reader, objects: &mut Objects, all: &mut Vec<Looks>) -> Option<Option<Slot>> {
    let count = reader.u16()?;
    let mut part = None;
    let mut known_tag: Option<u16>;
    for i in 0..count {
        let tag = reader.u16()?;
        let is_new_class = tag == NEW_CLASS;
        if is_new_class {
            reader.skip(BODY_CLASS.len() - 2)?;
        }
        let faces = reader.u16()?;
        let face = reader.u16()?;
        if is_new_class {
            reader.skip(FACE_CLASS.len() - 2)?;
            let mut ahead = reader.clone();
            listed_face(&mut ahead, &mut Objects::default())?;
            let later_face = ahead.u16().filter(|tag| faces > 1 && tag & NEW_OBJECT != 0);
            objects.start();
            objects.see_face(later_face);
            known_tag = later_face.and_then(|tag| tag.checked_sub(2));
        } else {
            objects.see_face(Some(face));
            known_tag = Some(tag);
        }
        objects.skip(if is_new_class { 2 } else { 1 });
        let mut looks = Looks { faces: Vec::with_capacity(faces.into()), ..Looks::default() };
        for face in 0..faces {
            if face > 0 && (reader.u16()? & NEW_OBJECT == 0) {
                return None;
            }
            objects.skip(if is_new_class && face == 0 { 2 } else { 1 });
            looks.faces.push(listed_face(reader, objects)?.color());
        }
        let start = reader.at;
        let (name, slot) = body(reader, start + 2 * APPEARANCE, objects)?;
        looks.name = name;
        looks.color = slot.color();
        all.push(looks);
        if i + 1 == count {
            part = part_slot(reader, DISPLAY_STATES, slot, objects);
        } else {
            let is_next = |at: &usize| {
                let tag = u16_at(reader.data, *at).filter(|tag| tag & NEW_OBJECT != 0 && known_tag.is_none_or(|known| known == *tag));
                tag.is_some_and(|tag| u16_at(reader.data, at + 4).is_some_and(|face| face > tag && face != NEW_CLASS))
            };
            reader.at = (reader.at..reader.at + APPEARANCE).find(is_next)?;
        }
    }
    Some(part)
}

/// The appearance of a face that has its triangles elsewhere.
fn listed_face(reader: &mut Reader, objects: &mut Objects) -> Option<Slot> {
    let slot = match u32_at(reader.data, reader.at)? {
        0 => {
            reader.skip(4)?;
            objects.ends_in_appearance = false;
            Slot::Empty
        }
        _ => objects.list(reader)?,
    };
    // The list ends in the middle of an appearance that is written out there.
    if objects.ends_in_appearance {
        skip_appearance(reader)?;
    }
    // Its number, its feature, and what it is in that.
    reader.skip(8)?;
    if reader.flag()? {
        reader.skip(8)?;
    }
    reader.skip(8)?;
    reader.raw_text()?;
    reader.skip(8)?;
    Some(slot)
}

/// The appearance of a face, after its tables.
fn face_slot(reader: &mut Reader, version: u32, objects: &mut Objects) -> Option<Slot> {
    if reader.flag()? {
        let count = reader.u32()? as usize;
        reader.skip(count.checked_mul(4)?)?;
    }
    reader.flag()?;
    // Its size is there at times without the flag for it. There is a table after it.
    let size = if version < 4700 { 88 } else { 80 };
    let is_table = |at: usize| u32_at(reader.data, at) == Some(1) && table(&mut Reader::new(reader.data, at + 4), 8, 100).is_some();
    let after = reader.at + 4 + size + 36;
    if reader.flag()? || is_table(after) {
        reader.skip(size)?;
    }
    reader.flag()?;
    if table(&mut reader.clone(), 4, 8) == Some(1) {
        table(reader, 4, 8)?;
    }
    reader.flag()?;
    reader.skip(28)?;
    // Places and directions on the texture.
    for (size, kind, count) in [(8, 100, 1), (12, 100, 2), (4, 100, 2)] {
        if reader.flag()? {
            for _ in 0..count {
                table(reader, size, kind)?;
            }
        }
    }
    if version < DISPLAY_STATES {
        reader.skip(if version < 3400 { 2 } else { 0 })?;
        return objects.slot(reader);
    }
    if let Some(end) = thread(reader.clone()) {
        reader.at = end;
    }
    surface(reader)?;
    objects.list(reader)
}

/// Where the second mesh of a face ends that starts here. It has the picture
/// of a thread.
fn thread(mut reader: Reader) -> Option<usize> {
    if !reader.flag()? {
        return None;
    }
    reader.skip(8)?;
    table(&mut reader, 4, 100)?;
    // One of these can be missing.
    if u32_at(reader.data, reader.at)? == 0 {
        reader.skip(4)?;
    } else {
        table(&mut reader, 4, 100)?;
    }
    reader.skip(4)?;
    table(&mut reader, 4, 8)?;
    table(&mut reader, 12, 100)?;
    table(&mut reader, 12, 100)?;
    if reader.flag()? {
        reader.skip(72)?;
    }
    Some(reader.at)
}

/// Skips a table, and gives its third number.
fn table(reader: &mut Reader, size: u32, kind: u32) -> Option<u32> {
    let (this_size, this_kind, flags, count) = (reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?);
    if (this_size, this_kind) != (size, kind) {
        return None;
    }
    reader.skip((count as usize).checked_mul(size as usize)?)?;
    Some(flags)
}

/// Skips the surface a face is on, and its edges.
fn surface(reader: &mut Reader) -> Option<()> {
    let (data, at) = (reader.data, reader.at);
    // One of another kind has no number, but like all of them a direction.
    let length = |at: usize| (0..3).try_fold(0.0, |sum, i| Some(sum + f64_at(data, at + 8 * i)?.powi(2)));
    let has_surface = |start: &usize| match u32_at(data, start + 28) {
        Some(u32::MAX) => length(start + 4).is_some_and(|length| (length - 1.0).abs() < 1e-6),
        kind => kind.is_some_and(|kind| SURFACES.contains(&kind)),
    };
    let Some(start) = [at + 12, at + 8].into_iter().find(has_surface) else {
        for _ in 0..5 {
            if u32_at(data, reader.at)? == 0 {
                reader.skip(4)?;
            }
        }
        return Some(());
    };
    reader.at = start + 96;
    let edges = reader.u32()? as usize;
    reader.skip(edges.checked_mul(8)?)?;
    reader.skip(16)?;
    if u32_at(data, reader.at)? != 0 {
        return Some(());
    }
    reader.skip(4)?;
    reader.raw_text()?;
    // The ends of the edges, which newer versions put more around. Drawings
    // have none, or a time and a number after them.
    let mut start = reader.at;
    if is_list(data, start) {
        return Some(());
    }
    // Around holes, the first of two flags says that there are places on a thread.
    let mut places = Reader::new(data, start + 1);
    if data.get(start) == Some(&1) && table(&mut places, 8, 100).is_some() {
        start = places.at - 1;
    }
    for (before, after) in [(0, 4), (2, 4), (2, 20), (2, TIME)] {
        let count = u32_at(data, start + before)?;
        if count > MOST_ENDS || after != TIME && u32_at(data, start + before + 4) != Some(0) {
            continue;
        }
        let end = start + before + 4 + count as usize * 28 + after;
        if is_list(data, end) || is_no_list(data, end) {
            reader.at = end;
            return Some(());
        }
    }
    None
}

/// The name and appearance of a body, after its last face.
fn body(reader: &mut Reader, next: usize, objects: &mut Objects) -> Option<(Option<String>, Slot)> {
    let end = next.min(reader.at + 2 * APPEARANCE);
    let start = reader.at;
    let is_new_class = objects.property_tag().is_none();
    // Both follow a count and a key.
    let known = objects.property_tag().and_then(|tag| find_property(reader.data, start, end, tag));
    let at = known.or_else(|| find(reader.data, PROPERTY_CLASS, start, end))?;
    reader.at = at - 8;
    let count = reader.u32().filter(|n| (1..MOST_STATES).contains(n))?;
    let mut first = None;
    for i in 0..count {
        if !is_key(reader.u32()?) {
            return None;
        }
        let tag = reader.u16()?;
        if tag == NEW_CLASS {
            reader.skip(PROPERTY_CLASS.len() - 2)?;
            objects.skip(1);
            objects.property_class = Some(objects.last);
        } else if is_new_class && i == 1 {
            objects.property_tag.get_or_insert(tag);
        }
        objects.skip(1);
        let slot = objects.slot(reader)?;
        first.get_or_insert(slot);
        if u32_at(reader.data, reader.at + 4) != Some(6) {
            reader.at = find(reader.data, &6u32.to_le_bytes(), reader.at, end).filter(|at| u32_at(reader.data, at - 4).is_some_and(|n| n < 2))? - 4;
        }
        reader.skip(16)?;
    }
    let mut named = reader.clone();
    let name = (named.u32() == Some(0)).then(|| named.text()).flatten();
    if name.is_some() {
        reader.at = named.at;
    }
    Some((name.filter(|name| !name.is_empty()), first?))
}

/// Whether there is the count of a list here, and a first key.
pub fn is_list(data: &[u8], at: usize) -> bool {
    u32_at(data, at).is_some_and(|count| (1..MOST_STATES).contains(&count)) && u32_at(data, at + 4).is_some_and(is_key)
}

/// Whether there is the count of an empty list of a face, and what follows it.
fn is_no_list(data: &[u8], at: usize) -> bool {
    let zeros = [0, 12, 20].iter().all(|after| u32_at(data, at + after) == Some(0));
    zeros && Reader::new(data, at + 24).raw_text().is_some()
}

fn find_property(data: &[u8], start: usize, end: usize, tag: u16) -> Option<usize> {
    let mut at = start + 8;
    loop {
        at = find(data, &tag.to_le_bytes(), at, end)?;
        if is_list(data, at - 8) {
            return Some(at);
        }
        at += 1;
    }
}

fn old_body(reader: &mut Reader, objects: &mut Objects) -> Option<(Option<String>, Slot)> {
    // The features the body comes from.
    let feature =
        (0..4).find(|i| u32_at(reader.data, reader.at + 4 * i + 4) == Some(0) && u32_at(reader.data, reader.at + 4 * i).is_some_and(|n| n > 0))?;
    reader.skip(4 * feature + 8)?;
    Some((None, objects.slot(reader)?))
}

fn part_slot(reader: &mut Reader, version: u32, body: Slot, objects: &mut Objects) -> Option<Slot> {
    if version >= DISPLAY_STATES {
        // Newer versions have more zeros before it.
        for _ in 0..3 {
            if u32_at(reader.data, reader.at)? == 0 {
                reader.skip(4)?;
            }
        }
        return objects.list(reader);
    }
    if body != Slot::Empty {
        // After an appearance there can be a texture.
        let before = reader.at;
        let tag = |at| u16_at(reader.data, at).filter(|tag| *tag & NEW_OBJECT != 0 && *tag != NEW_CLASS);
        let is_next = |at: &usize| tag(*at).is_some() && appearance(&mut Reader::new(reader.data, at + 2)).is_some();
        reader.at = (before..before + APPEARANCE).find(is_next)?;
    }
    objects.slot(reader)
}
