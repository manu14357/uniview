//! The axes of a chart, and the groups of series between them.

use std::fmt::Write;

use super::looks::{element, escape, turn, Automatic, Text};
use super::series::Kind;
use super::{Chart, Item, FONT, LINE_FORMAT};
use crate::bytes::{u16_at, u32_at, Bytes};

const AXIS: u16 = 0x101D;
const TICK: u16 = 0x101E;
const VALUE_RANGE: u16 = 0x101F;
const CATEGORY_RANGE: u16 = 0x1020;
const LINE_OF: u16 = 0x1021;
const FORMAT: u16 = 0x104E;

/// What one axis gets from its surroundings.
struct Place<'a> {
    name: &'a str,
    id: u32,
    /// The axis that it crosses, and where on that one.
    other: u32,
    crossing: &'a str,
    side: &'a str,
    title: &'a str,
    /// Whether values lie between the ticks of the categories.
    between: bool,
}

impl Chart<'_> {
    /// One of the two sets of axes with its groups, as parts of a `plotArea`.
    /// `count` goes up with every group of the chart.
    pub(super) fn axes(&self, axes: &Item, groups: &[&Item], number: usize, count: &mut usize) -> String {
        let ids = (number as u32 * 10 + 1, number as u32 * 10 + 2);
        let (mut out, mut kinds) = (String::new(), Vec::new());
        for group in groups {
            if let Some((kind, text)) = self.group(group, *count, ids) {
                out += &text;
                kinds.push(kind);
            }
            *count += 1;
        }
        let Some(&kind) = kinds.first().filter(|kind| **kind != Kind::Pie) else { return out };
        let axis = |kind| axes.all(AXIS).find(move |axis| axis.u16(0) == kind);
        let (first, second) = (axis(0), axis(1));
        let is_lying = kind == Kind::Bar { lying: true };
        let sides = match (is_lying, number) {
            (false, 0) => ("b", "l"),
            (false, _) => ("b", "r"),
            (true, 0) => ("l", "b"),
            (true, _) => ("l", "t"),
        };
        let title = |part, turned| {
            let text = axes.inside.iter().find(|item| item.is_text_of(part));
            text.map_or(String::new(), |text| self.title(text, turned))
        };
        let turned = if is_lying { (-90, 0) } else { (0, -90) };
        let place = Place {
            name: if kind.is_xy() { "valAx" } else { "catAx" },
            id: ids.0,
            other: ids.1,
            crossing: &crossing(second),
            side: sides.0,
            title: &title(3, turned.0),
            between: second.and(first).and_then(|axis| axis.one(CATEGORY_RANGE)).is_none_or(|range| range.u16(6) & 1 != 0),
        };
        out += &self.axis(first, &place);
        let place = Place {
            name: "valAx",
            id: ids.1,
            other: ids.0,
            crossing: &crossing(first),
            side: sides.1,
            title: &title(2, turned.1),
            ..place
        };
        out + &self.axis(second, &place)
    }

    fn axis(&self, axis: Option<&Item>, place: &Place) -> String {
        let (nothing, is_deleted) = (Item::default(), u8::from(axis.is_none()));
        let axis = axis.unwrap_or(&nothing);
        let Place { name, id, other, crossing, side, title, between } = place;
        let Scaling { inside, after } = scaling(axis);
        let mut out = format!("<{name}><axId val='{id}'/>{inside}<delete val='{is_deleted}'/><axPos val='{side}'/>");
        out += &self.lines(axis);
        out += title;
        if let Some(code) = axis.one(FORMAT).and_then(|format| self.code(format.u16(0))) {
            let _ = write!(out, "<numFmt formatCode='{}' sourceLinked='0'/>", escape(code));
        }
        out += &self.ticks(axis);
        let between = if *between { "between" } else { "midCat" };
        let _ = write!(out, "<crossAx val='{other}'/>{crossing}{after}<crossBetween val='{between}'/></{name}>");
        out
    }

    /// The axis itself and its gridlines: a record in front of each line says which it is.
    fn lines(&self, axis: &Item) -> String {
        let (mut out, mut part) = (String::new(), None);
        for item in &axis.inside {
            if item.id == LINE_OF {
                part = Some(item.u16(0));
            } else if item.id == LINE_FORMAT {
                let line = element("spPr", &self.line(item, Automatic::Frame));
                out += &match part.take() {
                    Some(0) => line,
                    Some(1) => element("majorGridlines", &line),
                    Some(2) => element("minorGridlines", &line),
                    _ => continue,
                };
            }
        }
        out
    }

    fn ticks(&self, axis: &Item) -> String {
        let Some(tick) = axis.one(TICK) else { return String::new() };
        let byte = |at: usize| tick.data.get(at).copied().unwrap_or(0);
        let mark = |name: &str, value: u8| {
            let kinds = ["none", "in", "out", "cross"];
            format!("<{name} val='{}'/>", kinds[usize::from(value & 3)])
        };
        let place = match byte(2) {
            0 => "none",
            1 => "low",
            2 => "high",
            _ => "nextTo",
        };
        let flags = tick.u16(24);
        let font = axis.one(FONT).map_or(0, |font| font.u16(0));
        let text = Text {
            font: self.styles.font(font.into()).clone(),
            color: (flags & 1 == 0).then(|| u32_at(tick.data, 4).swap_bytes() >> 8),
            // Excel may choose the turn itself.
            turn: turn(tick.u16(28)).filter(|_| flags & 0x20 == 0),
        };
        let marks = mark("majorTickMark", byte(0)) + &mark("minorTickMark", byte(1));
        format!("{marks}<tickLblPos val='{place}'/>{}", element("txPr", &text.write()))
    }
}

/// The numbers on an axis: what stands in front of its other parts, and behind them.
struct Scaling {
    inside: String,
    after: String,
}

fn scaling(axis: &Item) -> Scaling {
    let (mut inside, mut after) = (String::new(), String::new());
    let mut is_reversed = false;
    if let Some(range) = axis.one(VALUE_RANGE) {
        let flags = u16_at(range.data, 40);
        let is_log = flags & 0x20 != 0;
        is_reversed = flags & 0x40 != 0;
        if is_log {
            inside += "<logBase val='10'/>";
        }
        for (i, name) in ["min", "max", "majorUnit", "minorUnit"].into_iter().enumerate() {
            let is_step = i > 1;
            let Some(value) = number(range, i, is_log).filter(|n| !is_step || *n > 0.0) else { continue };
            let _ = write!(if is_step { &mut after } else { &mut inside }, "<{name} val='{value}'/>");
        }
    } else if let Some(range) = axis.one(CATEGORY_RANGE) {
        is_reversed = range.u16(6) & 4 != 0;
        let _ = write!(after, "<tickLblSkip val='{}'/><tickMarkSkip val='{}'/>", range.u16(2).max(1), range.u16(4).max(1));
    }
    let direction = if is_reversed { "maxMin" } else { "minMax" };
    Scaling { inside: format!("<scaling>{inside}<orientation val='{direction}'/></scaling>"), after }
}

/// One of the five numbers of a value axis; `None` if Excel chooses it.
fn number(range: &Item, place: usize, is_log: bool) -> Option<f64> {
    if u16_at(range.data, 40) >> place & 1 != 0 {
        return None;
    }
    let value = Bytes(range.data.get(place * 8..)?).f64()?;
    // On an axis of powers of ten these are the powers.
    Some(if is_log { 10f64.powf(value) } else { value }).filter(|n| n.is_finite())
}

/// Where the other axis crosses this one. Newer files say it at the other axis.
fn crossing(axis: Option<&Item>) -> String {
    let at = |value: f64| format!("<crossesAt val='{value}'/>");
    let last = "<crosses val='max'/>";
    let range = axis.and_then(|axis| axis.one(VALUE_RANGE).or_else(|| axis.one(CATEGORY_RANGE)));
    match range {
        Some(range) if range.id == VALUE_RANGE => {
            let flags = u16_at(range.data, 40);
            if flags & 0x80 != 0 { Some(last.into()) } else { number(range, 4, flags & 0x20 != 0).map(at) }
        }
        Some(range) if range.u16(6) & 2 != 0 => Some(last.into()),
        Some(range) => Some(at(range.u16(0).max(1).into())),
        None => None,
    }
    .unwrap_or_else(|| "<crosses val='autoZero'/>".into())
}
