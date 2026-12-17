//! EXT_meshopt_compression and KHR_meshopt_compression: compressed views,
//! written from the bitstream description in the extensions' specifications.

use crate::schema::{MeshoptFilter, MeshoptMode};

/// Elements are decoded in groups of this many.
const GROUP: usize = 16;
/// Most elements in one block.
const BLOCK: usize = 256;

/// The `count * stride` bytes of a view, or `None` for a broken stream.
pub fn decode(data: &[u8], mode: MeshoptMode, filter: MeshoptFilter, count: usize, stride: usize) -> Option<Vec<u8>> {
    match mode {
        MeshoptMode::Attributes => {
            let mut out = attributes(data, count, stride)?;
            apply(filter, &mut out, stride)?;
            Some(out)
        }
        MeshoptMode::Triangles => narrow(&triangles(data, count)?, stride),
        MeshoptMode::Indices => narrow(&indices(data, count)?, stride),
    }
}

fn narrow(indices: &[u32], stride: usize) -> Option<Vec<u8>> {
    match stride {
        2 => Some(indices.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect()),
        4 => Some(indices.iter().flat_map(|i| i.to_le_bytes()).collect()),
        _ => None,
    }
}

/// Reads a stream from its start.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    /// Seven bits per byte, the lowest first.
    fn varint(&mut self) -> Option<u32> {
        let mut value = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.byte()?;
            value |= u32::from(byte & 127) << shift;
            if byte < 128 {
                return Some(value);
            }
        }
        None
    }
}

/// Small numbers of either sign: 0, -1, 1, -2, ...
fn zigzag(v: u32) -> u32 {
    (v >> 1) ^ (v & 1).wrapping_neg()
}

fn zigzag8(v: u8) -> u8 {
    (v >> 1) ^ (v & 1).wrapping_neg()
}

fn zigzag16(v: u16) -> u16 {
    (v >> 1) ^ (v & 1).wrapping_neg()
}

fn attributes(data: &[u8], count: usize, stride: usize) -> Option<Vec<u8>> {
    if !(4..=256).contains(&stride) || !stride.is_multiple_of(4) {
        return None;
    }
    let (header, rest) = data.split_first()?;
    // Version 1 adds a mode per channel of four bytes and per block.
    let (channels, shortest_tail) = match header {
        0xa0 => (0, 32),
        0xa1 => (stride / 4, 24),
        _ => return None,
    };
    let tail = stride + channels;
    let body = rest.len().checked_sub(tail.max(shortest_tail))?;
    let (mut last, modes) = rest[rest.len() - tail..].split_at(stride);
    let mut body = Reader(&rest[..body]);
    let mut out = vec![0; count.checked_mul(stride)?];
    let block = ((8192 / stride) & !(GROUP - 1)).min(BLOCK);
    let mut planes = [[0; BLOCK]; 4];
    let mut previous = [0; 256];
    for elements in out.chunks_mut(block * stride) {
        let count = elements.len() / stride;
        let controls = body.take(channels)?;
        for channel in 0..stride / 4 {
            for (k, plane) in planes.iter_mut().enumerate() {
                let control = controls.get(channel).map(|c| c >> (2 * k) & 3);
                deltas(&mut body, control, &mut plane[..count.next_multiple_of(GROUP)], count)?;
            }
            let at = channel * 4;
            let start = last[at..at + 4].try_into().ok()?;
            undo(modes.get(channel).copied().unwrap_or(0), &planes, start, elements, stride, at)?;
        }
        previous[..stride].copy_from_slice(&elements[elements.len() - stride..]);
        last = &previous[..stride];
    }
    body.0.is_empty().then_some(out)
}

/// One byte of every element of a block, as differences.
fn deltas(body: &mut Reader, control: Option<u8>, plane: &mut [u8], count: usize) -> Option<()> {
    let widths: [usize; 4] = match control {
        None => [0, 2, 4, 8],
        Some(0) => [0, 1, 2, 4],
        Some(1) => [1, 2, 4, 8],
        Some(2) => {
            plane.fill(0);
            return Some(());
        }
        Some(_) => {
            plane[..count].copy_from_slice(body.take(count)?);
            return Some(());
        }
    };
    let groups = plane.len() / GROUP;
    let header = body.take(groups.div_ceil(4))?;
    for (g, group) in plane.as_chunks_mut::<GROUP>().0.iter_mut().enumerate() {
        let width = widths[usize::from(header[g / 4] >> (g % 4 * 2) & 3)];
        match width {
            0 => group.fill(0),
            8 => group.copy_from_slice(body.take(GROUP)?),
            _ => {
                let packed = body.take(width * GROUP / 8)?;
                let per_byte = 8 / width;
                let most = (1u8 << width) - 1;
                for (i, value) in group.iter_mut().enumerate() {
                    let place = i % per_byte;
                    // Single bits are stored from the lowest, wider ones from the highest.
                    let shift = if width == 1 { place } else { 8 - width * (place + 1) };
                    *value = packed[i / per_byte] >> shift & most;
                }
                // The largest value says that the real one follows as a byte.
                for value in group.iter_mut().filter(|v| **v == most) {
                    *value = body.byte()?;
                }
            }
        }
    }
    Some(())
}

/// Adds the differences of one channel of four bytes up.
fn undo(mode: u8, planes: &[[u8; BLOCK]; 4], start: [u8; 4], elements: &mut [u8], stride: usize, at: usize) -> Option<()> {
    let slots = elements.chunks_exact_mut(stride).enumerate();
    let delta = |i: usize| [planes[0][i], planes[1][i], planes[2][i], planes[3][i]];
    match (mode & 15, mode >> 4) {
        (0, 0) => {
            let mut value = start;
            for (i, element) in slots {
                for (v, d) in value.iter_mut().zip(delta(i)) {
                    *v = v.wrapping_add(zigzag8(d));
                }
                element[at..at + 4].copy_from_slice(&value);
            }
        }
        (1, 0) => {
            let pairs = |b: [u8; 4]| [u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]])];
            let mut value = pairs(start);
            for (i, element) in slots {
                for (k, d) in pairs(delta(i)).into_iter().enumerate() {
                    value[k] = value[k].wrapping_add(zigzag16(d));
                    element[at + 2 * k..at + 2 * k + 2].copy_from_slice(&value[k].to_le_bytes());
                }
            }
        }
        (2, turn) => {
            let mut value = u32::from_le_bytes(start);
            for (i, element) in slots {
                value ^= u32::from_le_bytes(delta(i)).rotate_right(u32::from(turn));
                element[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        _ => return None,
    }
    Some(())
}

/// The last 16 things seen; 0 is the latest.
struct Recent<T> {
    items: [T; 16],
    next: usize,
}

impl<T: Copy + Default> Recent<T> {
    fn new() -> Self {
        Self { items: [T::default(); 16], next: 0 }
    }

    fn push(&mut self, item: T) {
        self.items[self.next & 15] = item;
        self.next = self.next.wrapping_add(1);
    }

    fn get(&self, back: u8) -> T {
        self.items[self.next.wrapping_sub(1 + usize::from(back)) & 15]
    }
}

fn triangles(data: &[u8], count: usize) -> Option<Vec<u32>> {
    const TABLE: usize = 16;
    if !count.is_multiple_of(3) || data.first() != Some(&0xe1) {
        return None;
    }
    let mut data = Reader(&data[1..]);
    let codes = data.take(count / 3)?;
    let (body, table) = data.0.split_at_checked(data.0.len().checked_sub(TABLE)?)?;
    let mut data = Reader(body);
    let mut edges = Recent::<(u32, u32)>::new();
    let mut vertices = Recent::<u32>::new();
    let (mut next, mut last) = (0u32, 0u32);
    let mut out = Vec::with_capacity(count);

    let explicit = |data: &mut Reader, last: &mut u32| {
        *last = last.wrapping_add(zigzag(data.varint()?));
        Some(*last)
    };
    let fresh = |next: &mut u32| {
        let index = *next;
        *next = next.wrapping_add(1);
        index
    };
    for code in codes {
        let (high, low) = (code >> 4, code & 15);
        if high < 15 {
            let (a, b) = edges.get(high);
            let c = match low {
                0 => fresh(&mut next),
                1..=12 => vertices.get(low),
                13 | 14 => {
                    last = if low == 13 { last.wrapping_sub(1) } else { last.wrapping_add(1) };
                    last
                }
                _ => explicit(&mut data, &mut last)?,
            };
            if !(1..=12).contains(&low) {
                vertices.push(c);
            }
            edges.push((c, b));
            edges.push((a, c));
            out.extend([a, b, c]);
            continue;
        }
        // Three corners; the table holds the frequent pairs of the last two.
        let pair = if low < 14 { table[usize::from(low)] } else { data.byte()? };
        if low >= 14 && pair == 0 {
            next = 0;
        }
        let a = if low == 15 { explicit(&mut data, &mut last)? } else { fresh(&mut next) };
        let mut corner = |how: u8| {
            Some(match how {
                0 => (fresh(&mut next), true),
                15 => (explicit(&mut data, &mut last)?, true),
                _ => (vertices.get(how - 1), false),
            })
        };
        let (b, new_b) = corner(pair >> 4)?;
        let (c, new_c) = corner(pair & 15)?;
        vertices.push(a);
        if new_b {
            vertices.push(b);
        }
        if new_c {
            vertices.push(c);
        }
        edges.push((b, a));
        edges.push((c, b));
        edges.push((a, c));
        out.extend([a, b, c]);
    }
    data.0.is_empty().then_some(out)
}

fn indices(data: &[u8], count: usize) -> Option<Vec<u32>> {
    const TAIL: usize = 4;
    if data.first() != Some(&0xd1) {
        return None;
    }
    let body = data.len().checked_sub(TAIL).filter(|end| *end >= 1 && count < *end)?;
    let mut data = Reader(&data[1..body]);
    let mut last = [0u32; 2];
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let v = data.varint()?;
        let baseline = &mut last[(v & 1) as usize];
        *baseline = baseline.wrapping_add(zigzag(v >> 1));
        out.push(*baseline);
    }
    data.0.is_empty().then_some(out)
}

fn apply(filter: MeshoptFilter, data: &mut [u8], stride: usize) -> Option<()> {
    match (filter, stride) {
        (MeshoptFilter::None, _) => {}
        (MeshoptFilter::Octahedral, 4) => each(data, |v: [i8; 4]| {
            let [x, y, z] = octahedral([v[0], v[1], v[2]].map(f32::from), 127.0);
            [x as i8, y as i8, z as i8, v[3]]
        }),
        (MeshoptFilter::Octahedral, 8) => each(data, |v: [i16; 4]| {
            let [x, y, z] = octahedral([v[0], v[1], v[2]].map(f32::from), 32767.0);
            [x as i16, y as i16, z as i16, v[3]]
        }),
        (MeshoptFilter::Quaternion, 8) => each(data, quaternion),
        (MeshoptFilter::Exponential, _) => each(data, |v: [i32; 1]| {
            let mantissa = (v[0] << 8 >> 8) as f32;
            [(mantissa * 2f32.powi(v[0] >> 24)).to_bits() as i32]
        }),
        (MeshoptFilter::Color, 4) => each(data, |v: [i8; 4]| {
            let rest = [i32::from(v[1]), i32::from(v[2])];
            color(i32::from(v[0] as u8), rest, i32::from(v[3] as u8), 255.0).map(|c| c as u8 as i8)
        }),
        (MeshoptFilter::Color, 8) => each(data, |v: [i16; 4]| {
            let rest = [i32::from(v[1]), i32::from(v[2])];
            color(i32::from(v[0] as u16), rest, i32::from(v[3] as u16), 65535.0).map(|c| c as u16 as i16)
        }),
        _ => return None,
    }
    Some(())
}

trait Number: Copy + Default {
    const SIZE: usize;
    fn load(bytes: &[u8]) -> Self;
    fn store(self, bytes: &mut [u8]);
}

macro_rules! number {
    ($($t:ty),*) => {$(
        impl Number for $t {
            const SIZE: usize = std::mem::size_of::<$t>();
            fn load(bytes: &[u8]) -> Self {
                Self::from_le_bytes(bytes.try_into().expect("a chunk of SIZE bytes"))
            }
            fn store(self, bytes: &mut [u8]) {
                bytes.copy_from_slice(&self.to_le_bytes());
            }
        }
    )*};
}
number!(i8, i16, i32);

fn each<T: Number, const N: usize>(data: &mut [u8], change: impl Fn([T; N]) -> [T; N]) {
    for element in data.chunks_exact_mut(N * T::SIZE) {
        let mut values = [T::default(); N];
        for (value, bytes) in values.iter_mut().zip(element.chunks_exact(T::SIZE)) {
            *value = T::load(bytes);
        }
        for (value, bytes) in change(values).into_iter().zip(element.chunks_exact_mut(T::SIZE)) {
            value.store(bytes);
        }
    }
}

/// A direction from its place on an unfolded octahedron; `one` states the scale.
fn octahedral([x, y, one]: [f32; 3], most: f32) -> [f32; 3] {
    let (x, y) = (x / one, y / one);
    let z = 1.0 - x.abs() - y.abs();
    let fold = z.min(0.0);
    let v = [x - fold.copysign(x), y - fold.copysign(y), z];
    let length = v.iter().map(|c| c * c).sum::<f32>().sqrt();
    v.map(|c| (c / length * most).round())
}

/// A rotation whose largest component is left out and found again.
fn quaternion(v: [i16; 4]) -> [i16; 4] {
    let scale = std::f32::consts::FRAC_1_SQRT_2 / f32::from(v[3] | 3);
    let part = [v[0], v[1], v[2]].map(|c| f32::from(c) * scale);
    let largest = (1.0 - part.iter().map(|c| c * c).sum::<f32>()).max(0.0).sqrt();
    let left_out = (v[3] & 3) as usize;
    let mut out = [0; 4];
    out[left_out] = (largest * 32767.0).round() as i16;
    for (k, value) in part.into_iter().enumerate() {
        out[(left_out + 1 + k) & 3] = (value * 32767.0).round() as i16;
    }
    out
}

/// Brightness and two colour differences to red, green, blue and alpha. The
/// highest bit of alpha states the scale.
fn color(y: i32, [orange, green]: [i32; 2], alpha: i32, most: f32) -> [f32; 4] {
    let bits = 32 - alpha.leading_zeros();
    let scale = (1i32 << bits) - 1;
    let opacity = alpha & (scale >> 1);
    let channels = [y + orange - green, y + green, y - orange - green, opacity << 1 | opacity & 1];
    channels.map(|c| (c as f32 * (most / scale as f32)).round())
}
