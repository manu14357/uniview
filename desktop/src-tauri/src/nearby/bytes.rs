//! Small helpers for bytes that come from other computers. None of them can fail in another way than with `None`.

/// Takes one thing after the other from the front.
pub struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (front, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(front)
    }

    pub fn array<const COUNT: usize>(&mut self) -> Option<[u8; COUNT]> {
        self.take(COUNT)?.try_into().ok()
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.array::<1>().map(|[byte]| byte)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    pub fn text(&mut self, count: usize) -> Option<&'a str> {
        std::str::from_utf8(self.take(count)?).ok()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A name from another computer as it can be shown: without letters that cannot be seen or that turn the others around.
pub fn shown(name: &str, longest: usize) -> String {
    let is_seen = |letter: &char| {
        !letter.is_control()
            && !matches!(letter, '\u{00ad}' | '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let seen: String = name.chars().filter(is_seen).take(longest).collect();
    seen.trim().to_string()
}

/// Random bytes for a key or a number that nobody may guess.
pub fn random<const COUNT: usize>() -> Result<[u8; COUNT], String> {
    let mut bytes = [0; COUNT];
    getrandom::fill(&mut bytes).map_err(|_| "The system gives no random numbers. Restart the computer and try again.".to_string())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_no_more_than_there_is() {
        let mut bytes = Bytes(&[1, 2, 0, b'a', b'b']);
        assert_eq!((bytes.byte(), bytes.u16(), bytes.text(3)), (Some(1), Some(2), None));
        assert_eq!((bytes.text(2), bytes.byte(), bytes.u64()), (Some("ab"), None, None));
    }

    #[test]
    fn shows_only_what_can_be_seen() {
        assert_eq!(shown(" Anna\u{202e}\u{200b}\n’s PC ", 40), "Anna’s PC");
        assert_eq!(shown("ääää", 2), "ää");
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
    }
}
