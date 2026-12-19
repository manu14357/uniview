//! EMF and WMF pictures: drawing commands of Windows.

use crate::list::List;
use crate::media::Media;

#[derive(Debug, Default)]
pub struct Metafile {
    pub list: List,
    pub width: f32,
    pub height: f32,
}

impl Metafile {
    pub fn read(_bytes: &[u8], _media: &Media) -> Option<Self> {
        None
    }
}
