//! EMF and WMF pictures: drawing commands of Windows, painted again as
//! commands of the display list, so that they stay sharp at any size.

mod dib;
mod emf;
mod gdi;
mod wmf;

use crate::data::Data;
use crate::list::List;
use crate::media::Media;

#[derive(Debug, Default)]
pub struct Metafile {
    pub list: List,
    /// Its size in CSS pixels, from 0/0.
    pub width: f32,
    pub height: f32,
}

/// A bitmap without the start of its file, as a file that browsers can show.
pub fn bitmap_file(bitmap: &[u8]) -> Option<Vec<u8>> {
    dib::packed(bitmap, false)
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

#[cfg(test)]
mod tests;
