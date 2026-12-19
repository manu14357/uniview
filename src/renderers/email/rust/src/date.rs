//! Dates as mail programs write them.

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// Read a date header such as `Fri, 11 Dec 2026 16:30:00 +0000`, and the many
/// ways to get it wrong: no weekday, no seconds, two-digit years, names of
/// zones, the order of other countries. Gives milliseconds since 1970.
pub fn parse(text: &str) -> Option<f64> {
    let mut plain = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth <= 0 => plain.push(if c == ',' { ' ' } else { c.to_ascii_lowercase() }),
            _ => {}
        }
    }
    let mut numbers: Vec<(&str, i64)> = Vec::new();
    let (mut month, mut time, mut zone, mut afternoon) = (None, None, None, None);
    for word in plain.split_whitespace() {
        if let Some(found) = word.get(..3).and_then(|start| MONTHS.iter().position(|&m| m == start)) {
            month = month.or(Some(found as i64 + 1));
        } else if time.is_some() && zone.is_none() && zone_minutes(word).is_some() {
            zone = zone_minutes(word);
        } else if word == "am" || word == "pm" {
            afternoon = Some(word == "pm");
        } else if word.contains(':') {
            let (day, clock) = match word.split_once('t') {
                Some((day, clock)) if day.contains('-') => (Some(day), clock),
                _ => (None, word),
            };
            if let Some(day) = day {
                numbers.extend(day.split('-').filter_map(|part| Some((part, part.parse().ok()?))));
            }
            let (clock, rest) = clock.split_at(clock.find(['z', '+', '-']).unwrap_or(clock.len()));
            time = time.or(read_clock(clock));
            zone = zone.or(zone_minutes(&rest.replace(':', "")));
        } else {
            for part in word.split(['-', '/', '.']) {
                let digits = part.trim_end_matches(|c: char| c.is_ascii_alphabetic());
                if let Some(found) = part.get(..3).and_then(|s| MONTHS.iter().position(|&m| m == s)) {
                    month = month.or(Some(found as i64 + 1));
                } else if let Ok(number) = digits.parse() {
                    numbers.push((digits, number));
                }
            }
        }
    }
    // With the name of the month, two numbers are left; otherwise 2026-12-11.
    let at = |i: usize| numbers.get(i).copied();
    let (year, month, day) = match month {
        Some(month) => match (at(0)?, at(1)?) {
            ((long, year), (_, day)) if long.len() == 4 => (year, month, day),
            ((_, day), (_, year)) => (year, month, day),
        },
        None => match (at(0)?, at(1)?, at(2)?) {
            ((long, year), (_, month), (_, day)) if long.len() == 4 => (year, month, day),
            ((_, first), (_, second), (_, year)) if first > 12 => (year, second, first),
            ((_, first), (_, second), (_, year)) => (year, first, second),
        },
    };
    let year = match year {
        0..=49 => year + 2000,
        50..=999 => year + 1900, // also 126 for 2026, from programs that forgot the century
        _ => year,
    };
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (mut hour, minute, second) = time.unwrap_or((0, 0, 0));
    match afternoon {
        Some(true) if hour < 12 => hour += 12,
        Some(false) if hour == 12 => hour = 0,
        _ => {}
    }
    let minutes = (days_from_1970(year, month, day) * 24 + hour) * 60 + minute - zone.unwrap_or(0);
    Some((minutes * 60 + second) as f64 * 1000.0)
}

fn read_clock(text: &str) -> Option<(i64, i64, i64)> {
    let mut parts = text.split(':').map(|part| part.split('.').next().unwrap_or("").parse::<i64>().ok());
    let hour = parts.next()??;
    let minute = parts.next()??;
    let second = parts.next().flatten().unwrap_or(0);
    ((0..24).contains(&hour) && (0..60).contains(&minute) && (0..=60).contains(&second)).then_some((hour, minute, second))
}

/// Minutes to the east of Greenwich.
fn zone_minutes(text: &str) -> Option<i64> {
    let hours = match text {
        "ut" | "utc" | "gmt" | "z" | "wet" => 0,
        "est" | "cdt" => -5,
        "edt" => -4,
        "cst" | "mdt" => -6,
        "mst" | "pdt" => -7,
        "pst" => -8,
        "cet" | "met" | "bst" | "mez" => 1,
        "cest" | "mest" | "eet" | "mesz" => 2,
        "ist" => return Some(330),
        "jst" | "kst" => 9,
        _ => {
            let sign = if text.starts_with('-') { -1 } else { 1 };
            let digits = text.strip_prefix("gmt").unwrap_or(text).strip_prefix(['+', '-'])?.replace(':', "");
            let value: i64 = digits.parse().ok().filter(|_| matches!(digits.len(), 1..=4))?;
            return Some(sign * if digits.len() > 2 { value / 100 * 60 + value % 100 } else { value * 60 });
        }
    };
    Some(hours * 60)
}

/// Days from 1 January 1970, in the calendar of today.
fn days_from_1970(year: i64, month: i64, day: i64) -> i64 {
    // Years that start in March have their leap day at the end.
    let year = if month <= 2 { year - 1 } else { year };
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + in_year - 719_468
}

/// From a Windows file time: 100 ns since 1601.
pub fn from_file_time(time: u64) -> Option<f64> {
    // Outlook writes the year 4501 for "none".
    let milliseconds = time as f64 / 10_000.0 - 11_644_473_600_000.0;
    (time != 0 && milliseconds < 79_800_000_000_000.0).then_some(milliseconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: Option<f64> = Some(1_797_006_600_000.0); // 2026-12-11 16:30 UTC

    #[test]
    fn reads_the_usual_form() {
        assert_eq!(parse("Fri, 11 Dec 2026 16:30:00 +0000"), EXPECTED);
        assert_eq!(parse("Fri, 11 Dec 2026 17:30:00 +0100 (CET)"), EXPECTED);
        assert_eq!(parse("11 Dec 2026 11:30 -0500"), EXPECTED);
        assert_eq!(parse("Thu, 1 Jan 1970 00:00:00 GMT"), Some(0.0));
        assert_eq!(parse("Wed, 31 Dec 1969 23:59:59 GMT"), Some(-1000.0));
        assert_eq!(parse("Tue, 29 Feb 2000 12:00:00 Z"), Some(951_825_600_000.0));
    }

    #[test]
    fn reads_the_unusual_forms() {
        for text in [
            "11 Dec 26 16:30:00 GMT",
            "Fri Dec 11 16:30:00 2026",
            "Friday, December 11, 2026 4:30 PM",
            "Fri,11 Dec 2026 08:30:00 PST",
            "2026-12-11T16:30:00Z",
            "2026-12-11T18:00:00.000+01:30",
            "2026-12-11 16:30:00",
            "12/11/2026 16:30",
            "11-Dec-2026 16:30:00 +0000",
            "Fri, 11 Dec 126 16:30:00 +0000",
            "Fri, 11 Dec 2026 22:00:00 +0530",
        ] {
            assert_eq!(parse(text), EXPECTED, "{text}");
        }
        assert_eq!(parse("13.12.2026 00:00"), parse("13 Dec 2026"));
    }

    #[test]
    fn refuses_nonsense() {
        for text in ["", "soon", "99 Foo 2026", "11 Dec", "Fri, 41 Dec 2026 16:30:00", "(((", "::: ::: -", "1e9 Dec 5 5:5"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn file_times() {
        assert_eq!(from_file_time(116_444_736_000_000_000), Some(0.0));
        assert_eq!(from_file_time(0), None);
        assert_eq!(from_file_time(0x0CB3_4557_A3DD_4000), None);
    }
}
