//! Bounds-checked reading of little-endian data.

/// What is wrong with a piece of the file, in a few words.
pub type Fault = &'static str;
pub type Result<T> = std::result::Result<T, Fault>;

pub const CUT_SHORT: Fault = "data ends too early";

pub type Guid = [u8; 16];

#[derive(Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

macro_rules! number {
    ($name:ident, $type:ty) => {
        pub fn $name(&mut self) -> Result<$type> {
            self.array().map(<$type>::from_le_bytes)
        }
    };
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    pub fn left(&self) -> usize {
        self.data.len() - self.at
    }

    /// Everything that was not read yet.
    pub fn rest(&self) -> &'a [u8] {
        &self.data[self.at..]
    }

    pub fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let part = self.rest().get(..count).ok_or(CUT_SHORT)?;
        self.at += count;
        Ok(part)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let part = self.rest().first_chunk::<N>().ok_or(CUT_SHORT)?;
        self.at += N;
        Ok(*part)
    }

    number!(u8, u8);
    number!(u16, u16);
    number!(u32, u32);
    number!(i32, i32);
    number!(u64, u64);
    number!(f32, f32);
    number!(f64, f64);

    pub fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = self.f32()?;
        }
        Ok(values)
    }

    /// The length of a list whose entries take at least `size` bytes each.
    pub fn count(&mut self, size: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        if count > self.left() / size {
            return Err(CUT_SHORT);
        }
        Ok(count)
    }

    pub fn words(&mut self) -> Result<Vec<i32>> {
        let count = self.count(4)?;
        self.word_array(count)
    }

    pub fn word_array(&mut self, count: usize) -> Result<Vec<i32>> {
        let bytes = self.take(count.checked_mul(4).ok_or(CUT_SHORT)?)?;
        Ok(bytes.chunks_exact(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
    }

    /// A UTF-16 string with its length in front.
    pub fn string(&mut self) -> Result<String> {
        let count = self.count(2)?;
        let units = self.take(count * 2)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        Ok(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect())
    }
}
