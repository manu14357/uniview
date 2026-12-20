//! Sparklines, which worksheets have in their extensions.

use uniview_opc::xml::{Reader, Start};

use super::styles;
use crate::color::Colors;
use crate::grid::Range;
use crate::sheet::Sheet;
use crate::sparkline::{Empty, Group, Kind, Limit, Line, Marks};

/// Sparklines of a sheet beyond this are left out.
const MOST: usize = 100_000;

/// Read an `x14:sparklineGroup` element that was just opened.
pub fn read(tag: &Start, reader: &mut Reader, sheet: &mut Sheet, colors: &Colors) {
    let on = |name: &str| tag.flag(name).unwrap_or(false);
    let limit = |kind: &str, value: &str| match tag.attr(kind).as_deref() {
        Some("group") => Limit::Group,
        Some("custom") => tag.num(value).filter(|n| n.is_finite()).map_or(Limit::Own, Limit::Fixed),
        _ => Limit::Own,
    };
    let mut group = Group {
        kind: match tag.attr("type").as_deref() {
            Some("column") => Kind::Column,
            Some("stacked") => Kind::WinLoss,
            _ => Kind::Line,
        },
        empty: match tag.attr("displayEmptyCellsAs").as_deref() {
            Some("gap") => Empty::Gap,
            Some("span") => Empty::Span,
            _ => Empty::Zero,
        },
        min: limit("minAxisType", "manualMin"),
        max: limit("maxAxisType", "manualMax"),
        hidden: on("displayHidden"),
        right_to_left: on("rightToLeft"),
        weight: tag.num("lineWeight").filter(|w| (0.0..=1584.0).contains(w)).unwrap_or(0.75),
        ..Group::default()
    };
    let (mut axis, mut marks) = (None, Marks::default());
    let left = MOST.saturating_sub(sheet.sparklines.iter().map(|group| group.lines.len()).sum());
    let depth = reader.depth();
    while let Some(child) = reader.child(depth) {
        let color = || Some(styles::color(&child, colors));
        match child.name {
            "colorSeries" => group.color = styles::color(&child, colors),
            "colorAxis" => axis = color(),
            "colorNegative" => marks.negative = color(),
            "colorMarkers" => marks.all = color(),
            "colorFirst" => marks.first = color(),
            "colorLast" => marks.last = color(),
            "colorHigh" => marks.high = color(),
            "colorLow" => marks.low = color(),
            "sparklines" => {
                while reader.child(depth + 1).is_some() {
                    let (mut place, mut cell) = (String::new(), None);
                    while let Some(tag) = reader.child(depth + 2) {
                        match tag.name {
                            "f" => place = reader.text().into_owned(),
                            "sqref" => cell = Range::parse_list(&reader.text()).first().map(|r| (r.r0, r.c0)),
                            _ => {}
                        }
                    }
                    if let Some(cell) = cell.filter(|_| !place.is_empty() && group.lines.len() < left) {
                        group.lines.push(Line { cell, place });
                    }
                }
            }
            _ => {}
        }
    }
    // The file names all colours; which of them are used is said apart.
    let usual = group.color;
    let used = |name: &str, color: Option<_>| on(name).then(|| color.unwrap_or(usual));
    group.axis = used("displayXAxis", axis);
    group.marks = Marks {
        all: used("markers", marks.all),
        negative: used("negative", marks.negative),
        first: used("first", marks.first),
        last: used("last", marks.last),
        high: used("high", marks.high),
        low: used("low", marks.low),
    };
    if !group.lines.is_empty() {
        sheet.sparklines.push(group);
    }
}
