//! Number formats of OpenDocument, which are elements, as the codes of Excel.

use std::collections::HashMap;

use uniview_opc::xml::{Reader, Start};

/// A code, and the other formats that are used when a condition is met.
#[derive(Debug, Default)]
struct Format {
    code: String,
    others: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub struct Formats {
    list: HashMap<String, Format>,
}

/// Elements that describe a format.
pub fn is_format(name: &str) -> bool {
    matches!(name, "number-style" | "currency-style" | "percentage-style" | "date-style" | "time-style" | "boolean-style" | "text-style")
}

impl Formats {
    /// Read a format element that was just opened.
    pub fn read(&mut self, tag: &Start, reader: &mut Reader) {
        let Some(name) = tag.attr_any("name") else { return };
        let mut format = Format::default();
        let percent = tag.name == "percentage-style";
        // Hours, minutes or seconds that go on past a day: the first of them says so.
        let mut elapsed = tag.attr_any("truncate-on-overflow").as_deref() == Some("false");
        let depth = reader.depth();
        let mut color = String::new();
        while let Some(part) = reader.child(depth) {
            let long = part.attr_any("style").as_deref() == Some("long");
            let code = &mut format.code;
            let mut time = |letter: &str| {
                let letters = letter.repeat(1 + usize::from(long));
                if std::mem::take(&mut elapsed) { format!("[{letters}]") } else { letters }
            };
            match part.name {
                "number" => code.push_str(&number(&part, reader)),
                "scientific-number" => code.push_str(&scientific(&part)),
                "fraction" => code.push_str(&fraction(&part)),
                "text" => push_text(&reader.text(), percent, code),
                "currency-symbol" => push_text(&reader.text(), false, code),
                "fill-character" => {
                    if let Some(c) = reader.text().chars().next() {
                        code.extend(['*', c]);
                    }
                }
                "text-content" => code.push('@'),
                "boolean" => code.push_str("General"),
                "day" => code.push_str(if long { "dd" } else { "d" }),
                "day-of-week" => code.push_str(if long { "dddd" } else { "ddd" }),
                "month" => code.push_str(match (is_on(&part, "textual"), long) {
                    (true, true) => "mmmm",
                    (true, false) => "mmm",
                    (false, true) => "mm",
                    (false, false) => "m",
                }),
                "year" => code.push_str(if long { "yyyy" } else { "yy" }),
                "era" => code.push_str(if long { "ggg" } else { "g" }),
                "hours" => code.push_str(&time("h")),
                "minutes" => code.push_str(&time("m")),
                "seconds" => {
                    code.push_str(&time("s"));
                    let places = digits(&part, "decimal-places", 0);
                    if places > 0 {
                        code.push('.');
                        code.push_str(&"0".repeat(places));
                    }
                }
                "am-pm" => code.push_str("AM/PM"),
                "text-properties" => color = part.attr_any("color").as_deref().and_then(color_name).unwrap_or_default().to_string(),
                "map" => {
                    let condition = part.attr_any("condition").unwrap_or_default().replace("value()", "").replace("!=", "<>");
                    let other = part.attr_any("apply-style-name").unwrap_or_default().into_owned();
                    format.others.push((condition.replace(' ', ""), other));
                }
                _ => {}
            }
        }
        let language = tag.attr_any("language").and_then(|language| language_code(&language, &tag.attr_any("country").unwrap_or_default()));
        let language = language.filter(|_| format.code.contains("mmm") || format.code.contains("ddd"));
        format.code = format!("{color}{}{}", language.unwrap_or_default(), format.code);
        self.list.insert(name.into_owned(), format);
    }

    /// The complete code of a format.
    pub fn code(&self, name: &str) -> Option<String> {
        let format = self.list.get(name)?;
        let others: Vec<(&str, &str)> = format
            .others
            .iter()
            .filter_map(|(condition, name)| Some((condition.as_str(), self.list.get(name)?.code.as_str())))
            .take(3)
            .collect();
        // The usual conditions are those that the order of sections stands for.
        let usual = matches!(others[..], [(">=0", _)] | [(">0", _), ("<0", _)] | [(">0", _), ("<0", _), ("=0", _)]);
        let mut code = String::new();
        for (condition, other) in others {
            if !usual {
                code += &format!("[{condition}]");
            }
            code += other;
            code.push(';');
        }
        Some(code + &format.code)
    }
}

fn is_on(part: &Start, name: &str) -> bool {
    part.attr_any(name).as_deref() == Some("true")
}

/// A number of digits, which is small whatever the file says.
fn digits(part: &Start, name: &str, usual: usize) -> usize {
    part.attr_any(name).and_then(|text| text.trim().parse::<usize>().ok()).map_or(usual, |n| n.min(30))
}

/// The digits behind the point, those that are always there as zeros.
fn push_places(part: &Start, code: &mut String) {
    let places = digits(part, "decimal-places", 0);
    let shown = if part.attr_any("decimal-replacement").is_some() { 0 } else { digits(part, "min-decimal-places", places).min(places) };
    if places > 0 {
        code.push('.');
        code.push_str(&"0".repeat(shown));
        code.push_str(&"#".repeat(places - shown));
    }
}

fn number(part: &Start, reader: &mut Reader) -> String {
    let least = digits(part, "min-integer-digits", 0);
    let grouping = is_on(part, "grouping");
    // Texts between the digits, by the number of digits to their right.
    let mut texts: Vec<(usize, String)> = Vec::new();
    let depth = reader.depth();
    while let Some(tag) = reader.child(depth) {
        if tag.name == "embedded-text" {
            let at = digits(&tag, "position", 0);
            let mut text = String::new();
            push_text(&reader.text(), false, &mut text);
            texts.push((at, text));
        }
    }
    if part.attr_any("decimal-places").is_none() && !grouping && least <= 1 && texts.is_empty() {
        return "General".into();
    }
    let count = least.max(if grouping { 4 } else { 1 }).max(texts.iter().map(|t| t.0 + 1).max().unwrap_or(0));
    let mut code = String::new();
    for at in (0..count).rev() {
        code.push(if at < least { '0' } else { '#' });
        texts.iter().filter(|(place, _)| *place == at).for_each(|(_, text)| code.push_str(text));
        if grouping && at > 0 && at % 3 == 0 {
            code.push(',');
        }
    }
    push_places(part, &mut code);
    // Shown in thousands or millions.
    let mut factor = part.attr_any("display-factor").and_then(|text| text.trim().parse::<f64>().ok()).unwrap_or(1.0);
    for _ in 0..4 {
        if factor >= 1000.0 {
            code.push(',');
            factor /= 1000.0;
        }
    }
    code
}

fn scientific(part: &Start) -> String {
    let least = digits(part, "min-integer-digits", 1);
    let step = digits(part, "exponent-interval", 0);
    let mut code = "#".repeat(step.saturating_sub(least)) + &"0".repeat(least);
    push_places(part, &mut code);
    code.push_str(if part.attr_any("forced-exponent-sign").as_deref() == Some("false") { "E-" } else { "E+" });
    code + &"0".repeat(digits(part, "min-exponent-digits", 2).max(1))
}

fn fraction(part: &Start) -> String {
    let whole = match part.attr_any("min-integer-digits") {
        None => String::new(),
        Some(_) => match digits(part, "min-integer-digits", 0) {
            0 => "# ".into(),
            n => "0".repeat(n) + " ",
        },
    };
    let above = "?".repeat(digits(part, "min-numerator-digits", 1).max(1));
    let below = match part.attr_any("denominator-value").and_then(|text| text.trim().parse::<u32>().ok()) {
        Some(n) if n > 0 => n.to_string(),
        _ => "?".repeat(digits(part, "min-denominator-digits", 1).max(1)),
    };
    format!("{whole}{above}/{below}")
}

/// Text that is shown as it is. The sign of a percentage multiplies by 100.
fn push_text(text: &str, percent: bool, code: &mut String) {
    for (i, part) in text.split(|c| percent && c == '%').enumerate() {
        if i > 0 {
            code.push('%');
        }
        for (i, plain) in part.split('"').enumerate() {
            if i > 0 {
                code.push_str("\\\"");
            }
            if !plain.is_empty() {
                code.push('"');
                code.push_str(plain);
                code.push('"');
            }
        }
    }
}

/// The colours that format codes have a name for.
fn color_name(text: &str) -> Option<&'static str> {
    Some(match text.trim().to_ascii_lowercase().as_str() {
        "#ff0000" => "[Red]",
        "#0000ff" => "[Blue]",
        "#00ff00" => "[Green]",
        "#00ffff" => "[Cyan]",
        "#ff00ff" => "[Magenta]",
        "#ffff00" => "[Yellow]",
        "#ffffff" => "[White]",
        "#000000" => "[Black]",
        _ => return None,
    })
}

/// The language of names of months and days, as codes have it.
fn language_code(language: &str, country: &str) -> Option<String> {
    let id = match (language, country) {
        ("de", _) => 0x407,
        ("fr", _) => 0x40C,
        ("es", _) => 0xC0A,
        ("it", _) => 0x410,
        ("nl", _) => 0x413,
        ("pt", "BR") => 0x416,
        ("pt", _) => 0x816,
        ("ru", _) => 0x419,
        ("pl", _) => 0x415,
        ("cs", _) => 0x405,
        ("sk", _) => 0x41B,
        ("hu", _) => 0x40E,
        ("sv", _) => 0x41D,
        ("da", _) => 0x406,
        ("nb" | "no" | "nn", _) => 0x414,
        ("fi", _) => 0x40B,
        ("tr", _) => 0x41F,
        ("el", _) => 0x408,
        ("uk", _) => 0x422,
        ("ro", _) => 0x418,
        ("ja", _) => 0x411,
        ("ko", _) => 0x412,
        ("zh", "TW" | "HK") => 0x404,
        ("zh", _) => 0x804,
        ("ar", _) => 0x401,
        ("he", _) => 0x40D,
        ("hi", _) => 0x439,
        ("th", _) => 0x41E,
        ("vi", _) => 0x42A,
        _ => return None,
    };
    Some(format!("[$-{id:X}]"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> String {
        let text = format!("<s xmlns:number='n' xmlns:style='s' xmlns:fo='f'>{text}</s>");
        let mut reader = Reader::new(&text);
        let mut formats = Formats::default();
        reader.root();
        while let Some(tag) = reader.child(1) {
            formats.read(&tag, &mut reader);
        }
        formats.code("N").unwrap()
    }

    fn plain(inside: &str) -> String {
        code(&format!("<number:number-style style:name='N'>{inside}</number:number-style>"))
    }

    #[test]
    fn numbers() {
        assert_eq!(plain("<number:number number:min-integer-digits='1'/>"), "General");
        assert_eq!(plain("<number:number number:decimal-places='2' number:min-integer-digits='1' number:grouping='true'/><number:text> kg</number:text>"), "#,##0.00\" kg\"");
        assert_eq!(plain("<number:number number:decimal-places='3' number:min-decimal-places='1' number:min-integer-digits='7' number:grouping='true'/>"), "0,000,000.0##");
        assert_eq!(plain("<number:number number:decimal-places='0' number:min-integer-digits='5'><number:embedded-text number:position='2'>-</number:embedded-text></number:number>"), "000\"-\"00");
        assert_eq!(plain("<number:scientific-number number:decimal-places='2' number:min-integer-digits='1' number:min-exponent-digits='2'/>"), "0.00E+00");
        assert_eq!(plain("<number:fraction number:min-integer-digits='0' number:min-numerator-digits='1' number:denominator-value='8'/>"), "# ?/8");
        assert_eq!(
            code("<number:percentage-style style:name='N'><number:number number:decimal-places='0' number:min-integer-digits='1'/><number:text> %!</number:text></number:percentage-style>"),
            "0\" \"%\"!\""
        );
    }

    #[test]
    fn dates_and_times() {
        assert_eq!(
            code("<number:date-style style:name='N' number:language='de' number:country='DE'><number:day number:style='long'/><number:text>. </number:text><number:month number:textual='true' number:style='long'/><number:text> </number:text><number:year number:style='long'/></number:date-style>"),
            "[$-407]dd\". \"mmmm\" \"yyyy"
        );
        assert_eq!(
            code("<number:time-style style:name='N' number:truncate-on-overflow='false'><number:hours/><number:text>:</number:text><number:minutes number:style='long'/><number:text>:</number:text><number:seconds number:style='long' number:decimal-places='2'/></number:time-style>"),
            "[h]\":\"mm\":\"ss.00"
        );
    }

    #[test]
    fn other_formats_for_some_values() {
        let one = |condition: &str| {
            code(&format!(
                "<number:number-style style:name='P'><number:number number:decimal-places='1' number:min-integer-digits='1'/></number:number-style>\
                 <number:number-style style:name='N'><style:text-properties fo:color='#ff0000'/><number:text>-</number:text>\
                 <number:number number:decimal-places='1' number:min-integer-digits='1'/><style:map style:condition='{condition}' style:apply-style-name='P'/></number:number-style>"
            ))
        };
        assert_eq!(one("value()&gt;=0"), "0.0;[Red]\"-\"0.0");
        assert_eq!(one("value()&gt;100"), "[>100]0.0;[Red]\"-\"0.0");
    }
}
