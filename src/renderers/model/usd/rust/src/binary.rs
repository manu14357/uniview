//! The binary form ("crate", `.usdc`): a table of contents, tables of names,
//! paths, fields and prims, and values that fields point to.

use std::borrow::Cow;
use std::ops::Range;

use crate::bytes;
use crate::error::ReadError;
use crate::layer::{Field, Layer, ListOp, Numbers, Prim, Property, Raw, Real, Reference, Span, Tree};
use crate::pressed::{integers, long_integers, unpack};

pub const MAGIC: &[u8] = b"PXR-USDC";
/// Where the header says how far in the table of contents is.
const CONTENTS: usize = 16;
/// Versions this reader was checked against; higher ones add value types only.
const KNOWN: [u8; 2] = [0, 15];

const ARRAY: u64 = 1 << 63;
const INLINED: u64 = 1 << 62;
const PRESSED: u64 = 1 << 61;
const ARRAY_EDIT: u64 = 1 << 60;
const PAYLOAD: u64 = (1 << 48) - 1;
/// Shorter arrays are not pressed, whatever their flag says.
const SHORT: usize = 16;
/// Ends a list of fields.
const END: i32 = -1;

/// Value types that are read here.
mod kind {
    pub const STRING: u8 = 10;
    pub const TOKEN: u8 = 11;
    pub const ASSET: u8 = 12;
    pub const REFERENCES: u8 = 35;
    pub const PATH_LIST: u8 = 34;
    pub const PATHS: u8 = 40;
    pub const TOKENS: u8 = 41;
    pub const SPECIFIER: u8 = 42;
    pub const SELECTIONS: u8 = 45;
    pub const PAYLOAD: u8 = 47;
    pub const DOUBLES: u8 = 48;
    pub const STRINGS: u8 = 50;
    pub const BLOCK: u8 = 51;
    pub const PAYLOADS: u8 = 55;
}

/// Kinds of prims, properties and the like.
mod spec {
    pub const ATTRIBUTE: i32 = 1;
    pub const PRIM: i32 = 6;
    pub const LAYER: i32 = 7;
    pub const RELATIONSHIP: i32 = 8;
    pub const VARIANT: i32 = 10;
}

#[derive(Debug, Clone, Copy)]
struct Path {
    parent: u32,
    name: Span,
    property: bool,
}

/// Parent of a path that the file leaves out, and of the root.
const UNKNOWN: u32 = u32::MAX;
const ROOT: u32 = u32::MAX - 1;

pub struct Binary<'a> {
    data: &'a [u8],
    version: [u8; 3],
    tokens: Vec<Span>,
    /// Which token each string is.
    strings: Vec<u32>,
    paths: Vec<Path>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Number {
    Bool,
    Byte,
    Int,
    Uint,
    Long,
    Ulong,
    Half,
    Float,
    Double,
}

impl Number {
    fn size(self) -> usize {
        match self {
            Self::Bool | Self::Byte => 1,
            Self::Half => 2,
            Self::Int | Self::Uint | Self::Float => 4,
            Self::Long | Self::Ulong | Self::Double => 8,
        }
    }
}

/// The number type and how many make up one value.
fn shape(kind: u8) -> Option<(Number, usize)> {
    use Number::{Bool, Byte, Double, Float, Half, Int, Long, Uint, Ulong};
    Some(match kind {
        1 => (Bool, 1),
        2 => (Byte, 1),
        3 => (Int, 1),
        4 | kind::SPECIFIER => (Uint, 1),
        5 => (Long, 1),
        6 => (Ulong, 1),
        7 => (Half, 1),
        8 => (Float, 1),
        9 | 56 => (Double, 1),
        13 => (Double, 4),
        14 => (Double, 9),
        15 => (Double, 16),
        16 => (Double, 4),
        17 => (Float, 4),
        18 => (Half, 4),
        // Vectors of two, three and four doubles, floats, halves and integers.
        19..=30 => ([Double, Float, Half, Int][usize::from(kind - 19) % 4], usize::from(kind - 19) / 4 + 2),
        _ => return None,
    })
}

fn is_quaternion(kind: u8) -> bool {
    (16..=18).contains(&kind)
}

fn kind_of(raw: Raw) -> u8 {
    (raw.0 >> 48) as u8
}

pub fn is_blocked(raw: Raw) -> bool {
    matches!(kind_of(raw), kind::BLOCK | 60)
}

/// Whether the value changes an array and is none itself.
pub fn is_edit(raw: Raw) -> bool {
    raw.0 & ARRAY_EDIT != 0
}

pub fn read(data: &[u8]) -> Result<Layer<'_>, ReadError> {
    let version: [u8; 3] = bytes::array(data, 8).ok_or_else(incomplete)?;
    if version[0] != KNOWN[0] || version[1] > KNOWN[1] {
        let [major, minor, patch] = version;
        return Err(ReadError(format!("This USD file is in version {major}.{minor}.{patch} of the binary form, which is too new.")));
    }
    let contents = bytes::size(data, CONTENTS).ok_or_else(incomplete)?;
    let count = bytes::size(data, contents).ok_or_else(incomplete)?;
    let section = |name: &[u8]| {
        for i in 0..count.min(64) {
            let at = contents + 8 + i * 32;
            let label: [u8; 16] = bytes::array(data, at).ok_or_else(incomplete)?;
            if label.starts_with(name) && label[name.len()] == 0 {
                let (start, length) = (bytes::size(data, at + 16), bytes::size(data, at + 24));
                let end = start.zip(length).and_then(|(start, length)| start.checked_add(length));
                return start.zip(end).and_then(|(start, end)| data.get(start..end)).ok_or_else(incomplete);
            }
        }
        Err(ReadError::damaged(format_args!("it has no section {}", String::from_utf8_lossy(name))))
    };
    let part = |name: &str| ReadError::damaged(format_args!("its list of {name} cannot be read"));
    let old = version < [0, 4, 0];
    let (names, tokens) = read_tokens(section(b"TOKENS")?, old).ok_or_else(|| part("names"))?;
    let strings = section(b"STRINGS")?;
    let strings = bytes::size(strings, 0).and_then(|n| strings.get(8..n.checked_mul(4)?.checked_add(8)?)).ok_or_else(|| part("strings"))?;
    let strings = strings.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    let paths = read_paths(section(b"PATHS")?, &tokens, version).ok_or_else(|| part("paths"))?;
    let fields = read_fields(section(b"FIELDS")?, section(b"FIELDSETS")?, &names, &tokens, old).ok_or_else(|| part("fields"))?;
    let specs = read_specs(section(b"SPECS")?, version).ok_or_else(|| part("parts"))?;
    let binary = Binary { data, version, tokens, strings, paths };
    let tree = grow(&binary, &names, fields, &specs).ok_or_else(|| part("parts"))?;
    Ok(Layer::new(Cow::Owned(names), tree, Some(binary)))
}

fn incomplete() -> ReadError {
    ReadError("This USD file is incomplete: it ends before its data does.".into())
}

fn read_tokens(section: &[u8], old: bool) -> Option<(Vec<u8>, Vec<Span>)> {
    let (count, length) = (bytes::size(section, 0)?, bytes::size(section, 8)?);
    let names = if old {
        section.get(16..length.checked_add(16)?)?.to_vec()
    } else {
        let pressed = bytes::size(section, 16)?;
        unpack(section.get(24..pressed.checked_add(24)?)?, length)?
    };
    if count > names.len() {
        return None; // each ends with a zero
    }
    let mut spans = Vec::with_capacity(count);
    let mut start = 0;
    for (i, byte) in names.iter().enumerate() {
        if *byte == 0 && spans.len() < count {
            spans.push(Span::new(start, i));
            start = i + 1;
        }
    }
    (spans.len() == count).then_some((names, spans))
}

/// Reads rows of pressed integers that follow one another.
struct Rows<'a> {
    data: &'a [u8],
    at: usize,
}

impl Rows<'_> {
    fn next(&mut self, count: usize) -> Option<Vec<i32>> {
        let start = self.at + 8;
        let end = start.checked_add(bytes::size(self.data, self.at)?)?;
        self.at = end;
        integers(self.data.get(start..end)?, count)
    }
}

fn read_paths(section: &[u8], tokens: &[Span], version: [u8; 3]) -> Option<Vec<Path>> {
    let count = bytes::size(section, 0)?;
    // 4 paths fit into a byte before LZ4, and 255 of those into one after it.
    if count / 1020 > section.len() {
        return None;
    }
    let mut paths = vec![Path { parent: UNKNOWN, name: Span::default(), property: false }; count];
    let mut put = |index: u32, parent: u32, token: i32| {
        let name = if parent == ROOT { Span::default() } else { *tokens.get(token.unsigned_abs() as usize)? };
        // A path's parent comes before it, and the first mention counts: no
        // path can then be above itself.
        let path = paths.get_mut(index as usize)?;
        if path.parent == UNKNOWN {
            *path = Path { parent, name, property: token < 0 };
        }
        Some(())
    };
    let mut parent = ROOT;
    if version < [0, 4, 0] {
        // One record per path: index, name, and whether a child and a sibling follow.
        let pad = if version == [0, 0, 1] { 4 } else { 0 };
        let mut at = 8;
        let mut open = Vec::new();
        for _ in 0..count {
            let index = bytes::u32(section, at + pad)?;
            let token = bytes::u32(section, at + pad + 4)? as i32;
            let flags = *section.get(at + pad + 8)?;
            put(index, parent, if flags & 4 != 0 { token.checked_neg()? } else { token })?;
            at += pad + 12;
            match [1, 2].map(|bit| flags & bit != 0) {
                [true, sibling] => {
                    if sibling {
                        open.push(parent);
                        at += 8; // where the sibling is: after the children
                    }
                    parent = index;
                }
                [false, true] => {}
                [false, false] => match open.pop() {
                    Some(above) => parent = above,
                    None => break,
                },
            }
        }
        return Some(paths);
    }
    let coded = bytes::size(section, 8)?;
    if coded > count {
        return None;
    }
    let mut rows = Rows { data: section, at: 16 };
    let (indices, names, jumps) = (rows.next(coded)?, rows.next(coded)?, rows.next(coded)?);
    let mut open = Vec::new();
    let mut at = 0;
    for _ in 0..coded {
        let index = *indices.get(at)? as u32;
        put(index, parent, names[at])?;
        match jumps[at] {
            -2 => match open.pop() {
                Some((sibling, above)) => (at, parent) = (sibling, above),
                None => break,
            },
            -1 => (at, parent) = (at + 1, index),
            0 => at += 1,
            jump => {
                open.push((at.checked_add(usize::try_from(jump).ok()?)?, parent));
                (at, parent) = (at + 1, index);
            }
        }
    }
    Some(paths)
}

/// The fields, and by the place where each list of them starts, which those are.
struct Fields {
    all: Vec<(Field, Raw)>,
    lists: Vec<Range<u32>>,
}

fn read_fields(fields: &[u8], lists: &[u8], names: &[u8], tokens: &[Span], old: bool) -> Option<Fields> {
    // Most fields say things that are not shown.
    let useful: Vec<Option<Field>> = tokens
        .iter()
        .map(|t| Field::named(names.get(t.start as usize..t.start as usize + t.length as usize)?))
        .collect();
    let count = bytes::size(fields, 0)?;
    let (entries, steps): (Vec<(i32, u64)>, Vec<i32>);
    if old {
        let all = fields.get(8..count.checked_mul(16)?.checked_add(8)?)?;
        entries = all.as_chunks::<16>().0.iter().map(|f| Some((bytes::u32(f, 4)? as i32, bytes::u64(f, 8)?))).collect::<Option<_>>()?;
        let all = lists.get(8..bytes::size(lists, 0)?.checked_mul(4)?.checked_add(8)?)?;
        steps = all.as_chunks().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
    } else {
        let mut rows = Rows { data: fields, at: 8 };
        let tokens = rows.next(count)?;
        let start = rows.at + 8;
        let pressed = fields.get(start..start.checked_add(bytes::size(fields, rows.at)?)?)?;
        let values = unpack(pressed, count.checked_mul(8)?)?;
        let values = values.as_chunks().0;
        if values.len() != count {
            return None;
        }
        entries = tokens.into_iter().zip(values.iter().map(|b| u64::from_le_bytes(*b))).collect();
        steps = Rows { data: lists, at: 8 }.next(bytes::size(lists, 0)?)?;
    }
    let mut all = Vec::with_capacity(steps.len());
    let mut ranges = vec![0..0; steps.len()];
    let (mut start, mut first) = (0, 0);
    for (i, step) in steps.iter().enumerate() {
        if *step == END {
            ranges[start] = first..all.len() as u32;
            (start, first) = (i + 1, all.len() as u32);
        } else {
            let (token, value) = *entries.get(*step as usize)?;
            if let Some(field) = *useful.get(token as usize)? {
                all.push((field, Raw(value)));
            }
        }
    }
    Some(Fields { all, lists: ranges })
}

/// Which path each prim, property and so on has, its list of fields, and what it is.
fn read_specs(section: &[u8], version: [u8; 3]) -> Option<Vec<[i32; 3]>> {
    let count = bytes::size(section, 0)?;
    if version < [0, 4, 0] {
        let (pad, size) = if version == [0, 0, 1] { (4, 16) } else { (0, 12) };
        let all = section.get(8..count.checked_mul(size)?.checked_add(8)?)?;
        let one = |spec: &[u8]| Some([0, 4, 8].map(|at| bytes::u32(spec, pad + at).unwrap_or_default() as i32));
        return all.chunks_exact(size).map(one).collect();
    }
    let mut rows = Rows { data: section, at: 8 };
    let (paths, fields, kinds) = (rows.next(count)?, rows.next(count)?, rows.next(count)?);
    Some(paths.into_iter().zip(fields).zip(kinds).map(|((path, fields), kind)| [path, fields, kind]).collect())
}

/// Sorts items by the prim they belong to: the items of prim `i` are then
/// `items[ranges[i]]`.
fn by_owner(owners: &[(u32, u32)], count: usize) -> (Vec<u32>, Vec<Range<u32>>) {
    let mut ranges = vec![0..0u32; count];
    owners.iter().for_each(|(owner, _)| ranges[*owner as usize].end += 1);
    let mut next = 0;
    for range in &mut ranges {
        let count = range.end;
        *range = next..next;
        next += count;
    }
    let mut items = vec![0; owners.len()];
    for (owner, item) in owners {
        let end = &mut ranges[*owner as usize].end;
        items[*end as usize] = *item;
        *end += 1;
    }
    (items, ranges)
}

/// Puts the prims into a tree.
fn grow(binary: &Binary, names: &[u8], fields: Fields, specs: &[[i32; 3]]) -> Option<Tree> {
    const NONE: u32 = u32::MAX;
    let paths = &binary.paths;
    let path_of = |spec: &[i32; 3]| paths.get(spec[0] as usize);
    let list = |spec: &[i32; 3]| fields.lists.get(spec[1] as usize).cloned().unwrap_or(0..0);
    let mut prim_of = vec![NONE; paths.len()];
    let mut prims = vec![Prim::default()];
    for spec in specs {
        let path = path_of(spec)?;
        if spec[2] == spec::LAYER {
            prim_of[spec[0] as usize] = 0;
            prims[0].fields = list(spec);
        } else if matches!(spec[2], spec::PRIM | spec::VARIANT) && prim_of[spec[0] as usize] == NONE {
            prim_of[spec[0] as usize] = prims.len() as u32;
            let mut prim = Prim { name: path.name, fields: list(spec), ..Prim::default() };
            if spec[2] == spec::VARIANT {
                // Its name is "{set=variant}".
                let start = path.name.start as usize;
                let name = names.get(start..start + path.name.length as usize)?;
                let middle = name.iter().position(|b| *b == b'=')?;
                prim.set = Some(Span::new(start + 1, start + middle));
                prim.name = Span::new(start + middle + 1, (start + name.len() - 1).max(start + middle + 1));
            }
            prims.push(prim);
        }
    }
    let owner = |spec: &[i32; 3]| prim_of.get(path_of(spec)?.parent as usize).copied().filter(|p| *p != NONE);
    let mut below = Vec::with_capacity(prims.len());
    let mut stated = Vec::with_capacity(specs.len().saturating_sub(prims.len()));
    let mut properties = Vec::with_capacity(stated.capacity());
    for spec in specs {
        let Some(owner) = owner(spec) else {
            continue;
        };
        match spec[2] {
            spec::PRIM | spec::VARIANT => {
                let prim = prim_of[spec[0] as usize];
                prims[prim as usize].parent = owner;
                below.push((owner, prim));
            }
            spec::ATTRIBUTE | spec::RELATIONSHIP => {
                stated.push((owner, properties.len() as u32));
                properties.push(Property { name: path_of(spec)?.name, fields: list(spec) });
            }
            _ => {}
        }
    }
    let (mut children, ranges) = by_owner(&below, prims.len());
    prims.iter_mut().zip(ranges).for_each(|(prim, range)| prim.children = range);
    let (order, ranges) = by_owner(&stated, prims.len());
    prims.iter_mut().zip(ranges).for_each(|(prim, range)| prim.properties = range);
    let properties = order.into_iter().map(|i| properties[i as usize].clone()).collect();
    // Paths are sorted by name; the order of the parts is a field of its own.
    for prim in prims.iter().filter(|p| p.children.len() > 1) {
        let stated = &fields.all[prim.fields.start as usize..prim.fields.end as usize];
        let Some(order) = stated.iter().find(|(f, _)| *f == Field::PrimChildren).and_then(|(_, raw)| binary.words(*raw)) else {
            continue;
        };
        let mut places: Vec<(u32, usize)> = order.iter().enumerate().map(|(i, name)| (name.start, i)).collect();
        places.sort_unstable();
        let place = |child: &u32| {
            let found = places.binary_search_by_key(&prims[*child as usize].name.start, |(start, _)| *start);
            found.map_or(usize::MAX, |i| places[i].1)
        };
        children[prim.children.start as usize..prim.children.end as usize].sort_by_cached_key(place);
    }
    Some(Tree { prims, children, properties, fields: fields.all })
}

/// An array as it is in the file.
struct Array<'a> {
    number: Number,
    /// Numbers per value.
    width: usize,
    count: usize,
    data: &'a [u8],
    pressed: bool,
}

/// A place in the file that moves on with every value read.
struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn u32(&mut self) -> Option<u32> {
        let value = bytes::u32(self.data, self.at)?;
        self.at += 4;
        Some(value)
    }

    fn u64(&mut self) -> Option<u64> {
        let value = bytes::u64(self.data, self.at)?;
        self.at += 8;
        Some(value)
    }

    fn size(&mut self) -> Option<usize> {
        usize::try_from(self.u64()?).ok()
    }

    /// A count of items of at least `size` bytes each.
    fn count(&mut self, size: usize) -> Option<usize> {
        let count = self.size()?;
        (count <= self.data.len() / size).then_some(count)
    }

    /// Goes where the distance stored here leads.
    fn jump(&mut self) -> Option<()> {
        let distance = i64::from_le_bytes(bytes::array(self.data, self.at)?);
        self.at = self.at.checked_add_signed(isize::try_from(distance).ok()?)?;
        Some(())
    }
}

impl Binary<'_> {
    fn cursor(&self, raw: Raw) -> Cursor<'_> {
        Cursor { data: self.data, at: (raw.0 & PAYLOAD) as usize }
    }

    fn string(&self, index: u32) -> Option<Span> {
        self.tokens.get(*self.strings.get(index as usize)? as usize).copied()
    }

    pub fn word(&self, raw: Raw) -> Option<Span> {
        let index = raw.0 as u32;
        match kind_of(raw) {
            _ if raw.0 & ARRAY != 0 => None,
            kind::TOKEN | kind::ASSET => self.tokens.get(index as usize).copied(),
            kind::STRING => self.string(index),
            _ => None,
        }
    }

    pub fn words(&self, raw: Raw) -> Option<Vec<Span>> {
        let mut cursor = self.cursor(raw);
        let kind = kind_of(raw);
        let count = match kind {
            kind::TOKENS | kind::STRINGS => cursor.count(4)?,
            kind::TOKEN | kind::STRING if raw.0 & ARRAY != 0 => {
                if raw.0 & PAYLOAD == 0 {
                    return Some(Vec::new());
                }
                self.length(&mut cursor)?
            }
            _ => return self.word(raw).map(|word| vec![word]),
        };
        let strings = matches!(kind, kind::STRINGS | kind::STRING);
        let one = |i| if strings { self.string(i) } else { self.tokens.get(i as usize).copied() };
        (0..count).map(|_| one(cursor.u32()?)).collect()
    }

    /// The length of an array, stored in front of it.
    fn length(&self, cursor: &mut Cursor) -> Option<usize> {
        if self.version < [0, 5, 0] {
            cursor.u32()?; // number of dimensions, always one
        }
        if self.version < [0, 7, 0] { cursor.u32().map(|n| n as usize) } else { cursor.size() }
    }

    fn array(&self, raw: Raw) -> Option<Array<'_>> {
        if raw.0 & ARRAY == 0 || raw.0 & ARRAY_EDIT != 0 {
            return None;
        }
        let (number, width) = shape(kind_of(raw))?;
        if raw.0 & PAYLOAD == 0 {
            return Some(Array { number, width, count: 0, data: &[], pressed: false });
        }
        let mut cursor = self.cursor(raw);
        let count = self.length(&mut cursor)?;
        let pressed = raw.0 & PRESSED != 0 && count >= SHORT;
        let rest = self.data.get(cursor.at..)?;
        let data = if pressed { rest } else { rest.get(..count.checked_mul(number.size() * width)?)? };
        Some(Array { number, width, count, data, pressed })
    }

    pub fn numbers(&self, raw: Raw) -> Option<Numbers> {
        if raw.0 & (ARRAY | ARRAY_EDIT) != 0 {
            return None;
        }
        let kind = kind_of(raw);
        let (number, count) = shape(kind)?;
        let mut values = [0.0; 16];
        let low = raw.0 as u32;
        if count == 1 && (raw.0 & INLINED != 0 || number.size() <= 4) {
            values[0] = match number {
                Number::Bool => f64::from(u8::from(low & 0xFF != 0)),
                Number::Byte => f64::from(low as u8),
                Number::Int | Number::Long => f64::from(low as i32),
                Number::Uint | Number::Ulong => f64::from(low),
                Number::Half => f64::from(bytes::half(low as u16)),
                Number::Float | Number::Double => f64::from(f32::from_bits(low)),
            };
        } else if raw.0 & INLINED != 0 {
            // Small whole numbers take a byte each; a matrix has its diagonal.
            let small = |k: usize| f64::from((raw.0 >> (8 * k)) as i8);
            match (kind, number) {
                (13..=15, _) => {
                    let side = usize::from(kind) - 11;
                    (0..side).for_each(|k| values[k * (side + 1)] = small(k));
                }
                _ => (0..count).for_each(|k| values[k] = small(k)),
            }
        } else {
            let at = (raw.0 & PAYLOAD) as usize;
            let data = self.data.get(at..at.checked_add(count * number.size())?)?;
            for (value, bytes) in values.iter_mut().zip(data.chunks_exact(number.size())) {
                *value = one(number, bytes);
            }
            if is_quaternion(kind) {
                values[..4].rotate_right(1);
            }
        }
        Some(Numbers { values, count })
    }

    pub fn reals<T: Real, const N: usize>(&self, raw: Raw) -> Option<Vec<[T; N]>> {
        if raw.0 & ARRAY == 0 {
            let numbers = self.numbers(raw).filter(|n| n.count == N)?;
            return Some(vec![std::array::from_fn(|k| T::from_f64(numbers.values[k]))]);
        }
        let array = self.array(raw)?;
        if array.width != N {
            return None;
        }
        if array.pressed {
            let same = |value: T| std::array::from_fn(|_| value); // only single numbers are pressed
            let Array { number, count, data, .. } = array;
            return match (number, *data.first()?) {
                (Number::Half | Number::Float | Number::Double, b'i') => {
                    Some(row(data, 1, count)?.into_iter().map(|v| same(T::from_f64(f64::from(v)))).collect())
                }
                (Number::Half | Number::Float | Number::Double, b't') => {
                    let size = number.size();
                    let entries = bytes::u32(data, 1)? as usize;
                    let end = entries.checked_mul(size)?.checked_add(5)?;
                    let table: Vec<T> = data.get(5..end)?.chunks_exact(size).map(|b| T::from_f64(one(number, b))).collect();
                    row(data, end, count)?.into_iter().map(|i| table.get(i as usize).map(|v| same(*v))).collect()
                }
                (Number::Int | Number::Uint | Number::Long | Number::Ulong, _) => {
                    Some(self.integers(raw)?.into_iter().map(|v| same(T::from_f64(f64::from(v)))).collect())
                }
                _ => None,
            };
        }
        let data = array.data;
        let mut values: Vec<[T; N]> = match array.number {
            Number::Float => data
                .chunks_exact(4 * N)
                .map(|v| std::array::from_fn(|k| T::from_f32(f32::from_le_bytes([v[4 * k], v[4 * k + 1], v[4 * k + 2], v[4 * k + 3]]))))
                .collect(),
            number => {
                let size = number.size();
                let each = |v: &[u8]| std::array::from_fn(|k| T::from_f64(one(number, &v[k * size..(k + 1) * size])));
                data.chunks_exact(size * N).map(each).collect()
            }
        };
        if is_quaternion(kind_of(raw)) {
            values.iter_mut().for_each(|v| v.rotate_right(1));
        }
        Some(values)
    }

    pub fn integers(&self, raw: Raw) -> Option<Vec<i32>> {
        let Array { number, count, data, pressed, .. } = self.array(raw)?;
        Some(match (number, pressed) {
            (Number::Int | Number::Uint, true) => row(data, 0, count)?,
            (Number::Int | Number::Uint, false) => data.as_chunks().0.iter().map(|b| i32::from_le_bytes(*b)).collect(),
            (Number::Long | Number::Ulong, true) => {
                let data = data.get(8..bytes::size(data, 0)?.checked_add(8)?)?;
                long_integers(data, count)?.into_iter().map(|v| v as i32).collect()
            }
            (Number::Long | Number::Ulong, false) => data.as_chunks().0.iter().map(|b| i64::from_le_bytes(*b) as i32).collect(),
            _ => return None,
        })
    }

    /// The last sample before a time, or else the first of all, and the one
    /// after it with its share at that time.
    pub fn sample(&self, samples: Raw, time: f64) -> Option<(Raw, Option<(Raw, f64)>)> {
        let mut cursor = self.cursor(samples);
        cursor.jump()?;
        let times = Raw(cursor.u64()?);
        let times = if kind_of(times) == kind::DOUBLES {
            let mut times = self.cursor(times);
            let count = times.count(8)?;
            (0..count).map(|_| times.u64().map(f64::from_bits)).collect::<Option<Vec<_>>>()?
        } else {
            self.reals::<f64, 1>(times)?.into_iter().map(|[time]| time).collect()
        };
        cursor.jump()?;
        let count = cursor.count(8)?.min(times.len());
        let times = &times[..count];
        let place = times.partition_point(|t| *t <= time).saturating_sub(1);
        let value = |place: usize| bytes::u64(self.data, cursor.at + place * 8).map(Raw);
        let before = *times.get(place)?;
        let next = times.get(place + 1).filter(|next| before < time && **next > time);
        Some((value(place)?, next.and_then(|next| Some((value(place + 1)?, (time - before) / (next - before))))))
    }

    fn list<T>(&self, raw: Raw, size: usize, item: impl Fn(&mut Cursor) -> Option<T>) -> Option<ListOp<T>> {
        let mut cursor = self.cursor(raw);
        let flags = *self.data.get(cursor.at)?;
        cursor.at += 1;
        let mut items = |bit: u8| {
            let count = if flags & 1 << bit != 0 { cursor.count(size)? } else { 0 };
            (0..count).map(|_| item(&mut cursor)).collect::<Option<Vec<_>>>()
        };
        // In the order of the file: the whole list, added, first, last, deleted.
        let (whole, added, first, mut last, deleted) = (items(1)?, items(2)?, items(5)?, items(6)?, items(3)?);
        last.extend(added);
        let explicit = flags & 1 != 0;
        Some(ListOp { explicit, first: if explicit { whole } else { first }, last, deleted })
    }

    pub fn paths(&self, names: &[u8], raw: Raw) -> ListOp<String> {
        let path = |cursor: &mut Cursor| self.path(names, cursor.u32()?);
        match kind_of(raw) {
            kind::PATH_LIST => self.list(raw, 4, path),
            kind::PATHS => {
                let mut cursor = self.cursor(raw);
                let all = cursor.count(4).and_then(|n| (0..n).map(|_| path(&mut cursor)).collect());
                all.map(|first| ListOp { explicit: true, first, ..ListOp::default() })
            }
            _ => None,
        }
        .unwrap_or_default()
    }

    pub fn numbered(&self, raw: Raw) -> ListOp<i32> {
        // Lists of 32-bit and 64-bit numbers with and without a sign.
        let wide = matches!(kind_of(raw), 37 | 39);
        let one = |cursor: &mut Cursor| if wide { cursor.u64().map(|v| v as i32) } else { cursor.u32().map(|v| v as i32) };
        (36..=39).contains(&kind_of(raw)).then(|| self.list(raw, 4, one)).flatten().unwrap_or_default()
    }

    pub fn references(&self, names: &[u8], raw: Raw) -> ListOp<Reference> {
        let kind = kind_of(raw);
        let offset = kind == kind::REFERENCES || self.version >= [0, 8, 0];
        let one = |cursor: &mut Cursor| {
            let file = self.string(cursor.u32()?)?;
            let file = names.get(file.start as usize..file.start as usize + file.length as usize)?;
            let prim = self.path(names, cursor.u32()?)?;
            if offset {
                cursor.at += 16;
            }
            if kind == kind::REFERENCES {
                // Entries of notes: a name, and a value somewhere behind it.
                for _ in 0..cursor.count(12)? {
                    cursor.u32()?;
                    cursor.jump()?;
                    cursor.u64()?;
                }
            }
            let prim = if prim == "/" { String::new() } else { prim };
            Some(Reference { file: String::from_utf8_lossy(file).into_owned(), prim })
        };
        match kind {
            kind::REFERENCES | kind::PAYLOADS => self.list(raw, 8, one),
            kind::PAYLOAD => one(&mut self.cursor(raw)).map(|r| ListOp { explicit: true, first: vec![r], ..ListOp::default() }),
            _ => None,
        }
        .unwrap_or_default()
    }

    pub fn selections(&self, names: &[u8], raw: Raw) -> Vec<(String, String)> {
        if kind_of(raw) != kind::SELECTIONS {
            return Vec::new();
        }
        let mut cursor = self.cursor(raw);
        let text = |index: u32| {
            let span = self.string(index)?;
            Some(String::from_utf8_lossy(names.get(span.start as usize..(span.start + span.length) as usize)?).into_owned())
        };
        let count = cursor.count(8).unwrap_or(0);
        (0..count).map_while(|_| Some((text(cursor.u32()?)?, text(cursor.u32()?)?))).collect()
    }

    fn path(&self, names: &[u8], index: u32) -> Option<String> {
        let mut steps = Vec::new();
        let mut path = self.paths.get(index as usize)?;
        if path.parent == UNKNOWN {
            return Some(String::new());
        }
        while path.parent != ROOT {
            steps.push(path);
            path = self.paths.get(path.parent as usize)?;
        }
        let mut text = String::new();
        for step in steps.iter().rev() {
            let name = names.get(step.name.start as usize..(step.name.start + step.name.length) as usize)?;
            if !name.starts_with(b"{") {
                text.push(if step.property { '.' } else { '/' });
                text += &String::from_utf8_lossy(name);
            }
        }
        Some(if text.is_empty() { "/".into() } else { text })
    }
}

/// Pressed integers with their length in front.
fn row(data: &[u8], at: usize, count: usize) -> Option<Vec<i32>> {
    Rows { data, at }.next(count)
}

/// One number out of as many bytes as its type takes.
fn one(number: Number, data: &[u8]) -> f64 {
    let wide = || bytes::u64(data, 0).unwrap_or_default();
    let word = || bytes::u32(data, 0).unwrap_or_default();
    match number {
        Number::Bool => f64::from(u8::from(data[0] != 0)),
        Number::Byte => f64::from(data[0]),
        Number::Half => f64::from(bytes::half(bytes::u16(data, 0).unwrap_or_default())),
        Number::Int => f64::from(word() as i32),
        Number::Uint => f64::from(word()),
        Number::Float => f64::from(f32::from_bits(word())),
        Number::Long => wide() as i64 as f64,
        Number::Ulong => wide() as f64,
        Number::Double => f64::from_bits(wide()),
    }
}
