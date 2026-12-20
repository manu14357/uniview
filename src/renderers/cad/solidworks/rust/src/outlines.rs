//! The outlines of the parts in the views: edges in model coordinates, sorted
//! by what they are and whether they can be seen.

use crate::bytes::{find, u32_at, Reader};
use crate::commands::Point;

const CLASS: &[u8] = b"uiViewBucket_c";
/// The mark of each view after the first.
const NEXT: [u8; 2] = [0x01, 0x80];
const HEAD: usize = 44;
const LISTS: usize = 15;
/// SolidWorks 2022. Points have 64 bits from here on.
const WITH_DOUBLES: u32 = 15000;

/// What the edges of a list are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Visible,
    Hidden,
    SectionHatch,
    DetailBorder,
    Tangent,
    HiddenTangent,
}

const KINDS: [Option<Edge>; LISTS] = [
    None,
    Some(Edge::Visible),
    Some(Edge::Hidden),
    Some(Edge::Visible),
    Some(Edge::Hidden),
    Some(Edge::SectionHatch),
    Some(Edge::DetailBorder),
    Some(Edge::Tangent),
    Some(Edge::HiddenTangent),
    None,
    None,
    None,
    None,
    None,
    None,
];

/// How tangent edges are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tangents {
    /// In a line style of their own.
    Styled,
    Solid,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Head {
    /// The direction the view is seen from.
    pub direction: Point,
    pub tangents: Tangents,
    at: usize,
}

/// The place of the edges of every view in the order of the views. The last
/// ones are missing when the data is damaged.
pub fn heads(data: &[u8], version: u32, views: usize) -> Vec<Head> {
    let mut heads = Vec::with_capacity(views);
    let Some(mut at) = find(data, CLASS, 0, data.len()).map(|at| at + CLASS.len()) else { return heads };
    while heads.len() < views {
        // All the edges are passed on the way: their data could look like a head.
        let Some(head) = head(data, at) else { break };
        let end = each_edge(data, head, version, |_, _| ()).unwrap_or(at + HEAD);
        heads.push(head);
        let mut next = end;
        let found = loop {
            let Some(place) = find(data, &NEXT, next, data.len()) else { break None };
            if self::head(data, place + NEXT.len()).is_some() {
                break Some(place + NEXT.len());
            }
            next = place + 1;
        };
        let Some(next) = found else { break };
        at = next;
    }
    heads
}

fn head(data: &[u8], at: usize) -> Option<Head> {
    let head = data.get(at..at.checked_add(HEAD)?)?;
    // Most places fail here, without a look at the other numbers.
    let last = u32_at(head, 40)?;
    if (last != 25 && last != 50) || u32_at(head, 28)? != 0 {
        return None;
    }
    let number = |i: usize| head[i..].first_chunk().map(|b| f64::from_le_bytes(*b));
    let direction = [number(0)?, number(8)?, number(16)?];
    let scale = number(32)?;
    let length = direction.iter().map(|x| x * x).sum::<f64>().sqrt();
    let tangents = match u32_at(head, 24)? {
        0 => Tangents::Styled,
        2 => Tangents::Solid,
        1 | 3 => Tangents::Removed,
        _ => return None,
    };
    ((length - 1.0).abs() < 1e-3 && scale > 0.0 && scale < 1e6).then_some(Head { direction, tangents, at })
}

/// What an edge has of its own instead of the look of its kind.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnLook {
    pub style: String,
    pub weight: u16,
    pub color: Option<[u8; 3]>,
    pub layer: i32,
}

pub struct Line<'a> {
    points: &'a [u8],
    with_doubles: bool,
    pub is_straight: bool,
    pub look: Option<OwnLook>,
}

impl Line<'_> {
    pub fn points(&self) -> impl Iterator<Item = Point> + '_ {
        let size = if self.with_doubles { 24 } else { 12 };
        let number = move |b: &[u8], i: usize| {
            if self.with_doubles {
                b[8 * i..].first_chunk().map_or(0.0, |b| f64::from_le_bytes(*b))
            } else {
                b[4 * i..].first_chunk().map_or(0.0, |b| f64::from(f32::from_le_bytes(*b)))
            }
        };
        self.points.chunks_exact(size).map(move |b| [number(b, 0), number(b, 1), number(b, 2)])
    }
}

/// Call `draw` for every edge of a view. The result is the place after them.
/// What cannot be read ends the view, after the edges before it.
pub fn each_edge(data: &[u8], head: Head, version: u32, mut draw: impl FnMut(Edge, Line)) -> Option<usize> {
    let with_doubles = version >= WITH_DOUBLES;
    let mut reader = Reader::new(data, head.at + HEAD);
    for kind in KINDS {
        for _ in 0..reader.u32()? {
            let line = line(&mut reader, with_doubles)?;
            if let Some(kind) = kind {
                draw(kind, line);
            }
        }
    }
    Some(reader.at)
}

fn line<'a>(reader: &mut Reader<'a>, with_doubles: bool) -> Option<Line<'a>> {
    reader.skip(12)?;
    let count = reader.u32()? as usize;
    let points = reader.take(count.checked_mul(if with_doubles { 24 } else { 12 })?)?;
    let look = match reader.u8()? {
        0 => None,
        _ => {
            let (style, weight) = (reader.text()?, reader.u16()?);
            reader.skip(4)?;
            let (color, layer) = (reader.u32()?, reader.u32()? as i32);
            let [r, g, b, none] = color.to_le_bytes();
            Some(OwnLook { style, weight, color: (none == 0).then_some([r, g, b]), layer })
        }
    };
    let curve = reader.u32()?;
    let numbers = reader.u32()? as usize;
    reader.skip(numbers.checked_mul(8)?)?;
    reader.skip(if curve == 0 { 40 } else { 44 })?;
    if with_doubles {
        let more = reader.u32()?;
        reader.skip(if more == 1 { 83 + 36 } else { 36 })?;
    }
    Some(Line { points, with_doubles, is_straight: curve == 0, look })
}
