//! The objects of a document: the features of a part, the components of an
//! assembly. They refer to a list of texts for their class, name and
//! attributes, and to each other by number.

use std::collections::HashMap;

use crate::bytes::{find_all, u32_le, Reader};

/// Every block starts with two bytes for its kind and a length that counts them.
const OBJECT: [u8; 2] = [0x7c, 0x05];
const CLASS: [u8; 2] = [0x7c, 0x06];
const VALUES: [u8; 2] = [0x7c, 0x07];
const ALL_LINKS: [u8; 2] = [0x7c, 0x08];
const LINKS: [u8; 2] = [0x7c, 0x09];
const RELATIONS: [u8; 2] = [0x7c, 0x0a];
const LOOKS: [u8; 2] = [0x7c, 0x0b];
const TEXTS: [u8; 2] = [0x7c, 0x02];
const HEAD: usize = 6;

/// Stands between the objects and their links.
const BETWEEN: u8 = 0xde;
/// Ends an attribute.
const END: u8 = 0xfe;

pub struct Graph<'a> {
    texts: Vec<&'a str>,
    objects: Vec<Object<'a>>,
    by_id: HashMap<u32, usize>,
}

pub struct Object<'a> {
    pub class: &'a str,
    pub name: &'a str,
    values: &'a [u8],
    /// Links to other files, and behind them the relations to other objects.
    links: &'a [u8],
    /// The user has hidden it.
    pub is_hidden: bool,
}

/// A part of an attribute's value.
#[derive(Clone, Copy, PartialEq)]
pub enum Token<'a> {
    Text(&'a str),
    Number(f64),
    Other,
}

impl<'a> Graph<'a> {
    pub fn read(data: &'a [u8]) -> Option<Self> {
        find_all(data, &[BETWEEN, ALL_LINKS[0], ALL_LINKS[1]]).find_map(|end| Self::read_at(data, end))
    }

    /// `end` is where the objects end.
    fn read_at(data: &'a [u8], end: usize) -> Option<Self> {
        let (all_links, mut at) = block(data, end + 1, ALL_LINKS)?;
        let mut looks = None;
        if let Some((content, next)) = block(data, at, LOOKS) {
            looks = Some(Reader::new(content, 0));
            at = next + 1;
        }
        let texts = read_texts(block(data, at, TEXTS)?.0)?;
        let mut links = blocks(all_links, 0, LINKS).map(|(_, links)| links);

        let (mut objects, mut by_id) = (Vec::new(), HashMap::new());
        for object in object_blocks(&data[..end])? {
            let links = links.next().unwrap_or_default();
            let is_hidden = looks.as_mut().and_then(|looks| read_hidden(looks, &texts));
            if is_hidden.is_none() {
                // What follows cannot be told apart any more.
                looks = None;
            }
            if let Some((id, object)) = read_object(object, links, is_hidden == Some(true), &texts) {
                by_id.entry(id).or_insert(objects.len());
                objects.push(object);
            }
        }
        Some(Self { texts, objects, by_id })
    }

    pub fn has_text(&self, text: &str) -> bool {
        self.texts.contains(&text)
    }

    pub fn objects(&self) -> &[Object<'a>] {
        &self.objects
    }

    pub fn get(&self, id: u32) -> Option<&Object<'a>> {
        self.objects.get(*self.by_id.get(&id)?)
    }

    /// The value of an attribute, if the object has it.
    pub fn value(&self, object: &Object<'a>, attribute: &str) -> Option<Vec<Token<'a>>> {
        let mut reader = Reader::new(object.values, 0);
        // The value follows on what describes the attribute, which an empty
        // text closes.
        let (mut value, mut is_first, mut is_wanted) = (Vec::new(), true, false);
        while reader.at < object.values.len() {
            if reader.peek() == Some(END) {
                if is_wanted {
                    return Some(value);
                }
                is_first = true;
                reader.at += 1;
                continue;
            }
            let token = self.token(&mut reader)?;
            match token {
                Token::Text(text) if is_first => {
                    is_first = false;
                    is_wanted = text == attribute;
                }
                Token::Text("") => value.clear(),
                _ if is_wanted => value.push(token),
                _ => {}
            }
        }
        is_wanted.then_some(value)
    }

    pub fn text(&self, object: &Object<'a>, attribute: &str) -> Option<&'a str> {
        self.value(object, attribute)?.into_iter().rev().find_map(|token| match token {
            Token::Text(text) => Some(text),
            _ => None,
        })
    }

    fn token(&self, reader: &mut Reader<'a>) -> Option<Token<'a>> {
        let mut ahead = *reader;
        if let Some(place) = selector(&mut ahead) {
            *reader = ahead;
            return Some(Token::Text(self.texts.get(place).copied().unwrap_or("?")));
        }
        Some(match reader.byte()? {
            0xe6 => Token::Number(reader.f64()?),
            0xe7 => Token::Number(1.0),
            0xe8 => Token::Number(0.0),
            0xe9 => Token::Number(-1.0),
            0x80 => reader.take(4).map(|_| Token::Other)?,
            0xd1..=0xe4 => reader.take(1).map(|_| Token::Other)?,
            0xe5 => {
                let length = reader.u32()? as usize;
                reader.take(length).map(|_| Token::Other)?
            }
            _ => Token::Other,
        })
    }

    /// The numbers of the objects that `object` lists under `relation`.
    pub fn related(&self, object: &Object, relation: &str) -> Vec<u32> {
        // The links in front of the relations can hold anything, and so the
        // block is the one that ends where the links end.
        let mut starts = find_all(object.links, &RELATIONS);
        let block = starts.find_map(|at| block(object.links, at, RELATIONS).filter(|(_, end)| *end == object.links.len()));
        block.and_then(|(relations, _)| self.find_relation(relations, relation)).unwrap_or_default()
    }

    fn find_relation(&self, relations: &[u8], wanted: &str) -> Option<Vec<u32>> {
        let mut reader = Reader::new(relations, 0);
        loop {
            let name = selector(&mut reader)?;
            let first = whole_number(&mut reader)?;
            let mut ids = Vec::new();
            if reader.peek() == Some(0x81) {
                reader.at += 1;
                for _ in 1..first {
                    ids.push(whole_number(&mut reader)?.checked_sub(1)?);
                    whole_number(&mut reader)?;
                }
            } else {
                ids.extend(first.checked_sub(1));
            }
            if self.texts.get(name) == Some(&wanted) {
                return Some(ids);
            }
        }
    }
}

impl<'a> Object<'a> {
    /// What identifies the document that the object is stored in, if that is
    /// another one.
    pub fn document(&self) -> Option<&'a [u8; 16]> {
        const MARK: &[u8] = &[0x11, 0x03];
        let mut data = Reader::new(self.links, find_all(self.links, &[0xe5]).find(|at| self.links.get(at + 5..at + 7) == Some(MARK))?);
        data.take(7)?;
        self.links[data.at..].first_chunk()
    }

    /// The object of the same document that this one is a use of.
    pub fn original(&self) -> Option<u32> {
        let [0x14, 0 | 1, ..] = self.links else { return None };
        whole_number(&mut Reader::new(self.links, 2))?.checked_sub(1)
    }
}

/// What a block of this kind holds, and where it ends.
fn block(data: &[u8], at: usize, kind: [u8; 2]) -> Option<(&[u8], usize)> {
    let rest = data.get(at..)?;
    if !rest.starts_with(&kind) {
        return None;
    }
    let length = u32_le(rest, 2)? as usize;
    Some((rest.get(HEAD..length)?, at + length))
}

/// All blocks of one kind that follow each other, with the places where they start.
fn blocks(data: &[u8], mut at: usize, kind: [u8; 2]) -> impl Iterator<Item = (usize, &[u8])> {
    std::iter::from_fn(move || {
        let start = at;
        let (content, end) = block(data, at, kind)?;
        at = end;
        Some((start, content))
    })
}

/// The objects at the end of `data`. The same bytes can occur by chance in
/// what comes before them.
fn object_blocks(data: &[u8]) -> Option<Vec<&[u8]>> {
    let mut seen: Vec<usize> = Vec::new();
    for at in find_all(data, &OBJECT) {
        if seen.binary_search(&at).is_ok() {
            continue;
        }
        let (starts, objects): (Vec<_>, Vec<_>) = blocks(data, at, OBJECT).unzip();
        let last = starts.last().copied().unwrap_or(at);
        if objects.last().is_some_and(|object| last + HEAD + object.len() == data.len()) {
            return Some(objects);
        }
        seen = starts;
    }
    None
}

fn read_object<'a>(object: &'a [u8], links: &'a [u8], is_hidden: bool, texts: &[&'a str]) -> Option<(u32, Object<'a>)> {
    let (class, end) = block(object, 1, CLASS)?;
    let (values, _) = block(object, end, VALUES)?;
    let mut reader = Reader::new(class, 2);
    let mut names = [""; 2];
    for name in &mut names {
        // Only here the long form counts from 1.
        let is_long = reader.peek()? == 0x32;
        let before = reader;
        let Some(place) = selector(&mut reader) else {
            reader = before;
            break;
        };
        let place = place.checked_sub(usize::from(is_long));
        *name = place.and_then(|place| texts.get(place)).copied().unwrap_or_default();
    }
    let id = reader.at + class.get(reader.at..)?.iter().position(|byte| *byte == 0xea)?;
    let id = u32_le(class, id + 1)?;
    Some((id, Object { class: names[0], name: names[1], values, links, is_hidden }))
}

/// Whether the next object is hidden, from the list of how all objects look.
fn read_hidden(reader: &mut Reader, texts: &[&str]) -> Option<bool> {
    const HIDDEN: u8 = 0b1001;
    let mut is_hidden = false;
    for _ in 1..whole_number(reader)? {
        let name = selector(reader)?;
        let is_general = texts.get(name) == Some(&"VPGlobal");
        match reader.byte()? {
            0x81 => {}
            0x83..=0x86 => drop(whole_number(reader)?),
            0x87 => {
                let is_number = reader.byte()? == 0xe6;
                reader.take(if is_number { 8 } else { 0 })?;
            }
            0x8c | 0x8f => drop(selector(reader)?),
            0x8e => match reader.byte()? {
                0xee if reader.peek() != Some(0x84) => drop(reader.take(8)?),
                length @ 0xe8..=0xef => {
                    let flags = reader.take(usize::from(length - 0xe7) + 1)?;
                    is_hidden |= is_general && flags[1] & HIDDEN == HIDDEN;
                }
                0xe5 => skip_long(reader)?,
                _ => return None,
            },
            0xe5 => skip_long(reader)?,
            _ => return None,
        }
    }
    Some(is_hidden)
}

fn skip_long(reader: &mut Reader) -> Option<()> {
    let length = reader.u32()? as usize;
    reader.take(length).map(drop)
}

/// The place of a text in the list.
fn selector(reader: &mut Reader) -> Option<usize> {
    match reader.byte()? {
        0x32 => reader.u32().map(|place| place as usize),
        short @ 0x34..=0x7f => Some(usize::from(short - 0x34)),
        _ => None,
    }
}

fn read_texts(data: &[u8]) -> Option<Vec<&str>> {
    let mut reader = Reader::new(data, 0);
    whole_number(&mut reader)?;
    let mut texts = Vec::new();
    while reader.at < data.len() {
        // The length of a short text counts itself.
        let length = match reader.byte()? {
            0 => reader.u32()? as usize,
            short => usize::from(short) - 1,
        };
        texts.push(std::str::from_utf8(reader.take(length)?).unwrap_or("?"));
    }
    Some(texts)
}

pub fn whole_number(reader: &mut Reader) -> Option<u32> {
    match reader.byte()? {
        0x80 => reader.u32(),
        short @ 0x81..=0xd0 => Some(u32::from(short) - 0x80),
        high @ 0xd1..=0xe4 => Some((u32::from(high) - 0xd1) * 256 + u32::from(reader.byte()?) + 1),
        _ => None,
    }
}
