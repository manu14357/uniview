//! Bounds-checked numbers and text at a place in the data.

pub fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..)?.first_chunk().map(|b| u16::from_le_bytes(*b))
}

pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..)?.first_chunk().map(|b| u32::from_le_bytes(*b))
}

pub fn f64_at(data: &[u8], at: usize) -> Option<f64> {
    data.get(at..)?.first_chunk().map(|b| f64::from_le_bytes(*b))
}

/// A direction or a point of three 32-bit numbers.
pub fn vector(data: &[u8]) -> Option<[f32; 3]> {
    let bytes: &[u8; 12] = data.first_chunk()?;
    Some([0, 4, 8].map(|i| f32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]])))
}

/// Text of two bytes a character.
pub fn utf16(data: &[u8]) -> String {
    let units = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// Takes one value after the other.
#[derive(Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }

    pub fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let bytes = self.data.get(self.at..self.at.checked_add(length)?)?;
        self.at += length;
        Some(bytes)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).and_then(|b| u16_at(b, 0))
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take(4).and_then(|b| u32_at(b, 0))
    }

    pub fn f64(&mut self) -> Option<f64> {
        self.take(8).and_then(|b| f64_at(b, 0))
    }

    /// A number of things, which none of the files has more of than bytes.
    pub fn count(&mut self) -> Option<usize> {
        let count = self.u32()? as usize;
        (count <= self.data.len()).then_some(count)
    }

    /// Text after the number of its characters.
    pub fn text(&mut self) -> Option<String> {
        let length = self.count()?;
        self.take(length * 2).map(utf16)
    }
}
