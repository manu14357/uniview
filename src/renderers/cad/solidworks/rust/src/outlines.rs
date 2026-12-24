//! The outlines of the parts in the views: edges in model coordinates, sorted
//! by what they are and whether they can be seen.

use uniview_solidworks::bytes::{find, u32_at, Reader};

use crate::commands::Point;

const CLASS: &[u8] = b"uiViewBucket_c";
/// The mark of each view after the first.
const NEXT: [u8; 2] = [0x01, 0x80];
const HEAD: usize = 44;
/// Comes before the number of pieces of a view.
const BROKEN: u32 = 0x11;
const MOST_PIECES: u32 = 100;
/// SolidWorks 2020. Points have 64 bits from here on.
pub const WITH_DOUBLES: u32 = 13000;
/// SolidWorks 2024. The third number of an edge says what comes with it.
const WITH_BITS: u32 = 17000;
/// These two are always there.
const EVERY_EDGE: u32 = 0x300;
const WITH_ENDS: u32 = 0x20;
const KNOWN_BITS: u32 = 0x333;

/// What the edges of a list are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Visible,
    Hidden,
    SectionHatch,
    DetailBorder,
    Tangent,
    HiddenTangent,
    /// Shows where a part of an exploded view belongs.
    Explode,
}

const KINDS: [Option<Edge>; 15] = [
    None,
    Some(Edge::Visible),
    Some(Edge::Hidden),
    Some(Edge::Visible),
    Some(Edge::Hidden),
    Some(Edge::SectionHatch),
    Some(Edge::DetailBorder),
    Some(Edge::Tangent),
    Some(Edge::HiddenTangent),
    Some(Edge::Explode),
    // These have parts before them.
    Some(Edge::Explode),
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
    pub tangents: Tangents,
    /// Whether the edges are as they are in the view, not in the model. Those
    /// of a view that shows a part of another one are.
    pub is_flat: bool,
    at: usize,
}

/// Where the edges of the views are, in the order of the views.
#[derive(Default)]
pub struct Outlines {
    /// A view can be in several pieces, each with edges of its own.
    pub views: Vec<Vec<Head>>,
    /// Whether all of it was read.
    pub is_whole: bool,
    /// The place after the edges of the last view.
    pub end: usize,
}

/// The last views are missing when the data is damaged.
pub fn read(data: &[u8], version: u32, views: usize) -> Outlines {
    let mut outlines = Outlines { views: Vec::with_capacity(views), is_whole: true, end: 0 };
    let mut next = find(data, CLASS, 0, data.len()).map(|at| at + CLASS.len()).filter(|at| head(data, *at).is_some());
    while let Some((at, head)) = next.and_then(|at| Some((at, head(data, at)?))).filter(|_| outlines.views.len() < views) {
        let mut pieces;
        (pieces, next) = edges_of_view(data, head, version, &mut outlines);
        // A broken view has no edges itself. Those of its pieces come next, and
        // last the ones it had as a whole.
        for _ in 0..next.map_or(0, |next| pieces_before(data, next)) {
            let Some(head) = next.and_then(|at| self::head(data, at)) else { break };
            let piece;
            (piece, next) = edges_of_view(data, head, version, &mut outlines);
            pieces.extend(piece);
        }
        if pieces.len() > 1 {
            pieces.pop();
            pieces.iter_mut().for_each(|piece| piece.is_flat = true);
        }
        debug_assert!(next.is_none_or(|next| next > at));
        outlines.views.push(pieces);
    }
    outlines.is_whole &= outlines.views.len() == views;
    outlines
}

/// The head as the first piece of a view, and where the next head is.
fn edges_of_view(data: &[u8], mut head: Head, version: u32, outlines: &mut Outlines) -> (Vec<Head>, Option<usize>) {
    // All the edges are passed on the way: their data could look like a head.
    let end = head.find_end(data, version);
    outlines.is_whole &= end.is_some();
    outlines.end = end.unwrap_or(head.at + HEAD);
    let mut at = outlines.end;
    let next = loop {
        let Some(mark) = find(data, &NEXT, at, data.len()) else { break None };
        if self::head(data, mark + NEXT.len()).is_some() {
            break Some(mark + NEXT.len());
        }
        at = mark + 1;
    };
    (vec![head], next)
}

/// How many pieces of the view before it start with the head at `at`.
fn pieces_before(data: &[u8], at: usize) -> u32 {
    let number = |back: usize| at.checked_sub(back).and_then(|at| u32_at(data, at));
    match (number(10), number(6)) {
        (Some(BROKEN), Some(count @ 2..=MOST_PIECES)) => count,
        _ => 0,
    }
}

pub fn head(data: &[u8], at: usize) -> Option<Head> {
    let head = data.get(at..at.checked_add(HEAD)?)?;
    // Most places fail here, without a look at the other numbers.
    if !(1..256).contains(&u32_at(head, 40)?) || u32_at(head, 28)? != 0 {
        return None;
    }
    let number = |i: usize| head[i..].first_chunk().map(|b| f64::from_le_bytes(*b));
    // The direction the view is seen from.
    let direction = [number(0)?, number(8)?, number(16)?];
    let scale = number(32)?;
    let length = direction.iter().map(|x| x * x).sum::<f64>().sqrt();
    let tangents = match u32_at(head, 24)? {
        0 => Tangents::Styled,
        2 => Tangents::Solid,
        1 | 3 => Tangents::Removed,
        _ => return None,
    };
    ((length - 1.0).abs() < 1e-3 && scale > 0.0 && scale < 1e6).then_some(Head { tangents, is_flat: false, at })
}

impl Head {
    /// The place after the edges, which also tell where they are.
    pub fn find_end(&mut self, data: &[u8], version: u32) -> Option<usize> {
        each_edge(data, *self, version, |kind, _| self.is_flat |= kind == Edge::DetailBorder)
    }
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
    let mut reader = Reader::new(data, head.at + HEAD);
    let lists = match version {
        ..4100 => 12,
        4100..4700 => 14,
        _ => 15,
    };
    for kind in &KINDS[..lists] {
        for _ in 0..reader.u32()? {
            let line = line(&mut reader, version)?;
            if let Some(kind) = kind {
                draw(*kind, line);
            }
        }
    }
    Some(reader.at)
}

fn line<'a>(reader: &mut Reader<'a>, version: u32) -> Option<Line<'a>> {
    let with_doubles = version >= WITH_DOUBLES;
    reader.skip(8)?;
    let (bits, count) = (reader.u32()?, reader.u32()? as usize);
    let points = reader.take(count.checked_mul(if with_doubles { 24 } else { 12 })?)?;
    let has_look = reader.u8().filter(|flag| *flag < 2)? == 1;
    let look = if has_look {
        let (style, weight) = (reader.text()?, reader.u16()?);
        reader.skip(4)?;
        let (color, layer) = (reader.u32()?, reader.u32()? as i32);
        let [r, g, b, none] = color.to_le_bytes();
        Some(OwnLook { style, weight, color: (none == 0).then_some([r, g, b]), layer })
    } else {
        None
    };
    let is_straight = reader.u32()? == 0;
    if version >= WITH_BITS {
        if bits & !KNOWN_BITS != 0 || bits & EVERY_EDGE != EVERY_EDGE {
            return None;
        }
        if !is_straight {
            skip_numbers(reader)?;
        }
        reader.skip(if bits & WITH_ENDS != 0 { 20 + 83 + 32 } else { 20 + 32 })?;
    } else {
        skip_numbers(reader)?;
        reader.skip(if is_straight { 0 } else { 4 })?;
        reader.skip(match version {
            ..5000 => 12,
            5000..10000 => 16,
            10000..11000 => 20,
            13000..14000 => 44,
            _ => 40,
        })?;
        if with_doubles {
            let with_ends = reader.flag()?;
            reader.skip(match (version, with_ends) {
                (..14000, false) => 4,
                (..14000, true) => 104,
                (14000..15000, true) => 118,
                (_, false) => 36,
                (_, true) => 119,
            })?;
        }
    }
    Some(Line { points, with_doubles, is_straight, look })
}

/// What a curve is made from.
fn skip_numbers(reader: &mut Reader) -> Option<()> {
    let count = reader.u32()? as usize;
    reader.skip(count.checked_mul(8)?)
}
