//! Numbers in front of paragraphs: `1.`, `(b)`, `iv)`, `③`.

/// The number `n` (from 1) as a scheme such as `romanLcParenR` writes it.
pub fn number_text(scheme: &str, n: u32) -> String {
    const ENDS: [(&str, &str, &str); 5] =
        [("ParenBoth", "(", ")"), ("ParenR", "", ")"), ("Period", "", "."), ("Minus", "", "-"), ("Plain", "", "")];
    let found = ENDS.iter().find_map(|(end, before, after)| Some((scheme.strip_suffix(end)?, *before, *after)));
    let (digits, before, after) = found.unwrap_or((scheme, "", "."));
    let number = match digits {
        "alphaLc" => letters(n, 'a', 26),
        "alphaUc" => letters(n, 'A', 26),
        "romanLc" => roman(n).to_lowercase(),
        "romanUc" => roman(n),
        "arabicDb" => digits_from(n, '０'),
        "circleNumDb" | "circleNumWdWhite" => circled(n, 0x2460),
        "circleNumWdBlack" => circled(n, 0x2776),
        "ea1Chs" | "ea1Cht" | "ea1JpnChs" | "ea1JpnKor" | "ea1JpnChsDb" => chinese(n),
        "hebrew2" => hebrew(n),
        "arabic1" => pick(n, "أبتثجحخدذرزسشصضطظعغفقكلمنهوي"),
        "arabic2" => pick(n, "أبجدهوزحطيكلمنسعفصقرشتثخذضظغ"),
        "hindiAlpha" => pick(n, "अआइईउऊऋऌऍऎएऐऑऒओऔकखगघङचछजझञटठडढणतथदधन"),
        "hindiAlpha1" => pick(n, "कखगघङचछजझञटठडढणतथदधनऩपफबभमयरऱलळऴवशषसह"),
        "hindiNum" => digits_from(n, '०'),
        "thaiAlpha" => pick(n, "กขคงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟภมยรลวศษสหฬอฮ"),
        "thaiNum" => digits_from(n, '๐'),
        _ => n.to_string(),
    };
    format!("{before}{number}{after}")
}

/// a … z, aa … zz, aaa …
fn letters(n: u32, first: char, count: u32) -> String {
    let at = n.saturating_sub(1);
    let letter = char::from_u32(first as u32 + at % count).unwrap_or(first);
    std::iter::repeat_n(letter, (at / count + 1).min(20) as usize).collect()
}

fn pick(n: u32, letters: &str) -> String {
    let count = letters.chars().count() as u32;
    letters.chars().nth((n.saturating_sub(1) % count) as usize).map(String::from).unwrap_or_default()
}

pub(crate) fn roman(n: u32) -> String {
    const PARTS: [(u32, &str); 13] = [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"),
        (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
    ];
    if n == 0 || n > 9999 {
        return n.to_string();
    }
    let (mut rest, mut text) = (n, String::new());
    for (value, sign) in PARTS {
        while rest >= value {
            text.push_str(sign);
            rest -= value;
        }
    }
    text
}

fn digits_from(n: u32, zero: char) -> String {
    n.to_string().bytes().filter_map(|b| char::from_u32(zero as u32 + u32::from(b - b'0'))).collect()
}

fn circled(n: u32, first: u32) -> String {
    let last = if first == 0x2460 { 20 } else { 10 };
    match n {
        1.. if n <= last => char::from_u32(first + n - 1).map(String::from).unwrap_or_default(),
        _ => n.to_string(),
    }
}

/// Chinese numbers up to 9999, also used in Japan and Korea.
pub(crate) fn chinese(n: u32) -> String {
    const DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    const UNITS: [(u32, char); 3] = [(1000, '千'), (100, '百'), (10, '十')];
    if n == 0 || n > 9999 {
        return n.to_string();
    }
    let (mut text, mut rest, mut gap) = (String::new(), n, false);
    for (value, unit) in UNITS {
        let digit = rest / value;
        rest %= value;
        if digit > 0 {
            if gap {
                text.push('〇');
            }
            if !(digit == 1 && value == 10 && text.is_empty()) {
                text.push(DIGITS[digit as usize]);
            }
            text.push(unit);
            gap = false;
        } else {
            gap = !text.is_empty() && rest > 0;
        }
    }
    if rest > 0 {
        if gap {
            text.push('〇');
        }
        text.push(DIGITS[rest as usize]);
    }
    text
}

fn hebrew(n: u32) -> String {
    const SIGNS: [(u32, char); 22] = [
        (400, 'ת'), (300, 'ש'), (200, 'ר'), (100, 'ק'), (90, 'צ'), (80, 'פ'), (70, 'ע'), (60, 'ס'), (50, 'נ'), (40, 'מ'),
        (30, 'ל'), (20, 'כ'), (10, 'י'), (9, 'ט'), (8, 'ח'), (7, 'ז'), (6, 'ו'), (5, 'ה'), (4, 'ד'), (3, 'ג'), (2, 'ב'),
        (1, 'א'),
    ];
    if n == 0 || n > 999 {
        return n.to_string();
    }
    let (mut rest, mut text) = (n, String::new());
    while rest > 0 {
        // 15 and 16 would spell a name of God.
        if let 15 | 16 = rest {
            text.push_str(if rest == 15 { "טו" } else { "טז" });
            break;
        }
        let (value, sign) = SIGNS.iter().find(|(value, _)| *value <= rest).copied().unwrap_or((rest, 'א'));
        text.push(sign);
        rest -= value;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::number_text;

    #[test]
    fn numbers_are_written_as_the_scheme_says() {
        let cases = [
            ("arabicPeriod", 3, "3."), ("arabicParenR", 12, "12)"), ("arabicParenBoth", 1, "(1)"), ("arabicPlain", 7, "7"),
            ("alphaLcPeriod", 2, "b."), ("alphaUcParenR", 27, "AA)"), ("romanUcPeriod", 1994, "MCMXCIV."),
            ("romanLcParenBoth", 4, "(iv)"), ("circleNumDbPlain", 3, "③"), ("circleNumWdBlackPlain", 11, "11"),
            ("ea1ChsPeriod", 12, "十二."), ("ea1JpnKorPlain", 105, "一百〇五"), ("ea1ChtPlain", 20, "二十"),
            ("hebrew2Minus", 16, "טז-"), ("thaiNumPeriod", 10, "๑๐."), ("arabicDbPlain", 5, "５"),
            ("somethingNew", 9, "9."), ("alphaLcPeriod", 0, "a."), ("romanLcPeriod", 0, "0."),
        ];
        for (scheme, n, text) in cases {
            assert_eq!(number_text(scheme, n), text, "{scheme} {n}");
        }
        assert!(number_text("alphaLcPeriod", u32::MAX).len() < 30);
    }
}
