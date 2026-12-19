//! Numbers as Word writes them: for lists, pages and notes.

use crate::model::NumberFormat;

/// `value` in the given format. What a format has no sign for is written with digits.
pub fn format_number(value: i64, format: NumberFormat) -> String {
    use NumberFormat as F;
    let plain = || value.to_string();
    let n = usize::try_from(value).unwrap_or(0);
    match format {
        F::None | F::Bullet => String::new(),
        F::Decimal => plain(),
        F::DecimalZero if (0..10).contains(&value) => format!("0{value}"),
        F::DecimalZero => plain(),
        F::Hex => format!("{value:X}"),
        F::NumberInDash => format!("- {value} -"),
        F::InParentheses => format!("({value})"),
        F::WithStop => format!("{value}."),
        F::FullWidth => plain().chars().map(|c| shifted(c, '０')).collect(),
        F::Hindi => plain().chars().map(|c| shifted(c, '०')).collect(),
        F::Thai => plain().chars().map(|c| shifted(c, '๐')).collect(),
        _ if n == 0 => plain(),
        F::UpperRoman => roman(n).unwrap_or_else(plain),
        F::LowerRoman => roman(n).map_or_else(plain, |text| text.to_lowercase()),
        F::UpperLetter => repeated(n, "ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        F::LowerLetter => repeated(n, "abcdefghijklmnopqrstuvwxyz"),
        F::UpperCyrillic => repeated(n, "АБВГДЕЖЗИКЛМНОПРСТУФХЦЧШЩЫЭЮЯ"),
        F::LowerCyrillic => repeated(n, "абвгдежзиклмнопрстуфхцчшщыэюя"),
        F::Chicago => repeated(n, "*†‡§"),
        F::Ordinal => ordinal(n),
        F::CardinalText => capitalized(words(n, false)),
        F::OrdinalText => capitalized(words(n, true)),
        F::Circled => circled(n).map_or_else(plain, String::from),
        F::Aiueo => repeated(n, "ｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜｦﾝ"),
        F::Iroha => repeated(n, "ｲﾛﾊﾆﾎﾍﾄﾁﾘﾇﾙｦﾜｶﾖﾀﾚｿﾂﾈﾅﾗﾑｳｲﾉｵｸﾔﾏｹﾌｺｴﾃｱｻｷﾕﾒﾐｼｴﾋﾓｾｽﾝ"),
        F::Ideographs => ideographs(n, "零一二三四五六七八九", ["十", "百", "千", "万"], false),
        F::IdeographLegal => ideographs(n, "零壹貳參肆伍陸柒捌玖", ["拾", "佰", "仟", "萬"], true),
        F::IdeographDigits => digits(n, "〇一二三四五六七八九"),
        F::HeavenlyStems => repeated(n, "甲乙丙丁戊己庚辛壬癸"),
        F::EarthlyBranches => repeated(n, "子丑寅卯辰巳午未申酉戌亥"),
        F::Ganada => repeated(n, "가나다라마바사아자차카타파하"),
        F::Chosung => repeated(n, "ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ"),
        F::KoreanDigits => digits(n, "영일이삼사오육칠팔구"),
        F::Hebrew => hebrew(n).unwrap_or_else(plain),
        F::ArabicAlpha => repeated(n, "أبتثجحخدذرزسشصضطظعغفقكلمنهوي"),
        F::ArabicAbjad => repeated(n, "أبجدهوزحطيكلمنسعفصقرشتثخذضظغ"),
    }
}

fn shifted(c: char, zero: char) -> char {
    c.to_digit(10).and_then(|d| char::from_u32(zero as u32 + d)).unwrap_or(c)
}

fn roman(mut n: usize) -> Option<String> {
    const SIGNS: [(usize, &str); 13] = [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"),
        (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
    ];
    if n > 32_767 {
        return None;
    }
    let mut out = String::new();
    for (value, sign) in SIGNS {
        while n >= value {
            out.push_str(sign);
            n -= value;
        }
    }
    Some(out)
}

/// a, b, … z, aa, bb, …
fn repeated(n: usize, letters: &str) -> String {
    let count = letters.chars().count();
    let letter = letters.chars().nth((n - 1) % count).unwrap_or('?');
    std::iter::repeat_n(letter, ((n - 1) / count + 1).min(30)).collect()
}

fn ordinal(n: usize) -> String {
    let ending = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{ending}")
}

fn words(n: usize, ordinal: bool) -> String {
    const SMALL: [&str; 20] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
        "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    const TENS: [&str; 10] =
        ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let joined = |count: usize, name: &str, rest: usize, gap: &str| {
        let head = if name.is_empty() { TENS[count].to_string() } else { format!("{} {name}", words(count, false)) };
        match rest {
            0 if !ordinal => head,
            0 => nth(&head),
            _ => format!("{head}{gap}{}", words(rest, ordinal)),
        }
    };
    match n {
        0..=19 if ordinal => nth(SMALL[n]),
        0..=19 => SMALL[n].into(),
        20..=99 => joined(n / 10, "", n % 10, "-"),
        100..=999 => joined(n / 100, "hundred", n % 100, " "),
        1000..=999_999 => joined(n / 1000, "thousand", n % 1000, " "),
        _ => n.to_string(),
    }
}

fn nth(word: &str) -> String {
    const ODD: [(&str, &str); 7] = [
        ("one", "first"), ("two", "second"), ("three", "third"), ("five", "fifth"), ("eight", "eighth"),
        ("nine", "ninth"), ("twelve", "twelfth"),
    ];
    if let Some((_, odd)) = ODD.iter().find(|(plain, _)| *plain == word) {
        return (*odd).into();
    }
    match word.strip_suffix('y') {
        Some(stem) => format!("{stem}ieth"),
        None => format!("{word}th"),
    }
}

fn capitalized(text: String) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn circled(n: usize) -> Option<char> {
    let code = match n {
        1..=20 => 0x2460 + n - 1,
        21..=35 => 0x3251 + n - 21,
        36..=50 => 0x32b1 + n - 36,
        _ => return None,
    };
    char::from_u32(code as u32)
}

fn digits(n: usize, signs: &str) -> String {
    n.to_string().chars().filter_map(|c| signs.chars().nth(c.to_digit(10)? as usize)).collect()
}

/// `one_before_ten`: 一十 rather than 十.
fn ideographs(n: usize, signs: &str, units: [&str; 4], one_before_ten: bool) -> String {
    let sign = |d: usize| signs.chars().nth(d).unwrap_or('?');
    if n >= 10_000 {
        let rest = if n % 10_000 == 0 { String::new() } else { ideographs(n % 10_000, signs, units, one_before_ten) };
        return format!("{}{}{rest}", ideographs(n / 10_000, signs, units, one_before_ten), units[3]);
    }
    let mut out = String::new();
    let mut skipped = false;
    for (power, unit) in [(1000, units[2]), (100, units[1]), (10, units[0]), (1, "")] {
        let digit = n / power % 10;
        if digit == 0 {
            skipped = !out.is_empty();
            continue;
        }
        if std::mem::take(&mut skipped) {
            out.push(sign(0));
        }
        if digit != 1 || power != 10 || !out.is_empty() || one_before_ten {
            out.push(sign(digit));
        }
        out.push_str(unit);
    }
    out
}

fn hebrew(mut n: usize) -> Option<String> {
    const SIGNS: [(usize, char); 22] = [
        (400, 'ת'), (300, 'ש'), (200, 'ר'), (100, 'ק'), (90, 'צ'), (80, 'פ'), (70, 'ע'), (60, 'ס'), (50, 'נ'),
        (40, 'מ'), (30, 'ל'), (20, 'כ'), (10, 'י'), (9, 'ט'), (8, 'ח'), (7, 'ז'), (6, 'ו'), (5, 'ה'), (4, 'ד'),
        (3, 'ג'), (2, 'ב'), (1, 'א'),
    ];
    if n > 999 {
        return None;
    }
    let mut out = String::new();
    for (value, sign) in SIGNS {
        while n >= value {
            // 15 and 16 would spell the name of God.
            if n == 15 || n == 16 {
                out.push('ט');
                n -= 9;
                continue;
            }
            out.push(sign);
            n -= value;
        }
    }
    Some(out)
}

/// The format for a name used by `w:numFmt`.
pub fn format_of_name(name: &str) -> NumberFormat {
    use NumberFormat as F;
    match name {
        "decimalZero" => F::DecimalZero,
        "upperRoman" => F::UpperRoman,
        "lowerRoman" => F::LowerRoman,
        "upperLetter" => F::UpperLetter,
        "lowerLetter" => F::LowerLetter,
        "ordinal" => F::Ordinal,
        "cardinalText" => F::CardinalText,
        "ordinalText" => F::OrdinalText,
        "hex" => F::Hex,
        "chicago" => F::Chicago,
        "bullet" => F::Bullet,
        "none" => F::None,
        "numberInDash" => F::NumberInDash,
        "decimalEnclosedCircle" | "decimalEnclosedCircleChinese" => F::Circled,
        "decimalEnclosedParen" => F::InParentheses,
        "decimalEnclosedFullstop" => F::WithStop,
        "decimalFullWidth" | "decimalFullWidth2" => F::FullWidth,
        "aiueo" | "aiueoFullWidth" => F::Aiueo,
        "iroha" | "irohaFullWidth" => F::Iroha,
        "chineseCounting" | "chineseCountingThousand" | "japaneseCounting" | "taiwaneseCounting"
        | "taiwaneseCountingThousand" | "ideographEnclosedCircle" => F::Ideographs,
        "ideographDigital" | "japaneseDigitalTenThousand" | "taiwaneseDigital" => F::IdeographDigits,
        "chineseLegalSimplified" | "ideographLegalTraditional" | "japaneseLegal" => F::IdeographLegal,
        "ideographTraditional" => F::HeavenlyStems,
        "ideographZodiac" => F::EarthlyBranches,
        "ganada" => F::Ganada,
        "chosung" => F::Chosung,
        "koreanDigital" | "koreanDigital2" | "koreanCounting" => F::KoreanDigits,
        "hebrew1" | "hebrew2" => F::Hebrew,
        "arabicAlpha" => F::ArabicAlpha,
        "arabicAbjad" => F::ArabicAbjad,
        "hindiNumbers" => F::Hindi,
        "thaiNumbers" => F::Thai,
        "russianLower" => F::LowerCyrillic,
        "russianUpper" => F::UpperCyrillic,
        _ => F::Decimal,
    }
}

/// The format of a code in binary and RTF files (`nfc`).
pub fn format_of_code(code: u32) -> NumberFormat {
    use NumberFormat as F;
    match code {
        1 => F::UpperRoman,
        2 => F::LowerRoman,
        3 => F::UpperLetter,
        4 => F::LowerLetter,
        5 => F::Ordinal,
        6 => F::CardinalText,
        7 => F::OrdinalText,
        8 => F::Hex,
        9 => F::Chicago,
        10 | 11 | 16 | 33..=39 | 41 | 42 => F::Ideographs,
        12 | 20 => F::Aiueo,
        13 | 21 => F::Iroha,
        14 | 19 => F::FullWidth,
        18 => F::Circled,
        22 => F::DecimalZero,
        23 => F::Bullet,
        24 => F::Ganada,
        25 => F::Chosung,
        26 => F::WithStop,
        27 => F::InParentheses,
        30 => F::HeavenlyStems,
        31 => F::EarthlyBranches,
        45 | 47 => F::Hebrew,
        46 => F::ArabicAlpha,
        48 => F::ArabicAbjad,
        49 => F::Hindi,
        53 => F::Thai,
        57 => F::NumberInDash,
        58 => F::LowerCyrillic,
        59 => F::UpperCyrillic,
        255 => F::None,
        _ => F::Decimal,
    }
}

#[cfg(test)]
mod tests {
    use super::{format_number as f, NumberFormat as F};

    #[test]
    fn western() {
        assert_eq!(f(1994, F::UpperRoman), "MCMXCIV");
        assert_eq!(f(4, F::LowerRoman), "iv");
        assert_eq!((f(1, F::LowerLetter), f(26, F::LowerLetter), f(28, F::LowerLetter)), ("a".into(), "z".into(), "bb".into()));
        assert_eq!((f(1, F::Ordinal), f(12, F::Ordinal), f(23, F::Ordinal)), ("1st".into(), "12th".into(), "23rd".into()));
        assert_eq!(f(121, F::CardinalText), "One hundred twenty-one");
        assert_eq!(f(20, F::OrdinalText), "Twentieth");
        assert_eq!(f(1005, F::OrdinalText), "One thousand fifth");
        assert_eq!(f(200, F::OrdinalText), "Two hundredth");
        assert_eq!((f(7, F::DecimalZero), f(10, F::DecimalZero)), ("07".into(), "10".into()));
        assert_eq!(f(3, F::NumberInDash), "- 3 -");
        assert_eq!(f(5, F::Chicago), "**");
        assert_eq!(f(5, F::None), "");
    }

    #[test]
    fn eastern() {
        assert_eq!((f(3, F::Circled), f(21, F::Circled)), ("③".into(), "㉑".into()));
        assert_eq!((f(10, F::Ideographs), f(21, F::Ideographs), f(305, F::Ideographs)), ("十".into(), "二十一".into(), "三百零五".into()));
        assert_eq!(f(102, F::IdeographDigits), "一〇二");
        assert_eq!(f(12, F::IdeographLegal), "壹拾貳");
        assert_eq!(f(15, F::Hebrew), "טו");
        assert_eq!(f(12, F::FullWidth), "１２");
        assert_eq!(f(120_000, F::Ideographs), "十二万");
    }

    #[test]
    fn odd_values_do_not_panic() {
        for code in 0..70 {
            for value in [i64::MIN, -5, 0, 1, 9999, 10_000, 1_000_000, i64::MAX] {
                f(value, super::format_of_code(code));
            }
        }
        assert_eq!(f(0, F::UpperRoman), "0");
        assert_eq!(f(-3, F::LowerLetter), "-3");
    }
}
