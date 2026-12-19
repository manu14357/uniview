//! Bars, lines, areas, points and bubbles between two axes.

use uniview_opc::Node;

use super::axes::{straight, Frame, Pair, Range};
use super::labels::{Spot, Where};
use super::read::{flag, number, value, Data, Grouping, Plot, PlotKind, Series};
use super::{Chart, Looks, GRAY};
use crate::color::Color;
use crate::fill::Fill;
use crate::geometry::{point, Path, Point, Rect};
use crate::line::LineStyle;
use crate::list::{List, Rule};

/// Width of a line that a file says nothing about.
pub const LINE: f32 = 3.0;

/// What to do where a value is missing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Blanks {
    Gap,
    Zero,
    Span,
}

impl<'a> Chart<'a, '_> {
    /// Everything between the axes: grid, plots, axes, and labels on top.
    pub(super) fn flat_plots(&mut self, list: &mut List, chart: Node<'a>, plots: &[Plot<'a>], frame: &Frame<'a>) {
        self.grid(list, frame);
        let blanks = match value(chart, "dispBlanksAs") {
            Some("gap") => Blanks::Gap,
            Some("span") => Blanks::Span,
            _ => Blanks::Zero,
        };
        // Areas behind bars behind lines, whatever the order in the file.
        let rank = |kind: &PlotKind| match kind {
            PlotKind::Area => 0,
            PlotKind::Bar { .. } => 1,
            PlotKind::Line => 2,
            _ => 3,
        };
        let mut order: Vec<(usize, u8, usize)> = Vec::new();
        for (p, pair) in frame.pairs.iter().enumerate() {
            order.extend(pair.plots.iter().map(|i| (p, rank(&plots[*i].kind), *i)));
        }
        order.sort_unstable();
        let mut spots = Vec::new();
        list.scope(|list| {
            // Values outside a fixed range are cut off; lines on the edge are not.
            list.clip(&Path::rect(frame.area.grown(6.0)), Rule::NonZero);
            for (p, _, i) in &order {
                let (pair, plot) = (&frame.pairs[*p], &plots[*i]);
                match plot.kind {
                    PlotKind::Bar { gap, overlap, .. } => self.bars(list, plot, pair, (gap, overlap), &mut spots),
                    PlotKind::Area => self.areas(list, plot, pair, &mut spots),
                    PlotKind::Line => self.lines(list, plot, pair, blanks, &mut spots),
                    PlotKind::Scatter => self.scatter(list, plot, pair, &mut spots),
                    PlotKind::Bubble { scale, by_area } => {
                        self.bubbles(list, plot, pair, frame.area, (scale, by_area), &mut spots);
                    }
                    PlotKind::Pie { .. } | PlotKind::Radar { .. } => {}
                }
            }
        });
        self.axes(list, frame);
        self.labels(list, &spots, frame.area);
    }

    fn bars<'p>(
        &mut self,
        list: &mut List,
        plot: &'p Plot<'a>,
        pair: &Pair<'a>,
        (gap, overlap): (f32, f32),
        spots: &mut Vec<Spot<'p, 'a>>,
    ) {
        let stacked = plot.grouping != Grouping::Standard;
        let side_by_side = if stacked { 1.0 } else { plot.series.len() as f32 };
        let parts = 1.0 + (side_by_side - 1.0) * (1.0 - overlap) + gap;
        let width = (pair.x.slot_width() / parts).max(0.3);
        let total = width * (parts - gap);
        let upright = !pair.y.level;
        // The first bar is at the side where the axis starts.
        let forward = if pair.x.at(1.0) >= pair.x.at(0.0) { 1.0 } else { -1.0 };
        let mut stack = Stack::new(plot);
        for (s, series) in plot.series.iter().enumerate() {
            let shift = if stacked { 0.0 } else { width * (1.0 - overlap) * s as f32 };
            let whole = self.area_looks(plot, series, None);
            let inverts = flag(series.node, "invertIfNegative") == Some(true);
            for i in 0..series.values.numbers.len() {
                let Some((low, high)) = stack.add(i, series) else { continue };
                let Some(value) = series.values.number(i) else { continue };
                let middle = pair.x.slot(i) + forward * (shift + width / 2.0 - total / 2.0);
                let from = if stacked { pair.y.value(low) } else { pair.y.base() };
                let to = pair.y.value(high);
                let rect = if upright {
                    Rect::around(point(middle - width / 2.0, from), point(middle + width / 2.0, to))
                } else {
                    Rect::around(point(from, middle - width / 2.0), point(to, middle + width / 2.0))
                };
                let varied = plot.varied && plot.series.len() == 1;
                let mut looks = if varied || series.points.contains_key(&i) { self.area_looks(plot, series, Some(i)) } else { whole.clone() };
                if inverts && value < 0.0 && matches!(looks.fill, Fill::Solid(_)) {
                    looks.fill = Fill::Solid(Color::WHITE);
                    looks.line = looks.line.or(Some(LineStyle::solid(Color::BLACK, 1.0)));
                }
                self.bar(list, rect, &looks);
                let away = if (to < from) == upright { 1.0 } else { -1.0 };
                let end = if upright { Where::Up(away) } else { Where::Side(away) };
                spots.push(Spot { plot, series, i, value, share: stack.share(i, value), rect, end });
            }
            self.error_bars(list, series, pair, |i| {
                let moved = forward * (shift + width / 2.0 - total / 2.0);
                let along = pair.x.slot(i) + moved;
                Some((if upright { point(along, 0.0) } else { point(0.0, along) }, stack.top(i, series)?))
            });
        }
        if let (true, Some(lines)) = (stacked, plot.node.child("serLines")) {
            self.series_lines(list, lines, plot, pair, width);
        }
        self.trends(list, plot, pair);
    }

    /// Crisp edges for plain bars, paths for all others.
    fn bar(&self, list: &mut List, rect: Rect, looks: &Looks) {
        match (&looks.fill, &looks.line) {
            (Fill::Solid(color), None) if looks.effects.is_empty() => {
                if rect.width > 0.01 && rect.height > 0.01 {
                    list.fill_rect(rect, *color);
                }
            }
            _ => self.paint(list, &Path::rect(rect), rect, looks),
        }
    }

    /// Lines from one stacked bar to the next.
    fn series_lines(&mut self, list: &mut List, node: Node<'a>, plot: &Plot<'a>, pair: &Pair<'a>, width: f32) {
        let Some(line) = self.looks(node.child("spPr"), Fill::None, Some(LineStyle::solid(GRAY, 1.0))).line else { return };
        let mut stack = Stack::new(plot);
        for series in &plot.series {
            let tops: Vec<Option<f64>> =
                (0..series.values.numbers.len()).map(|i| stack.add(i, series).map(|(_, high)| high)).collect();
            for (i, ends) in tops.windows(2).enumerate() {
                let [Some(a), Some(b)] = ends else { continue };
                let (x1, x2) = (pair.x.slot(i), pair.x.slot(i + 1));
                let step = width / 2.0 * (x2 - x1).signum();
                let place = |x: f32, v: f64| if pair.y.level { point(pair.y.value(v), x) } else { point(x, pair.y.value(v)) };
                line.draw_rule(list, place(x1 + step, *a), place(x2 - step, *b));
            }
        }
    }

    fn areas<'p>(&mut self, list: &mut List, plot: &'p Plot<'a>, pair: &Pair<'a>, spots: &mut Vec<Spot<'p, 'a>>) {
        let mut stack = Stack::new(plot);
        let stacked = plot.grouping != Grouping::Standard;
        let base = pair.y.base();
        let mut areas = Vec::new();
        for series in &plot.series {
            let count = plot.series.iter().map(|series| series.values.numbers.len()).max().unwrap_or(0);
            let (mut upper, mut lower) = (Vec::new(), Vec::new());
            for i in 0..count {
                let (low, high) = stack.add(i, series).unwrap_or((0.0, 0.0));
                let x = pair.x.slot(i);
                upper.push(point(x, pair.y.value(high)));
                lower.push(point(x, if stacked { pair.y.value(low) } else { base }));
                if let Some(value) = series.values.number(i) {
                    let rect = Rect::around(upper[i], lower[i]);
                    spots.push(Spot { plot, series, i, value, share: stack.share(i, value), rect, end: Where::Inside });
                }
            }
            if count == 1 {
                // A single value fills the whole width.
                let (left, right) = (pair.x.at(0.0), pair.x.at(1.0));
                upper = vec![point(left, upper[0].y), point(right, upper[0].y)];
                lower = vec![point(left, lower[0].y), point(right, lower[0].y)];
            }
            lower.reverse();
            upper.extend(lower);
            areas.push((series, upper));
        }
        for (series, points) in areas {
            let mut path = Path::default();
            path.polygon(&points, true);
            let looks = self.area_looks(plot, series, None);
            self.paint(list, &path, path.bounds(), &looks);
        }
        self.drop_lines(list, plot, pair);
    }

    fn lines<'p>(
        &mut self,
        list: &mut List,
        plot: &'p Plot<'a>,
        pair: &Pair<'a>,
        blanks: Blanks,
        spots: &mut Vec<Spot<'p, 'a>>,
    ) {
        self.drop_lines(list, plot, pair);
        self.high_low(list, plot, pair);
        let mut stack = Stack::new(plot);
        for series in &plot.series {
            let stacked = plot.grouping != Grouping::Standard;
            let mut points: Vec<Option<Point>> = Vec::new();
            for i in 0..series.values.numbers.len() {
                let found = stack.add(i, series);
                let value = series.values.number(i);
                let high = match (value, found) {
                    (Some(_), Some((_, high))) => Some(high),
                    (None, Some((_, high))) if stacked => Some(high),
                    _ if blanks == Blanks::Zero => Some(0.0),
                    _ => None,
                };
                points.push(high.map(|high| point(pair.x.slot(i), pair.y.value(high))));
                if let (Some(value), Some(at)) = (value, points[i]) {
                    spots.push(Spot::at(plot, series, i, value, stack.share(i, value), at));
                }
            }
            self.curve(list, series, &points, blanks == Blanks::Span, true);
            self.markers(list, plot, series, &points);
            self.error_bars(list, series, pair, |i| Some((point(pair.x.slot(i), 0.0), stack.top(i, series)?)));
        }
        self.trends(list, plot, pair);
    }

    /// A line through points, in pieces where some are missing.
    fn curve(&mut self, list: &mut List, series: &Series<'a>, points: &[Option<Point>], spans: bool, automatic: bool) {
        let Some(line) = self.line_looks(series, None, LINE) else { return };
        if !automatic && series.node.at("spPr/ln").is_none() {
            return;
        }
        let draw = |chart: &Self, list: &mut List, piece: &[(usize, Point)]| {
            if piece.len() < 2 {
                return;
            }
            let single = piece[1..].iter().any(|(i, _)| series.points.contains_key(i));
            if single && !series.smooth {
                for ends in piece.windows(2) {
                    if let Some(line) = chart.line_looks(series, Some(ends[1].0), LINE) {
                        line.draw(list, &straight(&[ends[0].1, ends[1].1]), Rect::around(ends[0].1, ends[1].1));
                    }
                }
                return;
            }
            let only: Vec<Point> = piece.iter().map(|(_, at)| *at).collect();
            let path = if series.smooth { smooth(&only) } else { straight(&only) };
            line.draw(list, &path, path.bounds());
        };
        let mut piece: Vec<(usize, Point)> = Vec::new();
        for (i, at) in points.iter().enumerate() {
            match at {
                Some(at) => piece.push((i, *at)),
                None if spans => {}
                None => {
                    draw(self, list, &piece);
                    piece.clear();
                }
            }
        }
        draw(self, list, &piece);
    }

    fn markers(&mut self, list: &mut List, plot: &Plot<'a>, series: &Series<'a>, points: &[Option<Point>]) {
        let Some(whole) = self.marker(plot, series, None) else {
            // Single points may have a marker all the same.
            for (i, at) in points.iter().enumerate().filter(|(i, _)| series.points.contains_key(i)) {
                if let (Some(at), Some(marker)) = (at, self.marker(plot, series, Some(i))) {
                    self.draw_marker(list, &marker, *at);
                }
            }
            return;
        };
        for (i, at) in points.iter().enumerate() {
            let Some(at) = at else { continue };
            if series.points.contains_key(&i) {
                if let Some(marker) = self.marker(plot, series, Some(i)) {
                    self.draw_marker(list, &marker, *at);
                }
            } else {
                self.draw_marker(list, &whole, *at);
            }
        }
    }

    /// The marks of a series, or of one of its points. `None` if it has none.
    pub(super) fn marker(&self, plot: &Plot<'a>, series: &Series<'a>, point: Option<usize>) -> Option<Marker> {
        const USUAL: [&str; 9] = ["diamond", "square", "triangle", "x", "star", "circle", "plus", "dot", "dash"];
        let own = series.node.child("marker");
        let single = point.and_then(|i| series.points.get(&i)?.child("marker"));
        let told = single.and_then(|node| value(node, "symbol")).or_else(|| value(own?, "symbol"));
        let symbol = match told {
            Some("none") => return None,
            Some("auto") | None if !plot.markers => return None,
            Some("auto") | None => USUAL[series.index % USUAL.len()],
            Some(symbol) => symbol,
        };
        let nodes = [single, own];
        let size = nodes.iter().flatten().find_map(|node| number(*node, "size")).unwrap_or(5.0).clamp(2.0, 72.0) as f32;
        let color = self.color(series.index);
        let mut looks = self.looks(own.and_then(|own| own.child("spPr")), Fill::Solid(color), Some(LineStyle::solid(color, 1.0)));
        if let Some(shape) = single.and_then(|single| single.child("spPr")) {
            looks = self.looks(Some(shape), looks.fill, looks.line);
        }
        Some(Marker { symbol: symbol.to_string(), size: size * crate::text::POINT, looks })
    }

    pub(super) fn draw_marker(&self, list: &mut List, marker: &Marker, at: Point) {
        let half = marker.size / 2.0;
        let rect = Rect::new(at.x - half, at.y - half, marker.size, marker.size);
        let Rect { x, y, .. } = rect;
        let (right, bottom) = (rect.right(), rect.bottom());
        let mut path = Path::default();
        let mut open = false;
        match marker.symbol.as_str() {
            "circle" => path = Path::ellipse(rect),
            "diamond" => {
                path.polygon(&[point(at.x, y), point(right, at.y), point(at.x, bottom), point(x, at.y)], true);
            }
            "triangle" => {
                path.polygon(&[point(at.x, y), point(right, bottom), point(x, bottom)], true);
            }
            "dash" => path = Path::rect(Rect::new(x, at.y - marker.size * 0.15, marker.size, marker.size * 0.3)),
            "dot" => path = Path::rect(Rect::new(at.x, at.y - marker.size * 0.15, half, marker.size * 0.3)),
            "x" | "star" | "plus" => {
                open = true;
                if marker.symbol != "plus" {
                    path.move_to(x, y).line_to(right, bottom).move_to(right, y).line_to(x, bottom);
                }
                if marker.symbol != "x" {
                    path.move_to(at.x, y).line_to(at.x, bottom);
                }
                if marker.symbol == "plus" {
                    path.move_to(x, at.y).line_to(right, at.y);
                }
            }
            _ => path = Path::rect(rect),
        }
        let mut looks = marker.looks.clone();
        if open {
            looks.fill = Fill::None;
        }
        self.paint(list, &path, rect, &looks);
    }

    fn scatter<'p>(&mut self, list: &mut List, plot: &'p Plot<'a>, pair: &Pair<'a>, spots: &mut Vec<Spot<'p, 'a>>) {
        for series in &plot.series {
            let points: Vec<Option<Point>> = (0..series.values.numbers.len())
                .map(|i| {
                    let x = x_value(&series.categories, i)?;
                    Some(point(pair.x.value(x), pair.y.value(series.values.number(i)?)))
                })
                .collect();
            self.curve(list, series, &points, false, plot.lines);
            self.markers(list, plot, series, &points);
            for (i, at) in points.iter().enumerate() {
                if let (Some(at), Some(value)) = (at, series.values.number(i)) {
                    spots.push(Spot::at(plot, series, i, value, 0.0, *at));
                }
            }
            self.error_bars(list, series, pair, |i| {
                let (x, y) = (x_value(&series.categories, i)?, series.values.number(i)?);
                Some((point(pair.x.value(x), pair.y.value(y)), y))
            });
        }
        self.trends(list, plot, pair);
    }

    fn bubbles<'p>(
        &mut self,
        list: &mut List,
        plot: &'p Plot<'a>,
        pair: &Pair<'a>,
        area: Rect,
        (scale, by_area): (f32, bool),
        spots: &mut Vec<Spot<'p, 'a>>,
    ) {
        let sizes = plot.series.iter().flat_map(|series| series.sizes.numbers.iter().flatten());
        let largest = sizes.fold(0.0f64, |most, size| most.max(size.abs()));
        let widest = area.width.min(area.height) * 0.25 * scale;
        let negative = flag(plot.node, "showNegBubbles").unwrap_or(false);
        for series in &plot.series {
            for i in 0..series.values.numbers.len() {
                let (Some(x), Some(y)) = (x_value(&series.categories, i), series.values.number(i)) else { continue };
                let size = series.sizes.number(i).unwrap_or(largest.max(1.0));
                if size == 0.0 || size < 0.0 && !negative {
                    continue;
                }
                let share = if largest > 0.0 { (size.abs() / largest) as f32 } else { 1.0 };
                let width = widest * if by_area { share.sqrt() } else { share };
                let at = point(pair.x.value(x), pair.y.value(y));
                let rect = Rect::new(at.x - width / 2.0, at.y - width / 2.0, width, width);
                let looks = self.area_looks(plot, series, Some(i));
                self.paint(list, &Path::ellipse(rect), rect, &looks);
                spots.push(Spot { plot, series, i, value: y, share: 0.0, rect, end: Where::Right });
            }
        }
    }

    /// Lines from the points down to the axis.
    fn drop_lines(&mut self, list: &mut List, plot: &Plot<'a>, pair: &Pair<'a>) {
        let Some(node) = plot.node.child("dropLines") else { return };
        let Some(line) = self.looks(node.child("spPr"), Fill::None, Some(LineStyle::solid(GRAY, 1.0))).line else { return };
        for (i, (_, high)) in extremes(plot).into_iter().enumerate() {
            if high.is_finite() {
                let x = pair.x.slot(i);
                line.draw_rule(list, point(x, pair.y.value(high)), point(x, pair.y.base()));
            }
        }
    }

    /// What makes a stock chart: lines from the lowest to the highest value,
    /// and boxes from the first to the last series.
    fn high_low(&mut self, list: &mut List, plot: &Plot<'a>, pair: &Pair<'a>) {
        if let Some(node) = plot.node.child("hiLowLines") {
            if let Some(line) = self.looks(node.child("spPr"), Fill::None, Some(LineStyle::solid(GRAY, 1.0))).line {
                for (i, (low, high)) in extremes(plot).into_iter().enumerate() {
                    if low <= high {
                        let x = pair.x.slot(i);
                        line.draw_rule(list, point(x, pair.y.value(low)), point(x, pair.y.value(high)));
                    }
                }
            }
        }
        let (Some(node), [first, .., last]) = (plot.node.child("upDownBars"), plot.series.as_slice()) else { return };
        let gap = number(node, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) as f32 / 100.0;
        let width = pair.x.slot_width() / (1.0 + gap);
        let outline = Some(LineStyle::solid(GRAY, 1.0));
        let shape = |name: &str| node.child(name).and_then(|bars| bars.child("spPr"));
        let up = self.looks(shape("upBars"), Fill::Solid(Color::WHITE), outline.clone());
        let down = self.looks(shape("downBars"), Fill::Solid(Color::hex(0x404040)), outline);
        for i in 0..first.values.numbers.len() {
            let (Some(open), Some(close)) = (first.values.number(i), last.values.number(i)) else { continue };
            let x = pair.x.slot(i);
            let rect = Rect::around(point(x - width / 2.0, pair.y.value(open)), point(x + width / 2.0, pair.y.value(close)));
            self.paint(list, &Path::rect(rect), rect, if close >= open { &up } else { &down });
        }
    }

    /// `at` gives the middle of the bar of point `i` across the value axis, and its value.
    fn error_bars(
        &mut self,
        list: &mut List,
        series: &Series<'a>,
        pair: &Pair<'a>,
        at: impl Fn(usize) -> Option<(Point, f64)>,
    ) {
        for bars in series.node.all("errBars").take(2) {
            let Some(line) = self.looks(bars.child("spPr"), Fill::None, Some(LineStyle::solid(Color::BLACK, 1.0))).line else { continue };
            let along_x = value(bars, "errDir") == Some("x");
            let source = if along_x { &series.categories } else { &series.values };
            let view = if along_x { &pair.x } else { &pair.y };
            if along_x && !matches!(view.range, Range::Values(_)) {
                continue;
            }
            let amount = number(bars, "val").unwrap_or(0.0);
            let known: Vec<f64> = source.numbers.iter().flatten().copied().collect();
            let count = known.len().max(1) as f64;
            let mean = known.iter().sum::<f64>() / count;
            let spread = (known.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (count - 1.0).max(1.0)).sqrt();
            let (plus, minus) = (Data::new(bars.child("plus")), Data::new(bars.child("minus")));
            let kind = value(bars, "errValType").unwrap_or("fixedVal");
            let sides = value(bars, "errBarType").unwrap_or("both");
            let caps = flag(bars, "noEndCap") != Some(true);
            for i in 0..source.numbers.len() {
                let (Some((place, top)), Some(own)) = (at(i), source.number(i)) else { continue };
                let middle = if along_x { own } else { top };
                let (up, down) = match kind {
                    "percentage" => (own.abs() * amount / 100.0, own.abs() * amount / 100.0),
                    "stdDev" => (spread * amount, spread * amount),
                    "stdErr" => (spread / count.sqrt(), spread / count.sqrt()),
                    "cust" => (plus.number(i).unwrap_or(0.0), minus.number(i).unwrap_or(0.0)),
                    _ => (amount, amount),
                };
                for (end, shown) in [(middle + up, sides != "minus"), (middle - down, sides != "plus")] {
                    if !shown || end == middle || !end.is_finite() {
                        continue;
                    }
                    let (from, to) = (view.value(middle), view.value(end));
                    let place = |along: f32, across: f32| {
                        if view.level { point(along, place.y + across) } else { point(place.x + across, along) }
                    };
                    line.draw_rule(list, place(from, 0.0), place(to, 0.0));
                    if caps {
                        line.draw_rule(list, place(to, -4.0), place(to, 4.0));
                    }
                }
            }
        }
    }
}

/// A mark on a point of a line.
pub struct Marker {
    symbol: String,
    size: f32,
    looks: Looks,
}

/// The x value of a point; points without one are counted.
pub fn x_value(data: &Data, i: usize) -> Option<f64> {
    if data.numbers.is_empty() { Some(i as f64 + 1.0) } else { data.number(i) }
}

/// The lowest and highest value of all series for each category.
fn extremes(plot: &Plot) -> Vec<(f64, f64)> {
    let count = plot.series.iter().map(|series| series.values.numbers.len()).max().unwrap_or(0);
    let of = |i: usize| plot.series.iter().filter_map(move |series| series.values.number(i));
    (0..count).map(|i| (of(i).fold(f64::INFINITY, f64::min), of(i).fold(f64::NEG_INFINITY, f64::max))).collect()
}

/// Adds up the series of stacked plots.
struct Stack {
    grouping: Grouping,
    /// What is above and below 0 so far, for each category.
    sums: Vec<(f64, f64)>,
    totals: Vec<f64>,
}

impl Stack {
    fn new(plot: &Plot) -> Self {
        let count = plot.series.iter().map(|series| series.values.numbers.len()).max().unwrap_or(0);
        let total = |i: usize| plot.series.iter().filter_map(|series| series.values.number(i)).map(f64::abs).sum::<f64>();
        Self { grouping: plot.grouping, sums: vec![(0.0, 0.0); count], totals: (0..count).map(total).collect() }
    }

    /// From where to where the value of a series reaches on the axis.
    fn add(&mut self, i: usize, series: &Series) -> Option<(f64, f64)> {
        let value = series.values.number(i);
        if self.grouping == Grouping::Standard {
            return value.map(|value| (0.0, value));
        }
        let mut value = value.unwrap_or(0.0);
        if self.grouping == Grouping::Percent {
            value = self.share(i, value);
        }
        let (up, down) = self.sums.get_mut(i)?;
        let sum = if value >= 0.0 { up } else { down };
        let low = *sum;
        *sum += value;
        Some((low, *sum))
    }

    /// Part of the whole of its category.
    fn share(&self, i: usize, value: f64) -> f64 {
        let total = self.totals.get(i).copied().unwrap_or(0.0);
        if total > 0.0 { value / total } else { 0.0 }
    }

    /// The far end of the value that was added last.
    fn top(&self, i: usize, series: &Series) -> Option<f64> {
        let value = series.values.number(i)?;
        if self.grouping == Grouping::Standard {
            return Some(value);
        }
        self.sums.get(i).map(|(up, down)| if value >= 0.0 { *up } else { *down })
    }
}

/// A line that bends gently through all points.
pub fn smooth(points: &[Point]) -> Path {
    let mut path = Path::default();
    let Some(first) = points.first() else { return path };
    path.move_to(first.x, first.y);
    for i in 1..points.len() {
        let (a, b) = (points[i - 1], points[i]);
        let before = if i >= 2 { points[i - 2] } else { a };
        let after = points.get(i + 1).copied().unwrap_or(b);
        path.cubic_to(
            a.x + (b.x - before.x) / 6.0,
            a.y + (b.y - before.y) / 6.0,
            b.x - (after.x - a.x) / 6.0,
            b.y - (after.y - a.y) / 6.0,
            b.x,
            b.y,
        );
    }
    path
}
