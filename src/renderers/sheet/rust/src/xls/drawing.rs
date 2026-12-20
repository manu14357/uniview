//! Pictures of `.xls`, which Office keeps in a tree of its own records
//! ([MS-ODRAW]).

use std::borrow::Cow;
use std::ops::Range as Span;

use uniview_opc::relationships::is_safe_link;

use crate::bytes::{u16_at, u32_at, utf16, Bytes};
use crate::drawing::{Anchor, Content, Corner, Drawing, Offset, Picture};

/// Records within others, no deeper than this.
const DEEPEST: u32 = 12;
/// More shapes in one sheet are left out.
const MOST: usize = 20_000;
/// The largest picture that is unpacked.
const LARGEST: usize = 256 << 20;

const GROUP_STORE: u16 = 0xF001;
const STORED: u16 = 0xF007;
const SHAPE: u16 = 0xF004;

struct Part<'a> {
    kind: u16,
    /// The upper part of the first number, which has another meaning in each record.
    instance: u16,
    data: &'a [u8],
    /// Where `data` begins.
    at: usize,
}

/// The records side by side in `data`, which begins at `at`.
fn parts(data: &[u8], at: usize) -> impl Iterator<Item = Part<'_>> {
    let mut b = Bytes(data);
    std::iter::from_fn(move || {
        let (first, kind, length) = (b.u16()?, b.u16()?, b.u32()? as usize);
        let here = at + (data.len() - b.0.len());
        let inside = b.take(length.min(b.0.len()))?;
        Some(Part { kind, instance: first >> 4, data: inside, at: here })
    })
}

/// Call `found` for every record of a kind, however deep it is.
fn find<'a>(data: &'a [u8], at: usize, depth: u32, kind: u16, found: &mut dyn FnMut(Part<'a>)) {
    for part in parts(data, at) {
        if part.kind == kind {
            found(part);
        } else if (0xF000..=0xF003).contains(&part.kind) && depth < DEEPEST {
            find(part.data, part.at, depth + 1, kind, found);
        }
    }
}

/// The pictures of the workbook, as places in its drawing data.
pub fn images(group: &[u8]) -> Vec<Span<usize>> {
    let mut images = Vec::new();
    find(group, 0, 0, GROUP_STORE, &mut |store| {
        for part in parts(store.data, store.at) {
            let name = part.data.get(33).map_or(0, |n| usize::from(*n));
            images.push(match part.kind {
                STORED if part.data.len() > 36 + name => part.at + 36 + name..part.at + part.data.len(),
                STORED => 0..0, // deleted, but it keeps its number
                _ => part.at - 8..part.at + part.data.len(),
            });
        }
    });
    images
}

/// The file inside a stored picture.
pub fn image(stored: &[u8]) -> Option<Cow<'_, [u8]>> {
    let part = parts(stored, 0).next()?;
    // A picture that was changed has the number of the first version as well.
    let is_changed = matches!(part.instance, 0x3D5 | 0x217 | 0x543 | 0x46B | 0x6E3 | 0x6E1 | 0x7A9 | 0x6E5);
    let numbers = if is_changed { 32 } else { 16 };
    match part.kind {
        0xF01A | 0xF01B => {
            let header = part.data.get(numbers..numbers + 34)?;
            let data = &part.data[numbers + 34..];
            match header[32] {
                0 => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, LARGEST).ok().map(Cow::Owned),
                _ => Some(Cow::Borrowed(data)),
            }
        }
        0xF01F => bitmap(part.data.get(numbers + 1..)?).map(Cow::Owned),
        0xF01D | 0xF01E | 0xF029 | 0xF02A => part.data.get(numbers + 1..).map(Cow::Borrowed),
        _ => None,
    }
}

/// A `.bmp` file from a picture without the header of the file.
fn bitmap(data: &[u8]) -> Option<Vec<u8>> {
    let header = u32_at(data, 0) as usize;
    let (depth, used, masks) = match header {
        12 => (u16_at(data, 10), 0, 0),
        40..=255 => (u16_at(data, 14), u32_at(data, 32) as usize, usize::from(header == 40 && u32_at(data, 16) == 3) * 12),
        _ => return None,
    };
    let colors = if depth <= 8 && used == 0 { 1 << depth } else { used.min(256) };
    let pixels = 14 + header + masks + colors * if header == 12 { 3 } else { 4 };
    let mut file = Vec::with_capacity(data.len() + 14);
    file.extend(b"BM");
    file.extend((data.len() as u32 + 14).to_le_bytes());
    file.extend([0; 4]);
    file.extend((pixels as u32).to_le_bytes());
    file.extend(data);
    Some(file)
}

/// What the record `Obj` says about each shape, in the order of the shapes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Object {
    pub kind: u16,
    pub id: u16,
}

const PICTURE: u16 = 8;

/// The pictures of a sheet. `data` is its drawing, `objects` are its records `Obj`.
pub fn read(data: &[u8], objects: &[Object], drawings: &mut Vec<Drawing>) {
    let mut number = 0;
    find(data, 0, 0, SHAPE, &mut |shape| {
        let object = objects.get(number).copied().unwrap_or_default();
        let mut anchor = None;
        let mut picture = None;
        let mut flip = (false, false);
        for part in parts(shape.data, shape.at) {
            match part.kind {
                0xF00A => {
                    let flags = u32_at(part.data, 4);
                    flip = (flags & 0x40 != 0, flags & 0x80 != 0);
                }
                0xF00B => picture = properties(&part).or(picture.take()),
                0xF010 => anchor = client_anchor(part.data),
                0xF011 => number += 1,
                _ => {}
            }
        }
        if let (Some(anchor), Some(picture), PICTURE | 0) = (anchor, picture, object.kind) {
            if drawings.len() < MOST {
                drawings.push(Drawing { anchor, content: Content::Picture(Picture { flip, ..picture }) });
            }
        }
    });
}

/// The picture that the properties of a shape describe.
fn properties(part: &Part) -> Option<Picture> {
    let count = usize::from(part.instance);
    let mut fixed = Bytes(part.data);
    // Long values come one after the other behind the list.
    let mut long = Bytes(part.data.get(count * 6..).unwrap_or(&[]));
    let mut picture = Picture { opacity: 1.0, ..Picture::default() };
    let (mut image, mut hidden) = (None, false);
    for _ in 0..count {
        let (id, value) = (fixed.u16()?, fixed.u32()?);
        let data = if id & 0x8000 != 0 { long.take((value as usize).min(long.0.len()))? } else { &[] };
        let part = f64::from(value as i32) / 65536.0;
        match id & 0x3FFF {
            0x0004 => picture.rotation = part,
            0x0100 => picture.crop[1] = part,
            0x0101 => picture.crop[3] = part,
            0x0102 => picture.crop[0] = part,
            0x0103 => picture.crop[2] = part,
            0x0104 => image = value.checked_sub(1),
            0x0381 => picture.alt = utf16(data),
            0x0382 => picture.link = link(data),
            0x03BF => hidden = value & 0x0002_0002 == 0x0002_0002,
            _ => {}
        }
    }
    picture.image = image?;
    (!hidden).then_some(picture)
}

/// The address in the link of a shape.
fn link(data: &[u8]) -> Option<String> {
    let at = data.windows(4).position(|w| w == [0xE0, 0xC9, 0xEA, 0x79])? + 16;
    let length = u32_at(data, at) as usize;
    let address = utf16(data.get(at + 4..)?.get(..length)?);
    let address = address.split('\0').next()?.to_string();
    is_safe_link(&address).then_some(address)
}

fn client_anchor(data: &[u8]) -> Option<Anchor> {
    let mut b = Bytes(data);
    b.u16()?;
    let mut corner = || {
        let (col, x, row, y) = (b.u16()?, b.u16()?, b.u16()?, b.u16()?);
        let part = |n: u16, whole: f64| Offset::Part((f64::from(n) / whole).min(1.0));
        Some(Corner { col: col.into(), x: part(x, 1024.0), row: row.into(), y: part(y, 256.0) })
    };
    Some(Anchor::Between(corner()?, corner()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(instance: u16, kind: u16, data: &[u8]) -> Vec<u8> {
        let container = if kind <= 0xF004 { 0xF } else { 0 };
        let head = [(instance << 4 | container).to_le_bytes(), kind.to_le_bytes()].concat();
        [head, (data.len() as u32).to_le_bytes().to_vec(), data.to_vec()].concat()
    }

    #[test]
    fn a_picture_is_found_by_its_number() {
        let png = part(0x6E0, 0xF01E, &[&[7; 16][..], &[0xFF], b"\x89PNG"].concat());
        let stored = part(6, STORED, &[&[0; 36][..], &png].concat());
        let store = part(2, GROUP_STORE, &[part(0, STORED, &[0; 36]), stored].concat());
        let group = part(0, 0xF000, &store);
        let images = images(&group);
        assert_eq!((images.len(), images[0].is_empty()), (2, true));
        assert_eq!(image(&group[images[1].clone()]).as_deref(), Some(&b"\x89PNG"[..]));
    }

    #[test]
    fn shapes_with_a_picture_are_drawn_where_they_are_anchored() {
        let properties = part(2, 0xF00B, &[&[4, 1, 2, 0, 0, 0][..], &[2, 1, 0, 0x40, 0, 0]].concat());
        let anchor: Vec<u8> = [0u16, 1, 512, 2, 128, 3, 0, 4, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        let shape = [part(75, 0xF00A, &[0, 4, 0, 0, 0x40, 0, 0, 0]), properties, part(0, 0xF010, &anchor), part(0, 0xF011, &[])];
        let group = part(0, 0xF002, &part(0, 0xF003, &part(0, SHAPE, &shape.concat())));
        let mut drawings = Vec::new();
        read(&group, &[Object { kind: PICTURE, id: 1 }], &mut drawings);
        let Content::Picture(picture) = &drawings[0].content else { panic!() };
        assert_eq!((picture.image, picture.crop, picture.flip), (1, [0.25, 0.0, 0.0, 0.0], (true, false)));
        let from = Corner { col: 1, x: Offset::Part(0.5), row: 2, y: Offset::Part(0.5) };
        assert!(matches!(drawings[0].anchor, Anchor::Between(corner, _) if corner == from));
    }

    #[test]
    fn a_bitmap_gets_the_header_of_a_file() {
        let mut dib = vec![0; 40 + 8 + 4];
        dib[0] = 40;
        dib[14] = 1;
        let file = bitmap(&dib).unwrap();
        assert_eq!((&file[..2], u32_at(&file, 10)), (&b"BM"[..], 14 + 40 + 8));
        assert_eq!(bitmap(&[1, 2, 3]), None);
    }
}
