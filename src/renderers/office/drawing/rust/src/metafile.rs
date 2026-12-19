//! EMF and WMF pictures: drawing commands of Windows, painted again as
//! commands of the display list, so that they stay sharp at any size.

mod dib;
mod emf;
mod gdi;
mod wmf;

use crate::list::List;
use crate::media::Media;

#[derive(Debug, Default)]
pub struct Metafile {
    pub list: List,
    /// Its size in CSS pixels, from 0/0.
    pub width: f32,
    pub height: f32,
}

/// No metafile is drawn for longer than this many commands.
const MOST_RECORDS: usize = 2_000_000;

impl Metafile {
    /// `None` if it is something else, or has nothing that can be drawn.
    /// Bitmaps inside it become pictures of `media`.
    pub fn read(bytes: &[u8], media: &Media) -> Option<Self> {
        let data = Data(bytes);
        let drawing = if data.u32(0) == 1 && data.u32(40) == emf::SIGNATURE { emf::read(data, media) } else { wmf::read(data, media) }?;
        (!drawing.list.is_empty()).then_some(drawing)
    }
}

/// Little-endian numbers of a file. What is not there is 0.
#[derive(Clone, Copy, Debug)]
struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    fn bytes<const N: usize>(self, at: usize) -> [u8; N] {
        let found = at.checked_add(N).and_then(|end| self.0.get(at..end));
        found.and_then(|bytes| bytes.try_into().ok()).unwrap_or([0; N])
    }

    fn u8(self, at: usize) -> u8 {
        self.0.get(at).copied().unwrap_or(0)
    }

    fn u16(self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes(at))
    }

    fn i16(self, at: usize) -> i16 {
        i16::from_le_bytes(self.bytes(at))
    }

    fn u32(self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes(at))
    }

    fn i32(self, at: usize) -> i32 {
        i32::from_le_bytes(self.bytes(at))
    }

    fn f32(self, at: usize) -> f32 {
        let value = f32::from_le_bytes(self.bytes(at));
        if value.is_finite() { value } else { 0.0 }
    }

    /// As much of the range as there is.
    fn part(self, at: usize, length: usize) -> &'a [u8] {
        let start = at.min(self.0.len());
        &self.0[start..start.saturating_add(length).min(self.0.len())]
    }

    fn len(self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests;
