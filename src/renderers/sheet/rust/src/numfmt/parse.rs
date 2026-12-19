//! Reads a number format code, such as `#,##0.00;[Red]-#,##0.00`, into tokens.

use super::Rgb;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Hours,
    Minutes,
    Seconds,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    /// Text shown as it is.
    Text(String),
    /// `_x`: a space as wide as `x`.
    Pad(char),
    /// `*x`: `x` repeated until the cell is full.
    Fill(char),
    /// A digit placeholder: `0`, `#` or `?`.
    Digit(u8),
    Point,
    Comma,
    Percent,
    /// `E+` (true: always with a sign) or `E-`.
    Exponent(bool),
    /// The slash of a fraction.
    Slash,
    /// The fixed denominator of a fraction such as `# ?/16`.
    Denominator(u32),
    /// `@`: the text of the cell.
    At,
    General,
    Year(u8),
    Month(u8),
    Day(u8),
    Hour(u8),
    Minute(u8),
    Second(u8),
    /// The digits after the decimal point of the seconds.
    Fraction(u8),
    /// `[h]`, `[mm]`, `[s]`: hours, minutes or seconds that go on past a day.
    Elapsed(Unit, u8),
    /// The texts for before and after noon; empty for those of the language.
    AmPm(&'static str, &'static str),
    /// `g`, `gg`, `ggg`: the Japanese era.
    Era(u8),
    /// `e`: the year of the era, or the year in other languages.
    EraYear(u8),
    /// `b`: the Buddhist year.
    Buddhist(u8),
    /// `aaa`, `aaaa`: the weekday in East Asian languages.
    Weekday(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Less,
    LessOrEqual,
    Equal,
    NotEqual,
    GreaterOrEqual,
    Greater,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Condition {
    pub op: Op,
    pub limit: f64,
}

impl Condition {
    pub fn holds(&self, v: f64) -> bool {
        match self.op {
            Op::Less => v < self.limit,
            Op::LessOrEqual => v <= self.limit,
            Op::Equal => v == self.limit,
            Op::NotEqual => v != self.limit,
            Op::GreaterOrEqual => v >= self.limit,
            Op::Greater => v > self.limit,
        }
    }

    /// Only negative numbers meet it, so the section shows no minus sign.
    pub fn only_negative(&self) -> bool {
        match self.op {
            Op::Less => self.limit <= 0.0,
            Op::LessOrEqual | Op::Equal => self.limit < 0.0,
            _ => false,
        }
    }

    /// Every number from zero up meets it, so what is left over is negative.
    pub fn all_from_zero(&self) -> bool {
        match self.op {
            Op::GreaterOrEqual => self.limit <= 0.0,
            Op::Greater => self.limit < 0.0,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    General,
    Number,
    Date,
    Text,
}

/// One of the up to four parts of a format code.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub tokens: Vec<Token>,
    pub condition: Option<Condition>,
    pub color: Option<Rgb>,
    /// Windows language number, 0 for the language of the program.
    pub language: u16,
    /// How digits are written: 0 as usual, otherwise the script's number in the locale code.
    pub numerals: u8,
    pub kind: Kind,
}

const COLORS: [(&str, Rgb); 8] = [
    ("black", 0x000000),
    ("blue", 0x0000ff),
    ("cyan", 0x00ffff),
    ("green", 0x00ff00),
    ("magenta", 0xff00ff),
    ("red", 0xff0000),
    ("white", 0xffffff),
    ("yellow", 0xffff00),
];

/// Longest format code that is read; Excel allows 255 characters.
const MAX_CODE: usize = 2048;

/// Split a format code at the semicolons that are not quoted or escaped.
pub fn sections(code: &str) -> Vec<Section> {
    let chars: Vec<char> = code.chars().take(MAX_CODE).collect();
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        let (section, next) = section(&chars, at);
        out.push(section);
        match next {
            Some(n) => at = n,
            None => break,
        }
    }
    out.truncate(4);
    out
}

fn starts_with(chars: &[char], at: usize, word: &str) -> bool {
    let mut i = at;
    for w in word.chars() {
        match chars.get(i) {
            Some(c) if c.eq_ignore_ascii_case(&w) => i += 1,
            _ => return false,
        }
    }
    true
}

/// How often the letter at `at` is repeated.
fn run(chars: &[char], at: usize) -> usize {
    let first = chars[at].to_ascii_lowercase();
    chars[at..].iter().take_while(|c| c.to_ascii_lowercase() == first).count()
}

fn count(n: usize) -> u8 {
    n.min(9) as u8
}

struct Builder {
    tokens: Vec<Token>,
    text: String,
}

impl Builder {
    fn push(&mut self, token: Token) {
        self.flush();
        self.tokens.push(token);
    }

    fn flush(&mut self) {
        if !self.text.is_empty() {
            self.tokens.push(Token::Text(std::mem::take(&mut self.text)));
        }
    }

    fn last(&self) -> Option<&Token> {
        if self.text.is_empty() {
            self.tokens.last()
        } else {
            None
        }
    }
}

/// Reads one section; returns where the next one starts.
fn section(chars: &[char], start: usize) -> (Section, Option<usize>) {
    let mut b = Builder { tokens: Vec::new(), text: String::new() };
    let mut condition = None;
    let mut color = None;
    let mut language = 0u16;
    let mut numerals = 0u8;
    let mut i = start;
    let mut next = None;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ';' => {
                next = Some(i + 1);
                break;
            }
            '"' => {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    b.text.push(chars[i]);
                    i += 1;
                }
                i += 1;
            }
            '\\' => {
                if let Some(&x) = chars.get(i + 1) {
                    b.text.push(x);
                }
                i += 2;
            }
            '_' => {
                if let Some(&x) = chars.get(i + 1) {
                    b.push(Token::Pad(x));
                }
                i += 2;
            }
            '*' => {
                if let Some(&x) = chars.get(i + 1) {
                    b.push(Token::Fill(x));
                }
                i += 2;
            }
            '[' => {
                let Some(len) = chars[i..].iter().position(|&c| c == ']') else {
                    b.text.push(c);
                    i += 1;
                    continue;
                };
                let inner: String = chars[i + 1..i + len].iter().collect();
                i += len + 1;
                match bracket(&inner) {
                    Bracket::Color(rgb) => color = Some(rgb),
                    Bracket::Condition(c) => condition = Some(c),
                    Bracket::Elapsed(unit, n) => b.push(Token::Elapsed(unit, n)),
                    Bracket::Numerals(n) => numerals = n,
                    Bracket::Other => {}
                    Bracket::Locale { symbol, code } => {
                        b.text.push_str(&symbol);
                        let system = match code {
                            Some(0xF800) => Some(long_date()),
                            Some(0xF400) => Some(long_time()),
                            Some(code) => {
                                language = code as u16;
                                numerals = (code >> 24) as u8;
                                None
                            }
                            None => None,
                        };
                        if let Some(tokens) = system {
                            b.flush();
                            b.tokens.extend(tokens);
                            // What follows is for programs that do not know the code.
                            while i < chars.len() && chars[i] != ';' {
                                i += 1;
                            }
                        }
                    }
                }
            }
            '0' | '#' | '?' => {
                b.push(Token::Digit(c as u8));
                i += 1;
            }
            '1'..='9' if b.last() == Some(&Token::Slash) => {
                let n = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
                let value = chars[i..i + n.min(7)].iter().fold(0u32, |v, c| v * 10 + (*c as u32 - 48));
                b.push(Token::Denominator(value));
                i += n;
            }
            '.' => {
                let zeros = chars[i + 1..].iter().take_while(|&&c| c == '0').count();
                if zeros > 0 && matches!(b.last(), Some(Token::Second(_) | Token::Elapsed(Unit::Seconds, _))) {
                    b.push(Token::Fraction(count(zeros)));
                    i += zeros + 1;
                } else {
                    b.push(Token::Point);
                    i += 1;
                }
            }
            ',' => {
                b.push(Token::Comma);
                i += 1;
            }
            '%' => {
                b.push(Token::Percent);
                i += 1;
            }
            '/' => {
                b.push(Token::Slash);
                i += 1;
            }
            '@' => {
                b.push(Token::At);
                i += 1;
            }
            'E' | 'e' if matches!(chars.get(i + 1), Some('+' | '-')) && has_digit(&b.tokens) => {
                b.push(Token::Exponent(chars[i + 1] == '+'));
                i += 2;
            }
            'G' | 'g' if starts_with(chars, i, "general") => {
                b.push(Token::General);
                i += 7;
            }
            'A' | 'a' if starts_with(chars, i, "am/pm") => {
                b.push(Token::AmPm("", ""));
                i += 5;
            }
            'A' | 'a' if starts_with(chars, i, "a/p") => {
                b.push(if c == 'A' { Token::AmPm("A", "P") } else { Token::AmPm("a", "p") });
                i += 3;
            }
            '上' if starts_with(chars, i, "上午/下午") => {
                b.push(Token::AmPm("上午", "下午"));
                i += 5;
            }
            'Y' | 'y' | 'M' | 'm' | 'D' | 'd' | 'H' | 'h' | 'S' | 's' | 'E' | 'e' | 'G' | 'g' | 'B' | 'b' => {
                let n = run(chars, i);
                let len = count(n);
                b.push(match c.to_ascii_lowercase() {
                    'y' => Token::Year(len),
                    'm' => Token::Month(len),
                    'd' => Token::Day(len),
                    'h' => Token::Hour(len),
                    's' => Token::Second(len),
                    'e' => Token::EraYear(len),
                    'g' => Token::Era(len),
                    _ => Token::Buddhist(len),
                });
                i += n;
            }
            'A' | 'a' if run(chars, i) >= 3 => {
                let n = run(chars, i);
                b.push(Token::Weekday(count(n)));
                i += n;
            }
            _ => {
                b.text.push(c);
                i += 1;
            }
        }
    }
    b.flush();
    let mut tokens = b.tokens;
    let kind = classify(&tokens);
    if kind == Kind::Date {
        find_minutes(&mut tokens);
        as_date_text(&mut tokens);
    }
    (Section { tokens, condition, color, language, numerals, kind }, next)
}

fn has_digit(tokens: &[Token]) -> bool {
    tokens.iter().any(|t| matches!(t, Token::Digit(_)))
}

fn is_date(token: &Token) -> bool {
    matches!(
        token,
        Token::Year(_)
            | Token::Month(_)
            | Token::Day(_)
            | Token::Hour(_)
            | Token::Minute(_)
            | Token::Second(_)
            | Token::Elapsed(..)
            | Token::AmPm(..)
            | Token::Era(_)
            | Token::EraYear(_)
            | Token::Buddhist(_)
            | Token::Weekday(_)
    )
}

fn classify(tokens: &[Token]) -> Kind {
    if tokens.iter().any(|t| matches!(t, Token::General)) {
        Kind::General
    } else if tokens.iter().any(is_date) {
        Kind::Date
    } else if tokens.iter().any(|t| matches!(t, Token::At)) {
        Kind::Text
    } else {
        Kind::Number
    }
}

/// `m` is the minute right after the hour and right before the second.
fn find_minutes(tokens: &mut [Token]) {
    let mut after_hour = false;
    for i in 0..tokens.len() {
        match tokens[i] {
            Token::Month(n) => {
                let before_second = tokens[i + 1..]
                    .iter()
                    .find(|t| is_date(t))
                    .is_some_and(|t| matches!(t, Token::Second(_) | Token::Elapsed(Unit::Seconds, _)));
                if n <= 2 && (after_hour || before_second) {
                    tokens[i] = Token::Minute(n);
                }
                after_hour = false;
            }
            Token::Hour(_) | Token::Elapsed(Unit::Hours, _) => after_hour = true,
            _ if is_date(&tokens[i]) => after_hour = false,
            _ => {}
        }
    }
}

/// In a date, the signs that mean something in a number are plain text.
fn as_date_text(tokens: &mut [Token]) {
    for token in tokens {
        let text = match token {
            Token::Slash => "/".to_string(),
            Token::Comma => ",".to_string(),
            Token::Point => ".".to_string(),
            Token::Percent => "%".to_string(),
            Token::Digit(c) => (*c as char).to_string(),
            Token::Denominator(n) => n.to_string(),
            _ => continue,
        };
        *token = Token::Text(text);
    }
}

enum Bracket {
    Color(Rgb),
    Condition(Condition),
    Elapsed(Unit, u8),
    Locale { symbol: String, code: Option<u32> },
    Numerals(u8),
    Other,
}

fn bracket(inner: &str) -> Bracket {
    if let Some(rest) = inner.strip_prefix('$') {
        // `[$€-407]`: a currency sign and a language. The sign may hold a dash itself.
        let (symbol, code) = match rest.rfind('-') {
            Some(dash) => {
                let code = rest[dash + 1..].split(',').next().unwrap_or("");
                (rest[..dash].to_string(), u32::from_str_radix(code, 16).ok())
            }
            None => (rest.to_string(), None),
        };
        return Bracket::Locale { symbol, code };
    }
    let lower = inner.trim().to_ascii_lowercase();
    if let Some((_, rgb)) = COLORS.iter().find(|(name, _)| *name == lower) {
        return Bracket::Color(*rgb);
    }
    if let Some(n) = lower.strip_prefix("color").and_then(|n| n.trim().parse::<usize>().ok()) {
        return match n.checked_sub(1).and_then(|n| crate::color::PALETTE.get(n)) {
            Some(rgb) => Bracket::Color(*rgb),
            None => Bracket::Other,
        };
    }
    for (letter, unit) in [('h', Unit::Hours), ('m', Unit::Minutes), ('s', Unit::Seconds)] {
        if !lower.is_empty() && lower.chars().all(|c| c == letter) {
            return Bracket::Elapsed(unit, count(lower.len()));
        }
    }
    match lower.as_str() {
        "dbnum1" => return Bracket::Numerals(super::locale::DBNUM1),
        "dbnum2" => return Bracket::Numerals(super::locale::DBNUM2),
        "dbnum3" => return Bracket::Numerals(super::locale::DBNUM3),
        _ => {}
    }
    const OPS: [(&str, Op); 6] = [
        ("<=", Op::LessOrEqual),
        ("<>", Op::NotEqual),
        (">=", Op::GreaterOrEqual),
        ("<", Op::Less),
        (">", Op::Greater),
        ("=", Op::Equal),
    ];
    let Some((op, rest)) = OPS.iter().find_map(|(sign, op)| Some((*op, lower.strip_prefix(sign)?))) else {
        return Bracket::Other;
    };
    match rest.trim().parse::<f64>() {
        Ok(limit) if limit.is_finite() => Bracket::Condition(Condition { op, limit }),
        _ => Bracket::Other,
    }
}

fn text(s: &str) -> Token {
    Token::Text(s.to_string())
}

/// `[$-F800]`: the computer's long date, here as in the United States.
fn long_date() -> Vec<Token> {
    vec![Token::Day(4), text(", "), Token::Month(4), text(" "), Token::Day(1), text(", "), Token::Year(4)]
}

/// `[$-F400]`: the computer's time.
fn long_time() -> Vec<Token> {
    vec![Token::Hour(1), text(":"), Token::Minute(2), text(":"), Token::Second(2), text(" "), Token::AmPm("", "")]
}
