//! Reads the pieces a 3dm file is made of: numbers, chunks, objects and
//! compressed blocks. Every read is checked against the end of its chunk.

use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};

pub const MAGIC: &[u8] = b"3D Geometry File Format ";
/// Chunks of this bit hold a number and no content.
const SHORT: u32 = 0x8000_0000;
pub const CLASS: u32 = 0x0002_7ffa;
const CLASS_UUID: u32 = 0x0002_fffb;
const CLASS_DATA: u32 = 0x0002_fffc;

pub type Uuid = [u8; 16];

/// A cursor in a part of the file. `None` means the part ended too soon.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    data: &'a [u8],
    /// Newer files have chunk lengths of 8 bytes.
    wide: bool,
}

pub struct Chunk<'a> {
    pub code: u32,
    pub value: i64,
    pub body: Reader<'a>,
    /// The whole chunk with its head.
    pub bytes: &'a [u8],
}

/// An object of one of Rhino's classes.
pub struct Object<'a> {
    /// First part of the class's UUID, which no two classes share.
    pub class: u32,
    pub data: Reader<'a>,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8], wide: bool) -> Self {
        Self { data, wide }
    }

    pub fn left(&self) -> usize {
        self.data.len()
    }

    pub fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.data.split_at_checked(count)?;
        self.data = tail;
        Some(head)
    }

    pub fn skip(&mut self, count: usize) -> Option<()> {
        self.bytes(count).map(|_| ())
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.array::<1>().map(|b| b[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn i32(&mut self) -> Option<i32> {
        self.array().map(i32::from_le_bytes)
    }

    /// A finite number.
    pub fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_le_bytes).filter(|v| v.is_finite())
    }

    pub fn numbers<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = self.f64()?;
        }
        Some(values)
    }

    pub fn uuid(&mut self) -> Option<Uuid> {
        self.array()
    }

    /// A number of items of at least `size` bytes each, all still to come.
    pub fn count(&mut self, size: usize) -> Option<usize> {
        let count = usize::try_from(self.i32()?).ok()?;
        (count <= self.left() / size.max(1)).then_some(count)
    }

    pub fn list(&mut self) -> Option<Vec<f64>> {
        let count = self.count(8)?;
        (0..count).map(|_| self.f64()).collect()
    }

    pub fn string(&mut self) -> Option<String> {
        let count = self.count(2)?;
        let units: Vec<_> = self.bytes(count * 2)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        Some(String::from_utf16_lossy(units.strip_suffix(&[0]).unwrap_or(&units)))
    }

    pub fn chunk(&mut self) -> Option<Chunk<'a>> {
        let start = self.data;
        let code = self.u32()?;
        let value = if self.wide { i64::from_le_bytes(self.array()?) } else { i64::from(self.i32()?) };
        let length = if code & SHORT != 0 || value < 0 { 0 } else { usize::try_from(value).ok()? };
        let body = Reader { data: self.bytes(length)?, wide: self.wide };
        Some(Chunk { code, value, body, bytes: &start[..start.len() - self.left()] })
    }

    /// The chunks up to the end or the first broken one.
    pub fn chunks(mut self) -> impl Iterator<Item = Chunk<'a>> {
        std::iter::from_fn(move || self.chunk())
    }

    /// A chunk that starts with its version, which has to be 1.x: gives x and
    /// the rest.
    pub fn versioned(&mut self) -> Option<(i32, Reader<'a>)> {
        let mut body = self.chunk()?.body;
        (body.i32()? == 1).then_some(())?;
        Some((body.i32()?, body))
    }

    /// An object; `Some(None)` is a place in a list that was left empty.
    pub fn object(&mut self) -> Option<Option<Object<'a>>> {
        let chunk = self.chunk()?;
        if chunk.code != CLASS {
            return None;
        }
        let (mut class, mut data) = (0, None);
        for part in chunk.body.chunks() {
            match part.code {
                CLASS_UUID => class = part.body.clone().u32()?,
                CLASS_DATA => {
                    data = Some(part.body);
                    break;
                }
                _ => {}
            }
        }
        Some(data.map(|data| Object { class, data }))
    }

    /// A block of `size` bytes, packed or not; `Some(None)` if it was left out.
    pub fn buffer(&mut self, size: usize) -> Option<Option<Vec<u8>>> {
        /// The most that zlib can make out of one byte.
        const RATIO: usize = 1032;
        let stored = self.u32()? as usize;
        if stored == 0 {
            return Some(None);
        }
        self.u32()?; // checksum
        let packed = match self.u8()? {
            0 => return Some(Some(self.bytes(stored)?.to_vec()).filter(|b| b.len() == size)),
            1 => self.chunk()?.body.data,
            _ => return None,
        };
        if stored != size || size / RATIO > packed.len() {
            return Some(None);
        }
        let mut out = vec![0; size];
        let flags = inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        let (_, _, written) = decompress(&mut Box::<DecompressorOxide>::default(), packed, &mut out, 0, flags);
        Some((written == size).then_some(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn reads_chunks_of_both_widths() {
        for wide in [false, true] {
            let mut data = chunk(0x10, &[1, 2, 3], wide);
            data.extend(chunk(0x20, &[], wide));
            let found: Vec<_> = Reader::new(&data, wide).chunks().map(|c| (c.code, c.body.left(), c.bytes.len())).collect();
            let head = if wide { 12 } else { 8 };
            assert_eq!(found, [(0x10, 3, head + 3), (0x20, 0, head)]);
        }
    }

    #[test]
    fn stops_at_a_chunk_longer_than_the_file() {
        let data = [0x10, 0, 0, 0, 0xff, 0xff, 0, 0, 1, 2];
        assert_eq!(Reader::new(&data, false).chunks().count(), 0);
        assert!(Reader::new(&[0xff, 0xff, 0xff, 0x7f], false).count(1).is_none());
    }

    #[test]
    fn unpacks_a_block_only_in_its_stated_size() {
        let data: Vec<u8> = (0..200).map(|i| (i % 7) as u8).collect();
        let packed = buffer(&data, true);
        assert_eq!(Reader::new(&packed, true).buffer(200), Some(Some(data.clone())));
        assert_eq!(Reader::new(&packed, true).buffer(100), Some(None));
        let huge = [&u32::MAX.to_le_bytes()[..], &packed[4..]].concat();
        assert_eq!(Reader::new(&huge, true).buffer(u32::MAX as usize), Some(None));
    }

    #[test]
    fn reads_text() {
        assert_eq!(Reader::new(&text("Dächer"), true).string().as_deref(), Some("Dächer"));
        assert_eq!(Reader::new(&text(""), true).string().as_deref(), Some(""));
    }
}
