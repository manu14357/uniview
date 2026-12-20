//! Conditional formats of a worksheet, and the newer ones in its extensions.

use std::collections::HashMap;

use uniview_opc::xml::{Reader, Start};

use super::styles;
use crate::color::Colors;
use crate::conditional::{text_rule, Conditional, DataBar, IconRule, Point, Rule, Test};
use crate::formula::{parse, Op};
use crate::grid::Range;
use crate::sheet::Sheet;
use crate::style::Styles;

/// Where the data bars are that an extension says more about, by their id.
pub type Bars = HashMap<String, (usize, usize)>;

/// Rules beyond this are left out; they would make every cell slow.
const MOST: usize = 10_000;

/// What the children of a rule say.
#[derive(Default)]
struct Parts {
    formulas: Vec<String>,
    points: Vec<(Point, bool)>,
    colors: Vec<u32>,
    bar: DataBar,
    icons: Vec<(String, u8)>,
    icon_set: String,
    reverse: bool,
    hide_value: bool,
    dxf: Option<u32>,
    id: Option<String>,
}

/// Formulas are written for the top left cell of the ranges.
fn origin(ranges: &[Range]) -> (u32, u32) {
    let row = ranges.iter().map(|r| r.r0).min().unwrap_or(0);
    (row, ranges.iter().map(|r| r.c0).min().unwrap_or(0))
}

/// Read a `conditionalFormatting` element that was just opened.
pub fn read(tag: &Start, reader: &mut Reader, sheet: &mut Sheet, styles: &mut Styles, bars: &mut Bars) {
    let ranges = Range::parse_list(&tag.attr("sqref").unwrap_or_default());
    let depth = reader.depth();
    let mut rules = Vec::new();
    while let Some(tag) = reader.child(depth) {
        if tag.name != "cfRule" || rules.len() >= MOST {
            continue;
        }
        let parts = Parts::read(reader, origin(&ranges), styles);
        if let Some(id) = &parts.id {
            bars.insert(id.clone(), (sheet.conditionals.len(), rules.len()));
        }
        rules.extend(rule(&tag, parts, origin(&ranges)));
    }
    if !ranges.is_empty() && sheet.conditionals.len() < MOST {
        sheet.conditionals.push(Conditional { ranges, rules });
    }
}

/// Read an `x14:conditionalFormatting` element that was just opened.
pub fn read_extended(reader: &mut Reader, sheet: &mut Sheet, styles: &mut Styles, bars: &Bars) {
    let depth = reader.depth();
    // The ranges come last, but the formulas need them: look at the rules afterwards.
    let mut found: Vec<(Start, Parts)> = Vec::new();
    let mut ranges = Vec::new();
    while let Some(tag) = reader.child(depth) {
        match tag.name {
            "cfRule" if found.len() < MOST => {
                let parts = Parts::read(reader, (0, 0), styles);
                found.push((tag, parts));
            }
            "sqref" => ranges = Range::parse_list(&reader.text()),
            _ => {}
        }
    }
    let mut rules = Vec::new();
    for (tag, parts) in found {
        let known = tag.attr("id").and_then(|id| bars.get(&*id));
        let place = known.and_then(|&(c, r)| sheet.conditionals.get_mut(c)?.rules.get_mut(r));
        match place {
            Some(old) if matches!(old.test, Test::Bar(_)) => {
                if let Some(mut new) = rule(&tag, parts, origin(&ranges)) {
                    // Some programs say only in the older rule that the number is hidden.
                    if let (Test::Bar(new), Test::Bar(old)) = (&mut new.test, &old.test) {
                        new.show_value &= old.show_value;
                    }
                    old.test = new.test;
                }
            }
            _ => rules.extend(rule(&tag, parts, origin(&ranges))),
        }
    }
    if !rules.is_empty() && !ranges.is_empty() && sheet.conditionals.len() < MOST {
        sheet.conditionals.push(Conditional { ranges, rules });
    }
}

impl Parts {
    fn read(reader: &mut Reader, origin: (u32, u32), styles: &mut Styles) -> Parts {
        let mut parts = Parts::default();
        let depth = reader.depth();
        while let Some(tag) = reader.child(depth) {
            match tag.name {
                "formula" | "f" => parts.formulas.push(reader.text().into_owned()),
                "colorScale" => parts.read_list(reader, origin, &styles.colors),
                "dataBar" => {
                    parts.bar = data_bar(&tag);
                    parts.hide_value = tag.flag("showValue") == Some(false);
                    parts.read_list(reader, origin, &styles.colors);
                }
                "iconSet" => {
                    parts.icon_set = tag.attr("iconSet").map_or("3TrafficLights1".into(), |name| name.into_owned());
                    parts.reverse = tag.flag("reverse").unwrap_or(false);
                    parts.hide_value = tag.flag("showValue") == Some(false);
                    parts.read_list(reader, origin, &styles.colors);
                }
                "dxf" => {
                    let colors = styles.colors.clone();
                    let dxf = styles::dxf(reader, &colors, |id, code| {
                        if !code.is_empty() {
                            styles.define_format(id, code);
                        }
                        Some(styles.format(id))
                    });
                    styles.dxfs.push(dxf);
                    parts.dxf = Some(styles.dxfs.len() as u32 - 1);
                }
                "extLst" => {
                    while reader.child(depth + 1).is_some() {
                        while let Some(tag) = reader.child(depth + 2) {
                            if tag.name == "id" {
                                parts.id = Some(reader.text().into_owned());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        parts
    }

    /// The limits and colours of a scale, bar or set of icons.
    fn read_list(&mut self, reader: &mut Reader, (row, col): (u32, u32), colors: &Colors) {
        let depth = reader.depth();
        while let Some(tag) = reader.child(depth) {
            let color = || styles::color(&tag, colors).rgb().unwrap_or(0);
            match tag.name {
                "cfvo" => {
                    let kind = tag.attr("type").unwrap_or_default();
                    let mut value = tag.attr("val").unwrap_or_default();
                    while let Some(tag) = reader.child(depth + 1) {
                        if tag.name == "f" {
                            value = reader.text();
                        }
                    }
                    self.points.push((Point::new(&kind, &value, row, col), tag.flag("gte").unwrap_or(true)));
                }
                "color" => self.colors.push(color()),
                "fillColor" => self.bar.color = color(),
                "negativeFillColor" => self.bar.negative = color(),
                "borderColor" => self.bar.border = Some(color()),
                "cfIcon" => {
                    let icon = tag.int("iconId").unwrap_or(0).clamp(0, 4) as u8;
                    self.icons.push((tag.attr("iconSet").unwrap_or_default().into_owned(), icon));
                }
                _ => {}
            }
        }
        self.points.truncate(8);
    }
}

fn data_bar(tag: &Start) -> DataBar {
    let length = |name: &str, usual: f64| tag.num(name).unwrap_or(usual).clamp(0.0, 100.0) / 100.0;
    let extended = tag.attr("axisPosition");
    DataBar {
        gradient: tag.flag("gradient").unwrap_or(true),
        lengths: (length("minLength", 10.0), length("maxLength", 90.0)),
        // Only the newer bars have an axis.
        axis: tag.ns == uniview_opc::xml::Ns::Sheet2009 && extended.as_deref() != Some("none"),
        middle: extended.as_deref() == Some("middle"),
        right_to_left: tag.attr("direction").as_deref() == Some("rightToLeft"),
        ..DataBar::default()
    }
}

/// `negative` colours may be the same as the others.
fn finish_bar(mut bar: DataBar, points: Vec<(Point, bool)>, colors: &[u32], hide_value: bool) -> DataBar {
    let mut points = points.into_iter().map(|(point, _)| point);
    bar.min = points.next().unwrap_or(Point::Min);
    bar.max = points.next().unwrap_or(Point::Max);
    bar.color = colors.first().copied().unwrap_or(bar.color);
    bar.show_value = !hide_value;
    bar
}

fn rule(tag: &Start, parts: Parts, (row, col): (u32, u32)) -> Option<Rule> {
    let kind = tag.attr("type").unwrap_or_default();
    let formula = |at: usize| parse(parts.formulas.get(at)?, row, col);
    let number = |name: &str| tag.int(name).unwrap_or(0);
    let test = match &*kind {
        "cellIs" => {
            let op = match tag.attr("operator").as_deref() {
                Some("lessThan") => Op::Less,
                Some("lessThanOrEqual") => Op::LessOrEqual,
                Some("equal") => Op::Equal,
                Some("notEqual") => Op::NotEqual,
                Some("greaterThanOrEqual") => Op::GreaterOrEqual,
                Some("greaterThan") => Op::Greater,
                Some(between @ ("between" | "notBetween")) => {
                    let test = Test::Between(between == "between", formula(0)?, formula(1)?);
                    return Some(finish(tag, parts.dxf, test));
                }
                _ => return None,
            };
            Test::Cell(op, formula(0)?)
        }
        "colorScale" => {
            let points = parts.points.into_iter().map(|(point, _)| point);
            Test::Scale(points.zip(parts.colors.iter().copied()).collect())
        }
        "dataBar" => Test::Bar(Box::new(finish_bar(parts.bar, parts.points, &parts.colors, parts.hide_value))),
        "iconSet" => {
            let mut rule = IconRule::new(&parts.icon_set, parts.points, parts.reverse, !parts.hide_value);
            if parts.icons.len() == rule.steps.len() {
                rule.icons = parts.icons;
            }
            Test::Icons(rule)
        }
        "top10" => Test::Top {
            count: number("rank").clamp(1, 1000) as u32,
            percent: tag.flag("percent").unwrap_or(false),
            bottom: tag.flag("bottom").unwrap_or(false),
        },
        "aboveAverage" => Test::Average {
            above: tag.flag("aboveAverage").unwrap_or(true),
            or_equal: tag.flag("equalAverage").unwrap_or(false),
            deviations: number("stdDev").clamp(0, 10) as f64,
        },
        "duplicateValues" => Test::Repeated(true),
        "uniqueValues" => Test::Repeated(false),
        kind => Test::Formula(formula(0).or_else(|| text_rule(kind, &tag.attr("text")?, row, col))?),
    };
    Some(finish(tag, parts.dxf, test))
}

fn finish(tag: &Start, own: Option<u32>, test: Test) -> Rule {
    let dxf = own.or_else(|| tag.int("dxfId").and_then(|n| u32::try_from(n).ok()));
    let priority = tag.int("priority").unwrap_or(i64::from(i32::MAX)).clamp(0, i64::from(i32::MAX)) as i32;
    Rule::new(priority, tag.flag("stopIfTrue").unwrap_or(false), dxf, test)
}
