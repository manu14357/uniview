use super::*;

fn show(code: &str, v: f64) -> String {
    let shown = Format::new(code).number(v, false);
    if shown.hashes {
        "####".into()
    } else {
        shown.copied()
    }
}

#[track_caller]
fn check(cases: &[(&str, f64, &str)]) {
    for (code, v, expected) in cases {
        assert_eq!(show(code, *v), *expected, "{v} as {code}");
    }
}

#[test]
fn general_numbers() {
    for (v, expected) in [
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (-1.5, "-1.5"),
        (0.1 + 0.2, "0.3"),
        (1234567890.0, "1234567890"),
        (12345678901.0, "12345678901"),
        (123456789012.0, "1.23457E+11"),
        (1234567.891234, "1234567.891"),
        (1.0 / 3.0, "0.333333333"),
        (100.0 / 3.0, "33.33333333"),
        (0.0001234567, "0.000123457"),
        (0.00001, "0.00001"),
        (0.00001234567, "1.23457E-05"),
        (0.000000001, "0.000000001"),
        (1e-10, "1E-10"),
        (1e100, "1E+100"),
        (-123456789012.0, "-1.23457E+11"),
        (99999999999.9, "1E+11"),
        (9999999999.96, "10000000000"),
        (1.7976931348623157e308, "1.79769E+308"),
        (123456.123456789, "123456.1235"),
    ] {
        assert_eq!(general(v), expected, "{v:e}");
    }
}

#[test]
fn general_in_a_narrow_cell() {
    let fitted = |v: f64, width: usize| fit(v, |s| s.len() <= width);
    assert_eq!(fitted(3.14159265, 5).as_deref(), Some("3.142"));
    assert_eq!(fitted(3.14159265, 2).as_deref(), Some("3"));
    assert_eq!(fitted(1234.5678, 4).as_deref(), Some("1235"));
    assert_eq!(fitted(123456789.0, 6).as_deref(), Some("1.2E+08").filter(|s| s.len() <= 6).or(Some("1E+08")));
    assert_eq!(fitted(123456789.0, 4), None);
    assert_eq!(fitted(0.000123, 6).as_deref(), Some("0.0001"));
    assert_eq!(fitted(-2.5, 2).as_deref(), Some("-3"));
    assert_eq!(fitted(0.0000123, 2).as_deref(), Some("0"));
    assert_eq!(fitted(5.0, 0), None);
}

#[test]
fn digits_and_thousands() {
    check(&[
        ("0", 1.5, "2"),
        ("0", 2.5, "3"),
        ("0", -0.4, "-0"),
        ("0.00", 1.005, "1.01"),
        ("0.00", 0.285, "0.29"),
        ("0.00", -1234.567, "-1234.57"),
        ("#,##0", 1234567.0, "1,234,567"),
        ("#,##0", 999.0, "999"),
        ("#,##0.00", 999.995, "1,000.00"),
        ("#,##0", 0.0, "0"),
        ("#,###", 0.0, ""),
        ("#", 0.0, ""),
        ("#.##", 5.0, "5."),
        (".00", 12.5, "12.50"),
        (".00", 0.5, ".50"),
        ("0000", 42.0, "0042"),
        ("0,000", 42.0, "0,042"),
        ("00,000", 42.0, "00,042"),
        ("#,##0,", 1234567.0, "1,235"),
        ("0.0,,\"M\"", 1234567.0, "1.2M"),
        ("0.00,", 1234567.0, "1234.57"),
        ("0%", 0.256, "26%"),
        ("0.0%", 0.2555, "25.6%"),
        ("0%%", 0.5, "5000%%"),
        ("???.??", 1.5, "  1.5 "),
        ("(000) 000-0000", 5551234567.0, "(555) 123-4567"),
        ("000-00-0000", 123456789.0, "123-45-6789"),
        ("00-00", 12345.0, "123-45"),
        ("0\" units\"", 3.0, "3 units"),
        ("\\x0", 3.0, "x3"),
        ("\"$\"#,##0.00", 1234.5, "$1,234.50"),
        ("$#,##0", -5.0, "-$5"),
        ("0.0.0", 1.25, "1.2.5"),
        ("0.00", 1e15, "1000000000000000.00"),
        ("0", 123456789012345680000.0, "123456789012346000000"),
        ("\"only text\"", 5.0, "only text"),
    ]);
}

#[test]
fn sections_by_sign() {
    check(&[
        ("0;(0)", -5.0, "(5)"),
        ("0;(0)", 5.0, "5"),
        ("0;(0)", 0.0, "0"),
        ("0;-0;\"zero\"", 0.0, "zero"),
        ("0;;", -1.0, ""),
        ("0;;", 0.0, ""),
        (";;;", 12.0, ""),
        ("0;0;0;@", -3.0, "3"),
        ("0;@", -3.0, "-3"),
        ("#,##0_);(#,##0)", 5.0, "5 "),
        ("#,##0_);(#,##0)", -5.0, "(5)"),
    ]);
    assert_eq!(Format::new("0;[Red]0").number(-1.0, false).color, Some(0xff0000));
    assert_eq!(Format::new("0;[Red]0").number(1.0, false).color, None);
    assert_eq!(Format::new("[Color 10]0").number(1.0, false).color, Some(0x008000));
    assert_eq!(Format::new("[color99]0").number(1.0, false).color, None);
}

#[test]
fn conditions() {
    let grades = "[>=90]\"A\";[>=80]\"B\";\"C\"";
    let sizes = "[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0";
    check(&[
        (grades, 95.0, "A"),
        (grades, 85.0, "B"),
        (grades, 10.0, "C"),
        (grades, -10.0, "-C"),
        (sizes, 2_500_000.0, "2.5M"),
        (sizes, 2_500.0, "2.5K"),
        (sizes, 25.0, "25"),
        ("[<0]0;0.0", -5.0, "5"),
        ("[<0]0;0.0", 5.0, "5.0"),
        ("[<10]0;0.0", -5.0, "-5"),
        ("[=1]\"yes\";[=0]\"no\";0", 1.0, "yes"),
        ("[=1]\"yes\";[=0]\"no\";0", 0.0, "no"),
        ("[=1]\"yes\";[=0]\"no\";0", 2.0, "2"),
        ("[<>1]\"many\";\"one\"", 1.0, "one"),
        ("[<=9999999]###-####;(###) ###-####", 5551234.0, "555-1234"),
        ("[<=9999999]###-####;(###) ###-####", 2125551234.0, "(212) 555-1234"),
    ]);
}

#[test]
fn scientific() {
    check(&[
        ("0.00E+00", 12345.0, "1.23E+04"),
        ("0.00E+00", 0.00012, "1.20E-04"),
        ("0.00E+00", 0.0, "0.00E+00"),
        ("0.00E-00", 12345.0, "1.23E04"),
        ("0.00E-00", 0.00012, "1.20E-04"),
        ("0E+0", 9.9, "1E+1"),
        ("##0.0E+0", 12345.0, "12.3E+3"),
        ("##0.0E+0", 999990.0, "1.0E+6"),
        ("##0.0E+0", 0.0012, "1.2E-3"),
        ("0.0E+00", -1500.0, "-1.5E+03"),
    ]);
}

#[test]
fn fractions() {
    check(&[
        ("# ?/?", 0.5, " 1/2"),
        ("# ?/?", 1.5, "1 1/2"),
        ("# ?/?", 5.0, "5    "),
        ("# ?/?", 0.0, "0    "),
        ("# ??/??", 3.14159265, "3  1/7 "),
        ("# ???/???", 3.14159265, "3  16/113"),
        ("# ?/8", 0.374, " 3/8"),
        ("# ?/4", 1.99, "2    "),
        ("?/?", 1.5, "3/2"),
        ("# ?/?", 0.99, "1    "),
        ("# ?/?", -1.25, "-1 1/4"),
        ("# ??/16", 0.5, "  8/16"),
        ("0 0/0", 2.0, "2 0/1"),
        ("# ?/?", 0.3333, " 1/3"),
    ]);
}

#[test]
fn dates() {
    check(&[
        ("yyyy-mm-dd", 45_000.0, "2023-03-15"),
        ("m/d/yy", 1.0, "1/1/00"),
        ("m/d/yyyy", 59.0, "2/28/1900"),
        ("m/d/yyyy", 60.0, "2/29/1900"),
        ("m/d/yyyy", 61.0, "3/1/1900"),
        ("m/d/yyyy", 0.0, "1/0/1900"),
        ("dddd, mmmm d, yyyy", 45_000.0, "Wednesday, March 15, 2023"),
        ("ddd mmm mmmmm", 45_000.0, "Wed Mar M"),
        ("d/m/yyyy", 2_958_465.0, "31/12/9999"),
        ("d/m/yyyy", 2_958_466.0, "####"),
        ("d/m/yyyy", -1.0, "####"),
        ("dd.mm.yyyy", 36_585.0, "29.02.2000"),
        ("yyyy", 73_050.0, "2099"),
        ("[$-F800]dddd, mmmm dd, yyyy", 45_000.0, "Wednesday, March 15, 2023"),
        ("yyyy\"年\"m\"月\"d\"日\"", 45_000.0, "2023年3月15日"),
    ]);
}

#[test]
fn times() {
    check(&[
        ("h:mm", 0.5, "12:00"),
        ("h:mm AM/PM", 0.0, "12:00 AM"),
        ("h:mm AM/PM", 0.75, "6:00 PM"),
        ("h A/P", 0.75, "6 P"),
        ("hh:mm:ss", 0.999_999, "24:00:00".replace("24", "00").as_str()),
        ("mm:ss", 0.5 + 61.0 / 86_400.0, "01:01"),
        ("mm:ss.0", 61.26 / 86_400.0, "01:01.3"),
        ("ss.000", 1.2345 / 86_400.0, "01.235"),
        ("[h]:mm", 1.5, "36:00"),
        ("[mm]:ss", 0.25, "360:00"),
        ("[s]", 0.5, "43200"),
        ("[h]:mm:ss", 2.0 + 3723.0 / 86_400.0, "49:02:03"),
        ("yyyy-mm-dd hh:mm", 45_000.999_999_9, "2023-03-16 00:00"),
        ("[$-F400]h:mm:ss AM/PM", 0.25, "6:00:00 AM"),
        ("h:mm", -0.5, "####"),
    ]);
}

#[test]
fn the_1904_calendar() {
    let show = |code: &str, v: f64| Format::new(code).number(v, true);
    assert_eq!(show("yyyy-mm-dd", 0.0).text, "1904-01-01");
    assert_eq!(show("yyyy-mm-dd", 43_538.0).text, "2023-03-15");
    assert_eq!(show("[h]:mm", -0.5).text, "-12:00");
    assert_eq!(show("ddd", 0.0).text, "Fri");
    assert!(show("d/m/yyyy", 2_957_004.0).hashes);
}

#[test]
fn languages() {
    check(&[
        ("[$-407]dddd, d. mmmm yyyy", 45_000.0, "Mittwoch, 15. März 2023"),
        ("[$-40C]mmmm", 45_000.0, "mars"),
        ("[$-419]d mmmm yyyy", 45_000.0, "15 марта 2023"),
        ("[$-419]mmmm yyyy", 45_000.0, "Март 2023"),
        ("[$-411]ggge\"年\"m\"月\"d\"日\"", 45_000.0, "令和5年3月15日"),
        ("[$-411]aaa", 45_000.0, "水"),
        ("[$€-407] #,##0.00", 5.0, "€ 5.00"),
        ("#,##0.00 [$zł-415]", 5.0, "5.00 zł"),
        ("[$-D000000]0", 12.0, "๑๒"),
        ("[DBNum1]0", 12.0, "一二"),
        ("[$-FFFF]mmm", 45_000.0, "Mar"),
        ("bbbb", 45_000.0, "2566"),
    ]);
}

#[test]
fn text_in_cells() {
    let text = |code: &str, s: &str| Format::new(code).text(s).copied();
    assert_eq!(text("0.00", "abc"), "abc");
    assert_eq!(text("@", "abc"), "abc");
    assert_eq!(text("0;0;0;\"<\"@\">\"", "abc"), "<abc>");
    assert_eq!(text("\"note: \"@", "abc"), "note: abc");
    assert_eq!(text(";;;", "abc"), "");
    assert_eq!(text("_(@_)", "abc"), " abc ");
    assert!(Format::new("General").keeps_text());
    assert!(!Format::new(";;;").keeps_text());
    assert_eq!(show("@", 1.5), "1.5");
}

#[test]
fn accounting_marks() {
    let shown = Format::new("_($* #,##0.00_)").number(5.0, false);
    assert_eq!(shown.text, "\u{1}($\u{2} 5.00\u{1})");
    assert_eq!(shown.copied(), " $5.00 ");
    assert_eq!(show("_(* \"-\"??_)", 0.0), " -   ");
}

#[test]
fn general_with_text() {
    check(&[("General\" kg\"", 1.5, "1.5 kg"), ("General;-General", -2.0, "-2"), ("", 1.5, "1.5")]);
    assert!(Format::new("General").number(1.0, false).general);
    assert!(Format::new("general").is_general());
}

#[test]
fn every_builtin_shows_something() {
    for id in 0..200 {
        if let Some(code) = builtin(id) {
            let shown = Format::new(code).number(1234.5678, false);
            assert!(!shown.hashes && !shown.text.is_empty(), "{id}");
        }
    }
}

#[test]
fn strange_codes_do_no_harm() {
    let pieces = [
        "\"", "\\", "_", "*", "[", "]", ";", "0", "#", "?", ".", ",", "%", "/", "E+", "E-", "@", "General", "y", "m", "d", "h", "s", ".0",
        "[h]", "[$-411]", "[$", "[>5]", "AM/PM", "g", "e", "b", "aaa", "999999999999", "é", "日", "[DBNum2]", " ",
    ];
    let mut seed = 7u64;
    for _ in 0..20_000 {
        let mut code = String::new();
        for _ in 0..8 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            code.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
        }
        let format = Format::new(&code);
        for v in [0.0, 1.5, -1234567.891, 1e300, -1e-300, 45_000.6, f64::NAN, f64::INFINITY] {
            format.number(v, false);
            format.number(v, true);
        }
        format.text("x");
    }
}
