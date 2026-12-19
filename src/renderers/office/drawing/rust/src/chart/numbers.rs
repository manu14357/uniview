//! Writes numbers on axes and labels.

/// Writes a number as a format code of Excel says, such as `#,##0.00`.
pub trait NumberFormat {
    fn format(&self, code: &str, value: f64) -> String;
}

/// The formats that charts use. The sheet engine knows more and can give its own.
#[derive(Clone, Copy, Debug, Default)]
pub struct CommonFormats {
    /// Days count from 1904, as in files from old Macs.
    pub from_1904: bool,
}

impl NumberFormat for CommonFormats {
    fn format(&self, code: &str, value: f64) -> String {
        let sections = split_sections(code);
        let usual = sections.first().map_or("", String::as_str);
        let (section, value) = match (sections.len(), value) {
            (3.., 0.0) => (sections[2].as_str(), value),
            (2.., v) if v < 0.0 => (sections[1].as_str(), v.abs()),
            _ => (usual, value),
        };
        let section = strip_brackets(section);
        let section = section.trim();
        if section.is_empty() || section.eq_ignore_ascii_case("general") || section == "@" {
            return general(value);
        }
        if is_date(section) {
            return date(section, value, self.from_1904);
        }
        plain(section, value)
    }
}

/// Cut at `;` outside of quotes.
fn split_sections(code: &str) -> Vec<String> {
    let mut sections = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in code.chars().take(1000) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                sections.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(last) = sections.last_mut() {
            last.push(c);
        }
    }
    sections
}

/// Without colours and conditions; `[$€-407]` leaves its sign.
fn strip_brackets(section: &str) -> String {
    let mut text = String::new();
    let mut rest = section;
    while let Some(start) = rest.find('[') {
        text.push_str(&rest[..start]);
        let Some(length) = rest[start..].find(']') else { break };
        let inside = &rest[start + 1..start + length];
        if let Some(sign) = inside.strip_prefix('$') {
            text.push('"');
            text.push_str(sign.split('-').next().unwrap_or(""));
            text.push('"');
        } else if matches!(inside, "h" | "hh" | "m" | "mm" | "s" | "ss") {
            text.push_str(inside);
        }
        rest = &rest[start + length + 1..];
    }
    text.push_str(rest);
    text
}

/// As many digits as a number needs, 10 at most.
pub fn general(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".into();
    }
    let minus = if value < 0.0 { "-" } else { "" };
    let size = value.abs().log10().floor() as i32;
    if !(-9..=10).contains(&size) {
        let (digits, power) = scientific(value, 5);
        let digits = if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.') } else { &digits };
        let sign = if power < 0 { '-' } else { '+' };
        return format!("{minus}{digits}E{sign}{:0>2}", power.unsigned_abs());
    }
    let text = fixed(value, (9 - size).clamp(0, 12) as usize);
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    format!("{minus}{text}")
}

/// The 15 digits that Excel keeps of a number, and the power of ten of the first.
fn digits(value: f64) -> (Vec<u8>, i32) {
    let text = format!("{:.14e}", value.abs());
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    (digits.bytes().filter(u8::is_ascii_digit).map(|digit| digit - b'0').collect(), power.parse().unwrap_or(0))
}

/// A number without its sign, with so many decimal places. A half is rounded
/// up as people write it: 2.5 becomes 3, and 1.005 becomes 1.01 although the
/// number in the computer is a little less.
fn fixed(value: f64, places: usize) -> String {
    let (mut digits, power) = digits(value);
    let kept = power + 1 + places as i32;
    let up = usize::try_from(kept).is_ok_and(|kept| digits.get(kept).is_some_and(|digit| *digit >= 5));
    digits.resize(kept.max(0) as usize, 0);
    if up {
        // Nines become zeros, up to the digit that can grow.
        let nines = digits.iter().rev().take_while(|digit| **digit == 9).count();
        let grows = digits.len() - nines;
        digits[grows..].fill(0);
        match grows.checked_sub(1) {
            Some(last) => digits[last] += 1,
            None => digits.insert(0, 1),
        }
    }
    let text: String = digits.iter().map(|digit| char::from(b'0' + digit)).collect();
    let text = format!("{text:0>width$}", width = places + 1);
    let (whole, fraction) = text.split_at(text.len() - places);
    if places == 0 { whole.into() } else { format!("{whole}.{fraction}") }
}

/// As [`fixed`] for a number between 1 and 10, and the power of ten it lacks.
fn scientific(value: f64, places: usize) -> (String, i32) {
    let (digits, power) = digits(value);
    let first = digits.iter().rev().fold(0.0, |sum, digit| sum / 10.0 + f64::from(*digit));
    match fixed(first, places) {
        text if text.starts_with("10") => (fixed(1.0, places), power + 1),
        text => (text, power),
    }
}

fn is_date(section: &str) -> bool {
    let mut quoted = false;
    let mut escaped = false;
    for c in section.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' | '_' | '*' => escaped = true,
            '"' => quoted = !quoted,
            '0' | '#' | '?' if !quoted => return false,
            'y' | 'm' | 'd' | 'h' | 's' | 'Y' | 'M' | 'D' | 'H' | 'S' if !quoted => return true,
            _ => {}
        }
    }
    false
}

fn plain(section: &str, value: f64) -> String {
    // What stands for digits, and the texts around it.
    let (mut before, mut digits, mut after) = (String::new(), String::new(), String::new());
    let mut percents = 0;
    let mut chars = section.chars();
    while let Some(c) = chars.next() {
        let in_digits = after.is_empty();
        let text = if digits.is_empty() { &mut before } else { &mut after };
        match c {
            '"' => text.extend(chars.by_ref().take_while(|c| *c != '"')),
            '\\' => text.extend(chars.next()),
            '_' => {
                chars.next();
                text.push(' ');
            }
            '*' => {
                chars.next();
            }
            '%' => {
                percents += 1;
                text.push('%');
            }
            '0' | '#' | '?' | '.' | ',' if in_digits => digits.push(c),
            'E' | 'e' if !digits.is_empty() => {
                let exponent: String = chars.by_ref().take_while(|c| matches!(c, '+' | '-' | '0' | '#')).collect();
                let places = digits.split_once('.').map_or(0, |(_, places)| places.len());
                let (number, power) = scientific(value, places.min(14));
                let sign = if power < 0 { "-" } else if exponent.starts_with('+') { "+" } else { "" };
                let power = power.unsigned_abs();
                let width = exponent.matches('0').count();
                let minus = if value < 0.0 { "-" } else { "" };
                return format!("{minus}{before}{number}E{sign}{power:0>width$}");
            }
            c => text.push(c),
        }
    }
    if digits.is_empty() {
        return before + &after; // only text
    }
    let mut value = value * 100f64.powi(percents);
    // A comma at the end divides by a thousand.
    while digits.ends_with(',') {
        digits.pop();
        value /= 1000.0;
    }
    let (whole, places) = digits.split_once('.').unwrap_or((&digits, ""));
    let most = places.chars().filter(|c| *c != ',').count().min(20);
    let least = places.matches('0').count();
    let text = fixed(value, most);
    let (number, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut fraction = fraction.to_string();
    while fraction.len() > least && fraction.ends_with('0') {
        fraction.pop();
    }
    let number = number.trim_start_matches('0');
    let number = format!("{number:0>width$}", width = whole.matches('0').count());
    let is_zero = number.bytes().chain(fraction.bytes()).all(|b| b == b'0');
    let sign = if value < 0.0 && !is_zero { "-" } else { "" };
    let number = if whole.contains(',') { grouped(&number) } else { number };
    let point = if fraction.is_empty() { "" } else { "." };
    format!("{sign}{before}{number}{point}{fraction}{after}")
}

/// With a comma before every third digit.
fn grouped(digits: &str) -> String {
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            text.push(',');
        }
        text.push(c);
    }
    text
}

/// Year, month and day of a number of days, as Excel counts them.
pub fn calendar(days: f64, from_1904: bool) -> (i64, u32, u32) {
    let days = days.floor().clamp(-1e7, 1e7) as i64;
    // Excel believes that there was a 29 February 1900.
    let shift = if from_1904 { 24_107 } else if days < 60 { 25_568 } else { 25_569 };
    // Days from 1 March of year 0, then the usual arithmetic with eras of 400 years.
    let z = days - shift + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];
const DAYS: [&str; 7] = ["Saturday", "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday"];

fn date(section: &str, value: f64, from_1904: bool) -> String {
    let (year, month, day) = calendar(value, from_1904);
    let seconds = ((value - value.floor()) * 86_400.0).round() as u32;
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    let lower = section.to_lowercase();
    let twelve = lower.contains("am/pm") || lower.contains("a/p");
    let mut text = String::new();
    let chars: Vec<char> = section.chars().collect();
    let mut at = 0;
    let mut after_hours = false;
    while at < chars.len() {
        let c = chars[at].to_ascii_lowercase();
        let count = chars[at..].iter().take_while(|other| other.to_ascii_lowercase() == c).count();
        let rest: String = chars[at..].iter().take(5).collect::<String>().to_lowercase();
        let two = |n: u32| if count >= 2 { format!("{n:02}") } else { n.to_string() };
        if rest.starts_with("am/pm") || rest.starts_with("a/p") {
            text.push_str(if hour < 12 { "AM" } else { "PM" });
            at += if rest.starts_with("am/pm") { 5 } else { 3 };
            continue;
        }
        match c {
            'y' => text.push_str(&if count > 2 { format!("{year:04}") } else { format!("{:02}", year.rem_euclid(100)) }),
            'm' => {
                let next = chars[at + count..].iter().find(|c| c.is_ascii_alphabetic());
                let minutes = after_hours || next.is_some_and(|c| c.eq_ignore_ascii_case(&'s'));
                let name = MONTHS[(month as usize - 1) % 12];
                match count {
                    _ if minutes => text.push_str(&two(minute)),
                    1 | 2 => text.push_str(&two(month)),
                    3 => text.push_str(&name[..3]),
                    5 => text.push_str(&name[..1]),
                    _ => text.push_str(name),
                }
            }
            'd' => {
                let name = DAYS[(value.floor() as i64 + if from_1904 { 1462 } else { 0 }).rem_euclid(7) as usize];
                match count {
                    1 | 2 => text.push_str(&two(day)),
                    3 => text.push_str(&name[..3]),
                    _ => text.push_str(name),
                }
            }
            'h' => text.push_str(&two(if twelve { (hour + 11) % 12 + 1 } else { hour })),
            's' => text.push_str(&two(second)),
            '"' => {
                let quoted = chars[at + 1..].iter().take_while(|c| **c != '"');
                let length = quoted.clone().count();
                text.extend(quoted);
                at += length + 2;
                continue;
            }
            '\\' | '_' | '*' => {
                if c == '\\' {
                    text.extend(chars.get(at + 1));
                }
                at += 2;
                continue;
            }
            _ => {
                text.extend(&chars[at..at + count]);
                at += count;
                continue;
            }
        }
        after_hours = c == 'h' || (after_hours && c == 'm' && count > 2);
        at += count;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(code: &str, value: f64) -> String {
        CommonFormats::default().format(code, value)
    }

    #[test]
    fn numbers_look_as_their_format_says() {
        let cases = [
            ("General", 0.1 + 0.2, "0.3"), ("General", 1234567.0, "1234567"), ("General", 1e20, "1E+20"), ("", -0.5, "-0.5"),
            ("0", 2.5, "3"), ("0.00", -1.005, "-1.01"),
            ("0", 0.5, "1"), ("0", 1.5, "2"), ("0", -2.5, "-3"), ("0", 0.49, "0"), ("0", 99.5, "100"), ("0.00", 0.125, "0.13"),
            ("0.00", 1.005, "1.01"), ("0.00", 2.675, "2.68"), ("0.00", 9.995, "10.00"), ("0.00", 0.005, "0.01"), ("0.00", 0.0049, "0.00"),
            ("0%", 0.125, "13%"), ("0%", 0.995, "100%"), ("0.0%", 0.00125, "0.1%"), ("0.00%", 0.10005, "10.01%"), ("0%", -0.005, "-1%"),
            ("0.0E+00", 9.96, "1.0E+01"), ("0.0E+00", -0.00025, "-2.5E-04"), ("General", -1.2000000000000002, "-1.2"), ("0", 1e20, "100000000000000000000"), ("#,##0", 1234567.8, "1,234,568"), ("#,##0", 999.0, "999"),
            ("0%", 0.256, "26%"), ("0.0%", 0.256, "25.6%"), ("\"$\"#,##0.00", 1234.5, "$1,234.50"), ("$#,##0", -5.0, "-$5"),
            ("#,##0;(#,##0)", -1234.0, "(1,234)"), ("0;-0;\"none\"", 0.0, "none"), ("[$€-407]#,##0", 12.0, "€12"),
            ("#,##0,", 1_500_000.0, "1,500"), ("0.0,,\"M\"", 2_340_000.0, "2.3M"), ("0.00E+00", 12345.0, "1.23E+04"),
            ("#.##", 0.5, ".5"), ("0.###", 2.0, "2"), ("_(* #,##0_)", 7.0, " 7 "), ("[Red]0", 4.0, "4"), ("000", 7.0, "007"),
            ("\"Q\"0", 3.0, "Q3"), ("0", -0.2, "0"),
        ];
        for (code, value, text) in cases {
            assert_eq!(written(code, value), text, "{code} {value}");
        }
    }

    #[test]
    fn days_become_dates() {
        let cases = [
            ("yyyy-mm-dd", 45000.0, "2023-03-15"), ("d-mmm-yy", 45000.0, "15-Mar-23"), ("mmm", 1.0, "Jan"),
            ("m/d/yyyy h:mm", 45000.75, "3/15/2023 18:00"), ("h:mm AM/PM", 0.5, "12:00 PM"), ("dddd", 45000.0, "Wednesday"),
            ("yyyy", 59.0, "1900"), ("m/d/yyyy", 61.0, "3/1/1900"), ("mmmm d", 366.0, "December 31"),
        ];
        for (code, value, text) in cases {
            assert_eq!(written(code, value), text, "{code} {value}");
        }
        assert_eq!(CommonFormats { from_1904: true }.format("yyyy-mm-dd", 43538.0), "2023-03-15");
    }

    #[test]
    fn broken_formats_do_no_harm() {
        for code in ["\"", "\\", "[", "_", "*", ";;;;", "E+", "0E", "y\"", "[$", "0.0.0.0", "é", "mmmmmmmmmm"] {
            for value in [0.0, -1.5, 1e300, f64::MIN_POSITIVE, -1e15] {
                let _ = written(code, value);
            }
        }
    }
}
