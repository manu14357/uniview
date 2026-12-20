//! Conditional formatting: which rules a cell meets, and what they change.

use std::cell::{Cell as Counter, OnceCell};
use std::collections::HashMap;

use crate::color::{between, Rgb};
use crate::formula::{compare, parse, to_number, to_text, Cells, Context, Expr, Names, Op, Val};
use crate::grid::{column_name, Range};

/// A limit of a colour scale, data bar or icon set.
#[derive(Clone, Debug, PartialEq)]
pub enum Point {
    Min,
    Max,
    /// The smallest value, or zero when all are above it.
    AutoMin,
    AutoMax,
    Number(f64),
    /// A part of the way from the smallest to the largest value, 0 to 100.
    Percent(f64),
    /// The value that so many of the others are below, 0 to 100.
    Percentile(f64),
    Formula(Expr),
}

impl Point {
    /// From the type and value that files give, such as `percentile` and `50`.
    pub fn new(kind: &str, value: &str, row: u32, col: u32) -> Point {
        let number = value.trim().parse::<f64>().ok().filter(|n| n.is_finite());
        let formula = |otherwise: Point| parse(value, row, col).map_or(otherwise, Point::Formula);
        match (kind, number) {
            ("min", _) => Point::Min,
            ("max", _) => Point::Max,
            ("autoMin", _) => Point::AutoMin,
            ("autoMax", _) => Point::AutoMax,
            ("percent", Some(n)) => Point::Percent(n),
            ("percentile", Some(n)) => Point::Percentile(n),
            (_, Some(n)) => Point::Number(n),
            _ => formula(Point::Number(0.0)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataBar {
    pub min: Point,
    pub max: Point,
    pub color: Rgb,
    pub negative: Rgb,
    pub border: Option<Rgb>,
    pub gradient: bool,
    /// Parts of the cell that the shortest and the longest bar fill.
    pub lengths: (f64, f64),
    /// Negative bars go to the other side of an axis.
    pub axis: bool,
    /// The axis is in the middle whatever the values.
    pub middle: bool,
    pub right_to_left: bool,
    pub show_value: bool,
}

impl Default for DataBar {
    fn default() -> Self {
        DataBar {
            min: Point::Min,
            max: Point::Max,
            color: 0x638EC6,
            negative: 0xFF0000,
            border: None,
            gradient: true,
            lengths: (0.1, 0.9),
            axis: false,
            middle: false,
            right_to_left: false,
            show_value: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct IconRule {
    /// The set of each step, such as `3Arrows`, and which icon of it.
    pub icons: Vec<(String, u8)>,
    /// From which value on the step begins; the flag is false when the value itself is below.
    pub steps: Vec<(Point, bool)>,
    pub show_value: bool,
}

impl IconRule {
    pub fn new(set: &str, steps: Vec<(Point, bool)>, reverse: bool, show_value: bool) -> IconRule {
        let count = steps.len().min(5) as u8;
        let icon = |i: u8| (set.to_string(), if reverse { count - 1 - i } else { i });
        IconRule { icons: (0..count).map(icon).collect(), steps, show_value }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// The value against one limit, or two for between.
    Cell(Op, Expr),
    Between(bool, Expr, Expr),
    Formula(Expr),
    Scale(Vec<(Point, Rgb)>),
    Bar(Box<DataBar>),
    Icons(IconRule),
    Top { count: u32, percent: bool, bottom: bool },
    Average { above: bool, or_equal: bool, deviations: f64 },
    /// Values that are there more than once, or only once.
    Repeated(bool),
}

impl Test {
    /// The test says nothing until all cells of the range are known.
    pub fn needs_all(&self) -> bool {
        !matches!(self, Test::Cell(..) | Test::Between(..) | Test::Formula(_))
    }
}

impl Test {
    fn points(&mut self) -> Vec<&mut Point> {
        match self {
            Test::Scale(points) => points.iter_mut().map(|(point, _)| point).collect(),
            Test::Bar(bar) => vec![&mut bar.min, &mut bar.max],
            Test::Icons(rule) => rule.steps.iter_mut().map(|(point, _)| point).collect(),
            _ => Vec::new(),
        }
    }

    /// Put what names stand for in the place of them.
    pub fn resolve(&mut self, names: &mut Names) {
        match self {
            Test::Cell(_, e) | Test::Formula(e) => names.resolve(e),
            Test::Between(_, a, b) => {
                names.resolve(a);
                names.resolve(b);
            }
            _ => {
                for point in self.points() {
                    if let Point::Formula(e) = point {
                        names.resolve(e);
                    }
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct Rule {
    /// The lowest number comes first.
    pub priority: i32,
    pub stop: bool,
    /// Place in the list of partial formats.
    pub dxf: Option<u32>,
    pub test: Test,
    facts: OnceCell<Facts>,
}

impl Rule {
    pub fn new(priority: i32, stop: bool, dxf: Option<u32>, test: Test) -> Rule {
        Rule { priority, stop, dxf, test, facts: OnceCell::new() }
    }
}

#[derive(Debug, Default)]
pub struct Conditional {
    pub ranges: Vec<Range>,
    pub rules: Vec<Rule>,
}

/// What a rule needs to know about all cells of its range.
#[derive(Debug, Default)]
struct Facts {
    sorted: Vec<f64>,
    mean: f64,
    deviation: f64,
    counts: HashMap<String, u32>,
}

/// A bar in a cell; places are parts of its width.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub from: f64,
    pub to: f64,
    pub axis: Option<f64>,
    pub color: Rgb,
    pub border: Option<Rgb>,
    pub gradient: bool,
    /// The bar points to the left.
    pub leftwards: bool,
}

/// What the rules make of one cell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Partial formats, the most important one first.
    pub dxfs: Vec<u32>,
    pub fill: Option<Rgb>,
    pub bar: Option<Bar>,
    pub icon: Option<(String, u8)>,
    pub hide_value: bool,
}

impl Outcome {
    pub fn is_empty(&self) -> bool {
        self.dxfs.is_empty() && self.fill.is_none() && self.bar.is_none() && self.icon.is_none()
    }
}

/// The text rules, as formulas about the cell they are written for. `kind` as in `.xlsx`.
pub fn text_rule(kind: &str, text: &str, row: u32, col: u32) -> Option<Expr> {
    let cell = format!("{}{}", column_name(col), row + 1);
    let text = text.replace('"', "\"\"");
    let formula = match kind {
        "containsText" => format!("ISNUMBER(SEARCH(\"{text}\",{cell}))"),
        "notContainsText" => format!("ISERROR(SEARCH(\"{text}\",{cell}))"),
        "beginsWith" => format!("LEFT({cell},LEN(\"{text}\"))=\"{text}\""),
        "endsWith" => format!("RIGHT({cell},LEN(\"{text}\"))=\"{text}\""),
        "containsBlanks" => format!("LEN(TRIM({cell}))=0"),
        "notContainsBlanks" => format!("LEN(TRIM({cell}))>0"),
        "containsErrors" => format!("ISERROR({cell})"),
        "notContainsErrors" => format!("NOT(ISERROR({cell}))"),
        _ => return None,
    };
    parse(&formula, row, col)
}

fn key(v: &Val) -> Option<String> {
    match v {
        Val::Empty | Val::Error(_) | Val::Area(_) => None,
        Val::Text(t) if t.is_empty() => None,
        v => Some(to_text(v).to_lowercase()),
    }
}

fn gather(test: &Test, ranges: &[Range], cells: &dyn Cells) -> Facts {
    let (rows, cols) = cells.extent(None);
    let mut facts = Facts::default();
    for range in ranges {
        for r in range.r0..(range.r1 + 1).min(rows) {
            for c in range.c0..(range.c1 + 1).min(cols) {
                let v = cells.value(None, r, c);
                if let Test::Repeated(_) = test {
                    if let Some(key) = key(&v) {
                        *facts.counts.entry(key).or_default() += 1;
                    }
                } else if let Val::Number(n) = v {
                    facts.sorted.push(n);
                }
            }
        }
    }
    facts.sorted.sort_by(f64::total_cmp);
    let count = facts.sorted.len().max(1) as f64;
    facts.mean = facts.sorted.iter().sum::<f64>() / count;
    let squares: f64 = facts.sorted.iter().map(|n| (n - facts.mean).powi(2)).sum();
    facts.deviation = (squares / (count - 1.0).max(1.0)).sqrt();
    facts
}

impl Facts {
    fn min(&self) -> f64 {
        self.sorted.first().copied().unwrap_or(0.0)
    }

    fn max(&self) -> f64 {
        self.sorted.last().copied().unwrap_or(0.0)
    }

    fn point(&self, point: &Point, context: &Context) -> f64 {
        match point {
            Point::Min => self.min(),
            Point::Max => self.max(),
            Point::AutoMin => self.min().min(0.0),
            Point::AutoMax => self.max().max(0.0),
            Point::Number(n) => *n,
            Point::Percent(p) => self.min() + (self.max() - self.min()) * p / 100.0,
            Point::Percentile(p) => crate::formula::percentile(&self.sorted, (p / 100.0).clamp(0.0, 1.0)).unwrap_or(0.0),
            Point::Formula(e) => to_number(&context.eval(e)).unwrap_or(0.0),
        }
    }
}

fn scale_color(points: &[(f64, Rgb)], v: f64) -> Option<Rgb> {
    let (first, last) = (points.first()?, points.last()?);
    if v <= first.0 {
        return Some(first.1);
    }
    for pair in points.windows(2) {
        let ((a, from), (b, to)) = (pair[0], pair[1]);
        if v <= b {
            return Some(if b > a { between(from, to, (v - a) / (b - a)) } else { to });
        }
    }
    Some(last.1)
}

impl DataBar {
    fn bar(&self, min: f64, max: f64, v: f64) -> Bar {
        let part = |from: f64, to: f64| if to > from { ((v.clamp(from, to) - from) / (to - from)).clamp(0.0, 1.0) } else { 1.0 };
        let (from, to, axis) = if self.axis && (self.middle || min < 0.0) {
            let axis = if self.middle { 0.5 } else if max <= 0.0 { 1.0 } else { -min / (max - min) };
            let most = if self.middle { min.abs().max(max.abs()) } else { 0.0 };
            let room = |size: f64, side: f64, limit: f64| if limit > 0.0 { (size / limit).min(1.0) * side } else { 0.0 };
            if v < 0.0 {
                (axis - room(-v, axis, if self.middle { most } else { -min }), axis, Some(axis))
            } else {
                (axis, axis + room(v, 1.0 - axis, if self.middle { most } else { max }), Some(axis))
            }
        } else {
            let (shortest, longest) = self.lengths;
            (0.0, shortest + (longest - shortest) * part(min, max), None)
        };
        let negative = axis.is_some() && v < 0.0;
        let turn = |x: f64| if self.right_to_left { 1.0 - x } else { x };
        let (a, b) = (turn(from), turn(to));
        Bar {
            from: a.min(b),
            to: a.max(b),
            axis: axis.map(turn),
            color: if negative { self.negative } else { self.color },
            border: self.border,
            gradient: self.gradient,
            leftwards: negative != self.right_to_left,
        }
    }
}

impl Rule {
    /// Apply the rule to a cell. False when the cell does not meet it.
    fn apply(&self, ranges: &[Range], v: &Val, context: &Context, out: &mut Outcome) -> bool {
        let facts = || self.facts.get_or_init(|| gather(&self.test, ranges, context.cells));
        let number = if let Val::Number(n) = v { Some(*n) } else { None };
        let holds = match &self.test {
            Test::Cell(op, limit) => match (v, context.eval(limit)) {
                (Val::Error(_), _) | (_, Val::Error(_)) => false,
                (v, limit) => {
                    let order = compare(v, &limit);
                    match op {
                        Op::Less => order.is_lt(),
                        Op::LessOrEqual => order.is_le(),
                        Op::Equal => order.is_eq(),
                        Op::GreaterOrEqual => order.is_ge(),
                        Op::Greater => order.is_gt(),
                        _ => order.is_ne(),
                    }
                }
            },
            Test::Between(inside, a, b) => match (context.eval(a), context.eval(b)) {
                (Val::Error(_), _) | (_, Val::Error(_)) => false,
                _ if matches!(v, Val::Error(_)) => false,
                (a, b) => {
                    let (low, high) = if compare(&a, &b).is_gt() { (b, a) } else { (a, b) };
                    (compare(v, &low).is_ge() && compare(v, &high).is_le()) == *inside
                }
            },
            Test::Formula(e) => context.holds(e),
            Test::Repeated(wanted) => key(v).is_some_and(|key| (facts().counts.get(&key).copied().unwrap_or(0) > 1) == *wanted),
            Test::Top { count, percent, bottom } => number.is_some_and(|n| {
                let sorted = &facts().sorted;
                let count = *count as usize;
                let count = if *percent { sorted.len() * count / 100 } else { count }.clamp(1, sorted.len().max(1));
                match bottom {
                    true => sorted.get(count - 1).is_some_and(|limit| n <= *limit),
                    false => sorted.len().checked_sub(count).and_then(|at| sorted.get(at)).is_some_and(|limit| n >= *limit),
                }
            }),
            Test::Average { above, or_equal, deviations } => number.is_some_and(|n| {
                let facts = facts();
                let limit = facts.mean + facts.deviation * deviations * if *above { 1.0 } else { -1.0 };
                (*or_equal && n == limit) || if *above { n > limit } else { n < limit }
            }),
            Test::Scale(points) => {
                let Some(n) = number else { return false };
                let points: Vec<_> = points.iter().map(|(p, color)| (facts().point(p, context), *color)).collect();
                if out.fill.is_none() {
                    out.fill = scale_color(&points, n);
                }
                return true;
            }
            Test::Bar(bar) => {
                let Some(n) = number else { return false };
                let (min, max) = (facts().point(&bar.min, context), facts().point(&bar.max, context));
                if out.bar.is_none() {
                    out.bar = Some(bar.bar(min, max, n));
                    out.hide_value |= !bar.show_value;
                }
                return true;
            }
            Test::Icons(rule) => {
                let Some(n) = number else { return false };
                let reached = |(point, own): &(Point, bool)| {
                    let from = facts().point(point, context);
                    n > from || (*own && n == from)
                };
                // The lowest step takes everything below the others.
                let step = rule.steps.iter().skip(1).rposition(reached).map_or(0, |i| i + 1);
                if out.icon.is_none() {
                    out.icon = rule.icons.get(step).cloned().filter(|(set, _)| set != "NoIcons");
                    out.hide_value |= !rule.show_value;
                }
                return true;
            }
        };
        if holds {
            out.dxfs.extend(self.dxf);
        }
        holds
    }
}

/// The rules that may apply to the cells of `area`, the most important first.
pub struct Active<'a> {
    rules: Vec<(&'a Conditional, &'a Rule)>,
}

impl<'a> Active<'a> {
    /// `complete`: all cells of the sheet are known.
    pub fn new(all: &'a [Conditional], area: &Range, complete: bool) -> Active<'a> {
        let here = all.iter().filter(|c| c.ranges.iter().any(|range| range.meets(area)));
        let mut rules: Vec<_> = here.flat_map(|c| c.rules.iter().map(move |rule| (c, rule))).collect();
        rules.retain(|(_, rule)| complete || !rule.test.needs_all());
        rules.sort_by_key(|(_, rule)| rule.priority);
        Active { rules }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn apply(&self, cells: &dyn Cells, row: u32, col: u32, steps: &Counter<u32>) -> Outcome {
        let mut out = Outcome::default();
        let mut value = None;
        let context = Context { cells, row, col, steps };
        for (conditional, rule) in &self.rules {
            if !conditional.ranges.iter().any(|range| range.contains(row, col)) {
                continue;
            }
            let v = value.get_or_insert_with(|| cells.value(None, row, col));
            if rule.apply(&conditional.ranges, v, &context, &mut out) && rule.stop {
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One column: -10, 0, 10, 20, 20, "a", empty.
    struct Column;

    impl Cells for Column {
        fn value(&self, _: Option<u32>, row: u32, col: u32) -> Val {
            match (row, col) {
                (0..=3, 0) => Val::Number(f64::from(row) * 10.0 - 10.0),
                (4, 0) => Val::Number(20.0),
                (5, 0) => Val::Text("a".into()),
                _ => Val::Empty,
            }
        }
        fn extent(&self, _: Option<u32>) -> (u32, u32) {
            (6, 1)
        }
        fn format(&self, v: f64, _: &str) -> String {
            v.to_string()
        }
        fn now(&self) -> f64 {
            45_000.0
        }
        fn date1904(&self) -> bool {
            false
        }
    }

    fn outcomes(rules: Vec<Rule>) -> Vec<Outcome> {
        let all = [Conditional { ranges: vec![Range { r0: 0, c0: 0, r1: 6, c1: 0 }], rules }];
        let active = Active::new(&all, &Range::cell(3, 0), true);
        let steps = Counter::new(10_000);
        (0..7).map(|r| active.apply(&Column, r, 0, &steps)).collect()
    }

    fn met(test: Test) -> String {
        let all = outcomes(vec![Rule::new(1, false, Some(0), test)]);
        all.iter().map(|o| if o.dxfs.is_empty() { '-' } else { 'x' }).collect()
    }

    fn formula(text: &str) -> Expr {
        parse(text, 0, 0).unwrap()
    }

    #[test]
    fn which_cells_meet_a_rule() {
        assert_eq!(met(Test::Cell(Op::Greater, formula("5"))), "--xxxx-");
        assert_eq!(met(Test::Cell(Op::Equal, formula("0"))), "-x----x");
        assert_eq!(met(Test::Between(true, formula("10"), formula("0"))), "-xx---x");
        assert_eq!(met(Test::Between(false, formula("0"), formula("10"))), "x--xxx-");
        assert_eq!(met(Test::Formula(formula("MOD(ROW(),2)=0"))), "-x-x-x-");
        assert_eq!(met(Test::Repeated(true)), "---xx--");
        assert_eq!(met(Test::Repeated(false)), "xxx--x-");
        assert_eq!(met(Test::Top { count: 1, percent: false, bottom: false }), "---xx--");
        assert_eq!(met(Test::Top { count: 40, percent: true, bottom: true }), "xx-----");
        assert_eq!(met(Test::Average { above: true, or_equal: false, deviations: 0.0 }), "--xxx--");
        assert_eq!(met(Test::Average { above: false, or_equal: false, deviations: 1.0 }), "x------");
        assert_eq!(met(Test::Formula(text_rule("containsText", "A", 0, 0).unwrap())), "-----x-");
        assert_eq!(met(Test::Formula(text_rule("containsBlanks", "", 0, 0).unwrap())), "------x");
        assert_eq!(met(Test::Formula(text_rule("beginsWith", "1", 0, 0).unwrap())), "--x----");
    }

    #[test]
    fn the_first_rule_counts_and_may_stop() {
        let above = |limit: &str| Test::Cell(Op::Greater, formula(limit));
        let all = outcomes(vec![Rule::new(2, false, Some(2), above("5")), Rule::new(1, true, Some(1), above("15"))]);
        assert_eq!(all[3].dxfs, [1]);
        assert_eq!(all[2].dxfs, [2]);
        let all = outcomes(vec![Rule::new(2, false, Some(2), above("5")), Rule::new(1, false, Some(1), above("15"))]);
        assert_eq!(all[3].dxfs, [1, 2]);
    }

    #[test]
    fn colour_scales() {
        let points = vec![(Point::Min, 0x000000), (Point::Percentile(50.0), 0x646464), (Point::Max, 0xFFFFFF)];
        let all = outcomes(vec![Rule::new(1, false, None, Test::Scale(points))]);
        let fills: Vec<_> = all.iter().map(|o| o.fill).collect();
        assert_eq!(fills, [Some(0), Some(0x323232), Some(0x646464), Some(0xFFFFFF), Some(0xFFFFFF), None, None]);
    }

    #[test]
    fn data_bars_with_and_without_an_axis() {
        let plain = outcomes(vec![Rule::new(1, false, None, Test::Bar(Box::default()))]);
        let length = |o: &Outcome| o.bar.as_ref().map(|b| b.to - b.from);
        assert!((length(&plain[0]).unwrap() - 0.1).abs() < 1e-9 && (length(&plain[3]).unwrap() - 0.9).abs() < 1e-9);
        assert_eq!(length(&plain[5]), None);
        let bar = DataBar { min: Point::AutoMin, max: Point::AutoMax, axis: true, lengths: (0.0, 1.0), ..DataBar::default() };
        let all = outcomes(vec![Rule::new(1, false, None, Test::Bar(Box::new(bar)))]);
        let negative = all[0].bar.clone().unwrap();
        assert!((negative.axis.unwrap() - 1.0 / 3.0).abs() < 1e-9 && negative.from.abs() < 1e-9 && negative.leftwards);
        assert_eq!(negative.color, 0xFF0000);
        assert!((all[2].bar.as_ref().unwrap().to - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn icon_sets() {
        let steps = || vec![(Point::Percent(0.0), true), (Point::Percent(33.0), true), (Point::Percent(67.0), true)];
        let icons = |reverse| outcomes(vec![Rule::new(1, false, None, Test::Icons(IconRule::new("3Arrows", steps(), reverse, false)))]);
        let numbers = |all: Vec<Outcome>| all.iter().map(|o| o.icon.as_ref().map(|i| i.1)).collect::<Vec<_>>();
        assert_eq!(numbers(icons(false)), [Some(0), Some(1), Some(1), Some(2), Some(2), None, None]);
        assert_eq!(numbers(icons(true)), [Some(2), Some(1), Some(1), Some(0), Some(0), None, None]);
        assert!(icons(false)[0].hide_value);
    }

    #[test]
    fn nothing_that_needs_all_cells_before_they_are_there() {
        let all = [Conditional {
            ranges: vec![Range::cell(0, 0)],
            rules: vec![Rule::new(1, false, None, Test::Repeated(true)), Rule::new(1, false, None, Test::Formula(formula("TRUE")))],
        }];
        assert_eq!(Active::new(&all, &Range::cell(0, 0), false).rules.len(), 1);
        assert!(Active::new(&all, &Range::cell(1, 0), true).is_empty());
    }
}
