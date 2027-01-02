//! The numbers of a file: buffers, views into them and accessors.

use std::cell::{Cell, OnceCell};
use std::ops::Range;

use crate::error::ReadError;
use crate::meshopt;
use crate::schema::{Accessor, Buffer, Document, Meshopt, Shape};

/// Bytes of numbers one file may unfold to. More would not fit next to the
/// model itself in the 4 GB a page gives WebAssembly; small broken files claim
/// this much easily.
const BUDGET: usize = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
}

impl Component {
    fn new(gl: u32) -> Result<Self, ReadError> {
        Ok(match gl {
            5120 => Self::I8,
            5121 => Self::U8,
            5122 => Self::I16,
            5123 => Self::U16,
            5124 => Self::I32,
            5125 => Self::U32,
            5126 => Self::F32,
            _ => return Err(ReadError::damaged(format_args!("it uses the unknown number type {gl}"))),
        })
    }

    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
        }
    }
}

impl Shape {
    fn components(self) -> usize {
        match self {
            Self::Scalar => 1,
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Vec4 | Self::Mat2 => 4,
            Self::Mat3 => 9,
            Self::Mat4 => 16,
        }
    }
}

/// Elements in memory: `data` holds each of them in full.
#[derive(Clone, Copy)]
pub struct Elements<'a> {
    pub data: &'a [u8],
    pub stride: usize,
    pub count: usize,
    pub components: usize,
    pub kind: Component,
    pub normalized: bool,
}

impl<'a> Elements<'a> {
    fn size(&self) -> usize {
        self.components * self.kind.size()
    }

    /// `count` elements from the start of `data`, if it holds that many.
    pub fn checked(self) -> Option<Self> {
        let last = self.count.checked_sub(1).map_or(Some(0), |n| n.checked_mul(self.stride)?.checked_add(self.size()))?;
        (last <= self.data.len() && self.stride >= self.size()).then_some(self)
    }

    fn part(mut self, range: &Range<usize>) -> Option<Self> {
        if range.start > range.end || range.end > self.count {
            return None;
        }
        self.count = range.len();
        self.data = if range.is_empty() { &[] } else { &self.data[range.start * self.stride..] };
        Some(self)
    }

    fn each<const W: usize, const N: usize, T: Copy>(&self, missing: T, read: impl Fn([u8; W]) -> T) -> Vec<[T; N]> {
        let taken = self.components.min(N);
        let mut out = Vec::with_capacity(self.count);
        out.extend((0..self.count).map(|i| {
            let element = &self.data[i * self.stride..][..taken * W];
            let mut values = [missing; N];
            for (value, bytes) in values.iter_mut().zip(element.as_chunks().0) {
                *value = read(*bytes);
            }
            values
        }));
        out
    }

    /// Components the element does not have become 1: alpha, for example.
    pub fn floats<const N: usize>(&self) -> Vec<[f32; N]> {
        match (self.kind, self.normalized) {
            (Component::F32, _) => self.each(1.0, |b| Some(f32::from_le_bytes(b)).filter(|v| v.is_finite()).unwrap_or(0.0)),
            (Component::I8, false) => self.each(1.0, |b| f32::from(i8::from_le_bytes(b))),
            (Component::U8, false) => self.each(1.0, |b| f32::from(u8::from_le_bytes(b))),
            (Component::I16, false) => self.each(1.0, |b| f32::from(i16::from_le_bytes(b))),
            (Component::U16, false) => self.each(1.0, |b| f32::from(u16::from_le_bytes(b))),
            (Component::I32, false) => self.each(1.0, |b| i32::from_le_bytes(b) as f32),
            (Component::U32, false) => self.each(1.0, |b| u32::from_le_bytes(b) as f32),
            (Component::I8, true) => self.each(1.0, |b| (f32::from(i8::from_le_bytes(b)) / 127.0).max(-1.0)),
            (Component::U8, true) => self.each(1.0, |b| f32::from(u8::from_le_bytes(b)) / 255.0),
            (Component::I16, true) => self.each(1.0, |b| (f32::from(i16::from_le_bytes(b)) / 32767.0).max(-1.0)),
            (Component::U16, true) => self.each(1.0, |b| f32::from(u16::from_le_bytes(b)) / 65535.0),
            (Component::I32, true) => self.each(1.0, |b| (i32::from_le_bytes(b) as f32 / i32::MAX as f32).max(-1.0)),
            (Component::U32, true) => self.each(1.0, |b| u32::from_le_bytes(b) as f32 / u32::MAX as f32),
        }
    }

    fn whole_numbers(&self) -> Result<Vec<u32>, ReadError> {
        let numbers: Vec<[u32; 1]> = match self.kind {
            Component::U8 => self.each(0, |b| u32::from(u8::from_le_bytes(b))),
            Component::U16 => self.each(0, |b| u32::from(u16::from_le_bytes(b))),
            Component::U32 => self.each(0, u32::from_le_bytes),
            _ => return Err(ReadError::damaged("its indices are not whole numbers")),
        };
        Ok(numbers.into_flattened())
    }
}

pub struct Data<'a> {
    accessors: &'a [Accessor],
    document: &'a Document<'a>,
    /// The binary chunk of a GLB file: the first buffer, if that names no other source.
    binary: Option<&'a [u8]>,
    /// Files that the document names, in its order.
    others: Vec<&'a [u8]>,
    lacks_files: Cell<bool>,
    /// Buffers written into the document, decoded when first used.
    buffers: Vec<OnceCell<Vec<u8>>>,
    /// Views that are stored compressed.
    views: Vec<OnceCell<Vec<u8>>>,
    left: Cell<usize>,
}

fn outside() -> ReadError {
    ReadError::damaged("its geometry lies outside the data it holds")
}

/// An entry of one of the document's lists.
pub fn entry<'t, T>(list: &'t [T], index: usize, what: &str) -> Result<&'t T, ReadError> {
    list.get(index).ok_or_else(|| ReadError::damaged(format_args!("it refers to a missing {what}")))
}

fn cached(cell: &OnceCell<Vec<u8>>, make: impl FnOnce() -> Result<Vec<u8>, ReadError>) -> Result<&[u8], ReadError> {
    if cell.get().is_none() {
        let value = make()?;
        return Ok(cell.get_or_init(|| value));
    }
    Ok(cell.get().map_or(&[], Vec::as_slice))
}

impl<'a> Data<'a> {
    pub fn new(document: &'a Document<'a>, binary: Option<&'a [u8]>, others: Vec<&'a [u8]>) -> Self {
        Self {
            accessors: &document.accessors,
            document,
            binary,
            others,
            lacks_files: Cell::new(false),
            buffers: document.buffers.iter().map(|_| OnceCell::new()).collect(),
            views: document.buffer_views.iter().map(|_| OnceCell::new()).collect(),
            left: Cell::new(BUDGET),
        }
    }

    /// Counts numbers about to be unpacked against what one file may take.
    pub fn charge(&self, count: usize, size: usize) -> Result<(), ReadError> {
        let left = count.checked_mul(size).and_then(|bytes| self.left.get().checked_sub(bytes));
        self.left.set(left.ok_or_else(|| ReadError("This glTF model is too large to show in a browser.".into()))?);
        Ok(())
    }

    pub fn left(&self) -> usize {
        self.left.get()
    }

    fn buffer(&self, index: usize) -> Result<&[u8], ReadError> {
        let buffer = entry(&self.document.buffers, index, "buffer")?;
        let Some(uri) = &buffer.uri else {
            let binary = self.binary.filter(|_| index == 0);
            return binary.ok_or_else(|| ReadError::damaged("it does not hold its geometry"));
        };
        let Some(data) = uri.0.strip_prefix("data:") else {
            let place = self.document.buffers[..index].iter().filter(|buffer| is_elsewhere(buffer)).count();
            return self.others.get(place).copied().ok_or_else(|| {
                self.lacks_files.set(true);
                ReadError("This glTF file keeps its geometry in other files.".into())
            });
        };
        cached(&self.buffers[index], || {
            let encoded = data.split_once(',').filter(|(kind, _)| kind.ends_with(";base64")).map(|(_, text)| text);
            encoded.and_then(base64).ok_or_else(|| ReadError::damaged("the data written into it cannot be decoded"))
        })
    }

    /// The files that the document names, if one of them was needed and not
    /// there: in its order, with their folders.
    pub fn missing(&self) -> Vec<String> {
        let named = self.document.buffers.iter().filter(|buffer| self.lacks_files.get() && is_elsewhere(buffer));
        named.filter_map(|buffer| Some(file_name(&buffer.uri.as_ref()?.0))).collect()
    }

    pub fn view(&self, index: usize) -> Result<&[u8], ReadError> {
        let view = entry(&self.document.buffer_views, index, "block of data")?;
        if let Some(packed) = view.extensions.khr_meshopt.as_ref().or(view.extensions.ext_meshopt.as_ref()) {
            return cached(&self.views[index], || self.unpack(packed));
        }
        slice(self.buffer(view.buffer)?, view.byte_offset, view.byte_length)
    }

    fn unpack(&self, packed: &Meshopt) -> Result<Vec<u8>, ReadError> {
        let bytes = slice(self.buffer(packed.buffer)?, packed.byte_offset, packed.byte_length)?;
        self.charge(packed.count, packed.byte_stride)?;
        meshopt::decode(bytes, packed.mode, packed.filter, packed.count, packed.byte_stride)
            .ok_or_else(|| ReadError::damaged("its compressed geometry cannot be decoded"))
    }

    pub fn accessor(&self, index: usize) -> Result<&'a Accessor, ReadError> {
        entry(self.accessors, index, "list of numbers")
    }

    /// A part of an accessor, or `None` when the file leaves it out: then the
    /// numbers are zeros.
    fn elements(&self, accessor: &Accessor, range: &Range<usize>) -> Result<Option<Elements<'_>>, ReadError> {
        if range.end > accessor.count {
            return Err(outside());
        }
        let Some(index) = accessor.buffer_view else {
            return Ok(None);
        };
        let kind = Component::new(accessor.component_type)?;
        let components = accessor.shape.components();
        let stride = self.document.buffer_views.get(index).and_then(|v| v.byte_stride).filter(|s| *s > 0);
        let elements = Elements {
            data: self.view(index)?.get(accessor.byte_offset..).ok_or_else(outside)?,
            stride: stride.unwrap_or(components * kind.size()),
            count: accessor.count,
            components,
            kind,
            normalized: accessor.normalized,
        };
        elements.checked().and_then(|e| e.part(range)).map(Some).ok_or_else(outside)
    }

    /// The replacements of a sparse accessor: places and values.
    fn sparse(&self, accessor: &Accessor) -> Result<Option<(Vec<u32>, Elements<'_>)>, ReadError> {
        let Some(sparse) = &accessor.sparse else {
            return Ok(None);
        };
        let tight = |view: usize, offset: usize, component_type: u32, components: usize| {
            let kind = Component::new(component_type)?;
            let data = self.view(view)?.get(offset..).ok_or_else(outside)?;
            let stride = components * kind.size();
            let elements = Elements { data, stride, count: sparse.count, components, kind, normalized: accessor.normalized };
            elements.checked().ok_or_else(outside)
        };
        self.charge(sparse.count, 4 + 4 * accessor.shape.components())?;
        let places = tight(sparse.indices.buffer_view, sparse.indices.byte_offset, sparse.indices.component_type, 1)?;
        let values = &sparse.values;
        let values = tight(values.buffer_view, values.byte_offset, accessor.component_type, accessor.shape.components())?;
        Ok(Some((places.whole_numbers()?, values)))
    }

    /// Elements `range` of an accessor with `N` components. One with fewer is
    /// filled up with 1.
    pub fn floats<const N: usize>(&self, index: usize, range: Range<usize>) -> Result<Vec<[f32; N]>, ReadError> {
        let accessor = self.accessor(index)?;
        self.charge(range.len(), N * 4)?;
        let mut values = match self.elements(accessor, &range)? {
            Some(elements) => elements.floats(),
            None => vec![[0.0; N]; range.len()],
        };
        if let Some((places, changed)) = self.sparse(accessor)? {
            replace(&mut values, &range, &places, changed.floats());
        }
        Ok(values)
    }

    pub fn indices(&self, index: usize) -> Result<Vec<u32>, ReadError> {
        let accessor = self.accessor(index)?;
        let all = 0..accessor.count;
        self.charge(accessor.count, 4)?;
        let mut values = match self.elements(accessor, &all)? {
            Some(elements) => elements.whole_numbers()?,
            None => vec![0; accessor.count],
        };
        if let Some((places, changed)) = self.sparse(accessor)? {
            replace(&mut values, &all, &places, changed.whole_numbers()?);
        }
        Ok(values)
    }
}

fn replace<T>(values: &mut [T], range: &Range<usize>, places: &[u32], changed: Vec<T>) {
    for (place, value) in places.iter().zip(changed) {
        if let Some(slot) = (*place as usize).checked_sub(range.start).and_then(|i| values.get_mut(i)) {
            *slot = value;
        }
    }
}

fn slice(data: &[u8], offset: usize, length: usize) -> Result<&[u8], ReadError> {
    offset.checked_add(length).and_then(|end| data.get(offset..end)).ok_or_else(outside)
}

fn is_elsewhere(buffer: &Buffer) -> bool {
    buffer.uri.as_ref().is_some_and(|uri| !uri.0.starts_with("data:"))
}

/// The path in an address, with `%20` and the like turned back.
fn file_name(uri: &str) -> String {
    let path = uri.split(['?', '#']).next().filter(|path| !path.is_empty()).unwrap_or(uri);
    let path = path.replace('\\', "/");
    let name = path.strip_prefix("./").unwrap_or(&path);
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let code = after.get(..2).filter(|_| *first == b'%').and_then(|hex| std::str::from_utf8(hex).ok());
        match code.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

const NOT_BASE64: u8 = 255;

/// The value of each letter of base64, in both alphabets.
const BASE64: [u8; 256] = {
    let mut table = [NOT_BASE64; 256];
    let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut i = 0;
    while i < letters.len() {
        table[letters[i] as usize] = i as u8;
        i += 1;
    }
    table[b'-' as usize] = 62;
    table[b'_' as usize] = 63;
    table
};

fn base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches(['=', ' ', '\r', '\n']).as_bytes();
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 3);
    let (groups, rest) = text.as_chunks::<4>();
    for group in groups {
        let [a, b, c, d] = group.map(|letter| BASE64[letter as usize]);
        if a | b | c | d == NOT_BASE64 {
            return None;
        }
        out.extend_from_slice(&[a << 2 | b >> 4, b << 4 | c >> 2, c << 6 | d]);
    }
    let last: Vec<_> = rest.iter().map(|c| BASE64[*c as usize]).collect();
    match last[..] {
        _ if last.contains(&NOT_BASE64) => return None,
        [] => {}
        [a, b] => out.push(a << 2 | b >> 4),
        [a, b, c] => out.extend_from_slice(&[a << 2 | b >> 4, b << 4 | c >> 2]),
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64() {
        for (text, bytes) in [("", ""), ("Zg==", "f"), ("Zm8=", "fo"), ("Zm9v", "foo"), ("Zm9vYmE", "fooba")] {
            assert_eq!(base64(text).unwrap(), bytes.as_bytes());
        }
        assert_eq!(base64("-_+/").unwrap(), [0xfb, 0xff, 0xbf]);
        assert!(base64("Zm9*").is_none() && base64("Z").is_none());
    }

    #[test]
    fn names_the_file_of_an_address() {
        assert_eq!(file_name("../a/big%20part.bin?x=1"), "../a/big part.bin");
        assert_eq!(file_name("50%.bin"), "50%.bin");
    }
}
