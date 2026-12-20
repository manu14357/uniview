//! Numbers in a format section: digits, thousands, percent, exponents, fractions.

use super::parse::Token;
use super::Out;

/// Most digits after the decimal point that are shown.
const MAX_PLACES: usize = 200;

/// A number as Excel sees it when it shows it: 15 decimal digits.
/// The value is `0.d1d2d3... * 10^exp`; no digits means zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Decimal {
    digits: Vec<u8>,
    exp: i32,
}

impl Decimal {
    /// The size of `v`; the sign is the caller's business.
    pub fn new(v: f64) -> Decimal {
        if v == 0.0 || !v.is_finite() {
            return Decimal { digits: Vec::new(), exp: 0 };
        }
        let text = format!("{:.14e}", v.abs());
        let (mantissa, exp) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
        let mut d = Decimal { digits, exp: exp.parse::<i32>().unwrap_or(0) + 1 };
        d.trim();
        d
    }

    fn trim(&mut self) {
        while self.digits.last() == Some(&0) {
            self.digits.pop();
        }
        if self.digits.is_empty() {
            self.exp = 0;
        }
    }

    pub fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// The exponent in scientific notation.
    pub fn exponent(&self) -> i32 {
        if self.is_zero() {
            0
        } else {
            self.exp - 1
        }
    }

    fn shift(&mut self, places: i32) {
        if !self.is_zero() {
            self.exp += places;
        }
    }

    /// Round half up to `places` digits after the point.
    pub fn round(&mut self, places: i32) {
        let keep = self.exp + places;
        if keep >= self.digits.len() as i32 {
            return;
        }
        if keep < 0 {
            self.digits.clear();
            self.exp = 0;
            return;
        }
        let keep = keep as usize;
        let up = self.digits[keep] >= 5;
        self.digits.truncate(keep);
        if up {
            match self.digits.iter().rposition(|&d| d != 9) {
                Some(at) => {
                    self.digits[at] += 1;
                    self.digits.truncate(at + 1);
                }
                None => {
                    self.digits = vec![1];
                    self.exp += 1;
                }
            }
        }
        self.trim();
    }

    /// Round to `count` digits in all.
    pub fn round_significant(&mut self, count: i32) {
        self.round(count - self.exp);
    }

    fn digit(&self, at: i64) -> u8 {
        usize::try_from(at).ok().and_then(|at| self.digits.get(at)).copied().unwrap_or(0)
    }

    /// Digit `i` before the point, counted from the point: 0 is the ones.
    fn whole(&self, i: usize) -> u8 {
        self.digit(self.exp as i64 - 1 - i as i64)
    }

    fn whole_len(&self) -> usize {
        self.exp.max(0) as usize
    }

    /// Digit `i` after the point.
    fn part(&self, i: usize) -> u8 {
        self.digit(self.exp as i64 + i as i64)
    }

    fn part_len(&self) -> usize {
        (self.digits.len() as i32 - self.exp).max(0) as usize
    }

    /// Plain notation with as many digits as there are.
    pub fn plain(&self) -> String {
        let mut s = String::new();
        if self.whole_len() == 0 {
            s.push('0');
        }
        s.extend((0..self.whole_len()).rev().map(|i| (b'0' + self.whole(i)) as char));
        if self.part_len() > 0 {
            s.push('.');
            s.extend((0..self.part_len()).map(|i| (b'0' + self.part(i)) as char));
        }
        s
    }

    /// Scientific notation as General shows it: `1.23457E+11`.
    pub fn scientific(&self) -> String {
        let mut s = String::new();
        s.push((b'0' + self.digit(0)) as char);
        if self.digits.len() > 1 {
            s.push('.');
            s.extend(self.digits[1..].iter().map(|d| (b'0' + d) as char));
        }
        let e = self.exponent();
        s.push_str(if e < 0 { "E-" } else { "E+" });
        s.push_str(&format!("{:02}", e.abs()));
        s
    }
}

fn is_digit(token: &Token) -> bool {
    matches!(token, Token::Digit(_))
}

fn count_digits(tokens: &[Token]) -> usize {
    tokens.iter().filter(|t| is_digit(t)).count()
}

/// Show the size of `v` in this section.
pub fn write(tokens: &[Token], v: f64, out: &mut Out) {
    if tokens.iter().any(|t| matches!(t, Token::Slash)) && fraction(tokens, v.abs(), out) {
        return;
    }
    let mut d = Decimal::new(v);
    let exponent = tokens.iter().position(|t| matches!(t, Token::Exponent(_)));
    let mantissa = &tokens[..exponent.unwrap_or(tokens.len())];
    let point = mantissa.iter().position(|t| matches!(t, Token::Point)).unwrap_or(mantissa.len());
    let (whole, part) = mantissa.split_at(point);
    let places = count_digits(part).min(MAX_PLACES) as i32;

    d.shift(2 * tokens.iter().filter(|t| matches!(t, Token::Percent)).count() as i32);
    d.shift(-3 * (thousands(whole) + thousands(part)) as i32);

    let Some(at) = exponent else {
        d.round(places);
        write_whole(whole, &d, grouped(whole), out);
        if count_digits(whole) == 0 && count_digits(part) > 0 {
            (0..d.whole_len()).rev().for_each(|i| out.digit(d.whole(i))); // ".00" shows 12.50
        }
        write_part(part, &d, out);
        return;
    };
    // `##0.0E+0` moves the exponent in steps of three.
    let step = count_digits(whole) as i32;
    let mut exp = match step {
        _ if d.is_zero() => 0,
        0 => d.exponent() + 1,
        _ => d.exponent().div_euclid(step) * step,
    };
    let mut m = d.clone();
    m.shift(-exp);
    m.round(places);
    if m.exponent() >= step.max(1) {
        exp += step.max(1);
        m.shift(-step.max(1));
    }
    write_whole(whole, &m, false, out);
    write_part(part, &m, out);
    let with_sign = matches!(tokens[at], Token::Exponent(true));
    out.text(match exp {
        ..0 => "E-",
        _ if with_sign => "E+",
        _ => "E",
    });
    write_whole(&tokens[at + 1..], &Decimal::new(exp as f64), false, out);
}

/// Commas behind the last digit placeholder divide by a thousand each.
fn thousands(tokens: &[Token]) -> usize {
    match tokens.iter().rposition(is_digit) {
        Some(last) => tokens[last + 1..].iter().take_while(|t| matches!(t, Token::Comma)).count(),
        None => 0,
    }
}

/// A comma between digit placeholders groups the digits by thousands.
fn grouped(tokens: &[Token]) -> bool {
    let first = tokens.iter().position(is_digit);
    let last = tokens.iter().rposition(is_digit);
    match (first, last) {
        (Some(a), Some(b)) => tokens[a..b].iter().any(|t| matches!(t, Token::Comma)),
        _ => false,
    }
}

/// Everything that is not a digit placeholder.
fn write_other(token: &Token, after_digit: bool, out: &mut Out) {
    match token {
        Token::Text(s) => out.text(s),
        Token::Pad(c) => out.pad(*c),
        Token::Fill(c) => out.fill(*c),
        Token::Percent => out.text("%"),
        Token::Slash => out.text("/"),
        Token::Comma if !after_digit => out.text(","),
        Token::Point => out.text("."),
        Token::Denominator(n) => out.text(&n.to_string()),
        _ => {}
    }
}

/// Digit `i` before the point in its placeholder, and the comma behind it.
fn write_whole_digit(d: &Decimal, i: usize, placeholder: u8, group: bool, out: &mut Out) {
    let comma = group && i > 0 && i % 3 == 0;
    if i < d.whole_len() || placeholder == b'0' {
        out.digit(d.whole(i));
        if comma {
            out.text(",");
        }
    } else if placeholder == b'?' {
        out.pad('0');
        if comma {
            out.pad(',');
        }
    }
}

/// Digits fill the placeholders from the right; the first one takes all that are left.
fn write_whole(tokens: &[Token], d: &Decimal, group: bool, out: &mut Out) {
    let places = count_digits(tokens);
    let mut left = places;
    for token in tokens {
        if let Token::Digit(c) = token {
            if left == places {
                for i in (left..d.whole_len()).rev() {
                    write_whole_digit(d, i, *c, group, out);
                }
            }
            left -= 1;
            write_whole_digit(d, left, *c, group, out);
        } else {
            write_other(token, left < places, out);
        }
    }
}

/// `tokens` start with the point.
fn write_part(tokens: &[Token], d: &Decimal, out: &mut Out) {
    if tokens.is_empty() {
        return;
    }
    let mut i = 0;
    for token in tokens {
        if let Token::Digit(c) = token {
            if i < d.part_len() || *c == b'0' {
                out.digit(d.part(i));
            } else if *c == b'?' {
                out.pad('0');
            }
            i += 1;
        } else {
            write_other(token, i > 0, out);
        }
    }
}

/// The fraction Excel shows for `v` (0 to 1) with a denominator up to `max`:
/// the last step of its continued fraction that fits, so pi is 3 1/7.
fn approximate(v: f64, max: u64) -> (u64, u64) {
    let (mut n, mut d) = ((1u64, 0u64), (0u64, 1u64));
    let mut rest = v;
    for _ in 0..64 {
        let step = rest.floor();
        let next = (n.0.saturating_mul(step as u64).saturating_add(n.1), d.0.saturating_mul(step as u64).saturating_add(d.1));
        if next.1 > max {
            break;
        }
        (n, d) = ((next.0, n.0), (next.1, d.0));
        // What is left is only the inexactness of binary numbers.
        if (n.0 as f64 / d.0 as f64 - v).abs() < 1e-11 {
            break;
        }
        rest = 1.0 / (rest - step);
    }
    (n.0, d.0.max(1))
}

/// `# ??/??`. False when the tokens around the slash are not a fraction.
fn fraction(tokens: &[Token], v: f64, out: &mut Out) -> bool {
    let Some(slash) = tokens.iter().position(|t| matches!(t, Token::Slash)) else { return false };
    let top = slash - tokens[..slash].iter().rev().take_while(|t| is_digit(t)).count();
    let (fixed, end) = match tokens.get(slash + 1) {
        Some(Token::Denominator(n)) => (Some((*n).max(1) as u64), slash + 2),
        _ => (None, slash + 1 + tokens[slash + 1..].iter().take_while(|t| is_digit(t)).count()),
    };
    let bottom = end - slash - 1;
    if top == slash || bottom == 0 || v.is_nan() || v >= 1e15 {
        return false;
    }
    let before = &tokens[..top];
    let with_whole = before.iter().any(is_digit);
    let v = Decimal::new(v).plain().parse::<f64>().unwrap_or(v);
    let (mut whole, rest) = if with_whole { (v.trunc(), v.fract()) } else { (0.0, v) };
    let (mut n, den) = match fixed {
        Some(d) => ((rest * d as f64 + 0.5).floor(), d),
        None => {
            let (n, d) = approximate(rest.fract(), 10u64.pow(bottom.min(5) as u32) - 1);
            (rest.trunc() * d as f64 + n as f64, d)
        }
    };
    if with_whole && n >= den as f64 {
        whole += 1.0;
        n = 0.0;
    }
    if with_whole && whole == 0.0 && n == 0.0 {
        // Nothing at all would look like an empty cell.
        let last = before.iter().rposition(is_digit).unwrap_or(0);
        write_whole(&before[..last], &Decimal::new(0.0), false, out);
        out.digit(0);
        write_whole(&before[last + 1..], &Decimal::new(0.0), false, out);
    } else {
        write_whole(before, &Decimal::new(whole), grouped(before), out);
    }
    let den = den.to_string();
    let forced = tokens[top..end].iter().any(|t| matches!(t, Token::Digit(b'0')));
    if with_whole && n == 0.0 && !forced {
        for _ in 0..(slash - top) + 1 + if fixed.is_some() { den.len() } else { bottom } {
            out.pad('0');
        }
    } else {
        if n == 0.0 {
            (1..slash - top).for_each(|_| out.pad('0'));
            out.digit(0);
        } else {
            write_whole(&tokens[top..slash], &Decimal::new(n), false, out);
        }
        out.text("/");
        den.bytes().for_each(|b| out.digit(b - b'0'));
        if fixed.is_none() {
            let spare = tokens[slash + 1..end].iter().skip(den.len());
            spare.filter(|t| matches!(t, Token::Digit(b'?'))).for_each(|_| out.pad('0'));
        }
    }
    tokens[end..].iter().for_each(|t| write_other(t, true, out));
    true
}
