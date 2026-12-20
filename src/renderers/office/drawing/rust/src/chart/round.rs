//! Pies, rings and radar charts.

use super::labels::{Spot, Where};
use super::read::{number, Axis, AxisKind, Plot, PlotKind};
use super::scale::{Fixed, Scale};
use super::{Chart, GRAY};
use crate::fill::Fill;
use crate::geometry::{point, Path, Point, Rect};
use crate::line::LineStyle;
use crate::list::List;
use crate::text::POINT;

fn on_circle(middle: Point, radius: f32, degrees: f32) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    point(middle.x + radius * cos, middle.y + radius * sin)
}

/// A slice from `start` on, `sweep` wide, without what is nearer than `inner`.
fn slice(middle: Point, radius: f32, inner: f32, start: f32, sweep: f32) -> Path {
    let mut path = Path::default();
    let first = on_circle(middle, radius, start);
    path.move_to(first.x, first.y).arc(radius, radius, start, sweep);
    let full = sweep.abs() >= 359.99;
    if inner > 0.0 {
        let last = on_circle(middle, inner, start + sweep);
        if full {
            path.close().move_to(last.x, last.y);
        } else {
            path.line_to(last.x, last.y);
        }
        path.arc(inner, inner, start + sweep, -sweep);
    } else if !full {
        path.line_to(middle.x, middle.y);
    }
    path.close();
    path
}

impl<'a> Chart<'a, '_> {
    pub(super) fn round_plots(&mut self, list: &mut List, plots: &[Plot<'a>], area: Rect) {
        for plot in plots.iter().filter(|plot| plot.is_round()) {
            let PlotKind::Pie { start, hole } = plot.kind else { continue };
            // A pie shows its first series only, a ring all of them.
            let count = if hole > 0.0 { plot.series.len() } else { plot.series.len().min(1) };
            let apart = |series: &super::Series, i: usize| {
                let own = series.points.get(&i).and_then(|pt| number(*pt, "explosion"));
                own.or_else(|| number(series.node, "explosion")).unwrap_or(0.0).clamp(0.0, 400.0) as f32 / 100.0
            };
            let most = plot.series.iter().take(count).flat_map(|series| (0..series.values.len()).map(|i| apart(series, i)));
            let most = most.fold(0.0, f32::max);
            // Labels around the pie need some room.
            let outside = self.labels_outside(plot);
            let room = area.width.min(area.height) / 2.0 - if outside { self.text.size * POINT * 1.8 } else { 1.0 };
            let radius = (room / (1.0 + most)).max(2.0);
            let ring = radius * (1.0 - hole) / count.max(1) as f32;
            let mut spots = Vec::new();
            for (s, series) in plot.series.iter().take(count).enumerate() {
                let total: f64 = series.values.numbers.iter().flatten().map(|v| v.abs()).sum();
                if total <= 0.0 {
                    continue;
                }
                let inner = if hole > 0.0 { radius * hole + ring * s as f32 } else { 0.0 };
                let outer = if hole > 0.0 { inner + ring } else { radius };
                let mut angle = start - 90.0;
                for (i, value) in series.values.numbers.iter().enumerate() {
                    let Some(value) = value.filter(|v| *v != 0.0) else { continue };
                    let share = value.abs() / total;
                    let sweep = share as f32 * 360.0;
                    let half = angle + sweep / 2.0;
                    let middle = on_circle(area.center(), apart(series, i) * outer, half);
                    let looks = self.area_looks(plot, series, Some(i));
                    let path = slice(middle, outer, inner, angle, sweep);
                    let rect = Rect::new(middle.x - outer, middle.y - outer, outer * 2.0, outer * 2.0);
                    self.paint(list, &path, rect, &looks);
                    let end = Where::Out { angle: half, middle, radius: outer, inner };
                    spots.push(Spot { plot, series, i, value, share, rect, end });
                    angle += sweep;
                }
            }
            self.labels(list, &spots, area);
        }
    }

    fn labels_outside(&self, plot: &Plot<'a>) -> bool {
        let of_series = plot.series.first().and_then(|series| series.node.child("dLbls"));
        let Some(labels) = of_series.or_else(|| plot.node.child("dLbls")) else { return false };
        let shown = ["showVal", "showPercent", "showCatName"].iter().any(|name| super::flag(labels, name) == Some(true));
        shown && matches!(super::value(labels, "dLblPos"), Some("outEnd" | "bestFit") | None) && !matches!(plot.kind, PlotKind::Pie { hole, .. } if hole > 0.0)
    }

    pub(super) fn radar(&mut self, list: &mut List, plots: &[Plot<'a>], axes: &[Axis<'a>], area: Rect) {
        let radars: Vec<&Plot> = plots.iter().filter(|plot| matches!(plot.kind, PlotKind::Radar { .. })).collect();
        let series = || radars.iter().flat_map(|plot| &plot.series);
        let count = series().map(|series| series.values.len().max(series.categories.len())).max().unwrap_or(0);
        if count < 2 {
            return;
        }
        let values = || series().flat_map(|series| series.values.numbers.iter().flatten());
        let (low, high) = values().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(*v), high.max(*v)));
        let axis = axes.iter().find(|axis| axis.kind == AxisKind::Value);
        let names = axes.iter().find(|axis| axis.kind != AxisKind::Value);
        let scaling = axis.and_then(|axis| axis.node.child("scaling"));
        let fixed = Fixed {
            min: scaling.and_then(|node| number(node, "min")),
            max: scaling.and_then(|node| number(node, "max")),
            major: axis.and_then(|axis| number(axis.node, "majorUnit")),
            ..Fixed::default()
        };
        let (style, _) = self.text(names.and_then(|axis| axis.node.child("txPr")), 1.0, None);
        let line = style.size * POINT * 1.2;
        let middle = area.center();
        let radius = ((area.width - line * 4.0).min(area.height - line * 2.4) / 2.0).max(4.0);
        let scale = Scale::new(low, high, f64::from((radius / (style.size * POINT)).floor().clamp(2.0, 10.0)), fixed);
        let angle = |i: usize| i as f32 / count as f32 * 360.0 - 90.0;
        let place = |i: usize, value: f64| on_circle(middle, radius * scale.share(value).clamp(0.0, 1.0), angle(i));

        let hidden = axis.is_some_and(|axis| axis.hidden);
        let grid = axis.and_then(|axis| axis.node.child("majorGridlines"));
        let looks = self.looks(grid.and_then(|grid| grid.child("spPr")), Fill::None, Some(LineStyle::solid(GRAY, 1.0)));
        if let Some(line) = looks.line {
            if grid.is_some() {
                for step in scale.steps() {
                    let points: Vec<Point> = (0..count).map(|i| place(i, step)).collect();
                    let mut path = Path::default();
                    path.polygon(&points, true);
                    line.draw(list, &path, area);
                }
            }
            for i in (0..count).filter(|_| !hidden) {
                line.draw_rule(list, middle, on_circle(middle, radius, angle(i)));
            }
        }
        for plot in &radars {
            let PlotKind::Radar { filled } = plot.kind else { continue };
            let mut spots = Vec::new();
            for series in &plot.series {
                let points: Vec<(usize, Point)> =
                    (0..count).filter_map(|i| Some((i, place(i, series.values.number(i)?)))).collect();
                let only: Vec<Point> = points.iter().map(|(_, at)| *at).collect();
                let mut path = Path::default();
                path.polygon(&only, true);
                if filled {
                    let looks = self.area_looks(plot, series, None);
                    self.paint(list, &path, area, &looks);
                } else if let Some(line) = self.line_looks(series, None, super::flat::LINE) {
                    line.draw(list, &path, area);
                }
                if let Some(marker) = self.marker(plot, series, None).filter(|_| !filled) {
                    only.iter().for_each(|at| self.draw_marker(list, &marker, *at));
                }
                for (i, at) in points {
                    let value = series.values.number(i).unwrap_or(0.0);
                    spots.push(Spot::at(plot, series, i, value, 0.0, at));
                }
            }
            self.labels(list, &spots, area);
        }
        if let Some(axis) = axis.filter(|axis| !axis.hidden && super::value(axis.node, "tickLblPos") != Some("none")) {
            let (style, _) = self.text(axis.node.child("txPr"), 1.0, None);
            let own = axis.node.child("numFmt").and_then(|format| format.attr("formatCode"));
            let source = series().map(|series| series.values.format.clone()).next().unwrap_or_default();
            let code = own.map_or(source, str::to_string);
            for step in scale.steps() {
                let at = place(0, step);
                let text = self.formats.format(&code, step);
                self.write(list, &text, &style, point(at.x - 4.0, at.y), point(1.0, 0.5), f32::INFINITY, 0.0);
            }
        }
        let Some(first) = series().find(|series| series.categories.len() > 0) else { return };
        for i in (0..count).filter(|_| names.is_none_or(|names| !names.hidden)) {
            let data = &first.categories;
            let text = match data.number(i) {
                Some(number) => self.formats.format(&data.format, number),
                None => data.texts.get(i).cloned().unwrap_or_default(),
            };
            let at = on_circle(middle, radius + 6.0, angle(i));
            let (sin, cos) = angle(i).to_radians().sin_cos();
            self.write(list, &text, &style, at, point(0.5 - cos / 2.0, 0.5 - sin / 2.0), area.width * 0.3, 0.0);
        }
    }
}
