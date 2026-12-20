//! Cuts an RTF file into words, marks and letters.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token<'a> {
    Open,
    Close,
    /// `\name` and the number after it.
    Word(&'a str, Option<i32>),
    /// A control of one sign, such as `\~`.
    Sign(u8),
    /// `\'` and two digits: one byte of a letter.
    Byte(u8),
    Text(&'a [u8]),
    /// What `\bin` says stands here as it is.
    Binary(&'a [u8]),
}

pub struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Tokens<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Tokens { bytes, at: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn take_while(&mut self, belongs: impl Fn(u8) -> bool) -> &'a [u8] {
        let rest = &self.bytes[self.at..];
        let length = rest.iter().position(|byte| !belongs(*byte)).unwrap_or(rest.len());
        self.at += length;
        &rest[..length]
    }

    fn control(&mut self) -> Option<Token<'a>> {
        if !self.peek()?.is_ascii_alphabetic() {
            let sign = self.peek()?;
            self.at += 1;
            if sign != b'\'' {
                return Some(Token::Sign(sign));
            }
            let mut code = 0;
            for _ in 0..2 {
                // Only digits belong to it: a brace may follow a broken one.
                let Some(digit) = self.peek().and_then(hex) else { break };
                code = code << 4 | digit;
                self.at += 1;
            }
            return Some(Token::Byte(code));
        }
        let name = std::str::from_utf8(self.take_while(|byte| byte.is_ascii_alphabetic())).unwrap_or_default();
        let is_negative = self.peek() == Some(b'-') && self.bytes.get(self.at + 1).is_some_and(u8::is_ascii_digit);
        self.at += usize::from(is_negative);
        let digits = self.take_while(|byte| byte.is_ascii_digit());
        let size = digits.iter().fold(0i32, |all, digit| all.saturating_mul(10).saturating_add(i32::from(digit - b'0')));
        let number = (!digits.is_empty()).then_some(if is_negative { -size } else { size });
        self.at += usize::from(self.peek() == Some(b' '));
        if name == "bin" {
            let from = self.at;
            self.at = from.saturating_add(number.unwrap_or(0).max(0) as usize).min(self.bytes.len());
            return Some(Token::Binary(&self.bytes[from..self.at]));
        }
        Some(Token::Word(name, number))
    }
}

pub fn hex(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).map(|digit| digit as u8)
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        self.take_while(|byte| matches!(byte, b'\r' | b'\n' | 0));
        match self.peek()? {
            b'{' => {
                self.at += 1;
                Some(Token::Open)
            }
            b'}' => {
                self.at += 1;
                Some(Token::Close)
            }
            b'\\' => {
                self.at += 1;
                self.control()
            }
            _ => Some(Token::Text(self.take_while(|byte| !matches!(byte, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0)))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_token() {
        let tokens: Vec<Token> = Tokens::new(b"{\\b0 a\r\nb\\fi-360\\'e9\\~\\bin3 {}\\x\\u-5?}\\").collect();
        use Token::*;
        let expected = [
            Open, Word("b", Some(0)), Text(b"a"), Text(b"b"), Word("fi", Some(-360)), Byte(0xE9), Sign(b'~'), Binary(b"{}\\"),
            Text(b"x"), Word("u", Some(-5)), Text(b"?"), Close,
        ];
        assert_eq!(tokens, expected);
    }

    #[test]
    fn broken_ends_and_numbers() {
        assert_eq!(Tokens::new(b"\\bin99999999999 ab").last(), Some(Token::Binary(b"ab")));
        assert_eq!(Tokens::new(b"\\'4").last(), Some(Token::Byte(4)));
        assert_eq!(Tokens::new(b"\\fs99999999999").last(), Some(Token::Word("fs", Some(i32::MAX))));
    }
}
