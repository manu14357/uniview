//! The day a presentation is shown, for dates that are to follow it.

/// A moment by the clock of the reader.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub year: u32,
    /// From 1.
    pub month: u32,
    pub day: u32,
    /// From 0, which is Sunday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

#[cfg(target_arch = "wasm32")]
pub fn now() -> Moment {
    let date = js_sys::Date::new_0();
    Moment {
        year: date.get_full_year(),
        month: date.get_month() + 1,
        day: date.get_date(),
        weekday: date.get_day(),
        hour: date.get_hours(),
        minute: date.get_minutes(),
        second: date.get_seconds(),
    }
}

/// Only the browser knows the clock of the reader; tests want the same day always.
#[cfg(not(target_arch = "wasm32"))]
pub fn now() -> Moment {
    Moment { year: 2026, month: 1, day: 4, weekday: 0, hour: 15, minute: 5, second: 9 }
}

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

impl Moment {
    /// As PowerPoint writes it; `format` is the number of one of its formats.
    pub fn text(&self, format: u16) -> String {
        let Self { year, month, day, hour, minute, second, .. } = *self;
        let name = MONTHS.get(month as usize - 1).copied().unwrap_or("");
        let weekday = DAYS.get(self.weekday as usize).copied().unwrap_or("");
        let (short, half) = (&name[..name.len().min(3)], if hour < 12 { "AM" } else { "PM" });
        let (twelve, two) = ((hour + 11) % 12 + 1, year % 100);
        match format {
            1 => format!("{weekday}, {name} {day}, {year}"),
            2 => format!("{day} {name} {year}"),
            3 => format!("{name} {day}, {year}"),
            4 => format!("{day}-{short}-{two:02}"),
            5 => format!("{name} {two:02}"),
            6 => format!("{short}-{two:02}"),
            7 => format!("{month}/{day}/{year} {twelve}:{minute:02} {half}"),
            8 => format!("{month}/{day}/{year} {twelve}:{minute:02}:{second:02} {half}"),
            9 => format!("{hour:02}:{minute:02}"),
            10 => format!("{hour:02}:{minute:02}:{second:02}"),
            11 => format!("{twelve}:{minute:02} {half}"),
            12 => format!("{twelve}:{minute:02}:{second:02} {half}"),
            _ => format!("{month}/{day}/{year}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format() {
        let texts: Vec<String> = (0..14).map(|format| now().text(format)).collect();
        let expected = [
            "1/4/2026", "Sunday, January 4, 2026", "4 January 2026", "January 4, 2026", "4-Jan-26", "January 26", "Jan-26",
            "1/4/2026 3:05 PM", "1/4/2026 3:05:09 PM", "15:05", "15:05:09", "3:05 PM", "3:05:09 PM", "1/4/2026",
        ];
        assert_eq!(texts, expected);
        let midnight = Moment { hour: 0, ..now() };
        assert_eq!(midnight.text(11), "12:05 AM");
    }
}
