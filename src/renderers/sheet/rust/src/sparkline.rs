//! Small charts within cells: what files say about them, and the shape that
//! the page paints.

use std::collections::HashMap;

use crate::color::Color;
use crate::json::Json;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Line,
    Column,
    /// Columns of the same height, up for what is above zero and down for what is below.
    WinLoss,
}

/// What is shown for a cell without a number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Empty {
    Gap,
    #[default]
    Zero,
    /// The line goes on to the next number.
    Span,
}

/// Where the lower or upper end of the height is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Limit {
    /// At the lowest or highest value of each sparkline.
    #[default]
    Own,
    /// The same for the whole group.
    Group,
    Fixed(f64),
}

/// Colours of points that stand out; `None` for those that do not.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Marks {
    pub all: Option<Color>,
    pub negative: Option<Color>,
    pub first: Option<Color>,
    pub last: Option<Color>,
    pub high: Option<Color>,
    pub low: Option<Color>,
}

/// One sparkline: its cell, and the cells with its values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub cell: (u32, u32),
    pub place: String,
}

/// Sparklines that look the same.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub kind: Kind,
    pub empty: Empty,
    pub min: Limit,
    pub max: Limit,
    /// Values in hidden rows and columns count as well.
    pub hidden: bool,
    pub right_to_left: bool,
    /// Of the line, in points.
    pub weight: f64,
    pub color: Color,
    pub axis: Option<Color>,
    pub marks: Marks,
    pub lines: Vec<Line>,
}

pub type Values = Vec<Option<f64>>;

/// Sparklines by their cell.
pub type Sparks = HashMap<(u32, u32), Spark>;

/// A sparkline that is ready to be painted. Heights go from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Spark {
    is_line: bool,
    color: Color,
    weight: f64,
    points: Values,
    /// Where columns begin and the axis is.
    zero: f64,
    axis: Option<Color>,
    marks: Vec<(usize, Color)>,
}

/// More values than this are not told apart in a cell.
const MOST_POINTS: usize = 1000;

/// The lowest and highest of some values; `None` without any.
fn limits<'a>(values: impl IntoIterator<Item = &'a Option<f64>>) -> Option<(f64, f64)> {
    values.into_iter().flatten().fold(None, |found, &n| {
        let (low, high) = found.unwrap_or((n, n));
        Some((n.min(low), n.max(high)))
    })
}

/// Fewer values that look the same: the lowest and highest of those next to each other.
fn thinned(values: Values) -> Values {
    if values.len() <= MOST_POINTS {
        return values;
    }
    let part = values.len().div_ceil(MOST_POINTS / 2);
    let both = |values: &[Option<f64>]| {
        let Some((low, high)) = limits(values) else { return [None, None] };
        let at = |n: f64| values.iter().position(|v| *v == Some(n));
        if at(low) <= at(high) { [Some(low), Some(high)] } else { [Some(high), Some(low)] }
    };
    values.chunks(part).flat_map(both).collect()
}

/// Straight lines over what is missing between two numbers.
fn span(values: &mut Values) {
    let mut last: Option<(usize, f64)> = None;
    for i in 0..values.len() {
        let Some(n) = values[i] else { continue };
        if let Some((from, start)) = last {
            let count = (i - from) as f64;
            (from + 1..i).for_each(|at| {
                let part = (at - from) as f64 / count;
                values[at] = Some(start * (1.0 - part) + n * part);
            });
        }
        last = Some((i, n));
    }
}

impl Group {
    /// The sparklines with the values of each, in the order of `lines`.
    pub fn sparks(&self, values: Vec<Values>) -> Vec<Option<Spark>> {
        let mut values: Vec<Values> = values.into_iter().map(thinned).collect();
        if self.empty == Empty::Zero {
            for values in values.iter_mut().filter(|values| values.iter().any(Option::is_some)) {
                values.iter_mut().for_each(|n| *n = n.or(Some(0.0)));
            }
        }
        let all = limits(values.iter().flatten());
        values.into_iter().map(|values| self.spark(values, all)).collect()
    }

    fn spark(&self, mut values: Values, group: Option<(f64, f64)>) -> Option<Spark> {
        let own = limits(&values)?;
        let group = group.unwrap_or(own);
        let end = |limit: Limit, own: f64, group: f64| match limit {
            Limit::Own => own,
            Limit::Group => group,
            Limit::Fixed(n) => n,
        };
        let is_line = self.kind == Kind::Line;
        let (low, high) = match self.kind {
            Kind::WinLoss => (-1.0, 1.0),
            _ => (end(self.min, own.0, group.0), end(self.max, own.1, group.1)),
        };
        // Halves, because the whole of a very large height is infinite.
        let height = |n: f64| match high / 2.0 - low / 2.0 {
            whole if whole > 0.0 => ((n / 2.0 - low / 2.0) / whole).clamp(0.0, 1.0),
            _ if is_line => 0.5,
            _ => f64::from(u8::from(n > 0.0 || (n == 0.0 && low < 0.0))),
        };
        let mut marks = self.marked(&values, own);
        match self.kind {
            Kind::Line if self.empty == Empty::Span => span(&mut values),
            Kind::Line => {}
            // Nothing is as high as zero.
            Kind::Column => values.iter_mut().for_each(|n| *n = n.filter(|n| *n != 0.0)),
            Kind::WinLoss => values.iter_mut().for_each(|n| *n = n.filter(|n| *n != 0.0).map(f64::signum)),
        }
        let mut points: Values = values.into_iter().map(|n| n.map(height)).collect();
        if self.right_to_left {
            points.reverse();
            marks.iter_mut().for_each(|(i, _)| *i = points.len() - 1 - *i);
        }
        // The axis is at zero, which may be out of sight.
        let axis = self.axis.filter(|_| low <= 0.0 && high >= 0.0);
        Some(Spark { is_line, color: self.color, weight: self.weight, points, zero: height(0.0), axis, marks })
    }

    /// The points that stand out, with their colours.
    fn marked(&self, values: &Values, (low, high): (f64, f64)) -> Vec<(usize, Color)> {
        let m = &self.marks;
        let first = values.iter().position(Option::is_some);
        let last = values.iter().rposition(Option::is_some);
        let color = |i: usize, n: f64| {
            let on = |color: Option<Color>, is_so: bool| color.filter(|_| is_so);
            on(m.high, n == high)
                .or(on(m.low, n == low))
                .or(on(m.first, Some(i) == first))
                .or(on(m.last, Some(i) == last))
                .or(on(m.negative, n < 0.0))
                .or(on(m.all, self.kind == Kind::Line))
        };
        values.iter().enumerate().filter_map(|(i, n)| Some((i, color(i, (*n)?)?))).collect()
    }
}

impl Spark {
    /// `Sparkline` in protocol.ts.
    pub fn write(&self, j: &mut Json) {
        j.key("line").flag(self.is_line).key("color").raw(&self.color.json()).key("zero").number(self.zero);
        if self.is_line {
            j.key("weight").number(self.weight);
        }
        j.key("points").list(|j| {
            for point in &self.points {
                match point {
                    Some(height) => j.number(*height),
                    None => j.raw("null"),
                };
            }
        });
        if let Some(axis) = self.axis {
            j.key("axis").raw(&axis.json());
        }
        if !self.marks.is_empty() {
            j.key("marks").list(|j| {
                for (i, color) in &self.marks {
                    j.list(|j| {
                        j.number(*i as f64).raw(&color.json());
                    });
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::Rgb(0xFF0000);
    const BLUE: Color = Color::Rgb(0x0000FF);

    fn one(group: &Group, values: &[Option<f64>]) -> Spark {
        group.sparks(vec![values.to_vec()]).remove(0).unwrap()
    }

    fn numbers(values: &[f64]) -> Values {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn heights_lie_between_the_limits() {
        let line = Group::default();
        assert_eq!(one(&line, &numbers(&[10.0, 30.0, 20.0])).points, numbers(&[0.0, 1.0, 0.5]));
        assert_eq!(one(&line, &numbers(&[7.0, 7.0])).points, numbers(&[0.5, 0.5]));
        let fixed = Group { min: Limit::Fixed(0.0), max: Limit::Fixed(20.0), ..Group::default() };
        assert_eq!(one(&fixed, &numbers(&[10.0, 30.0, -5.0])).points, numbers(&[0.5, 1.0, 0.0]));
        let same = Group { min: Limit::Group, max: Limit::Group, ..Group::default() };
        let sparks = same.sparks(vec![numbers(&[0.0, 5.0]), numbers(&[10.0]), vec![None]]);
        assert_eq!(sparks[0].as_ref().unwrap().points, numbers(&[0.0, 0.5]));
        assert_eq!(sparks[1].as_ref().unwrap().points, numbers(&[1.0]));
        assert_eq!(sparks[2], None);
    }

    #[test]
    fn columns_begin_at_zero() {
        let column = Group { kind: Kind::Column, axis: Some(RED), ..Group::default() };
        let spark = one(&column, &numbers(&[-1.0, 0.0, 3.0]));
        assert_eq!((spark.zero, spark.axis), (0.25, Some(RED)));
        assert_eq!(spark.points, [Some(0.0), None, Some(1.0)]);
        let above = one(&column, &numbers(&[2.0, 4.0]));
        assert_eq!((above.zero, above.axis), (0.0, None));
        assert_eq!(one(&column, &numbers(&[-2.0, -4.0])).zero, 1.0);
        let same = |n: f64| one(&column, &numbers(&[n, n]));
        assert_eq!((same(5.0).zero, same(5.0).points[0]), (0.0, Some(1.0)));
        assert_eq!((same(-5.0).zero, same(-5.0).points[0]), (1.0, Some(0.0)));
        let spark = one(&Group { kind: Kind::WinLoss, ..column }, &numbers(&[-9.0, 0.0, 0.1]));
        assert_eq!((spark.zero, spark.points), (0.5, vec![Some(0.0), None, Some(1.0)]));
    }

    #[test]
    fn cells_without_a_number() {
        let values = [Some(1.0), None, Some(3.0), None];
        let points = |empty| one(&Group { empty, ..Group::default() }, &values).points;
        assert_eq!(points(Empty::Gap), [Some(0.0), None, Some(1.0), None]);
        assert_eq!(points(Empty::Span), [Some(0.0), Some(0.5), Some(1.0), None]);
        assert_eq!([points(Empty::Zero)[1], points(Empty::Zero)[3]], [Some(0.0); 2]);
    }

    #[test]
    fn points_that_stand_out() {
        let marks = Marks { high: Some(RED), first: Some(BLUE), negative: Some(BLUE), ..Marks::default() };
        let group = Group { kind: Kind::Column, marks, empty: Empty::Gap, ..Group::default() };
        let values = [None, Some(2.0), Some(5.0), Some(-1.0), Some(5.0), Some(1.0)];
        assert_eq!(one(&group, &values).marks, [(1, BLUE), (2, RED), (3, BLUE), (4, RED)]);
        let back = one(&Group { right_to_left: true, ..group }, &values);
        assert_eq!(back.points[5], None);
        assert_eq!(back.marks, [(4, BLUE), (3, RED), (2, BLUE), (1, RED)]);
    }

    #[test]
    fn extreme_values_stay_in_the_cell() {
        let odd = [Some(f64::MAX), None, Some(f64::MIN), Some(1e-320), Some(0.0), None];
        for kind in [Kind::Line, Kind::Column, Kind::WinLoss] {
            for limit in [Limit::Own, Limit::Group, Limit::Fixed(f64::MAX), Limit::Fixed(f64::MIN)] {
                for empty in [Empty::Gap, Empty::Zero, Empty::Span] {
                    let spark = one(&Group { kind, empty, min: limit, max: limit, ..Group::default() }, &odd);
                    assert!(spark.points.iter().flatten().chain([&spark.zero]).all(|n| (0.0..=1.0).contains(n)), "{spark:?}");
                }
            }
        }
        assert_eq!(Group::default().sparks(vec![vec![], vec![None; 9]]), [None, None]);
    }

    #[test]
    fn many_values_keep_their_highest_and_lowest() {
        let mut values = numbers(&vec![5.0; 100_000]);
        (values[777], values[99_999]) = (Some(9.0), Some(1.0));
        let points = one(&Group::default(), &values).points;
        assert!(points.len() <= MOST_POINTS);
        assert!(points[..10].contains(&Some(1.0)) && points.last() == Some(&Some(0.0)));
    }
}
