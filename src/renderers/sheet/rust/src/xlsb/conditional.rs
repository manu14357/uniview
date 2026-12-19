//! Conditional formats of `.xlsb`.

use crate::bytes::Bytes;
use crate::color::Colors;
use crate::conditional::{Conditional, DataBar, IconRule, Point, Rule, Test};
use crate::formula::{from_tokens, Dialect, Expr};
use crate::xls::conditional::{cell_test, ICON_SETS};

use super::records::{formula, range, text};
use super::styles::color;

/// The ranges of a group of rules.
pub fn group(mut b: Bytes) -> Option<Conditional> {
    b.take(8)?;
    let count = b.u32()?;
    let ranges = (0..count).map_while(|_| range(&mut b)).collect();
    Some(Conditional { ranges, rules: Vec::new() })
}

/// A rule whose record was read, while the records inside of it follow.
#[derive(Default)]
pub struct Parts {
    priority: i32,
    stop: bool,
    dxf: Option<u32>,
    /// The test of a rule that needs nothing more.
    test: Option<Test>,
    home: (u32, u32),
    points: Vec<(Point, bool)>,
    colors: Vec<u32>,
    bar: Option<DataBar>,
    /// The set, whether it is turned around, and whether the value is shown.
    icons: Option<(&'static str, bool, bool)>,
}

impl Parts {
    pub fn new(mut b: Bytes, group: &Conditional) -> Option<Parts> {
        let home = group.ranges.first().map_or((0, 0), |range| (range.r0, range.c0));
        let (kind, template, dxf, priority, number) = (b.u32()?, b.u32()?, b.u32()?, b.i32()?, b.i32()?);
        b.take(8)?;
        let flags = b.u16()?;
        let lengths = [b.u32()?, b.u32()?, b.u32()?];
        text(&mut b)?;
        let formulas = lengths.map(|length| match length {
            0 => None,
            _ => from_tokens(formula(&mut b)?, Dialect::Xlsb, home.0, home.1),
        });
        Some(Parts {
            priority,
            stop: flags & 2 != 0,
            dxf: (dxf != u32::MAX).then_some(dxf),
            test: test(kind, template, number, flags, formulas),
            home,
            ..Parts::default()
        })
    }

    /// A record inside of the rule.
    pub fn add(&mut self, id: u16, mut b: Bytes, colors: &Colors) -> Option<()> {
        match id {
            0x1D7 => self.points.push(point(b, self.home)?),
            0x234 => self.colors.push(color(&mut b, colors)?.rgb().unwrap_or(0xFFFFFF)),
            0x1D3 => {
                let (shortest, longest, shown) = (b.u8()?, b.u8()?, b.u8()?);
                let lengths = (f64::from(shortest) / 100.0, f64::from(longest) / 100.0);
                self.bar = Some(DataBar { lengths, show_value: shown != 0, ..DataBar::default() });
            }
            0x1D1 => {
                let set = ICON_SETS.get(b.u32()? as usize)?;
                let flags = b.u16()?;
                self.icons = Some((set, flags & 4 != 0, flags & 2 == 0));
            }
            _ => {}
        }
        Some(())
    }

    pub fn finish(self) -> Option<Rule> {
        let test = if let Some(mut bar) = self.bar {
            let mut points = self.points.into_iter().map(|(point, _)| point);
            bar.min = points.next()?;
            bar.max = points.next()?;
            bar.color = self.colors.first().copied().unwrap_or(bar.color);
            Test::Bar(Box::new(bar))
        } else if let Some((set, reverse, show_value)) = self.icons {
            Test::Icons(IconRule::new(set, self.points, reverse, show_value))
        } else if self.colors.len() > 1 && self.points.len() > 1 {
            Test::Scale(self.points.into_iter().map(|(point, _)| point).zip(self.colors).collect())
        } else {
            self.test?
        };
        Some(Rule::new(self.priority, self.stop, self.dxf, test))
    }
}

/// A limit, and whether the value itself belongs to what begins there.
fn point(mut b: Bytes, home: (u32, u32)) -> Option<(Point, bool)> {
    let (kind, number) = (b.u32()?, b.f64()?);
    b.u32()?;
    let included = b.u32()? != 0;
    let tokens = if b.u32()? > 0 { formula(&mut b) } else { None };
    let expr = tokens.and_then(|tokens| from_tokens(tokens, Dialect::Xlsb, home.0, home.1));
    let point = match (kind, expr) {
        (2, _) => Point::Min,
        (3, _) => Point::Max,
        (_, Some(expr)) => Point::Formula(expr),
        (4, _) => Point::Percent(number),
        (5, _) => Point::Percentile(number),
        _ => Point::Number(number),
    };
    Some((point, included))
}

fn test(kind: u32, template: u32, number: i32, flags: u16, formulas: [Option<Expr>; 3]) -> Option<Test> {
    let average = |above, or_equal| Some(Test::Average { above, or_equal, deviations: f64::from(number.max(0)) });
    let [first, second, _] = formulas;
    match (kind, template) {
        (1, _) => cell_test(u8::try_from(number).ok()?, first, second),
        (_, 5) => Some(Test::Top { count: u32::try_from(number).ok()?, percent: flags & 0x10 != 0, bottom: flags & 8 != 0 }),
        (_, 7) => Some(Test::Repeated(false)),
        (_, 0x1B) => Some(Test::Repeated(true)),
        (_, 0x19) => average(true, false),
        (_, 0x1A) => average(false, false),
        (_, 0x1D) => average(true, true),
        (_, 0x1E) => average(false, true),
        _ => first.map(Test::Formula),
    }
}
