//! The two ways the same values are written: as text and as binary data.

/// What an unknown real number is written as.
pub const UNKNOWN: f64 = -3.141_58e13;

pub trait Source {
    /// A byte, such as a count of fields.
    fn byte(&mut self) -> Option<u32>;
    fn letter(&mut self) -> Option<u8>;
    /// A letter within a row of letters, where a space is one, too.
    fn next_letter(&mut self) -> Option<u8>;
    fn flag(&mut self) -> Option<bool>;
    fn short(&mut self) -> Option<i32>;
    fn integer(&mut self) -> Option<i32>;
    /// The number of a node, or 0 for none.
    fn link(&mut self) -> Option<u32>;
    fn real(&mut self) -> Option<f64>;
    /// Numbers that a text may leave out together.
    fn reals(&mut self, count: u8, out: &mut Vec<f64>) -> Option<()>;
    /// A name with its length before it, as a byte in binary data.
    fn name(&mut self) -> Option<&str>;
    /// The same with a longer length, as the header has it.
    fn title(&mut self) -> Option<String>;
    /// How much is left: no list can have more values than this.
    fn left(&self) -> usize;
}

pub struct Binary<'a> {
    data: &'a [u8],
    at: usize,
    is_little: bool,
}

impl<'a> Binary<'a> {
    pub fn new(data: &'a [u8], at: usize, is_little: bool) -> Self {
        Self { data, at, is_little }
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut bytes = *self.data.get(self.at..)?.first_chunk::<N>()?;
        self.at += N;
        if self.is_little {
            bytes.reverse();
        }
        Some(bytes)
    }

    fn text(&mut self, length: usize) -> Option<&'a str> {
        let text = self.data.get(self.at..self.at.checked_add(length)?)?;
        self.at += length;
        std::str::from_utf8(text).ok()
    }
}

impl Source for Binary<'_> {
    fn byte(&mut self) -> Option<u32> {
        self.letter().map(u32::from)
    }

    fn letter(&mut self) -> Option<u8> {
        self.take::<1>().map(|[byte]| byte)
    }

    fn next_letter(&mut self) -> Option<u8> {
        self.letter()
    }

    fn flag(&mut self) -> Option<bool> {
        match self.letter()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn short(&mut self) -> Option<i32> {
        self.take().map(|bytes| i16::from_be_bytes(bytes).into())
    }

    fn integer(&mut self) -> Option<i32> {
        self.take().map(i32::from_be_bytes)
    }

    fn link(&mut self) -> Option<u32> {
        // One more than the number. A large one takes two shorts.
        const PART: i32 = 32_767;
        let low = self.short()?;
        // Some programs write no link as 0, as in text.
        if low == 0 {
            return Some(0);
        }
        let value = if low >= 0 { low } else { self.short().filter(|high| *high >= 0)? * PART - low };
        u32::try_from(value - 1).ok()
    }

    fn real(&mut self) -> Option<f64> {
        self.take().map(f64::from_be_bytes)
    }

    fn reals(&mut self, count: u8, out: &mut Vec<f64>) -> Option<()> {
        for _ in 0..count {
            out.push(self.real()?);
        }
        Some(())
    }

    fn name(&mut self) -> Option<&str> {
        let length = self.byte()?;
        self.text(length as usize)
    }

    fn title(&mut self) -> Option<String> {
        let length = usize::try_from(self.integer()?).ok()?;
        self.text(length).map(str::to_owned)
    }

    fn left(&self) -> usize {
        self.data.len() - self.at
    }
}

/// Values with a space after each, except for letters and flags. Lines end
/// after 80 letters wherever that is, also within a number.
pub struct Text {
    data: Vec<u8>,
    at: usize,
}

impl Text {
    /// With `is_trimmed`, the spaces that were at the ends of the lines are
    /// missing, which other programs do to text files, or the lines end only
    /// between values.
    pub fn new(text: &[u8], is_trimmed: bool) -> Self {
        const LINE: usize = 80;
        let is_free = is_trimmed && text.split(|byte| *byte == b'\n').any(|line| line.trim_ascii_end().len() > LINE);
        let mut data = Vec::with_capacity(text.len());
        for line in text.split_inclusive(|byte| *byte == b'\n') {
            let is_whole = line.ends_with(b"\n");
            let line = line.strip_suffix(b"\n").unwrap_or(line);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            data.extend_from_slice(line);
            if is_trimmed && is_whole && (is_free || line.len() < LINE) {
                data.push(b' ');
            }
        }
        Self { data, at: 0 }
    }

    /// Not all programs write as few spaces as Parasolid.
    fn skip_spaces(&mut self) {
        while self.data.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
    }

    fn word(&mut self) -> Option<&[u8]> {
        self.skip_spaces();
        let rest = self.data.get(self.at..)?;
        let length = rest.iter().position(|byte| *byte == b' ').unwrap_or(rest.len());
        self.at += length + 1;
        rest.get(..length).filter(|word| !word.is_empty())
    }

    fn number(&mut self) -> Option<i64> {
        let word = self.word()?;
        let (is_minus, digits) = word.strip_prefix(b"-").map_or((false, word), |digits| (true, digits));
        let mut value = 0i64;
        for digit in digits {
            value = value.checked_mul(10)?.checked_add(i64::from(digit.checked_sub(b'0').filter(|digit| *digit < 10)?))?;
        }
        (!digits.is_empty()).then_some(if is_minus { -value } else { value })
    }

    /// Skips the mark for an unknown value.
    fn is_unknown(&mut self) -> bool {
        self.skip_spaces();
        let is_unknown = self.data.get(self.at) == Some(&b'?');
        self.at += usize::from(is_unknown);
        is_unknown
    }

    fn text(&mut self, length: usize) -> Option<&str> {
        let text = self.data.get(self.at..self.at.checked_add(length)?)?;
        self.at += length;
        std::str::from_utf8(text).ok()
    }
}

impl Source for Text {
    fn byte(&mut self) -> Option<u32> {
        self.number()?.try_into().ok()
    }

    fn letter(&mut self) -> Option<u8> {
        self.skip_spaces();
        self.next_letter()
    }

    fn next_letter(&mut self) -> Option<u8> {
        let letter = *self.data.get(self.at)?;
        self.at += 1;
        Some(letter)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.letter()? {
            b'F' => Some(false),
            b'T' => Some(true),
            _ => None,
        }
    }

    fn short(&mut self) -> Option<i32> {
        self.number()?.try_into().ok()
    }

    fn integer(&mut self) -> Option<i32> {
        // Some writers give large numbers without their sign.
        self.number().map(|number| number as i32)
    }

    fn link(&mut self) -> Option<u32> {
        self.number()?.try_into().ok()
    }

    fn real(&mut self) -> Option<f64> {
        if self.is_unknown() {
            return Some(UNKNOWN);
        }
        std::str::from_utf8(self.word()?).ok()?.parse().ok()
    }

    fn reals(&mut self, count: u8, out: &mut Vec<f64>) -> Option<()> {
        if self.is_unknown() {
            out.resize(out.len() + usize::from(count), UNKNOWN);
            return Some(());
        }
        for _ in 0..count {
            out.push(self.real()?);
        }
        Some(())
    }

    fn name(&mut self) -> Option<&str> {
        let length = self.number()?;
        self.text(length.try_into().ok()?)
    }

    fn title(&mut self) -> Option<String> {
        self.name().map(str::to_owned)
    }

    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_links() {
        let data = [0, 0, 0, 1, 0, 2, 0x80, 1, 0, 1];
        let mut source = Binary::new(&data, 0, false);
        let links: Vec<_> = std::iter::from_fn(|| source.link()).collect();
        assert_eq!(links, [0, 0, 1, 65_533]);
    }
}
