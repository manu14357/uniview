//! Dates and times: serial numbers as Excel counts them, and their format sections.

use super::locale;
use super::parse::{Section, Token, Unit};
use super::Out;

/// 31 December 9999, the last day Excel shows.
pub const LAST_DAY: f64 = 2_958_465.0;

/// Days from 1 January 1900 to 1 January 1904.
const DAYS_1904: i64 = 1462;

const DAY_SECONDS: i64 = 86_400;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    /// Days since the start of the 1900 calendar.
    pub day: i64,
    pub year: i64,
    pub month: u32,
    /// Day of the month; 0 on the "0 January 1900" that Excel has.
    pub date: u32,
    /// 0 is Sunday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// Thousandth parts, or as many as the format shows.
    pub fraction: u64,
    /// Seconds since the start, for elapsed time.
    total: i64,
}

/// Year, month and day of a serial day, with Excel's 29 February 1900.
pub fn civil(day: i64) -> (i64, u32, u32) {
    match day {
        60 => return (1900, 2, 29),
        0 => return (1900, 1, 0),
        _ => {}
    }
    // Days since 1 March of year 0 (Howard Hinnant's calendar formula).
    let z = day - if day > 60 { 25_569 } else { 25_568 } + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let date = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, date)
}

/// The serial day of a date in the 1900 calendar; months and days may run over.
pub fn serial(year: i64, month: i64, date: i64) -> i64 {
    let months = year * 12 + month - 1;
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    let shifted = y - i64::from(m <= 2);
    let era = shifted.div_euclid(400);
    let yoe = shifted.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + date - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let day = era * 146_097 + doe - 719_468 + 25_569;
    if day > 60 {
        day
    } else {
        day - 1
    }
}

impl Moment {
    /// `places`: digits of the second that are shown. The time is rounded to them.
    pub fn new(serial: f64, date1904: bool, places: u32) -> Moment {
        let unit = 10u64.pow(places.min(9));
        let mut day = serial.floor();
        let mut ticks = ((serial - day) * DAY_SECONDS as f64 * unit as f64).round() as i64;
        let per_day = DAY_SECONDS * unit as i64;
        if ticks >= per_day {
            day += 1.0;
            ticks -= per_day;
        }
        let shown = day as i64 + if date1904 { DAYS_1904 } else { 0 };
        let (year, month, date) = civil(shown);
        let seconds = ticks / unit as i64;
        Moment {
            day: shown,
            year,
            month,
            date,
            weekday: (shown - 1).rem_euclid(7) as u32,
            hour: (seconds / 3600) as u32,
            minute: (seconds / 60 % 60) as u32,
            second: (seconds % 60) as u32,
            fraction: (ticks % unit as i64) as u64,
            total: day as i64 * DAY_SECONDS + seconds,
        }
    }
}

/// Show a date in this section. False when Excel fills the cell with `####`.
pub fn write(section: &Section, value: f64, date1904: bool, out: &mut Out) -> bool {
    let last = LAST_DAY + 1.0 - if date1904 { DAYS_1904 as f64 } else { 0.0 };
    if !value.is_finite() || value.abs() >= last || (value < 0.0 && !date1904) {
        return false;
    }
    let places = section.tokens.iter().filter_map(|t| if let Token::Fraction(n) = t { Some(*n) } else { None }).max();
    let places = places.unwrap_or(0) as u32;
    if value < 0.0 {
        out.text("-");
    }
    let m = Moment::new(value.abs(), date1904, places);
    let names = locale::names(section.language);
    let half_day = section.tokens.iter().any(|t| matches!(t, Token::AmPm(..)));
    let with_date = section.tokens.iter().any(|t| matches!(t, Token::Day(1 | 2)));
    let japanese = section.language & 0x3ff == 0x11;
    for token in &section.tokens {
        match token {
            Token::Year(n) if *n <= 2 => out.number(m.year.rem_euclid(100) as u64, 2),
            Token::Year(_) => out.number(m.year as u64, 4),
            Token::EraYear(n) => {
                let year = if japanese { locale::era(m.day).1 } else { m.year };
                out.number(year as u64, *n as usize);
            }
            Token::Era(n) if japanese => out.text(locale::era(m.day).0[(*n).clamp(1, 3) as usize - 1]),
            Token::Era(_) => {}
            Token::Buddhist(n) if *n <= 2 => out.number((m.year + 543) as u64 % 100, 2),
            Token::Buddhist(_) => out.number((m.year + 543) as u64, 4),
            Token::Month(n) => match n {
                1 | 2 => out.number(m.month as u64, *n as usize),
                3 => out.text(names.month_short(m.month)),
                5 => out.text(names.month(m.month, false).get(..).map_or("", first_letter)),
                _ => out.text(names.month(m.month, with_date)),
            },
            Token::Day(n) => match n {
                1 | 2 => out.number(m.date as u64, *n as usize),
                3 => out.text(names.day_short(m.weekday)),
                _ => out.text(names.day(m.weekday)),
            },
            Token::Weekday(n) => {
                let names = if section.language == 0 { locale::names(0x411) } else { names };
                out.text(if *n == 3 { names.day_short(m.weekday) } else { names.day(m.weekday) });
            }
            Token::Hour(n) => {
                let hour = if half_day { (m.hour + 11) % 12 + 1 } else { m.hour };
                out.number(hour as u64, (*n).min(2) as usize);
            }
            Token::Minute(n) => out.number(m.minute as u64, (*n).min(2) as usize),
            Token::Second(n) => out.number(m.second as u64, (*n).min(2) as usize),
            Token::Fraction(n) => {
                out.text(".");
                out.number(m.fraction / 10u64.pow(places - (*n as u32).min(places)), *n as usize);
            }
            Token::Elapsed(unit, n) => {
                let total = match unit {
                    Unit::Hours => m.total / 3600,
                    Unit::Minutes => m.total / 60,
                    Unit::Seconds => m.total,
                };
                out.number(total as u64, *n as usize);
            }
            Token::AmPm(am, pm) => {
                let text = if m.hour < 12 { *am } else { *pm };
                out.text(match text {
                    "" if m.hour < 12 => names.am,
                    "" => names.pm,
                    own => own,
                });
            }
            Token::Text(s) => out.text(s),
            Token::Pad(c) => out.pad(*c),
            Token::Fill(c) => out.fill(*c),
            _ => {}
        }
    }
    true
}

fn first_letter(name: &str) -> &str {
    let end = name.char_indices().nth(1).map_or(name.len(), |(i, _)| i);
    &name[..end]
}
