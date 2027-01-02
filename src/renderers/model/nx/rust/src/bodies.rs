//! The bodies a part is made of, as NX lists them. The meshes of a file can
//! include bodies that are used up by a later feature, and only this list tells
//! which are left, whether they are hidden, and their colours.

use uniview_model::DEFAULT_COLOR;

use crate::bytes::{f64_at, find_all, packed_float, packed_index, u16_at, u32_at};
use crate::corners::Listed;

const METRE: f64 = 1000.0;
/// A flag of everything that can be on the screen.
const IS_HIDDEN: u32 = 4;

/// Two opposite corners, in millimetres.
pub type Extent = [f64; 6];

pub type Color = [u8; 4];

pub struct Body {
    pub number: u32,
    /// Its size as it can be read from the bytes; one of these is right. None
    /// when NX has not computed the size.
    pub extents: Vec<Extent>,
    pub is_hidden: bool,
    pub color: Option<Color>,
    pub faces: Vec<Listed>,
    /// The colours of these faces, of those that have their own.
    face_colors: Vec<Option<Color>>,
}

impl Body {
    pub fn face_colors(&self) -> impl Iterator<Item = Color> + '_ {
        let of_body = self.color.unwrap_or(DEFAULT_COLOR);
        self.face_colors.iter().map(move |color| color.unwrap_or(of_body))
    }

    pub fn has_many_colors(&self) -> bool {
        let mut colors = self.face_colors();
        let first = colors.next();
        colors.any(|color| Some(color) != first)
    }

    /// The one for a picture in a single colour: what most of the faces have.
    pub fn main_color(&self) -> Option<Color> {
        let mut colors: Vec<Color> = self.face_colors().collect();
        colors.sort_unstable();
        colors.chunk_by(Color::eq).max_by_key(|same| same.len()).map(|same| same[0]).or(self.color)
    }
}

/// `list` is the stream with the bodies and `colors` the one with the colours.
pub fn read(list: &[u8], colors: &[u8]) -> Vec<Body> {
    let mut rows = packed_rows(list);
    if rows.is_empty() {
        rows = early_packed_rows(list);
    }
    if rows.is_empty() {
        rows = plain_rows(list);
    }
    let colors = palette(colors);
    let mut bodies = Vec::new();
    let mut faces = Vec::new();
    for row in rows {
        let color = colors.get(row.color as usize).copied();
        match row.kind {
            Kind::Body(extents) => bodies.push(Body {
                number: row.body,
                extents,
                is_hidden: row.flags & IS_HIDDEN != 0,
                color,
                faces: Vec::new(),
                face_colors: Vec::new(),
            }),
            Kind::Face(face) => faces.push((row.body, face, color)),
        }
    }
    faces.sort_unstable_by_key(|(body, face, _)| (*body, face.number));
    for body in &mut bodies {
        let start = faces.partition_point(|(of, ..)| *of < body.number);
        let own = faces[start..].iter().take_while(|(of, ..)| *of == body.number);
        (body.faces, body.face_colors) = own.map(|(_, face, color)| (*face, *color)).unzip();
    }
    // One without faces is used up by a feature, like one that is gone.
    if bodies.iter().any(|body| !body.faces.is_empty()) {
        bodies.retain(|body| !body.faces.is_empty());
    }
    bodies
}

/// A body or face in use.
struct Row {
    flags: u32,
    color: u32,
    /// The number of the body, or of the one a face is part of.
    body: u32,
    kind: Kind,
}

enum Kind {
    Body(Vec<Extent>),
    Face(Listed),
}

/// The rows as they are since NX 9.
fn packed_rows(list: &[u8]) -> Vec<Row> {
    // Every object on the screen has: its kind, its state, of which 4 is in
    // use, 1, and flags after the byte 0xc0.
    const START: &[u8] = &[0x47];
    const BODY: &[u8] = &[0x47, 1, 4, 1, 0xc0];
    const FACE: &[u8] = &[0x47, 3, 4, 1, 0xc0];
    const PLANE: u8 = 22;
    let read = |at: usize| {
        let is_body = list[at..].starts_with(BODY);
        if !is_body && !list[at..].starts_with(FACE) {
            return None;
        }
        let mut data = &list[at + BODY.len() - 1..];
        let flags = u32_at(data, 0)?.swap_bytes();
        data = &data[4..];
        let color = packed_index(&mut data)?.unwrap_or(u32::MAX);
        let _layer = packed_index(&mut data)?;
        let body = packed_index(&mut data)??;
        let number = packed_index(&mut data)??;
        let kind = if is_body { Kind::Body(extents(&list[..at])) } else { Kind::Face(Listed { number, is_flat: data.get(2) == Some(&PLANE) }) };
        Some(Row { flags, color, body, kind })
    };
    find_all(list, START).filter_map(read).collect()
}

/// The same rows as some parts of NX 4 and 5 have them, which are packed but
/// still in the order of the older ones.
fn early_packed_rows(list: &[u8]) -> Vec<Row> {
    const START: &[u8] = &[4, 1, 0x47];
    const PLANE: u8 = 22;
    let read = |at: usize| {
        let first = at.checked_sub(1)?;
        let is_body = match list[first] {
            1 => true,
            3 => false,
            _ => return None,
        };
        let mut data = &list[at + START.len()..];
        let color = packed_index(&mut data)?.unwrap_or(u32::MAX);
        let _layer = packed_index(&mut data)?;
        let flags = packed_index(&mut data)?.unwrap_or(0);
        let body = packed_index(&mut data)??;
        let number = packed_index(&mut data)??;
        let kind = match data {
            [0x93, 0x8e, ..] if is_body => Kind::Body(extents(&list[..first])),
            [0x93, 0x8c, surface, ..] if !is_body => Kind::Face(Listed { number, is_flat: *surface == PLANE }),
            _ => return None,
        };
        Some(Row { flags, color, body, kind })
    };
    find_all(list, START).filter_map(read).collect()
}

/// The same rows in older files, where all numbers are in full. Their length
/// depends on the version, and so they are found by what follows.
fn plain_rows(list: &[u8]) -> Vec<Row> {
    /// Where a row starts, seen from its end, and what is where in it.
    struct Layout {
        length: usize,
        flags: usize,
        color: usize,
        starts: &'static [[u8; 8]],
    }
    const NX_8: Layout = Layout { length: 24, flags: 8, color: 12, starts: &[[0x46, 0, 0, 0, 3, 0, 0, 0]] };
    const BEFORE: Layout = Layout { length: 22, flags: 12, color: 8, starts: &[[0x46, 0, 0, 0, 3, 0, 0, 0], [0, 0, 3, 0, 0, 0, 0x46, 0]] };
    const BODY: u8 = 0x8e;
    const FACE: u8 = 0x8c;
    const PLANE: u16 = 21;
    let read = |at: usize| {
        let is_face = match at.checked_sub(1).map(|at| list[at])? {
            BODY => false,
            FACE => true,
            _ => return None,
        };
        let end = at - 1;
        [NX_8, BEFORE].iter().find_map(|layout| {
            let first = end.checked_sub(layout.length)?;
            let row = &list[first..];
            let is_start = |start: &[u8; 8]| {
                // The kind is 0 for a body and 2 for a face.
                let kind = if start[0] == 0 { 0 } else { 2 };
                let mut start = *start;
                start[kind] = if is_face { 2 } else { 0 };
                row.starts_with(&start)
            };
            layout.starts.iter().any(is_start).then_some(())?;
            let kind = if is_face {
                let is_flat = u16_at(row, layout.length + 2) == Some(PLANE);
                Kind::Face(Listed { number: u32_at(row, layout.length - 4)?, is_flat })
            } else {
                Kind::Body(plain_extent(&list[..first]).into_iter().collect())
            };
            let color = u16_at(row, layout.color)?.into();
            Some(Row { flags: row[layout.flags].into(), color, body: u32_at(row, layout.length - 8)?, kind })
        })
    };
    find_all(list, &[0x13]).filter_map(read).collect()
}

fn plain_extent(data: &[u8]) -> Option<Extent> {
    let start = data.len().checked_sub(48)?;
    let mut extent = [0.0; 6];
    for (i, value) in extent.iter_mut().enumerate() {
        *value = f64_at(data, start + i * 8)? * METRE;
    }
    is_extent(&extent).then_some(extent)
}

fn is_extent(extent: &Extent) -> bool {
    extent.iter().all(|value| value.is_finite()) && (0..3).all(|i| extent[i] <= extent[i + 3])
}

/// The size is six numbers at the end of `data`, or before attributes there.
fn extents(data: &[u8]) -> Vec<Extent> {
    const ATTRIBUTES: u8 = 0xf0;
    const LONGEST_ATTRIBUTES: usize = 16;
    let found = extents_at_end(data);
    if !found.is_empty() {
        return found;
    }
    let starts = (data.len().saturating_sub(LONGEST_ATTRIBUTES)..data.len()).rev().filter(|at| data[*at] == ATTRIBUTES);
    starts.map(|at| extents_at_end(&data[..at])).find(|found| !found.is_empty()).unwrap_or_default()
}

/// Only the end of the numbers is known, and so every start is tried.
fn extents_at_end(data: &[u8]) -> Vec<Extent> {
    const LONGEST: usize = 6 * 9;
    let read = |length: usize| {
        let mut rest = &data[data.len().checked_sub(length)?..];
        let mut extent = [0.0; 6];
        for value in &mut extent {
            *value = packed_float(&mut rest)? * METRE;
        }
        (rest.is_empty() && is_extent(&extent)).then_some(extent)
    };
    (6..=LONGEST).filter_map(read).collect()
}

/// The colours a part can use. NX has had several sets, and they can be edited.
fn palette(data: &[u8]) -> Vec<Color> {
    /// With the background, which is the first.
    const COLORS: usize = 217;
    const PACKED: &[u8] = &[0xc0, 0x13, 0x0a, 0xc6, 1, 0x80, COLORS as u8];
    const PLAIN: &[u8] = &[0xc6, 0x0a, 0x13, 0, 1, COLORS as u8, 0, 0, 0];
    let mut colors = Vec::new();
    if let Some(start) = find_all(data, PACKED).next() {
        let mut rest = &data[start + PACKED.len()..];
        while colors.len() < COLORS {
            let Some(color) = packed_color(&mut rest, colors.is_empty()) else { break };
            colors.push(color);
        }
    } else if let Some(start) = find_all(data, PLAIN).next() {
        let mut at = start + PLAIN.len();
        while colors.len() < COLORS {
            let Some(color) = plain_color(data, &mut at, colors.is_empty()) else { break };
            colors.push(color);
        }
    }
    colors
}

/// A colour, with the name of the one before it.
fn packed_color(data: &mut &[u8], is_first: bool) -> Option<Color> {
    if !is_first {
        match **data {
            [3, length, ..] => *data = data.get(1 + usize::from(length)..)?,
            // The names are elsewhere, and here is the index.
            [5, ..] => {
                *data = &data[1..];
                packed_index(data)?;
            }
            _ => return None,
        }
        packed_index(data)?;
    }
    packed_index(data)?;
    Some(color([packed_float(data)?, packed_float(data)?, packed_float(data)?]))
}

fn plain_color(data: &[u8], at: &mut usize, is_first: bool) -> Option<Color> {
    if !is_first {
        (data.get(*at) == Some(&3)).then_some(())?;
        *at = at.checked_add(9)?.checked_add(u32_at(data, *at + 1)? as usize)?;
    }
    let start = at.checked_add(2)?;
    *at = start.checked_add(24)?;
    Some(color([f64_at(data, start)?, f64_at(data, start + 8)?, f64_at(data, start + 16)?]))
}

fn color(parts: [f64; 3]) -> Color {
    let [r, g, b] = parts.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
    [r, g, b, 255]
}
