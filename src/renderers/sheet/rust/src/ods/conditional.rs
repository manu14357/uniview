//! Conditional formats as LibreOffice writes them behind the rows of a sheet.

use uniview_opc::xml::{Reader, Start};

use crate::conditional::{text_rule, Conditional, DataBar, IconRule, Point, Rule, Test};
use crate::formula::{parse, Op};
use crate::sheet::Sheet;
use crate::style::Styles;

use super::places;
use super::styles::{color_of, Sheets};

/// Read the element that lists all of them.
pub fn read(element: &str, names: &mut Sheets, sheet: &mut Sheet, styles: &mut Styles) {
    let mut reader = Reader::new(element);
    reader.root();
    while let Some(tag) = reader.child(1) {
        let ranges = places::ranges(&tag.attr_any("target-range-address").unwrap_or_default());
        let Some(first) = ranges.first() else { continue };
        let home = (first.r0, first.c0);
        let mut rules = Vec::new();
        while let Some(tag) = reader.child(2) {
            let (test, style) = match tag.name {
                "condition" => {
                    let value = tag.attr_any("value").unwrap_or_default();
                    let home = tag.attr_any("base-cell-address").and_then(|text| places::range(&text)).map_or(home, |(_, r)| (r.r0, r.c0));
                    (test(&value, home), tag.attr_any("apply-style-name"))
                }
                "color-scale" => (Some(Test::Scale(points(&mut reader, home).into_iter().map(|(point, color)| (point, color)).collect())), None),
                "data-bar" => (bar(&tag, points(&mut reader, home)), None),
                "icon-set" => {
                    let set = tag.attr_any("icon-set-type").unwrap_or_default();
                    let steps = points(&mut reader, home).into_iter().map(|(point, _)| (point, true)).collect();
                    let shown = tag.attr_any("show-value").as_deref() != Some("false");
                    (Some(Test::Icons(IconRule::new(&set, steps, false, shown))), None)
                }
                _ => continue,
            };
            if let Some(test) = test {
                let dxf = style.map(|name| names.partial(&name, styles));
                // The first condition that is met wins.
                rules.push(Rule::new(rules.len() as i32, dxf.is_some(), dxf, test));
            }
        }
        if !rules.is_empty() {
            sheet.conditionals.push(Conditional { ranges, rules });
        }
    }
}

/// The limits of a scale, bar or set of icons, with their colours.
fn points(reader: &mut Reader, (row, col): (u32, u32)) -> Vec<(Point, u32)> {
    let depth = reader.depth();
    let mut points = Vec::new();
    while let Some(tag) = reader.child(depth) {
        let kind = match tag.attr_any("type").as_deref() {
            Some("minimum") => "min",
            Some("maximum") => "max",
            Some("auto-minimum") => "autoMin",
            Some("auto-maximum") => "autoMax",
            Some("percent") => "percent",
            Some("percentile") => "percentile",
            Some("formula") => "formula",
            _ => "num",
        };
        let value = places::formula(&tag.attr_any("value").unwrap_or_default());
        let color = tag.attr_any("color").and_then(|text| color_of(&text)).unwrap_or(0xFFFFFF);
        points.push((Point::new(kind, &value, row, col), color));
        if points.len() >= 8 {
            break;
        }
    }
    points
}

fn bar(tag: &Start, points: Vec<(Point, u32)>) -> Option<Test> {
    let mut points = points.into_iter().map(|(point, _)| point);
    let color = |name: &str, usual: u32| tag.attr_any(name).and_then(|text| color_of(&text)).unwrap_or(usual);
    let length = |name: &str, usual: f64| tag.attr_any(name).and_then(|text| text.parse::<f64>().ok()).unwrap_or(usual).clamp(0.0, 100.0) / 100.0;
    let axis = tag.attr_any("axis-position").unwrap_or_default();
    let usual = DataBar::default();
    Some(Test::Bar(Box::new(DataBar {
        min: points.next()?,
        max: points.next()?,
        color: color("positive-color", usual.color),
        negative: color("negative-color", usual.negative),
        gradient: tag.attr_any("gradient").as_deref() != Some("false"),
        lengths: (length("min-length", 0.0), length("max-length", 100.0)),
        axis: axis != "none",
        middle: axis == "middle",
        show_value: tag.attr_any("show-value").as_deref() != Some("false"),
        ..usual
    })))
}

/// The parts of `1;"a,b"` between the separators outside of texts and brackets.
fn arguments(text: &str) -> Vec<&str> {
    let (mut parts, mut start, mut depth, mut quoted) = (Vec::new(), 0, 0, false);
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth -= 1,
            ',' | ';' if !quoted && depth == 0 => {
                parts.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

fn test(value: &str, (row, col): (u32, u32)) -> Option<Test> {
    let expr = |text: &str| parse(&places::formula(text.trim()), row, col);
    let value = value.trim();
    for (sign, op) in [("<=", Op::LessOrEqual), (">=", Op::GreaterOrEqual), ("!=", Op::NotEqual), ("<>", Op::NotEqual), ("<", Op::Less), (">", Op::Greater), ("=", Op::Equal)] {
        if let Some(limit) = value.strip_prefix(sign) {
            return Some(Test::Cell(op, expr(limit)?));
        }
    }
    let (name, inside) = match value.split_once('(') {
        Some((name, inside)) => (name.trim(), inside.trim_end().strip_suffix(')').unwrap_or(inside)),
        None => (value, ""),
    };
    let arguments = arguments(inside);
    let count = || inside.trim().parse::<f64>().ok().filter(|n| *n >= 0.0).map_or(10, |n| n.min(1000.0) as u32);
    let text = |kind: &str| {
        let text = inside.trim().strip_prefix('"').and_then(|text| text.strip_suffix('"')).unwrap_or(inside).replace("\"\"", "\"");
        text_rule(kind, &text, row, col).map(Test::Formula)
    };
    let top = |percent, bottom| Some(Test::Top { count: count(), percent, bottom });
    let average = |above, or_equal| Some(Test::Average { above, or_equal, deviations: 0.0 });
    match name {
        "between" | "not-between" => Some(Test::Between(name == "between", expr(arguments.first()?)?, expr(arguments.get(1)?)?)),
        "formula-is" => Some(Test::Formula(expr(inside)?)),
        "duplicate" => Some(Test::Repeated(true)),
        "unique" => Some(Test::Repeated(false)),
        "top-elements" => top(false, false),
        "bottom-elements" => top(false, true),
        "top-percent" => top(true, false),
        "bottom-percent" => top(true, true),
        "above-average" => average(true, false),
        "below-average" => average(false, false),
        "above-equal-average" => average(true, true),
        "below-equal-average" => average(false, true),
        "is-error" => text("containsErrors"),
        "is-no-error" => text("notContainsErrors"),
        "begins-with" => text("beginsWith"),
        "ends-with" => text("endsWith"),
        "contains-text" => text("containsText"),
        "not-contains-text" => text("notContainsText"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions() {
        let five = || parse("5", 0, 0).unwrap();
        let test = |text: &str| test(text, (0, 0));
        assert_eq!(test(">=5"), Some(Test::Cell(Op::GreaterOrEqual, five())));
        assert_eq!(test("=[.$B$1]"), Some(Test::Cell(Op::Equal, parse("$B$1", 0, 0).unwrap())));
        assert_eq!(test("between(5,5)"), Some(Test::Between(true, five(), five())));
        assert_eq!(test("formula-is(AND([.A1]>5;[.B1]=\"a;b\"))"), Some(Test::Formula(parse("AND(A1>5,B1=\"a;b\")", 0, 0).unwrap())));
        assert_eq!(test("top-percent(20)"), Some(Test::Top { count: 20, percent: true, bottom: false }));
        assert!(matches!(test("contains-text(\"a\")"), Some(Test::Formula(_))));
        assert_eq!([test("between(5)"), test("something"), test("")], [None, None, None]);
    }
}
