//! Numbers one after the other, as binary files have them: the low byte first.

/// Reads from the front. `None` once there is too little left.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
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

    pub fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_le_bytes)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The 16-bit number at a place, or 0 when the data ends before it.
pub fn u16_at(data: &[u8], at: usize) -> u16 {
    Bytes(data.get(at..).unwrap_or(&[])).u16().unwrap_or(0)
}

pub fn u32_at(data: &[u8], at: usize) -> u32 {
    Bytes(data.get(at..).unwrap_or(&[])).u32().unwrap_or(0)
}

/// UTF-16 without the zeros that some programs fill fields up with.
pub fn utf16(bytes: &[u8]) -> String {
    let mut text = uniview_cfb::text::decode_utf16_le(bytes);
    text.truncate(text.trim_end_matches('\0').len());
    text
}

/// A number in four bytes: a whole one or the upper half of a `f64`, and
/// perhaps a hundred times too large.
pub fn rk(n: u32) -> f64 {
    let value = match n & 2 {
        0 => f64::from_bits(u64::from(n & !3) << 32),
        _ => f64::from(n as i32 >> 2),
    };
    if n & 1 != 0 { value / 100.0 } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_numbers() {
        let whole = |n: i32| (n << 2) as u32 | 2;
        assert_eq!(rk(whole(12345)), 12345.0);
        assert_eq!(rk(whole(-7)), -7.0);
        assert_eq!(rk(whole(12345) | 1), 123.45);
        assert_eq!(rk((1.5f64.to_bits() >> 32) as u32), 1.5);
        assert_eq!(rk((150f64.to_bits() >> 32) as u32 | 1), 1.5);
    }

    #[test]
    fn nothing_is_read_beyond_the_end() {
        let mut b = Bytes(&[1, 0, 2]);
        assert_eq!((b.u16(), b.u16(), b.u8(), b.u8()), (Some(1), None, Some(2), None));
        assert_eq!((u16_at(&[1], 0), u32_at(&[0, 1, 0, 0, 0], 1)), (0, 1));
    }
}
