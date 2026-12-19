//! Conditional formats of `.xls`: the three rules of Excel 97, and what Excel
//! 2007 adds in records that older programs leave out.

use crate::bytes::Bytes;
use crate::conditional::{Conditional, DataBar, IconRule, Point, Rule, Test};
use crate::formula::{from_tokens, Dialect, Expr, Op};
use crate::style::Styles;

use super::links::range;
use super::styles::{cf_color, dxf};
use super::text::Encoding;

/// The order in which files number icon sets.
pub const ICON_SETS: [&str; 17] = [
    "3Arrows", "3ArrowsGray", "3Flags", "3TrafficLights1", "3TrafficLights2", "3Signs", "3Symbols", "3Symbols2", "4Arrows",
    "4ArrowsGray", "4RedToBlack", "4Rating", "4TrafficLights", "5Arrows", "5ArrowsGray", "5Rating", "5Quarters",
];

/// The ranges in front of a group of rules; `b` is after their number.
fn ranges(b: &mut Bytes) -> Option<Conditional> {
    b.take(2 + 2 + 8)?;
    let count = b.u16()?;
    let ranges = (0..count).map_while(|_| range(b)).collect();
    Some(Conditional { ranges, rules: Vec::new() })
}

/// The record `CondFmt`.
pub fn group(data: &[u8]) -> Option<Conditional> {
    ranges(&mut Bytes(data))
}

/// The record `CondFmt12`.
pub fn group12(data: &[u8]) -> Option<Conditional> {
    ranges(&mut Bytes(data.get(12..)?))
}

/// The rule of one cell against one or two values.
pub fn cell_test(op: u8, a: Option<Expr>, b: Option<Expr>) -> Option<Test> {
    let op = match op {
        1 => return Some(Test::Between(true, a?, b?)),
        2 => return Some(Test::Between(false, a?, b?)),
        3 => Op::Equal,
        4 => Op::NotEqual,
        5 => Op::Greater,
        6 => Op::Less,
        7 => Op::GreaterOrEqual,
        8 => Op::LessOrEqual,
        _ => return None,
    };
    Some(Test::Cell(op, a?))
}

/// Where the formulas of a group are written for: its first cell.
fn home(group: &Conditional) -> (u32, u32) {
    group.ranges.first().map_or((0, 0), |range| (range.r0, range.c0))
}

/// The record `CF`.
pub fn rule(data: &[u8], group: &Conditional, priority: i32, encoding: Encoding, styles: &mut Styles) -> Option<Rule> {
    let mut b = Bytes(data);
    let (kind, op, first, second) = (b.u8()?, b.u8()?, b.u16()?, b.u16()?);
    let dxf = dxf(&mut b, encoding, styles)?;
    let (row, col) = home(group);
    let mut formula = |length: u16| from_tokens(b.take(usize::from(length))?, Dialect::Xls { biff8: encoding.biff8 }, row, col);
    let (first, second) = (formula(first), formula(second));
    let test = match kind {
        1 => cell_test(op, first, second)?,
        2 => Test::Formula(first?),
        _ => return None,
    };
    styles.dxfs.push(dxf);
    Some(Rule::new(priority, true, Some(styles.dxfs.len() as u32 - 1), test))
}

/// A limit of a scale, a bar or icons.
fn point(b: &mut Bytes, row: u32, col: u32) -> Option<Point> {
    let kind = b.u8()?;
    let length = usize::from(b.u16()?);
    let formula = b.take(length)?;
    let number = if length == 0 && !matches!(kind, 2 | 3) { b.f64()? } else { 0.0 };
    let formula = from_tokens(formula, Dialect::Xls { biff8: true }, row, col);
    Some(match (kind, formula) {
        (2, _) => Point::Min,
        (3, _) => Point::Max,
        (_, Some(formula)) => Point::Formula(formula),
        (4, _) => Point::Percent(number),
        (5, _) => Point::Percentile(number),
        _ => Point::Number(number),
    })
}

/// The record `CF12`.
pub fn rule12(data: &[u8], group: &Conditional, encoding: Encoding, styles: &mut Styles) -> Option<Rule> {
    let mut b = Bytes(data.get(12..)?);
    let (kind, op, first, second) = (b.u8()?, b.u8()?, b.u16()?, b.u16()?);
    let size = b.u32()? as usize;
    let look = if size == 0 {
        b.take(2)?;
        None
    } else {
        dxf(&mut Bytes(b.take(size)?), encoding, styles)
    };
    let (row, col) = home(group);
    let mut formula = |length: u16| from_tokens(b.take(usize::from(length))?, Dialect::Xls { biff8: true }, row, col);
    let (first, second) = (formula(first), formula(second));
    let length = usize::from(b.u16()?);
    b.take(length)?;
    let flags = b.u8()?;
    let priority = i32::from(b.u16()?);
    b.u16()?;
    let length = usize::from(b.u8()?);
    let mut more = Bytes(b.take(length)?);
    let test = match kind {
        1 => cell_test(op, first, second)?,
        2 => Test::Formula(first?),
        3 => scale(&mut b, styles, row, col)?,
        4 => bar(&mut b, styles, row, col)?,
        5 => {
            let flags = more.u8()?;
            Test::Top { count: more.u16()?.into(), percent: flags & 2 != 0, bottom: flags & 1 == 0 }
        }
        6 => icons(&mut b, row, col)?,
        _ => return None,
    };
    let dxf = look.map(|look| {
        styles.dxfs.push(look);
        styles.dxfs.len() as u32 - 1
    });
    Some(Rule::new(priority, flags & 2 != 0, dxf, test))
}

fn scale(b: &mut Bytes, styles: &Styles, row: u32, col: u32) -> Option<Test> {
    b.take(3)?;
    let (points, colors) = (b.u8()?.min(8), b.u8()?.min(8));
    b.u8()?;
    let mut limits = Vec::new();
    for _ in 0..points {
        limits.push(point(b, row, col)?);
        b.f64()?;
    }
    let mut stops = Vec::new();
    for limit in limits.into_iter().take(usize::from(colors)) {
        b.f64()?;
        stops.push((limit, cf_color(b, &styles.colors)?.rgb().unwrap_or(0xFFFFFF)));
    }
    (stops.len() > 1).then_some(Test::Scale(stops))
}

fn bar(b: &mut Bytes, styles: &Styles, row: u32, col: u32) -> Option<Test> {
    b.take(3)?;
    let (flags, shortest, longest) = (b.u8()?, b.u8()?, b.u8()?);
    let color = cf_color(b, &styles.colors)?.rgb().unwrap_or(0x638EC6);
    let (min, max) = (point(b, row, col)?, point(b, row, col)?);
    Some(Test::Bar(Box::new(DataBar {
        min,
        max,
        color,
        lengths: (f64::from(shortest) / 100.0, f64::from(longest) / 100.0),
        right_to_left: flags & 1 != 0,
        show_value: flags & 2 != 0,
        ..DataBar::default()
    })))
}

fn icons(b: &mut Bytes, row: u32, col: u32) -> Option<Test> {
    b.take(3)?;
    let (count, set, flags) = (b.u8()?.min(5), b.u8()?, b.u8()?);
    let mut steps = Vec::new();
    for _ in 0..count {
        let limit = point(b, row, col)?;
        steps.push((limit, b.u8()? != 0));
        b.u32()?;
    }
    let set = ICON_SETS.get(usize::from(set))?;
    Some(Test::Icons(IconRule::new(set, steps, flags & 4 != 0, flags & 1 == 0)))
}
