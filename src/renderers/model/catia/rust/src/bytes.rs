//! Bounds-checked reading of the numbers and lists in CATIA's streams.

/// A place in a stream. Every method moves on over what it reads, and gives
/// `None` where the stream ends too early.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    pub data: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }

    pub fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let bytes = self.data.get(self.at..)?.get(..length)?;
        self.at += length;
        Some(bytes)
    }

    pub fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = *self.data.get(self.at..)?.first_chunk()?;
        self.at += N;
        Some(bytes)
    }

    pub fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.bytes().map(|[byte]| byte)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    pub fn f64(&mut self) -> Option<f64> {
        self.bytes().map(f64::from_le_bytes)
    }

    pub fn point(&mut self) -> Option<[f32; 3]> {
        let bytes: [u8; 12] = self.bytes()?;
        let value = |i: usize| f32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        Some([value(0), value(4), value(8)])
    }

    /// One byte, or four behind a 255.
    pub fn count(&mut self) -> Option<usize> {
        match self.byte()? {
            255 => self.u32().map(|count| count as usize),
            short => Some(usize::from(short)),
        }
    }

    /// `count` numbers of `size` bytes, only once it is known that the stream
    /// holds them all.
    pub fn list(&mut self, count: usize, size: usize) -> Option<&'a [u8]> {
        self.take(count.checked_mul(size)?)
    }
}

pub fn u32_le(data: &[u8], at: usize) -> Option<u32> {
    Reader::new(data, at).u32()
}

pub fn u32_be(data: &[u8], at: usize) -> Option<u32> {
    u32_le(data, at).map(u32::swap_bytes)
}

/// Old files have names in the letters of western Europe.
pub fn to_text(bytes: &[u8]) -> String {
    let latin = || bytes.iter().map(|byte| char::from(*byte)).collect();
    std::str::from_utf8(bytes).map_or_else(|_| latin(), str::to_owned)
}

/// Where `what` occurs in `data`, from the front.
pub fn find_all<'a>(data: &'a [u8], what: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let mut at = 0;
    std::iter::from_fn(move || loop {
        let found = at + find_byte(data.get(at..)?, what[0])?;
        at = found + 1;
        if data[found..].starts_with(what) {
            return Some(found);
        }
    })
}

/// Looks at eight bytes at a time, as the data can be many megabytes.
fn find_byte(data: &[u8], byte: u8) -> Option<usize> {
    const LOW: u64 = u64::from_ne_bytes([0x01; 8]);
    const HIGH: u64 = u64::from_ne_bytes([0x80; 8]);
    let wanted = u64::from_ne_bytes([byte; 8]);
    // Bytes that are the wanted one become 0, and only then is the result not 0.
    let without = data.chunks_exact(8).take_while(|chunk| {
        let rest = chunk.first_chunk().map_or(0, |chunk| u64::from_ne_bytes(*chunk)) ^ wanted;
        rest.wrapping_sub(LOW) & !rest & HIGH == 0
    });
    let start = without.count() * 8;
    Some(start + data[start..].iter().position(|b| *b == byte)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_at_the_end() {
        let mut reader = Reader::new(&[3, 255, 0, 1, 0, 0, 255, 1], 0);
        assert_eq!(reader.count(), Some(3));
        assert_eq!(reader.count(), Some(256));
        assert_eq!(reader.count(), None);
        assert_eq!(Reader::new(&[0; 8], 0).list(usize::MAX, 4), None);
        assert_eq!(Reader::new(&[0; 8], 9).take(0), None);
    }

    #[test]
    fn finds_bytes_anywhere() {
        let mut data = vec![7; 40];
        for at in [0, 5, 13, 38] {
            data[at..at + 2].copy_from_slice(&[1, 2]);
        }
        data[39] = 1;
        assert_eq!(find_all(&data, &[1, 2]).collect::<Vec<_>>(), [0, 5, 13]);
    }
}
