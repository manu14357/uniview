//! Reading old binary files.

/// Little-endian numbers of a file. What is not there is 0.
#[derive(Clone, Copy, Debug)]
pub struct Data<'a>(pub &'a [u8]);

impl<'a> Data<'a> {
    fn bytes<const N: usize>(self, at: usize) -> [u8; N] {
        let found = at.checked_add(N).and_then(|end| self.0.get(at..end));
        found.and_then(|bytes| bytes.try_into().ok()).unwrap_or([0; N])
    }

    pub fn u8(self, at: usize) -> u8 {
        self.0.get(at).copied().unwrap_or(0)
    }

    pub fn u16(self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes(at))
    }

    pub fn i16(self, at: usize) -> i16 {
        i16::from_le_bytes(self.bytes(at))
    }

    pub fn u32(self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes(at))
    }

    pub fn i32(self, at: usize) -> i32 {
        i32::from_le_bytes(self.bytes(at))
    }

    pub fn f32(self, at: usize) -> f32 {
        let value = f32::from_le_bytes(self.bytes(at));
        if value.is_finite() { value } else { 0.0 }
    }

    /// As much of the range as there is.
    pub fn part(self, at: usize, length: usize) -> &'a [u8] {
        let start = at.min(self.0.len());
        &self.0[start..start.saturating_add(length).min(self.0.len())]
    }

    pub fn len(self) -> usize {
        self.0.len()
    }

    pub fn is_empty(self) -> bool {
        self.0.is_empty()
    }
}
