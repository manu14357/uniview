//! The axes of a chart: their range, the room for their labels, and where a
//! value is between them.

use std::rc::Rc;

use uniview_opc::Node;

use super::numbers::calendar;
use super::read::{number, value, Axis, AxisKind, Data, Grouping, Plot, PlotKind};
use super::scale::{Fixed, Scale};
use super::{Chart, GRAY};
use crate::fill::Fill;
use crate::geometry::{point, Path, Rect};
use crate::line::LineStyle;
use crate::list::List;
use crate::text::{CharStyle, TextBody};

/// What stands along an axis.
pub enum Range {
    Values(Scale),
    Slots {
        /// Where each category is, counted in slots from the first one.
        places: Vec<f64>,
        count: f64,
        /// Categories are in the middle of their slots, not at the ends of the axis.
        between: bool,
        labels: Vec<(f64, String)>,
        outer: Vec<Vec<(usize, String)>>,
    },
}

/// An axis with its place on the page.
pub struct View<'a> {
    pub axis: Option<Axis<'a>>,
    pub range: Range,
    /// Along the page rather than up.
    pub level: bool,
    /// Where it starts and ends on the page; the end comes first when it is turned around.
    from: f32,
    to: f32,
    format: String,
}

/// Two axes and the plots between them.
pub struct Pair<'a> {
    /// Categories, or the x values of points.
    pub x: View<'a>,
    pub y: View<'a>,
    /// Which plots use them.
    pub plots: Vec<usize>,
}

pub struct Frame<'a> {
    pub area: Rect,
    pub pairs: Vec<Pair<'a>>,
}

/// How the labels of an axis are laid out.
#[derive(Clone)]
struct LabelPlan {
    style: Rc<CharStyle>,
    turn: f32,
    /// Every how many labels is one written.
    every: usize,
    /// Room they need away from the axis.
    depth: f32,
    /// Width that one label may have.
    limit: f32,
}

impl View<'_> {
    /// Where a share of the axis is on the page.
    pub fn at(&self, share: f32) -> f32 {
        self.from + (self.to - self.from) * share
    }

    pub fn value(&self, value: f64) -> f32 {
        match &self.range {
            Range::Values(scale) => self.at(scale.share(value)),
            Range::Slots { .. } => self.at(0.0),
        }
    }

    /// The middle of category `i`.
    pub fn slot(&self, i: usize) -> f32 {
        let Range::Slots { places, count, between, .. } = &self.range else { return self.value(i as f64 + 1.0) };
        let place = places.get(i).copied().unwrap_or(i as f64);
        self.at(self.slot_share(place, *count, *between))
    }

    fn slot_share(&self, place: f64, count: f64, between: bool) -> f32 {
        let share = if between { (place + 0.5) / count } else if count > 1.0 { place / (count - 1.0) } else { 0.5 };
        share as f32
    }

    /// Width of one category.
    pub fn slot_width(&self) -> f32 {
        match &self.range {
            Range::Slots { count, between, .. } => {
                let parts = if *between { *count } else { (*count - 1.0).max(1.0) };
                (self.to - self.from).abs() / parts as f32
            }
            Range::Values(_) => 0.0,
        }
    }

    /// Where bars and areas start: at 0 if that can be seen.
    pub fn base(&self) -> f32 {
        match &self.range {
            Range::Values(scale) => self.value(if scale.log.is_some() { scale.min } else { 0f64.clamp(scale.min, scale.max) }),
            Range::Slots { .. } => self.at(0.0),
        }
    }

    fn place(&mut self, area: Rect) {
        let reversed = self.axis.as_ref().is_some_and(|axis| axis.reversed);
        let (start, end) = if self.level { (area.x, area.right()) } else { (area.bottom(), area.y) };
        (self.from, self.to) = if reversed { (end, start) } else { (start, end) };
    }

    /// Where on this axis, as a share of it, another one crosses it.
    fn crossed_at(&self, other: Option<&Axis>) -> f32 {
        let node = other.map(|other| other.node);
        let at = node.and_then(|node| number(node, "crossesAt"));
        let how = node.and_then(|node| value(node, "crosses")).unwrap_or("autoZero");
        match (&self.range, at, how) {
            (_, None, "max") => 1.0,
            (_, None, "min") => 0.0,
            (Range::Values(scale), at, _) => scale.share(at.unwrap_or(0.0)).clamp(0.0, 1.0),
            (Range::Slots { count, .. }, Some(at), _) => ((at - 1.0) / count).clamp(0.0, 1.0) as f32,
            (Range::Slots { .. }, None, _) => 0.0,
        }
    }
}

/// How many of the steps of its axis fit on one.
fn step_count(length: f32, size: f32) -> f64 {
    f64::from((length / size.max(1.0)).floor().clamp(2.0, 10.0))
}

/// The smallest and largest value that the plots show on an axis.
fn reach(plots: &[&Plot]) -> (f64, f64) {
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut add = |value: f64| {
        low = low.min(value);
        high = high.max(value);
    };
    for plot in plots {
        if plot.grouping == Grouping::Standard {
            plot.series.iter().flat_map(|series| series.values.numbers.iter().flatten()).for_each(|value| add(*value));
            continue;
        }
        let count = plot.series.iter().map(|series| series.values.numbers.len()).max().unwrap_or(0);
        for i in 0..count {
            let values = plot.series.iter().filter_map(|series| series.values.number(i));
            let (up, down) = values.fold((0.0, 0.0), |(up, down), v| if v >= 0.0 { (up + v, down) } else { (up, down + v) });
            if plot.grouping == Grouping::Percent {
                let total = up - down;
                if total > 0.0 {
                    add(up / total);
                    add(down / total);
                }
            } else {
                add(up);
                add(down);
            }
        }
    }
    (low, high)
}

/// The slots of a category axis: one for each category, or one for each day,
/// month or year between the first and the last date.
fn slots(data: &Data, axis: Option<&Axis>, between: bool, chart: &Chart, count: usize) -> Range {
    let code = axis.and_then(|axis| axis.node.child("numFmt")).and_then(|format| format.attr("formatCode"));
    let code = code.filter(|code| !code.eq_ignore_ascii_case("general")).unwrap_or(&data.format);
    let named = |i: usize| match data.number(i) {
        Some(number) => chart.formats.format(code, number),
        None => data.texts.get(i).cloned().unwrap_or_else(|| if data.len() == 0 { (i + 1).to_string() } else { String::new() }),
    };
    let dates = axis.is_some_and(|axis| axis.kind == AxisKind::Date) && !data.numbers.is_empty();
    if dates {
        let unit = axis.and_then(|axis| value(axis.node, "baseTimeUnit")).unwrap_or("days");
        let from_1904 = chart.formats.format("yyyy", 0.0) == "1904";
        let of = |days: f64| {
            let (year, month, _) = calendar(days, from_1904);
            match unit {
                "months" => (year * 12 + i64::from(month)) as f64,
                "years" => year as f64,
                _ => days.floor(),
            }
        };
        let known: Vec<f64> = data.numbers.iter().flatten().map(|days| of(*days)).collect();
        let first = known.iter().copied().fold(f64::INFINITY, f64::min);
        let last = known.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let count = last - first + 1.0;
        if (1.0..1e6).contains(&count) {
            let places: Vec<f64> = data.numbers.iter().map(|days| days.map_or(0.0, |days| of(days) - first)).collect();
            let labels = (0..places.len()).filter(|i| data.number(*i).is_some()).map(|i| (places[i], named(i)));
            let mut labels: Vec<(f64, String)> = labels.collect();
            labels.sort_by(|a, b| a.0.total_cmp(&b.0));
            labels.dedup_by(|a, b| a.0 == b.0);
            return Range::Slots { places, count, between, labels, outer: Vec::new() };
        }
    }
    let count = count.max(data.len()).max(1);
    Range::Slots {
        places: (0..count).map(|i| i as f64).collect(),
        count: count as f64,
        between,
        labels: (0..count).map(|i| (i as f64, named(i))).collect(),
        outer: data.outer.clone(),
    }
}

fn fixed(axis: Option<&Axis>) -> Fixed {
    let Some(node) = axis.map(|axis| axis.node) else { return Fixed::default() };
    let scaling = node.child("scaling");
    let scaled = |name| scaling.and_then(|scaling| number(scaling, name));
    Fixed {
        min: scaled("min"),
        max: scaled("max"),
        major: number(node, "majorUnit"),
        minor: number(node, "minorUnit"),
        log: scaled("logBase"),
    }
}

impl<'a> Frame<'a> {
    /// Work out the axes of all plots in `outer`, which their labels are
    /// inside of, or around `inner` if the file says where exactly the plots are.
    pub fn new(chart: &mut Chart<'a, '_>, plots: &[Plot<'a>], axes: &[Axis<'a>], outer: Rect, inner: Option<Rect>) -> Self {
        let find = |id: i64| axes.iter().find(|axis| axis.id == id).and_then(|axis| Axis::new(axis.node));
        let mut groups: Vec<(Vec<i64>, Vec<usize>)> = Vec::new();
        for (i, plot) in plots.iter().enumerate() {
            match groups.iter_mut().find(|(ids, _)| *ids == plot.axes) {
                Some((_, users)) => users.push(i),
                None => groups.push((plot.axes.clone(), vec![i])),
            }
        }
        let mut pairs: Vec<Pair> = Vec::new();
        for (ids, users) in groups {
            let used: Vec<&Plot> = users.iter().map(|i| &plots[*i]).collect();
            let points = matches!(used[0].kind, PlotKind::Scatter | PlotKind::Bubble { .. });
            let found: Vec<Axis> = ids.iter().filter_map(|id| find(*id)).collect();
            let (mut x, mut y) = (None, None);
            for axis in found {
                let is_x = if points { matches!(axis.side, 'b' | 't') || y.is_some() } else { axis.kind != AxisKind::Value };
                let slot = if is_x && x.is_none() { &mut x } else { &mut y };
                if slot.is_none() {
                    *slot = Some(axis);
                }
            }
            let upright = matches!(used[0].kind, PlotKind::Bar { level: true, .. });
            pairs.push(Pair {
                x: chart.x_view(x, y.as_ref(), &used, points, upright, outer),
                y: chart.y_view(y, &used, upright, outer),
                plots: users,
            });
        }
        let mut frame = Self { area: inner.unwrap_or(outer), pairs };
        if inner.is_none() {
            frame.make_room(chart, outer);
        }
        for pair in &mut frame.pairs {
            pair.x.place(frame.area);
            pair.y.place(frame.area);
        }
        frame
    }

    /// Make the area of the plots smaller until the labels around it fit.
    fn make_room(&mut self, chart: &mut Chart<'a, '_>, outer: Rect) {
        // The length of an axis decides how its labels are laid out, and their
        // size the length of the other one: the second round is close enough.
        for _ in 0..2 {
            let mut sides = [0.0f32; 4];
            let mut overhang = 0.0f32;
            for pair in &self.pairs {
                for (view, other) in [(&pair.x, &pair.y), (&pair.y, &pair.x)] {
                    let Some(axis) = view.axis.as_ref().filter(|axis| !axis.hidden) else { continue };
                    let length = if view.level { self.area.width } else { self.area.height };
                    let across = if view.level { outer.height } else { outer.width };
                    let plan = chart.plan_labels(view, length, across);
                    let crossing = other.crossed_at(Some(axis));
                    let side = outside(view, other, crossing);
                    let mut depth = chart.title_depth(axis, across);
                    if let Some(side) = side.labels {
                        sides[side] = sides[side].max(plan.depth + depth);
                        depth = 0.0;
                    }
                    sides[side.title] = sides[side.title].max(depth);
                    if view.level && matches!(view.range, Range::Values(_)) {
                        overhang = overhang.max(plan.style.size * 1.2);
                    } else if !view.level {
                        overhang = overhang.max(plan.style.size * 0.3);
                    }
                }
            }
            let [left, top, right, bottom] = sides;
            let area = outer.inset(left, top.max(overhang * 0.6), right.max(overhang), bottom);
            self.area = Rect::new(area.x, area.y, area.width.max(outer.width * 0.2), area.height.max(outer.height * 0.2));
        }
    }
}

/// Which side of the plots (left, top, right, bottom) labels and title are on;
/// no side for labels that stand inside.
struct Sides {
    labels: Option<usize>,
    title: usize,
}

fn outside(view: &View, other: &View, crossing: f32) -> Sides {
    let reversed = other.axis.as_ref().is_some_and(|axis| axis.reversed);
    // Low and high are ends of the other axis; on the page they may have changed places.
    let side = |high: bool| match (view.level, high != reversed) {
        (true, false) => 3,
        (true, true) => 1,
        (false, false) => 0,
        (false, true) => 2,
    };
    let near = side(crossing > 0.5);
    let place = view.axis.as_ref().and_then(|axis| value(axis.node, "tickLblPos")).unwrap_or("nextTo");
    let labels = match place {
        "none" => None,
        "low" => Some(side(false)),
        "high" => Some(side(true)),
        _ => (crossing <= 0.001 || crossing >= 0.999).then_some(near),
    };
    Sides { labels, title: labels.unwrap_or(near) }
}

impl<'a> Chart<'a, '_> {
    fn x_view(
        &mut self,
        axis: Option<Axis<'a>>,
        crossing: Option<&Axis>,
        plots: &[&Plot<'a>],
        points: bool,
        upright: bool,
        outer: Rect,
    ) -> View<'a> {
        let first = plots.iter().flat_map(|plot| &plot.series).find(|series| series.categories.len() > 0);
        let empty = Data::default();
        let data = first.map_or(&empty, |series| &series.categories);
        let range = if points {
            let all = plots.iter().flat_map(|plot| &plot.series).flat_map(|series| {
                (0..series.values.len()).filter_map(|i| Some(if series.categories.numbers.is_empty() { i as f64 + 1.0 } else { series.categories.number(i)? }))
            });
            let (low, high) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), x| (low.min(x), high.max(x)));
            let size = self.text.size * 4.0 * crate::text::POINT;
            Range::Values(Scale::new(low, high, step_count(outer.width, size), fixed(axis.as_ref())))
        } else {
            let between = match crossing.and_then(|axis| value(axis.node, "crossBetween")) {
                Some("midCat") => !plots.iter().all(|plot| matches!(plot.kind, PlotKind::Line | PlotKind::Area)),
                Some(_) => true,
                None => !plots.iter().all(|plot| plot.kind == PlotKind::Area),
            };
            let count = plots.iter().flat_map(|plot| &plot.series).map(|series| series.values.len()).max().unwrap_or(0);
            slots(data, axis.as_ref(), between, self, count)
        };
        let format = number_format(axis.as_ref(), &data.format);
        View { axis, range, level: !upright, from: 0.0, to: 0.0, format }
    }

    fn y_view(&mut self, axis: Option<Axis<'a>>, plots: &[&Plot<'a>], upright: bool, outer: Rect) -> View<'a> {
        let (low, high) = reach(plots);
        let percent = plots.iter().all(|plot| plot.grouping == Grouping::Percent);
        let source = plots.iter().flat_map(|plot| &plot.series).map(|series| series.values.format.as_str()).find(|f| !f.is_empty());
        let format = number_format(axis.as_ref(), if percent { "0%" } else { source.unwrap_or("") });
        let (style, _) = self.text(axis.as_ref().and_then(|axis| axis.node.child("txPr")), 1.0, None);
        let line = style.size * crate::text::POINT;
        let (length, size) = if upright { (outer.width, line * 4.0) } else { (outer.height * 0.85, line * 2.2) };
        let mut fixed = fixed(axis.as_ref());
        if percent {
            fixed.max = fixed.max.or((high > 0.0).then_some(1.0));
            fixed.min = fixed.min.or((low < 0.0).then_some(-1.0));
        }
        let scale = Scale::new(low, high, step_count(length, size), fixed);
        View { axis, range: Range::Values(scale), level: upright, from: 0.0, to: 0.0, format }
    }

    /// Decide how the labels of an axis of this length fit next to each other.
    fn plan_labels(&mut self, view: &View<'a>, length: f32, across: f32) -> LabelPlan {
        let node = view.axis.as_ref().map(|axis| axis.node);
        let (style, turn) = self.text(node.and_then(|node| node.child("txPr")), 1.0, None);
        let line = style.size * crate::text::POINT * 1.2;
        let gap = line * 0.5 + 2.0;
        let mut plan = LabelPlan { style: style.clone(), turn: turn.unwrap_or(0.0), every: 1, depth: 0.0, limit: f32::INFINITY };
        if node.and_then(|node| value(node, "tickLblPos")) == Some("none") {
            return plan;
        }
        let (count, labels, outer) = match &view.range {
            Range::Values(scale) => {
                let texts = scale.steps().into_iter().map(|step| self.formats.format(&view.format, step));
                (scale.steps().len() as f32, texts.collect::<Vec<_>>(), 0)
            }
            Range::Slots { labels, count, outer, .. } => {
                (*count as f32, labels.iter().map(|(_, text)| text.clone()).collect(), outer.len())
            }
        };
        // The longest ones decide; measuring thousands of labels would take long.
        let mut longest: Vec<&String> = labels.iter().collect();
        longest.sort_by_key(|text| std::cmp::Reverse(text.len()));
        longest.truncate(12);
        let slot = length / count.max(1.0);
        let skip = node.and_then(|node| number(node, "tickLblSkip")).map(|skip| skip.clamp(1.0, 1e6) as usize);
        let levels = outer as f32 * line * 1.1;
        if !view.level {
            let limit = across * 0.35;
            let widest = longest.iter().map(|text| self.measure(text, &style, limit).0).fold(0.0, f32::max);
            plan.limit = limit;
            plan.depth = widest + gap + levels;
            plan.every = skip.unwrap_or_else(|| (line / slot.max(1e-3)).ceil().max(1.0) as usize);
            return plan;
        }
        let widest = longest.iter().map(|text| self.measure(text, &style, f32::INFINITY).0).fold(0.0, f32::max);
        if matches!(view.range, Range::Values(_)) {
            plan.every = skip.unwrap_or_else(|| ((widest + 4.0) / slot.max(1e-3)).ceil().max(1.0) as usize);
            plan.depth = line + gap;
            return plan;
        }
        let word = longest.iter().flat_map(|text| text.split(' ')).collect::<Vec<_>>();
        let word = word.into_iter().map(|word| self.measure(word, &style, f32::INFINITY).0).fold(0.0, f32::max);
        let every = skip.unwrap_or(1);
        let room = slot * every as f32 - 3.0;
        let deepest = across * 0.4;
        if turn.is_none_or(|turn| turn == 0.0) {
            if widest <= room {
                plan.depth = line + gap + levels;
                plan.every = every;
                return plan;
            }
            if word <= room {
                let tallest = longest.iter().map(|text| self.measure(text, &style, room).1).fold(0.0, f32::max);
                if tallest <= deepest.min(line * 3.5) || turn.is_some() {
                    (plan.limit, plan.depth, plan.every) = (room, tallest + gap + levels, every);
                    return plan;
                }
            }
            if turn.is_some() || widest < line * 2.0 {
                // Told to stay level, or too short to be turned: leave some out.
                plan.every = skip.unwrap_or_else(|| ((widest + 4.0) / slot.max(1e-3)).ceil().max(1.0) as usize);
                plan.depth = line + gap + levels;
                return plan;
            }
            plan.turn = if slot * every as f32 > line * 1.5 { -45.0 } else { -90.0 };
        }
        let angle = plan.turn.abs().to_radians();
        plan.limit = deepest / angle.sin().max(0.3);
        plan.depth = (widest.min(plan.limit) * angle.sin() + line * angle.cos()).min(deepest) + gap + levels;
        plan.every = skip.unwrap_or_else(|| (line / angle.sin().max(0.3) / slot.max(1e-3)).ceil().max(1.0) as usize);
        plan
    }

    fn axis_title(&self, axis: &Axis<'a>) -> Option<(TextBody, f32)> {
        let title = axis.node.child("title")?;
        let body = self.title_body(Some(title), 1.0, "Axis Title")?;
        let told = title.at("tx/rich/bodyPr").or_else(|| title.at("txPr/bodyPr"));
        let turn = told.and_then(|body| body.num("rot")).map(|turn| (turn / 60_000.0) as f32).filter(|turn| turn.abs() <= 90.0);
        let turn = turn.unwrap_or(if matches!(axis.side, 'l' | 'r') { -90.0 } else { 0.0 });
        Some((body, turn))
    }

    fn title_depth(&mut self, axis: &Axis<'a>, across: f32) -> f32 {
        let Some((body, turn)) = self.axis_title(axis) else { return 0.0 };
        let size = crate::text::Laid::new(&body, self.fonts, across, f32::INFINITY);
        let upright = matches!(axis.side, 'l' | 'r');
        (if upright == (turn.abs() > 45.0) { size.height } else { size.width }) + 8.0
    }

    /// Lines across the plots at the steps of the axes.
    pub(super) fn grid(&mut self, list: &mut List, frame: &Frame<'a>) {
        for pair in &frame.pairs {
            for view in [&pair.x, &pair.y] {
                let Some(axis) = &view.axis else { continue };
                for (name, shares) in [("minorGridlines", view.minor_marks()), ("majorGridlines", view.marks())] {
                    let Some(grid) = axis.node.child(name) else { continue };
                    let Some(line) = self.looks(grid.child("spPr"), Fill::None, Some(LineStyle::solid(GRAY, 1.0))).line else { continue };
                    for share in shares {
                        let at = view.at(share);
                        let area = frame.area;
                        let (from, to) = if view.level {
                            (point(at, area.y), point(at, area.bottom()))
                        } else {
                            (point(area.x, at), point(area.right(), at))
                        };
                        line.draw_rule(list, from, to);
                    }
                }
            }
        }
    }

    /// The axes themselves with marks, labels and titles.
    pub(super) fn axes(&mut self, list: &mut List, frame: &Frame<'a>) {
        for pair in &frame.pairs {
            self.axis(list, &pair.x, &pair.y, frame.area);
            self.axis(list, &pair.y, &pair.x, frame.area);
        }
    }

    fn axis(&mut self, list: &mut List, view: &View<'a>, other: &View<'a>, area: Rect) {
        let Some(axis) = view.axis.as_ref().filter(|axis| !axis.hidden) else { return };
        let share = other.crossed_at(Some(axis));
        let sides = outside(view, other, share);
        let at = other.at(share);
        // Away from the plots: -1 is left or up.
        let sign = |side: usize| if side < 2 { -1.0f32 } else { 1.0 };
        let near = sign(if view.level {
            if at < area.center().y - 0.5 && share != 0.0 || sides.title == 1 { 1 } else { 3 }
        } else if sides.title == 2 && sides.labels.is_some() { 2 } else { 0 });
        let line = self.looks(axis.node.child("spPr"), Fill::None, Some(LineStyle::solid(GRAY, 1.0))).line;
        if let Some(line) = &line {
            let (from, to) = if view.level {
                (point(area.x, at), point(area.right(), at))
            } else {
                (point(at, area.y), point(at, area.bottom()))
            };
            line.draw_rule(list, from, to);
            let marks = [("majorTickMark", view.marks(), 5.0), ("minorTickMark", view.minor_marks(), 3.0)];
            for (name, shares, length) in marks {
                let (inside, outside) = match value(axis.node, name).unwrap_or("none") {
                    "out" => (0.0, length),
                    "in" => (length, 0.0),
                    "cross" => (length, length),
                    _ => continue,
                };
                let shares = if matches!(view.range, Range::Slots { .. }) { view.slot_edges() } else { shares };
                for along in shares.into_iter().map(|share| view.at(share)) {
                    let (from, to) = (at - near * inside, at + near * outside);
                    let place = |across: f32| if view.level { point(along, across) } else { point(across, along) };
                    line.draw_rule(list, place(from), place(to));
                }
            }
        }
        let across = if view.level { area.height } else { area.width } * 1.6;
        let length = if view.level { area.width } else { area.height };
        let plan = self.plan_labels(view, length, across);
        let mut edge = at;
        if value(axis.node, "tickLblPos") != Some("none") {
            let (from, away) = match sides.labels {
                Some(0) => (area.x.min(if share <= 0.001 { at } else { area.x }), -1.0),
                Some(1) => (area.y, -1.0),
                Some(2) => (area.right(), 1.0),
                Some(_) => (area.bottom(), 1.0),
                None => (at, near),
            };
            self.axis_labels(list, view, &plan, from, away);
            edge = from + away * plan.depth;
        }
        if let Some((body, turn)) = self.axis_title(axis) {
            let side = sign(sides.title);
            let place = if view.level {
                point(area.center().x, edge + side * 5.0)
            } else {
                point(edge + side * 5.0, area.center().y)
            };
            // Turned text is as deep as it is high.
            let anchor = if view.level {
                point(0.5, if side > 0.0 { 0.0 } else { 1.0 })
            } else if turn < -45.0 {
                point(0.5, if side > 0.0 { 0.0 } else { 1.0 })
            } else if turn > 45.0 {
                point(0.5, if side > 0.0 { 1.0 } else { 0.0 })
            } else {
                point(if side > 0.0 { 0.0 } else { 1.0 }, 0.5)
            };
            self.write_body(list, &body, place, anchor, length, turn);
        }
    }

    fn axis_labels(&mut self, list: &mut List, view: &View<'a>, plan: &LabelPlan, from: f32, away: f32) {
        let gap = plan.style.size * 0.35 + 3.0;
        let at = from + away * gap;
        let texts: Vec<(f32, String)> = match &view.range {
            Range::Values(scale) => {
                scale.steps().iter().map(|step| (scale.share(*step), self.formats.format(&view.format, *step))).collect()
            }
            Range::Slots { labels, count, between, .. } => {
                labels.iter().map(|(place, text)| (view.slot_share(*place, *count, *between), text.clone())).collect()
            }
        };
        let turned = plan.turn.abs() > 1.0;
        for (share, text) in texts.iter().step_by(plan.every).filter(|(_, text)| !text.is_empty()) {
            let along = view.at(*share);
            let (place, anchor) = if view.level && turned {
                // Turned labels end at their mark.
                let ends = (plan.turn < 0.0) == (away > 0.0);
                (point(along, at), point(if ends { 1.0 } else { 0.0 }, 0.5))
            } else if view.level {
                (point(along, at), point(0.5, if away > 0.0 { 0.0 } else { 1.0 }))
            } else {
                (point(at, along), point(if away > 0.0 { 0.0 } else { 1.0 }, 0.5))
            };
            self.write(list, text, &plan.style, place, anchor, plan.limit, plan.turn);
        }
        if let Range::Slots { outer, count, .. } = &view.range {
            let line = plan.style.size * crate::text::POINT * 1.3;
            let mut depth = plan.depth - outer.len() as f32 * line * 0.92;
            for level in outer {
                for (i, (start, text)) in level.iter().enumerate() {
                    let end = level.get(i + 1).map_or(*count, |(next, _)| *next as f64);
                    let middle = view.at(((*start as f64 + end) / 2.0 / count) as f32);
                    let (place, anchor, turn) = if view.level {
                        (point(middle, from + away * depth), point(0.5, if away > 0.0 { 0.0 } else { 1.0 }), 0.0)
                    } else {
                        (point(from + away * depth, middle), point(0.5, if away > 0.0 { 0.0 } else { 1.0 }), -90.0)
                    };
                    self.write(list, text, &plan.style, place, anchor, f32::INFINITY, turn);
                }
                depth += line;
            }
        }
    }
}

/// The format of the labels of an axis: its own, or that of the cells.
fn number_format(axis: Option<&Axis>, source: &str) -> String {
    let own = axis.and_then(|axis| axis.node.child("numFmt"));
    let linked = own.and_then(|own| own.flag("sourceLinked")).unwrap_or(true);
    let code = own.and_then(|own: Node| own.attr("formatCode")).unwrap_or("");
    if (linked || code.is_empty()) && !source.is_empty() { source.into() } else { code.into() }
}

impl View<'_> {
    /// Shares of the axis that have a mark.
    fn marks(&self) -> Vec<f32> {
        match &self.range {
            Range::Values(scale) => scale.steps().into_iter().map(|step| scale.share(step)).collect(),
            Range::Slots { .. } => self.slot_edges(),
        }
    }

    fn minor_marks(&self) -> Vec<f32> {
        match &self.range {
            Range::Values(scale) => scale.minor_steps().into_iter().map(|step| scale.share(step)).collect(),
            Range::Slots { .. } => Vec::new(),
        }
    }

    /// Between the categories.
    fn slot_edges(&self) -> Vec<f32> {
        let Range::Slots { count, between, .. } = &self.range else { return Vec::new() };
        let parts = if *between { *count } else { (*count - 1.0).max(1.0) };
        let every = (parts / 200.0).ceil().max(1.0);
        let skip = self.axis.as_ref().and_then(|axis| number(axis.node, "tickMarkSkip")).unwrap_or(1.0).clamp(1.0, 1e6);
        let step = every.max(skip);
        (0..=(parts / step).floor() as u32).map(|i| (f64::from(i) * step / parts) as f32).collect()
    }
}

/// Outline of a straight line, for series that need a path.
pub fn straight(points: &[crate::Point]) -> Path {
    let mut path = Path::default();
    path.polygon(points, false);
    path
}
