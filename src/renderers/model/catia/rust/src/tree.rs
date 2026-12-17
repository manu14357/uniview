//! What a part shows on screen: groups inside groups, one for every feature of
//! the part that has a shape, and the bodies in them.

use uniview_model::Mesh;

use crate::bytes::{find_all, u32_le, Reader};
use crate::display;

/// The outermost group; old files have a common one there.
const WHOLE: u8 = 0xa3;
const GROUP: u8 = 0x62;
const BODY: u8 = 0x95;
/// Every element starts with its kind and line style; most have these bytes.
const USUAL: &[u8] = &[0xfd, 0xff, 0, 0, 0];
const TO_USUAL: usize = 4;
/// A look without a picture is this long, or one byte longer.
const PLAIN_LOOK: usize = 148;

pub struct Group {
    pub parent: Option<usize>,
    /// The number of the feature.
    pub id: u32,
}

pub struct Body {
    /// `None` for one that was found outside all groups.
    pub group: Option<usize>,
    pub mesh: Mesh,
}

#[derive(Default)]
pub struct Tree {
    pub groups: Vec<Group>,
    pub bodies: Vec<Body>,
    pub damaged: usize,
}

struct Element {
    kind: u8,
    /// Behind the sphere, where what is special to the kind begins.
    content: usize,
    id: u32,
    /// Where the next one begins; not known for a group.
    end: usize,
}

pub fn read(data: &[u8]) -> Option<Tree> {
    let mut tree = Tree::default();
    let root = read_element(data, 0).filter(|root| matches!(root.kind, WHOLE | GROUP))?;
    let mut seen = Vec::new();
    if !tree.walk(data, root, &mut seen) {
        tree.add_lost(data, &seen);
    }
    Some(tree)
}

impl Tree {
    /// Returns whether every element was where it should be. Puts the places
    /// of the bodies into `seen`.
    fn walk(&mut self, data: &[u8], root: Element, seen: &mut Vec<usize>) -> bool {
        // Groups with the number of elements that they still have to come.
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut is_complete = true;
        let mut next = Some(root);
        while let Some(element) = next {
            let group = open.last().map(|(group, _)| *group);
            let mut at = element.end;
            match element.kind {
                WHOLE | GROUP => {
                    let mut reader = Reader::new(data, element.content);
                    let head: Option<[u8; 5]> = reader.bytes();
                    let Some([_, _, _, has_look, is_longer]) = head else { return false };
                    self.groups.push(Group { parent: group, id: element.id });
                    if has_look != 0 && !skip_look(&mut reader, PLAIN_LOOK + usize::from(is_longer)) {
                        return false;
                    }
                    let Some(count) = reader.count() else { return false };
                    open.push((self.groups.len() - 1, count));
                    at = reader.at;
                }
                BODY => {
                    seen.push(element.content);
                    self.add_body(data, element.content, group);
                }
                _ => {}
            }
            while open.last().is_some_and(|(_, left)| *left == 0) {
                open.pop();
            }
            let Some((_, left)) = open.last_mut() else { break };
            *left -= 1;
            next = next_element(data, at).or_else(|| {
                is_complete = false;
                search(data, at)
            });
            is_complete &= next.is_some();
        }
        is_complete
    }

    fn add_body(&mut self, data: &[u8], at: usize, group: Option<usize>) {
        match display::read(data, at) {
            Some(mesh) if mesh.is_empty() => {}
            Some(mesh) => self.bodies.push(Body { group, mesh }),
            None => self.damaged += 1,
        }
    }

    /// Adds the bodies that the walk has not come to.
    fn add_lost(&mut self, data: &[u8], seen: &[usize]) {
        for place in find_all(data, USUAL) {
            let Some(start) = place.checked_sub(TO_USUAL + 6).filter(|at| data[*at] == BODY) else { continue };
            if let Some(body) = read_element(data, start).filter(|body| !seen.contains(&body.content)) {
                self.add_body(data, body.content, None);
            }
        }
    }
}

/// Skips the material of a group.
fn skip_look(reader: &mut Reader, plain: usize) -> bool {
    let plain = reader.at + plain;
    let has_count = |at: usize| {
        let mut reader = Reader::new(reader.data, at);
        reader.peek() == Some(0xff) && reader.count().is_some() && next_element(reader.data, reader.at).is_some()
    };
    if has_count(plain) {
        reader.at = plain;
        return true;
    }
    // A picture of any size. The number of elements is in front of the first.
    let mut places = find_all(&reader.data[reader.at.min(reader.data.len())..], USUAL).map(|place| place + reader.at);
    let count = places.find_map(|place| {
        [TO_USUAL + 1, TO_USUAL + 6].iter().flat_map(|back| [back + 6, back + 7]).filter_map(|back| place.checked_sub(back)).find(|at| has_count(*at))
    });
    if let Some(at) = count {
        reader.at = at;
    }
    count.is_some()
}

/// The element after one that ended at `at`.
fn next_element(data: &[u8], at: usize) -> Option<Element> {
    let after_number = |at: usize| {
        let mut reader = Reader::new(data, at);
        if reader.count()? != 0 {
            reader.byte()?;
        }
        read_element(data, reader.at)
    };
    // If the number in front of an element takes more than a byte, the first
    // of them counts as part of the element before.
    after_number(at).or_else(|| after_number(at.checked_sub(1).filter(|at| data.get(*at) == Some(&0xff))?))
}

/// The first element after `at` that is like most are.
fn search(data: &[u8], at: usize) -> Option<Element> {
    find_all(data.get(at..)?, USUAL).find_map(|place| {
        let start = at + place.checked_sub(TO_USUAL)?;
        let read = |back: usize, is_group: bool| {
            let element = read_element(data, start.checked_sub(back).filter(|start| *start >= at)?)?;
            ((element.kind == GROUP) == is_group).then_some(element)
        };
        read(1, true).or_else(|| read(6, false))
    })
}

fn read_element(data: &[u8], at: usize) -> Option<Element> {
    let mut reader = Reader::new(data, at);
    let kind = reader.byte()?;
    let mut end = 0;
    if kind != GROUP {
        // A negative length does not count the kind and itself.
        let [0xff, a, b, c, d] = reader.bytes()? else { return None };
        let length = i32::from_le_bytes([a, b, c, d]);
        end = at.checked_add(length.unsigned_abs() as usize)?.checked_add(if length > 0 { 2 } else { 0 })?;
        if end <= at || end > data.len() {
            return None;
        }
    }
    let _flags = reader.count()?;
    let [_, _, 4 | 5] = reader.bytes()? else { return None };
    let _line_style = reader.take(7)?;
    let sphere = [reader.point()?, reader.point()?];
    let (id, content) = (u32_le(data, reader.at - 4)?, reader.at);
    if sphere.iter().flatten().take(5).any(|number| !number.is_finite()) {
        return None;
    }
    let fits = match data.get(content..content + 5)? {
        [_, _, shown, look, _] if kind == GROUP => *shown <= 1 && *look <= 1,
        head => kind != BODY || matches!(head, [0xff, 0xff, _, 0, 0 | 1]),
    };
    fits.then_some(Element { kind, content, id, end })
}
