//! Lists of files as FTP servers write them: the one with a standard (MLSD), and those as Unix and Windows show folders.

use crate::item::{Item, FOLDER, HIDDEN, LINK};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// Milliseconds since 1970 of a moment in the calendar.
pub fn moment(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> Option<i64> {
    let is_good = (1600..10_000).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    if !is_good || !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..=60).contains(&second) {
        return None;
    }
    // Years that begin in March have their leap day at the end.
    let year = if month <= 2 { year - 1 } else { year };
    let (era, in_era) = (year.div_euclid(400), year.rem_euclid(400));
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + in_year - 719_468;
    Some(days * DAY + (hour * 60 + minute) * MINUTE + second * 1000)
}

/// The moment as `20270102030405`.
pub fn stamp(modified: u64) -> String {
    let seconds = (modified / 1000) as i64;
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let shifted = days + 719_468;
    let (era, in_era) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year_of_era = (in_era - in_era / 1460 + in_era / 36_524 - in_era / 146_096) / 365;
    let in_year = in_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * in_year + 2) / 153;
    let day = in_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}{:02}{:02}{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

fn in_time(moment: Option<i64>) -> u64 {
    moment.map_or(0, |moment| moment.max(0) as u64)
}

/// A name from a server, if it can be one. Some write the folder before it.
fn named(name: &str) -> Option<String> {
    let name = name.trim_end_matches('/');
    let name = name.rsplit('/').next().unwrap_or(name);
    (!name.is_empty() && name != "." && name != ".." && !name.contains(['\0', '\r', '\n'])).then(|| name.to_string())
}

fn item(name: String, size: u64, modified: u64, flags: u8) -> Item {
    // A dot in front hides a file for those who made it.
    let hidden = if name.starts_with('.') || crate::folders::has_hidden_name(&name) { HIDDEN } else { 0 };
    Item { name, size: if flags & FOLDER != 0 { 0 } else { size }, modified, created: 0, flags: flags | hidden }
}

/// Of `type=file;size=5;modify=20270102030405.123; name`.
fn of_standard(line: &str) -> Option<Item> {
    let (facts, name) = match line.strip_prefix(' ') {
        Some(name) => ("", name),
        None => line.split_once("; ")?,
    };
    let (mut flags, mut size, mut modified) = (0, 0, 0);
    for (key, value) in facts.split(';').filter_map(|fact| fact.split_once('=')) {
        match key.to_ascii_lowercase().as_str() {
            "type" => {
                let kind = value.to_ascii_lowercase();
                match kind.as_str() {
                    // The folder itself, and the one above.
                    "cdir" | "pdir" => return None,
                    "dir" => flags = FOLDER,
                    _ if kind.contains("link") => flags = LINK,
                    _ => {}
                }
            }
            "size" => size = value.parse().unwrap_or(0),
            "modify" => modified = in_time(digits(value)),
            _ => {}
        }
    }
    Some(item(named(name)?, size, modified, flags))
}

/// Of `20270102030405`, which may have a fraction behind it.
fn digits(text: &str) -> Option<i64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    moment(number(0, 4)?, number(4, 6)?, number(6, 8)?, number(8, 10)?, number(10, 12)?, number(12, 14)?)
}

/// The words of a line, each with the place where it ends.
fn words(line: &str) -> Vec<(&str, usize)> {
    let start = line.as_ptr() as usize;
    line.split([' ', '\t']).filter(|word| !word.is_empty()).map(|word| (word, word.as_ptr() as usize - start + word.len())).collect()
}

fn clock(text: &str) -> Option<(i64, i64)> {
    let mut pieces = text.split(':');
    let (hour, minute) = (pieces.next()?.parse().ok()?, pieces.next()?.parse().ok()?);
    Some((hour, minute))
}

/// Of `-rw-r--r-- 1 user group 1234 Nov 5 13:46 name`. Some servers leave columns out, and names of users can have spaces.
fn of_unix(line: &str, now: i64) -> Option<Item> {
    let flags = match line.chars().next()? {
        'd' => FOLDER,
        'l' => LINK,
        '-' => 0,
        _ => return None,
    };
    let words = words(line);
    if words.first()?.0.len() < 10 {
        return None;
    }
    let number = |at: usize| words.get(at).and_then(|(word, _)| word.parse::<i64>().ok());
    let month = |at: usize| words.get(at).and_then(|(word, _)| word.get(..3)).and_then(|word| MONTHS.iter().position(|month| word.eq_ignore_ascii_case(month)));
    for at in 1..words.len() {
        // The size stands right before the date.
        let Some(size) = number(at).filter(|size| *size >= 0) else { continue };
        let (last, modified) = if let (Some(month), Some(day)) = (month(at + 1), number(at + 2)) {
            (at + 3, of_short(month as i64 + 1, day, words.get(at + 3)?.0, now))
        } else if let (Some(day), Some(month)) = (number(at + 1), month(at + 2)) {
            (at + 3, of_short(month as i64 + 1, day, words.get(at + 3)?.0, now))
        } else if let Some(date) = words.get(at + 1).and_then(|(word, _)| of_date(word)) {
            let (hour, minute) = words.get(at + 2).and_then(|(word, _)| clock(word))?;
            (at + 2, moment(date.0, date.1, date.2, hour, minute, 0))
        } else {
            continue;
        };
        let Some(modified) = modified else { continue };
        // One space parts the date from the name, which can begin with more of them.
        let name = line.get(words.get(last)?.1 + 1..)?;
        let name = if flags == LINK { name.split_once(" -> ").map_or(name, |(name, _)| name) } else { name };
        return Some(item(named(name)?, size as u64, in_time(Some(modified)), flags));
    }
    None
}

/// Of `2027-01-02`.
fn of_date(text: &str) -> Option<(i64, i64, i64)> {
    let mut pieces = text.split('-').map(|piece| piece.parse::<i64>().ok());
    let date = (pieces.next()??, pieces.next()??, pieces.next()??);
    (date.0 > 1600).then_some(date)
}

/// `last` is the year, or the time of day in the last twelve months.
fn of_short(month: i64, day: i64, last: &str, now: i64) -> Option<i64> {
    let Some((hour, minute)) = clock(last) else { return moment(last.parse().ok()?, month, day, 0, 0, 0) };
    let this_year = stamp(now.max(0) as u64).get(..4)?.parse::<i64>().ok()?;
    // The clock of the server can be ahead of ours.
    let is_past = |moment: &i64| *moment <= now + DAY;
    [this_year, this_year - 1].into_iter().filter_map(|year| moment(year, month, day, hour, minute, 0)).find(is_past)
}

/// Of `01-02-27  03:04PM  <DIR>  name`, or with a size.
fn of_windows(line: &str) -> Option<Item> {
    let words = words(line);
    let mut date = words.first()?.0.split(['-', '/']).map(|piece| piece.parse::<i64>().ok());
    let (month, day, year) = (date.next()??, date.next()??, date.next()??);
    // Some write it the standard way.
    let (year, month, day) = if month > 1600 { (month, day, year) } else { (year, month, day) };
    let year = if year < 70 { year + 2000 } else if year < 100 { year + 1900 } else { year };
    let time = words.get(1)?.0.to_ascii_uppercase();
    let (mut hour, minute) = clock(time.trim_end_matches(['A', 'P', 'M']))?;
    let mut at = 2;
    let half = if time.ends_with('M') { Some(time) } else { words.get(2).map(|(word, _)| word.to_ascii_uppercase()).filter(|word| matches!(word.as_str(), "AM" | "PM")).inspect(|_| at = 3) };
    if let Some(half) = half {
        hour = hour % 12 + if half.ends_with("PM") { 12 } else { 0 };
    }
    let (what, end) = *words.get(at)?;
    let is_folder = what.eq_ignore_ascii_case("<DIR>") || what.eq_ignore_ascii_case("<JUNCTION>");
    let size = if is_folder { 0 } else { what.replace([',', '.'], "").parse().ok()? };
    // After a folder the names are moved to a column, after a size there is one space.
    let rest = line.get(end..)?;
    let name = if is_folder { rest.trim_start() } else { rest.get(1..)? };
    Some(item(named(name)?, size, in_time(moment(year, month, day, hour, minute, 0)), if is_folder { FOLDER } else { 0 }))
}

/// Reads a list by the standard. Lines without a good name are left out.
pub fn standard(text: &str) -> Vec<Item> {
    text.lines().filter_map(of_standard).collect()
}

/// Reads a list as people see it. `None` if no line of it is understood.
pub fn usual(text: &str, now: i64) -> Option<Vec<Item>> {
    let mut items = Vec::new();
    let mut is_strange = false;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match of_unix(line, now).or_else(|| of_windows(line)) {
            Some(item) => items.push(item),
            None => is_strange |= !is_known(line),
        }
    }
    (!items.is_empty() || !is_strange).then_some(items)
}

/// A line that is no file: the sum at the top, and the folder itself.
fn is_known(line: &str) -> bool {
    let line = line.trim_end();
    line.starts_with("total ") || line.ends_with(" .") || line.ends_with(" ..") || line.ends_with(" ./") || line.ends_with(" ../")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 2nd of January 2027, at noon.
    const NOW: i64 = 1_798_891_200_000;

    fn one(line: &str) -> (String, u64, String, u8) {
        let items = usual(line, NOW).unwrap_or_else(|| panic!("{line}"));
        assert_eq!(items.len(), 1, "{line}");
        (items[0].name.clone(), items[0].size, stamp(items[0].modified), items[0].flags)
    }

    #[test]
    fn counts_days() {
        assert_eq!(moment(1970, 1, 1, 0, 0, 0), Some(0));
        assert_eq!(moment(2027, 1, 2, 12, 0, 0), Some(NOW));
        assert_eq!(moment(2024, 2, 29, 23, 59, 59), Some(1_709_251_199_000));
        assert_eq!(moment(2024, 13, 1, 0, 0, 0), None);
        for time in [0, 951_782_400_000, 1_709_251_199_000, NOW as u64, 4_102_444_800_000] {
            assert_eq!(digits(&stamp(time)), Some(time as i64));
        }
    }

    #[test]
    fn reads_the_standard() {
        let items = standard(concat!(
            "type=cdir;modify=20270101000000; .\r\n",
            "type=pdir; ..\r\n",
            "Type=dir;Modify=20201019151930.123;UNIX.mode=0755; pub; files\r\n",
            "size=5000000000;type=file;modify=20201019151930;  two spaces.txt\r\n",
            "type=OS.unix=slink:/else;size=3; link\r\n",
            " only a name\r\n",
            "nonsense\r\n"
        ));
        let seen: Vec<_> = items.iter().map(|item| (item.name.as_str(), item.size, item.flags)).collect();
        assert_eq!(seen, [("pub; files", 0, FOLDER), (" two spaces.txt", 5_000_000_000, 0), ("link", 3, LINK), ("only a name", 0, 0)]);
        assert_eq!(stamp(items[0].modified), "20201019151930");
    }

    #[test]
    fn reads_lists_of_unix() {
        assert_eq!(one("-rw-r--r--   1 user group     1234 Nov  5 13:46 exa mple.txt"), ("exa mple.txt".into(), 1234, "20261105134600".into(), 0));
        assert_eq!(one("drwxr-xr-x 2 0 0 4096 Jan  1  2020 Gärten"), ("Gärten".into(), 0, "20200101000000".into(), FOLDER));
        // No group, a name of a user with a space, a size in front of a month.
        assert_eq!(one("-rw-r--r-- 1 user 77 Dec 31 2025 a"), ("a".into(), 77, "20251231000000".into(), 0));
        assert_eq!(one("-rw-rw-rw-+ 1 Max M. users 5 Jan 2 08:00 Jan 2 2001 x"), ("Jan 2 2001 x".into(), 5, "20270102080000".into(), 0));
        assert_eq!(one("lrwxrwxrwx 1 a b 9 Mar 3 2021 now -> /var/now"), ("now".into(), 9, "20210303000000".into(), LINK));
        assert_eq!(one("-rw-r--r-- 1 a b 5 3 Mar 2021 x").2, "20210303000000");
        assert_eq!(one("-rw-r--r-- 1 a b 5 2021-03-03 07:08 x").2, "20210303070800");
        assert_eq!(one("-rw-r--r-- 1 a b 5 Mar 3 2021  x").0, " x");
        assert_eq!(one("-rw-r--r-- 1 a b 5 Mar 3 2021 .profile").3, HIDDEN);
        assert_eq!(one("-rw-r--r-- 1 a b 5 Mar 3 2021 /pub/x").0, "x");
    }

    #[test]
    fn takes_the_last_twelve_months() {
        // Tomorrow by the clock of the server, and the day after that.
        assert_eq!(one("-rw-r--r-- 1 a b 5 Jan 3 09:00 x").2, "20270103090000");
        assert_eq!(one("-rw-r--r-- 1 a b 5 Jan 4 09:00 x").2, "20260104090000");
    }

    #[test]
    fn reads_lists_of_windows() {
        assert_eq!(one("10-19-20  03:19PM       <DIR>          pub files"), ("pub files".into(), 0, "20201019151900".into(), FOLDER));
        assert_eq!(one("04-08-2014  12:09AM              1,403 read me.txt"), ("read me.txt".into(), 1403, "20140408000900".into(), 0));
        assert_eq!(one("04-08-14  13:09 7 a").2, "20140408130900");
        assert_eq!(one("2014-04-08  01:09 PM 7 a").2, "20140408130900");
    }

    #[test]
    fn says_when_it_understands_nothing() {
        assert_eq!(usual("", NOW), Some(Vec::new()));
        assert_eq!(usual("total 0\r\ndrwxr-xr-x 2 0 0 4096 Jan 1 2020 .\r\ndrwxr-xr-x 2 0 0 4096 Jan 1 2020 ..\r\n", NOW), Some(Vec::new()));
        assert_eq!(usual("+i8388621.48594,m825718503,r,s280,\tdjb.html\r\n", NOW), None);
        // Letters of two bytes in strange places must not end the app.
        for line in ["dääääääääää", "-rw-r--r-- ä 5 äöü", "-rw-r--r-- 1 a b 5 Mär 3 2021 x", "ä-b-c", "1-2-3 ä", "-rw-r--r-- 1 a b 5 Mar 3 2021", "04-08-14 01:09 7"] {
            assert_eq!(usual(line, NOW), None, "{line}");
        }
    }

    #[test]
    fn leads_nowhere_else() {
        assert_eq!(standard("type=file; ../../etc/passwd")[0].name, "passwd");
        assert!(standard("type=file; ..\r\ntype=dir; /\r\ntype=dir; ../").is_empty());
    }
}
