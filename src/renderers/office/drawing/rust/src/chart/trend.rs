//! Trend lines: the curve of a kind that fits the points of a series best.

use uniview_opc::Node;

use super::axes::{straight, Pair, Range};
use super::flat::x_value;
use super::read::{number, value, Plot, Series};
use super::Chart;
use crate::fill::Fill;
use crate::geometry::{point, Point};
use crate::line::LineStyle;
use crate::list::List;

/// The name of a kind, for the legend.
pub fn title(kind: Option<&str>) -> &'static str {
    match kind {
        Some("exp") => "Expon.",
        Some("log") => "Log.",
        Some("movingAvg") => "Moving average",
        Some("poly") => "Poly.",
        Some("power") => "Power",
        _ => "Linear",
    }
}

/// The numbers `c` for which `c0 + c1 x + c2 x² …` fits the points best.
fn fit(points: &[(f64, f64)], degree: usize) -> Option<Vec<f64>> {
    let size = degree + 1;
    if points.len() < size {
        return None;
    }
    // Smaller numbers keep the sums exact; undone by the caller's `x / largest`.
    let mut rows = vec![vec![0.0f64; size + 1]; size];
    for (x, y) in points {
        for (r, row) in rows.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell += if c == size { y * x.powi(r as i32) } else { x.powi((r + c) as i32) };
            }
        }
    }
    for i in 0..size {
        let best = (i..size).max_by(|a, b| rows[*a][i].abs().total_cmp(&rows[*b][i].abs()))?;
        rows.swap(i, best);
        if rows[i][i].abs() < 1e-12 {
            return None;
        }
        let pivot = rows[i].clone();
        for (_, row) in rows.iter_mut().enumerate().filter(|(r, _)| *r != i) {
            let times = row[i] / pivot[i];
            row.iter_mut().zip(&pivot).for_each(|(cell, p)| *cell -= times * p);
        }
    }
    Some((0..size).map(|i| rows[i][size] / rows[i][i]).collect())
}

/// What a trend line of this kind is at `x`.
fn curve(kind: &str, degree: usize, points: &[(f64, f64)]) -> Option<Box<dyn Fn(f64) -> f64>> {
    let largest = points.iter().map(|(x, _)| x.abs()).fold(1e-300, f64::max);
    let mapped = |x: &dyn Fn(f64) -> f64, y: &dyn Fn(f64) -> f64| {
        points.iter().map(|(a, b)| (x(*a), y(*b))).filter(|(a, b)| a.is_finite() && b.is_finite()).collect::<Vec<_>>()
    };
    Some(match kind {
        "exp" => {
            let c = fit(&mapped(&|x| x / largest, &f64::ln), 1)?;
            Box::new(move |x| (c[0] + c[1] * x / largest).exp())
        }
        "log" => {
            let c = fit(&mapped(&f64::ln, &|y| y), 1)?;
            Box::new(move |x| c[0] + c[1] * x.ln())
        }
        "power" => {
            let c = fit(&mapped(&f64::ln, &f64::ln), 1)?;
            Box::new(move |x| (c[0] + c[1] * x.ln()).exp())
        }
        _ => {
            let c = fit(&mapped(&|x| x / largest, &|y| y), if kind == "poly" { degree } else { 1 })?;
            Box::new(move |x| c.iter().rev().fold(0.0, |sum, c| sum * (x / largest) + c))
        }
    })
}

impl<'a> Chart<'a, '_> {
    pub(super) fn trend_looks(&self, trend: Node<'a>, series: &Series<'a>) -> Option<LineStyle> {
        self.looks(trend.child("spPr"), Fill::None, Some(LineStyle::solid(self.color(series.index), 2.0))).line
    }

    pub(super) fn trends(&mut self, list: &mut List, plot: &Plot<'a>, pair: &Pair<'a>) {
        for series in &plot.series {
            for trend in series.node.all("trendline").take(4) {
                let Some(line) = self.trend_looks(trend, series) else { continue };
                let slots = matches!(pair.x.range, Range::Slots { .. });
                let x_of = |i: usize| if slots { Some(i as f64 + 1.0) } else { x_value(&series.categories, i) };
                let values = (0..series.values.numbers.len()).filter_map(|i| Some((x_of(i)?, series.values.number(i)?)));
                let points: Vec<(f64, f64)> = values.collect();
                // Between two categories the place is taken in proportion.
                let along = |x: f64| {
                    if slots {
                        let (first, second) = (pair.x.slot(0), pair.x.slot(1));
                        first + (second - first) * (x - 1.0) as f32
                    } else {
                        pair.x.value(x)
                    }
                };
                let place = |x: f64, y: f64| {
                    let (a, b) = (along(x), pair.y.value(y));
                    if pair.y.level { point(b, a) } else { point(a, b) }
                };
                let kind = value(trend, "trendlineType").unwrap_or("linear");
                let drawn: Vec<Point> = if kind == "movingAvg" {
                    let period = number(trend, "period").unwrap_or(2.0).clamp(2.0, 255.0) as usize;
                    let mean = |window: &[(f64, f64)]| window.iter().map(|(_, y)| y).sum::<f64>() / window.len() as f64;
                    points.windows(period).map(|window| place(window[period - 1].0, mean(window))).collect()
                } else {
                    let degree = number(trend, "order").unwrap_or(2.0).clamp(1.0, 6.0) as usize;
                    let Some(curve) = curve(kind, degree, &points) else { continue };
                    let (low, high) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), (x, _)| (l.min(*x), h.max(*x)));
                    let room = |name| number(trend, name).unwrap_or(0.0).clamp(0.0, 1e6);
                    let (low, high) = (low - room("backward"), high + room("forward"));
                    let steps = if kind == "linear" { 1 } else { 60 };
                    let x = |i: i32| low + (high - low) * f64::from(i) / f64::from(steps);
                    (0..=steps).map(|i| (x(i), curve(x(i)))).filter(|(_, y)| y.is_finite()).map(|(x, y)| place(x, y)).collect()
                };
                if drawn.len() > 1 {
                    let path = straight(&drawn);
                    line.draw(list, &path, path.bounds());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_go_through_points_that_lie_on_them() {
        let on = |f: &dyn Fn(f64) -> f64| (1..8).map(|i| (f64::from(i), f(f64::from(i)))).collect::<Vec<_>>();
        let cases: [(&str, Box<dyn Fn(f64) -> f64>); 5] = [
            ("linear", Box::new(|x| 3.0 * x - 2.0)),
            ("poly", Box::new(|x| x * x - 4.0 * x + 1.0)),
            ("exp", Box::new(|x| 2.0 * (0.5 * x).exp())),
            ("log", Box::new(|x| 1.0 + 2.0 * x.ln())),
            ("power", Box::new(|x| 3.0 * x.powf(1.5))),
        ];
        for (kind, f) in cases {
            let found = curve(kind, 2, &on(&f)).unwrap();
            for x in [1.0, 3.5, 9.0] {
                assert!((found(x) - f(x)).abs() < 1e-6 * f(x).abs().max(1.0), "{kind} {x}");
            }
        }
        assert!(curve("linear", 2, &[(1.0, 1.0)]).is_none());
        assert!(curve("linear", 2, &[(1.0, 1.0), (1.0, 2.0)]).is_none());
        assert!(curve("exp", 2, &[(1.0, -1.0), (2.0, -2.0)]).is_none());
    }
}
