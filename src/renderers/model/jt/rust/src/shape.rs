//! The triangles, lines and points of one shape at one level of detail.

use crate::bytes::{Fault, Reader, Result};
use crate::file::next_element;
use crate::graph::{is_common, level, split};
use crate::packet::{self, Generation};
use crate::primitive;
use crate::topology::{self, Symbols};

const BAD_SHAPE: Fault = "the data of a shape is damaged";

/// No shape of a real file comes near this many bytes.
const MAX_RAW: usize = 1 << 30;

#[derive(Default)]
pub struct Shape {
    pub positions: Vec<[f32; 3]>,
    /// One per position, or empty.
    pub normals: Vec<[f32; 3]>,
    /// One per position, or empty.
    pub colors: Vec<[u8; 4]>,
    pub triangles: Vec<[u32; 3]>,
    /// For every triangle the face it is part of, or empty.
    pub faces: Vec<u32>,
    pub lines: Vec<Vec<u32>>,
}

/// Reads a segment with one shape. Kinds that are not known give no triangles.
pub fn read(segment: &[u8], generation: Generation) -> Result<Shape> {
    let mut reader = Reader::new(segment);
    let Some(element) = next_element(&mut reader)? else { return Ok(Shape::default()) };
    let mut data = element.data;
    let (first, tail) = split(&element.kind);
    let kind = match first {
        0x10dd_10ab if is_common(tail) => Form::Strips,
        0x10dd_109f if is_common(tail) => Form::Polygons,
        0x10dd_10a1 if is_common(tail) => Form::Lines,
        0xe403_73c2 => return primitive::read(&mut data, generation),
        _ => return Ok(Shape::default()),
    };
    if generation == Generation::V8 {
        return indexed(&mut data, kind);
    }
    let read = |mut data: Reader, has_checksum| {
        let reader = Packed { generation, data: &mut data, has_checksum };
        if kind == Form::Lines { reader.lines() } else { reader.mesh() }
    };
    // Files of JT 9.0 have no checksum in front of their shapes, and nothing tells it but that they cannot be read with one.
    read(data.clone(), true).or_else(|fault| if generation == Generation::V9 { read(data, false).map_err(|_| fault) } else { Err(fault) })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Strips,
    Polygons,
    Lines,
}

/// Maps the codes 0, 1, 2.. of a number to even steps of a range.
struct Quantizer {
    min: f32,
    max: f32,
    bits: u8,
}

impl Quantizer {
    fn read(reader: &mut Reader) -> Result<Self> {
        let [min, max] = reader.floats()?;
        let bits = reader.u8()?;
        if bits > 32 { Err(BAD_SHAPE) } else { Ok(Self { min, max, bits }) }
    }

    fn value(&self) -> impl Fn(i32) -> f32 {
        let codes = ((1u64 << self.bits) - 1).max(1) as f64;
        let (min, size) = (f64::from(self.min), (f64::from(self.max) - f64::from(self.min)) / codes);
        move |code| (min + f64::from(code as u32) * size) as f32
    }
}

/// Which data the vertices have.
struct Bindings(u64);

impl Bindings {
    fn normals(&self) -> bool {
        self.0 & 0x8 != 0
    }

    fn colors(&self) -> bool {
        self.0 & 0x30 != 0
    }
}

/// The compact layout of versions 9 and 10.
struct Packed<'r, 'a> {
    generation: Generation,
    data: &'r mut Reader<'a>,
    has_checksum: bool,
}

impl Packed<'_, '_> {
    fn version(&mut self) -> Result<u16> {
        if self.generation == Generation::V9 { self.data.u16() } else { self.data.u8().map(u16::from) }
    }

    fn list(&mut self) -> Result<Vec<i32>> {
        packet::read(self.data, self.generation)
    }

    fn lag1(&mut self) -> Result<Vec<i32>> {
        packet::read_lag1(self.data, self.generation)
    }

    /// What comes before the topology, the same for all shapes.
    fn header(&mut self) -> Result<()> {
        self.data.i32()?;
        self.version()?;
        self.version()?;
        self.data.u64()?;
        if self.generation == Generation::V10 {
            // The rest is an element within the element.
            const ELEMENT_HEADER: usize = 4 + 16 + 1 + 4;
            self.data.take(ELEMENT_HEADER)?;
        }
        self.version()?;
        if self.has_checksum {
            self.data.u32()?;
        }
        self.version()?;
        Ok(())
    }

    fn mesh(mut self) -> Result<Shape> {
        self.header()?;
        let mut symbols = Symbols::default();
        for list in &mut symbols.degrees {
            *list = self.list()?;
        }
        symbols.valences = self.list()?;
        let faces = self.list()?;
        self.list()?;
        for list in &mut symbols.masks {
            *list = self.list()?;
        }
        symbols.long_masks = self.long_masks()?;
        symbols.huge_masks = self.data.words()?;
        symbols.split_points = self.lag1()?;
        symbols.split_positions = self.list()?;
        self.data.u32()?;
        if faces.len() != symbols.valences.len() {
            return Err(BAD_SHAPE);
        }

        let bindings = Bindings(self.data.u64()?);
        self.data.u32()?;
        let points = self.data.u32()? as usize;
        if points == 0 {
            return Ok(Shape::default());
        }
        let records = self.data.u32()? as usize;
        let coordinates = self.coordinates()?;
        let normals = if bindings.normals() { self.normals()? } else { Vec::new() };
        let colors = if bindings.colors() { self.colors()? } else { Vec::new() };

        let polygons = topology::polygons(&symbols)?;
        if polygons.point_count != points || coordinates.len() != points {
            return Err(BAD_SHAPE);
        }
        let mut shape = Shape::default();
        let mut add = |corners: &[u32]| {
            for (polygon, face) in faces.iter().enumerate() {
                // A negative face only closes the holes of the surface.
                let Ok(face) = u32::try_from(*face) else { continue };
                let corners = &corners[polygons.starts[polygon] as usize..polygons.starts[polygon + 1] as usize];
                for pair in corners.get(1..).unwrap_or_default().windows(2) {
                    shape.triangles.push([corners[0], pair[0], pair[1]]);
                    shape.faces.push(face);
                }
            }
        };
        if normals.is_empty() && colors.is_empty() {
            add(&polygons.points);
            shape.positions = coordinates;
            return Ok(shape);
        }
        // Every attribute record belongs to one point.
        let fits = |count: usize| count == 0 || count == records;
        if polygons.attribute_count != records || !fits(normals.len()) || !fits(colors.len()) {
            return Err(BAD_SHAPE);
        }
        if polygons.attributes.iter().any(|a| *a as usize >= records) {
            return Err(BAD_SHAPE);
        }
        add(&polygons.attributes);
        shape.positions = polygons.attribute_points.iter().map(|p| coordinates[*p as usize]).collect();
        shape.normals = normals;
        shape.colors = colors;
        Ok(shape)
    }

    fn long_masks(&mut self) -> Result<Vec<u64>> {
        let join = |low: Vec<i32>, high: Vec<i32>, shift: u32| {
            if low.len() != high.len() {
                return Err(BAD_SHAPE);
            }
            Ok(low.into_iter().zip(high).map(|(l, h)| u64::from(l as u32) | u64::from(h as u32) << shift).collect::<Vec<_>>())
        };
        let low = self.list()?;
        let middle = self.list()?;
        if self.generation == Generation::V10 {
            return join(low, middle, 32);
        }
        let high = self.list()?;
        let mut masks = join(low, middle, 30)?;
        if masks.len() != high.len() {
            return Err(BAD_SHAPE);
        }
        for (mask, high) in masks.iter_mut().zip(high) {
            *mask |= u64::from(high as u32) << 60;
        }
        Ok(masks)
    }

    fn lines(mut self) -> Result<Shape> {
        self.header()?;
        self.data.take(12)?;
        let mut lists = [Vec::new(), Vec::new(), Vec::new()];
        for list in &mut lists {
            *list = if self.generation == Generation::V10 { self.lag1()? } else { self.list()? };
        }
        let [_, starts, vertices] = lists;
        self.data.u32()?;
        let bindings = Bindings(self.data.u64()?);
        self.data.u32()?;
        let records = self.data.u32()? as usize;
        if records == 0 {
            return Ok(Shape::default());
        }
        if self.generation == Generation::V9 {
            self.data.u32()?;
        }
        let repeats = self.list()?;
        self.data.u32()?;
        let coordinates = self.coordinates()?;
        if repeats.len() != coordinates.len() || repeats.iter().map(|r| i64::from(*r).max(0)).sum::<i64>() != records as i64 || records > 1 << 26 {
            return Err(BAD_SHAPE);
        }
        let positions: Vec<_> = coordinates.into_iter().zip(repeats).flat_map(|(p, count)| std::iter::repeat_n(p, count.max(0) as usize)).collect();
        if bindings.normals() {
            self.normals()?;
        }
        let colors = if bindings.colors() { self.colors()? } else { Vec::new() };
        let vertices = indices(vertices, records)?;
        let lines = starts
            .windows(2)
            .map(|range| vertices.get(range[0].max(0) as usize..range[1].max(0) as usize).map(<[u32]>::to_vec).ok_or(BAD_SHAPE))
            .collect::<Result<Vec<_>>>()?;
        Ok(Shape { positions, lines, colors: if colors.len() == records { colors } else { Vec::new() }, ..Shape::default() })
    }

    /// Numbers that are stored with all their bits.
    fn exact(&mut self, count: usize, lag1: bool) -> Result<Vec<f32>> {
        let split = self.generation == Generation::V9;
        let mut next = || if lag1 { self.lag1() } else { self.list() };
        let values: Vec<f32> = if split {
            let (exponents, mantissas) = (next()?, next()?);
            if exponents.len() != mantissas.len() {
                return Err(BAD_SHAPE);
            }
            exponents.into_iter().zip(mantissas).map(|(e, m)| f32::from_bits((e as u32) << 23 | m as u32 & 0x7f_ffff)).collect()
        } else {
            next()?.into_iter().map(|bits| f32::from_bits(bits as u32)).collect()
        };
        if values.len() == count { Ok(values) } else { Err(BAD_SHAPE) }
    }

    fn coordinates(&mut self) -> Result<Vec<[f32; 3]>> {
        let count = self.data.u32()? as usize;
        if self.data.u8()? != 3 {
            return Err(BAD_SHAPE);
        }
        let quantizers = [Quantizer::read(self.data)?, Quantizer::read(self.data)?, Quantizer::read(self.data)?];
        let mut axes = [Vec::new(), Vec::new(), Vec::new()];
        for (axis, quantizer) in axes.iter_mut().zip(&quantizers) {
            *axis = if quantizer.bits == 0 {
                self.exact(count, true)?
            } else {
                self.lag1()?.into_iter().map(quantizer.value()).collect()
            };
            if axis.len() != count {
                return Err(BAD_SHAPE);
            }
        }
        self.data.u32()?;
        Ok(interleave(axes))
    }

    fn normals(&mut self) -> Result<Vec<[f32; 3]>> {
        let count = self.data.u32()? as usize;
        if self.data.u8()? != 3 {
            return Err(BAD_SHAPE);
        }
        let bits = u32::from(self.data.u8()?);
        let normals = if bits == 0 {
            interleave([self.exact(count, false)?, self.exact(count, false)?, self.exact(count, false)?])
        } else if self.generation == Generation::V9 {
            deering(bits, [self.list()?, self.list()?, self.list()?, self.list()?])?
        } else {
            let table = Deering::new(bits)?;
            let mask = (1 << bits) - 1;
            self.list()?
                .into_iter()
                .map(|code| {
                    let code = code as u32;
                    table.normal(code >> (2 * bits + 3), code >> (2 * bits) & 7, code >> bits & mask, code & mask)
                })
                .collect()
        };
        self.data.u32()?;
        if normals.len() == count { Ok(normals) } else { Err(BAD_SHAPE) }
    }

    fn colors(&mut self) -> Result<Vec<[u8; 4]>> {
        let count = self.data.u32()? as usize;
        let components = usize::from(self.data.u8()?);
        let bits = self.data.u8()?;
        if !(3..=4).contains(&components) {
            return Err(BAD_SHAPE);
        }
        let colors: Vec<[u8; 4]> = if bits == 0 {
            let mut channels = [vec![], vec![], vec![], vec![1.0; if components == 3 { count } else { 0 }]];
            for channel in channels.iter_mut().take(components) {
                *channel = self.exact(count, false)?;
                if self.generation == Generation::V9 {
                    // A checksum of every channel, unlike for coordinates.
                    self.data.u32()?;
                }
            }
            let [r, g, b, a] = channels;
            (0..count).map(|i| [r[i], g[i], b[i], a[i]].map(level)).collect()
        } else {
            let quantizer = ColorQuantizer::read(self.data)?;
            if self.generation == Generation::V9 {
                quantizer.arrays([self.lag1()?, self.lag1()?, self.lag1()?, self.lag1()?])
            } else {
                quantizer.packed(&self.list()?)
            }
        };
        if colors.len() == count { Ok(colors) } else { Err(BAD_SHAPE) }
    }
}

fn interleave([x, y, z]: [Vec<f32>; 3]) -> Vec<[f32; 3]> {
    x.into_iter().zip(y).zip(z).map(|((x, y), z)| [x, y, z]).collect()
}

fn indices(list: Vec<i32>, count: usize) -> Result<Vec<u32>> {
    if list.iter().all(|i| (*i as u32 as usize) < count) { Ok(list.into_iter().map(|i| i as u32).collect()) } else { Err(BAD_SHAPE) }
}

/// Four quantizers for red, green, blue and alpha, or for hue, saturation,
/// value and alpha.
struct ColorQuantizer {
    hue: bool,
    channels: [Quantizer; 4],
}

impl ColorQuantizer {
    fn read(reader: &mut Reader) -> Result<Self> {
        let hue = reader.u8()? != 0;
        let channels = if hue {
            let bits: [u8; 4] = reader.array()?;
            if bits.iter().any(|b| *b > 32) {
                return Err(BAD_SHAPE);
            }
            [0, 1, 2, 3].map(|i| Quantizer { min: 0.0, max: if i == 0 { 6.0 } else { 1.0 }, bits: bits[i] })
        } else {
            [Quantizer::read(reader)?, Quantizer::read(reader)?, Quantizer::read(reader)?, Quantizer::read(reader)?]
        };
        Ok(Self { hue, channels })
    }

    fn color(&self, codes: [i32; 4]) -> [u8; 4] {
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| self.channels[i].value()(codes[i]));
        let alpha = if self.channels[3].bits == 0 { 1.0 } else { d };
        if !self.hue {
            return [a, b, c, alpha].map(level);
        }
        let (hue, saturation, value) = (a.clamp(0.0, 6.0), b, c);
        // Each channel follows the same curve, a third of the circle apart.
        let channel = |shift: f32| {
            let k = (shift + hue) % 6.0;
            value - value * saturation * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        [channel(5.0), channel(3.0), channel(1.0), alpha].map(level)
    }

    fn arrays(&self, [a, b, c, d]: [Vec<i32>; 4]) -> Vec<[u8; 4]> {
        let alpha = d.into_iter().chain(std::iter::repeat(0));
        a.into_iter().zip(b).zip(c).zip(alpha).map(|(((a, b), c), d)| self.color([a, b, c, d])).collect()
    }

    /// Codes with all four channels in one number, alpha in the lowest bits.
    fn packed(&self, codes: &[i32]) -> Vec<[u8; 4]> {
        codes
            .iter()
            .map(|code| {
                let mut rest = u64::from(*code as u32);
                let mut codes = [0; 4];
                for (code, channel) in codes.iter_mut().zip(&self.channels).rev() {
                    *code = (rest & ((1u64 << channel.bits) - 1)) as i32;
                    rest >>= channel.bits;
                }
                self.color(codes)
            })
            .collect()
    }
}

/// Normals as angles within one of 48 equal patches of the sphere.
struct Deering {
    /// Cosine and sine of every angle.
    theta: Vec<(f32, f32)>,
    psi: Vec<(f32, f32)>,
}

impl Deering {
    fn new(bits: u32) -> Result<Self> {
        const MAX_PSI: f64 = 0.615_479_709;
        if !(1..=13).contains(&bits) {
            return Err(BAD_SHAPE);
        }
        let steps = 1 << bits;
        let angles = |angle: &dyn Fn(f64) -> f64| {
            (0..=steps + 1)
                .map(|i| {
                    let (sin, cos) = angle(f64::from(i) / f64::from(steps)).sin_cos();
                    (cos as f32, sin as f32)
                })
                .collect()
        };
        Ok(Self { theta: angles(&|part| (MAX_PSI * (1.0 - part)).tan().clamp(-1.0, 1.0).asin()), psi: angles(&|part| MAX_PSI * part) })
    }

    fn normal(&self, sextant: u32, octant: u32, theta: u32, psi: u32) -> [f32; 3] {
        let last = self.theta.len() - 1;
        let (cos_theta, sin_theta) = self.theta[last.min((theta as usize).saturating_add((sextant & 1) as usize))];
        let (cos_psi, sin_psi) = self.psi[last.min(psi as usize)];
        let (x, y, z) = (cos_theta * cos_psi, sin_psi, sin_theta * cos_psi);
        let [x, y, z] = match sextant {
            0 => [x, y, z],
            1 => [z, y, x],
            2 => [y, z, x],
            3 => [y, x, z],
            4 => [z, x, y],
            _ => [x, z, y],
        };
        let sign = |bit: u32, value: f32| if octant & bit == 0 { -value } else { value };
        [sign(4, x), sign(2, y), sign(1, z)]
    }
}

fn deering(bits: u32, [sextants, octants, thetas, psis]: [Vec<i32>; 4]) -> Result<Vec<[f32; 3]>> {
    let table = Deering::new(bits)?;
    let codes = sextants.into_iter().zip(octants).zip(thetas.into_iter().zip(psis));
    Ok(codes.map(|((s, o), (t, p))| table.normal(s as u32, o as u32, t as u32, p as u32)).collect())
}

/// The layout of version 8: strips of vertices, with their data once for each
/// vertex or shared through an index.
fn indexed(reader: &mut Reader, form: Form) -> Result<Shape> {
    const PER_VERTEX: u8 = 1;
    let list = |reader: &mut Reader| packet::read(reader, Generation::V8);
    let lag1 = |reader: &mut Reader| packet::read_lag1(reader, Generation::V8);
    reader.take(2 + 4 + 4 + 2 + 2)?;
    let [normal, texture, color]: [u8; 3] = reader.array()?;
    let [bits, ..]: [u8; 4] = reader.array()?;
    let mut starts = list(reader)?;
    packet::undo_stride1(&mut starts);

    let mut shape = Shape::default();
    let vertices: Vec<u32>;
    if bits == 0 {
        let raw = raw_vertices(reader)?;
        let mut floats = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let stride = 4 * (3 + if texture != 0 { 2 } else { 0 } + if color != 0 { 3 } else { 0 } + if normal != 0 { 3 } else { 0 });
        let three = |floats: &mut dyn Iterator<Item = f32>| [(); 3].map(|()| floats.next().unwrap_or(0.0));
        for _ in 0..raw.len() / stride {
            if texture != 0 {
                floats.by_ref().take(2).for_each(drop);
            }
            if color != 0 {
                let [r, g, b] = three(&mut floats);
                shape.colors.push([r, g, b, 1.0].map(level));
            }
            if normal != 0 {
                shape.normals.push(three(&mut floats));
            }
            shape.positions.push(three(&mut floats));
        }
        vertices = (0..shape.positions.len() as u32).collect();
    } else {
        let quantizers = [Quantizer::read(reader)?, Quantizer::read(reader)?, Quantizer::read(reader)?];
        let count = reader.u32()? as usize;
        let mut axes = [Vec::new(), Vec::new(), Vec::new()];
        for (axis, quantizer) in axes.iter_mut().zip(&quantizers) {
            *axis = lag1(reader)?.into_iter().map(quantizer.value()).collect();
            if axis.len() != count {
                return Err(BAD_SHAPE);
            }
        }
        shape.positions = interleave(axes);
        if normal != 0 {
            let bits = u32::from(reader.u8()?);
            reader.u32()?;
            shape.normals = deering(bits, [lag1(reader)?, lag1(reader)?, lag1(reader)?, lag1(reader)?])?;
        }
        if texture != 0 {
            reader.take(2 * 9 + 1)?;
            lag1(reader)?;
            lag1(reader)?;
        }
        if color != 0 {
            let quantizer = ColorQuantizer::read(reader)?;
            reader.take(2)?;
            let arrays = reader.u8()? != 0;
            shape.colors = if arrays {
                quantizer.arrays([lag1(reader)?, lag1(reader)?, lag1(reader)?, lag1(reader)?])
            } else {
                quantizer.packed(&list(reader)?)
            };
        }
        let mut list = list(reader)?;
        packet::undo_strip_index(&mut list);
        vertices = indices(list, count)?;
    }
    // Normals per face are left to be computed again.
    if normal != PER_VERTEX || shape.normals.len() != shape.positions.len() {
        shape.normals.clear();
    }
    if color != PER_VERTEX || shape.colors.len() != shape.positions.len() {
        shape.colors.clear();
    }

    for range in starts.windows(2) {
        let primitive = vertices.get(range[0].max(0) as usize..range[1].max(0) as usize).ok_or(BAD_SHAPE)?;
        match form {
            Form::Lines => shape.lines.push(primitive.to_vec()),
            Form::Strips => shape.triangles.extend(primitive.windows(3).enumerate().map(|(i, t)| {
                // Every second triangle of a strip runs the other way round.
                if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] }
            })),
            Form::Polygons => {
                for pair in primitive.get(1..).unwrap_or_default().windows(2) {
                    shape.triangles.push([primitive[0], pair[0], pair[1]]);
                }
            }
        }
    }
    shape.triangles.retain(|[a, b, c]| a != b && b != c && c != a);
    Ok(shape)
}

fn raw_vertices(reader: &mut Reader) -> Result<Vec<u8>> {
    let size = reader.u32()? as usize;
    let packed = reader.i32()?;
    let data = reader.take(packed.unsigned_abs() as usize)?;
    let raw = if packed < 0 {
        data.to_vec()
    } else {
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, MAX_RAW).map_err(|_| BAD_SHAPE)?
    };
    if raw.len() == size { Ok(raw) } else { Err(BAD_SHAPE) }
}
