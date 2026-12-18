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
pub fn vector(data: &[u8; 12]) -> [f32; 3] {
    let [a, b, c, d, e, f, g, h, i, j, k, l] = *data;
    [f32::from_le_bytes([a, b, c, d]), f32::from_le_bytes([e, f, g, h]), f32::from_le_bytes([i, j, k, l])]
}

/// Text of two bytes a character.
pub fn utf16(data: &[u8]) -> String {
    let units = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// The first place from `from` on, but before `end`, with these bytes.
pub fn find(data: &[u8], what: &[u8], from: usize, end: usize) -> Option<usize> {
    let first = *what.first()?;
    let mut at = from;
    loop {
        // Looking for one byte is a lot faster than for all of them.
        at += data.get(at..end.min(data.len()))?.iter().position(|byte| *byte == first)?;
        let found = data[at..end.min(data.len())].get(..what.len())?;
        if found == what {
            return Some(at);
        }
        at += 1;
    }
}

/// Takes one value after the other.
#[derive(Clone)]
pub struct Reader<'a> {
    pub data: &'a [u8],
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

    pub fn skip(&mut self, length: usize) -> Option<()> {
        self.take(length).map(|_| ())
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

    /// A number that is 0 or 1.
    pub fn flag(&mut self) -> Option<bool> {
        let value = self.u32()?;
        (value < 2).then_some(value == 1)
    }

    /// Text after a mark and the number of its characters.
    pub fn text(&mut self) -> Option<String> {
        self.raw_text().map(utf16)
    }

    pub fn raw_text(&mut self) -> Option<&'a [u8]> {
        (self.take(3)? == [0xff, 0xfe, 0xff]).then_some(())?;
        let length = match self.u8()? {
            0xff => self.u16()?.into(),
            short => usize::from(short),
        };
        self.take(length * 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_framed_text() {
        let mut data = vec![0xff, 0xfe, 0xff, 2, b'A', 0, 0xe9, 0, 0xff, 0xfe, 0xff, 0xff, 1, 0, b'B', 0];
        let mut reader = Reader::new(&data, 0);
        assert_eq!((reader.text().as_deref(), reader.text().as_deref()), (Some("A\u{e9}"), Some("B")));
        data[11] = 200;
        assert_eq!(Reader::new(&data, 8).text(), None);
        assert_eq!(find(&data, &[0xff, 0xfe], 1, 99), Some(8));
        assert_eq!(find(&data, &[0xff, 0xfe], 1, 9), None);
    }
}
