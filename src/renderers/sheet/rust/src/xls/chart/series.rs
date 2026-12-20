//! The series of a chart: their values, and how they look.

use std::fmt::Write;

use super::looks::{element, escape, solid, Automatic};
use super::{Cells, Chart, Item, Kept, AREA_FORMAT, DATA_FORMAT, LINE_FORMAT, SERIES};
use crate::bytes::{u16_at, u32_at};

const MARKER: u16 = 0x1009;
const SLICE: u16 = 0x100B;
const LABEL: u16 = 0x100C;
const REFERENCE: u16 = 0x1051;
const GROUP_OF: u16 = 0x1045;
/// A trend line or error bars, which belong to another series.
const PARENT: u16 = 0x104A;
const SMOOTH: u16 = 0x105D;

const NAME: u16 = 0;
const VALUES: u16 = 1;
const CATEGORIES: u16 = 2;
const SIZES: u16 = 3;

/// The number of a format that is for all points of a series.
const ALL_POINTS: u16 = 0xFFFF;
/// Points beyond these get no colour of their own.
const MOST_POINTS: usize = 1000;

/// What kind of chart a group of series is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bar { lying: bool },
    Line,
    Area,
    Pie,
    Scatter,
    Bubble,
    Radar,
}

impl Kind {
    pub fn is_xy(self) -> bool {
        matches!(self, Kind::Scatter | Kind::Bubble)
    }

    fn has_lines(self) -> bool {
        matches!(self, Kind::Line | Kind::Scatter | Kind::Radar)
    }
}

/// The element for a group, and what it holds in front of the series and behind them.
struct Outline {
    name: &'static str,
    kind: Kind,
    before: String,
    after: String,
}

fn grouping(flags: u16, usual: &str) -> String {
    let name = match flags & 3 {
        0 => usual,
        1 => "stacked",
        _ => "percentStacked",
    };
    format!("<grouping val='{name}'/>")
}

fn outline(group: &Item) -> Option<Outline> {
    group.inside.iter().find_map(|item| {
        let flags = item.u16(4);
        let (name, kind, before, after) = match item.id {
            0x1017 => {
                let lying = flags & 1 != 0;
                let before = format!("<barDir val='{}'/>{}", if lying { "bar" } else { "col" }, grouping(flags >> 1, "clustered"));
                // Here a positive number is the space between bars, there it is their overlap.
                let overlap = -i32::from(item.u16(0) as i16);
                ("barChart", Kind::Bar { lying }, before, format!("<gapWidth val='{}'/><overlap val='{overlap}'/>", item.u16(2)))
            }
            0x1018 => ("lineChart", Kind::Line, grouping(item.u16(0), "standard"), "<marker val='1'/>".into()),
            0x1019 => {
                let start = format!("<firstSliceAng val='{}'/>", item.u16(0));
                match item.u16(2) {
                    0 => ("pieChart", Kind::Pie, String::new(), start),
                    hole => ("doughnutChart", Kind::Pie, String::new(), format!("{start}<holeSize val='{hole}'/>")),
                }
            }
            0x101A => ("areaChart", Kind::Area, grouping(item.u16(0), "standard"), String::new()),
            0x101B if flags & 1 != 0 => {
                let size = if item.u16(2) == 2 { "w" } else { "area" };
                let after = format!("<bubbleScale val='{}'/><sizeRepresents val='{size}'/>", item.u16(0));
                ("bubbleChart", Kind::Bubble, String::new(), after)
            }
            0x101B => ("scatterChart", Kind::Scatter, "<scatterStyle val='lineMarker'/>".into(), String::new()),
            0x103E => ("radarChart", Kind::Radar, "<radarStyle val='marker'/>".into(), String::new()),
            0x1040 => ("radarChart", Kind::Radar, "<radarStyle val='filled'/>".into(), String::new()),
            _ => return None,
        };
        Some(Outline { name, kind, before, after })
    })
}

/// Shapes of markers in the order in which Excel gives them to series.
const MARKERS: [&str; 9] = ["diamond", "square", "triangle", "x", "star", "circle", "plus", "dot", "dash"];

impl Chart<'_> {
    /// A group of series; `number` is its place among all groups.
    pub(super) fn group(&self, group: &Item, number: usize, axes: (u32, u32)) -> Option<(Kind, String)> {
        let Outline { name, kind, before, after } = outline(group)?;
        let is_here = |series: &Item| {
            let of = series.one(GROUP_OF).map_or(0, |item| item.u16(0));
            usize::from(of) == number && series.one(PARENT).is_none()
        };
        let all: Vec<(usize, &Item)> = self.root.all(SERIES).enumerate().filter(|(_, series)| is_here(series)).collect();
        let is_varied = group.u16(16) & 1 != 0 && all.len() == 1;
        let mut out = format!("<{name}>{before}<varyColors val='{}'/>", u8::from(is_varied || kind == Kind::Pie));
        for (i, series) in all {
            out += &self.series(series, i, kind, is_varied, group);
        }
        let _ = write!(out, "{after}<axId val='{}'/><axId val='{}'/></{name}>", axes.0, axes.1);
        Some((kind, out))
    }

    fn series(&self, series: &Item, number: usize, kind: Kind, is_varied: bool, group: &Item) -> String {
        let common = group.one(DATA_FORMAT);
        let own = series.all(DATA_FORMAT).find(|format| format.u16(0) == ALL_POINTS);
        let whole = own.or(common);
        // Its number in the order of the automatic colours.
        let place = own.or_else(|| series.one(DATA_FORMAT)).map(|format| usize::from(format.u16(4)));
        let place = place.filter(|place| *place < 256).unwrap_or(number);
        let mut out = format!("<ser><idx val='{place}'/><order val='{number}'/>");
        if let Some(name) = self.words(series) {
            let _ = write!(out, "<tx><strRef><strCache><pt idx='0'><v>{}</v></pt></strCache></strRef></tx>", escape(&name));
        } else if let Some(cells) = self.cells_of(series, NAME) {
            out += &element("tx", &element("strRef", &element("f", &escape(&cells.text))));
        }
        out += &self.looks(own, common, place, kind);
        let (count, values) = self.values(series, number, VALUES);
        if kind == Kind::Pie || is_varied && !kind.has_lines() {
            for i in 0..count.min(MOST_POINTS) {
                let own = series.all(DATA_FORMAT).find(|format| usize::from(format.u16(0)) == i);
                let _ = write!(out, "<dPt><idx val='{i}'/>{}</dPt>", self.looks(own, whole, i, kind));
            }
        } else {
            for point in series.all(DATA_FORMAT).filter(|format| format.u16(0) != ALL_POINTS) {
                let _ = write!(out, "<dPt><idx val='{}'/>{}</dPt>", point.u16(0), self.looks(Some(point), whole, place, kind));
            }
        }
        out += &labels(whole);
        let (categories, data) = if kind.is_xy() { ("xVal", "yVal") } else { ("cat", "val") };
        out += &element(categories, &self.values(series, number, CATEGORIES).1);
        out += &element(data, &values);
        if kind == Kind::Bubble {
            out += &element("bubbleSize", &self.values(series, number, SIZES).1);
        }
        let is_smooth = whole.and_then(|format| format.one(SMOOTH)).is_some_and(|item| item.u16(0) & 1 != 0);
        let _ = write!(out, "<smooth val='{}'/></ser>", u8::from(is_smooth));
        out
    }

    /// Fill, line and markers of one format, or else of the one it goes back to.
    fn looks(&self, own: Option<&Item>, common: Option<&Item>, place: usize, kind: Kind) -> String {
        let common = |id| common.and_then(|common| common.one(id));
        let find = |id| own.and_then(|own| own.one(id)).or_else(|| common(id));
        let (line, area) = (find(LINE_FORMAT), find(AREA_FORMAT));
        let mut out = String::new();
        if kind.has_lines() {
            let usual = || format!("<ln w='9525'>{}</ln>", solid(self.automatic(place, true)));
            let line = line.map_or_else(usual, |line| self.line(line, Automatic::Series(place)));
            let fill = area.filter(|_| kind == Kind::Radar).map(|area| self.area(area, Automatic::Series(place)));
            out += &element("spPr", &(fill.unwrap_or_default() + &line));
            out += &self.marker(find(MARKER), place);
        } else {
            // The lines around bars are black, not in the colour of the series.
            let line = line.map_or_else(|| format!("<ln w='9525'>{}</ln>", solid(0)), |line| self.line(line, Automatic::Frame));
            let fill = area.map_or_else(|| solid(self.automatic(place, false)), |area| self.area(area, Automatic::Series(place)));
            out += &element("spPr", &(fill + &line));
        }
        if let Some(slice) = find(SLICE).filter(|_| kind == Kind::Pie) {
            let _ = write!(out, "<explosion val='{}'/>", slice.u16(0));
        }
        out
    }

    fn marker(&self, item: Option<&Item>, place: usize) -> String {
        let usual = MARKERS[place % MARKERS.len()];
        let Some(item) = item.filter(|item| item.u16(10) & 1 == 0) else {
            let color = solid(self.automatic(place, true));
            return format!("<marker><symbol val='{usual}'/><size val='5'/><spPr>{color}<ln w='9525'>{color}</ln></spPr></marker>");
        };
        let symbol = match item.u16(8) {
            0 => return "<marker><symbol val='none'/></marker>".into(),
            1 => "square",
            2 => "diamond",
            3 => "triangle",
            4 => "x",
            5 => "star",
            6 => "dot",
            7 => "dash",
            8 => "circle",
            9 => "plus",
            _ => usual,
        };
        let paint = |none: u16, at: usize| match item.u16(10) & none {
            0 => solid(u32_at(item.data, at).swap_bytes() >> 8),
            _ => "<noFill/>".into(),
        };
        let size = match u32_at(item.data, 16) / 20 {
            0 => 5,
            size => size.clamp(2, 72),
        };
        let (fill, line) = (paint(0x10, 4), paint(0x20, 0));
        format!("<marker><symbol val='{symbol}'/><size val='{size}'/><spPr>{fill}<ln w='9525'>{line}</ln></spPr></marker>")
    }

    /// Where the values of one kind come from.
    fn cells_of(&self, series: &Item, what: u16) -> Option<Cells> {
        let formula = reference(series, what)?.data.get(8..)?;
        (self.cells)(formula)
    }

    /// How many values of one kind a series has, and the element with them.
    fn values(&self, series: &Item, number: usize, what: u16) -> (usize, String) {
        let kept = self.kept.iter().filter(|(kind, of, ..)| (*kind, usize::from(*of)) == (what, number));
        let (mut points, mut count, mut is_text) = (String::new(), 0, false);
        for (.., point, value) in kept {
            count = count.max(usize::from(*point) + 1);
            let text = match value {
                Kept::Number(n) => n.to_string(),
                Kept::Text(text) => {
                    is_text = true;
                    escape(text)
                }
            };
            let _ = write!(points, "<pt idx='{point}'><v>{text}</v></pt>");
        }
        if count == 0 {
            let cells = self.cells_of(series, what);
            return cells.map_or_else(Default::default, |cells| (cells.count, element("numRef", &element("f", &escape(&cells.text)))));
        }
        points = format!("<ptCount val='{count}'/>{points}");
        if is_text {
            return (count, element("strRef", &element("strCache", &points)));
        }
        let code = reference(series, what).and_then(|item| self.code(u16_at(item.data, 4))).unwrap_or("General");
        let cache = format!("<numCache><formatCode>{}</formatCode>{points}</numCache>", escape(code));
        (count, element("numRef", &cache))
    }
}

/// What the file says about the source of a name or of values.
fn reference<'a, 'b>(series: &'b Item<'a>, what: u16) -> Option<&'b Item<'a>> {
    series.all(REFERENCE).find(|item| item.data.first() == Some(&(what as u8)))
}

/// What is written next to the points.
fn labels(format: Option<&Item>) -> String {
    let flags = format.and_then(|format| format.one(LABEL)).map_or(0, |item| item.u16(0));
    let show = |name: &str, bits: u16| format!("<{name} val='{}'/>", u8::from(flags & bits != 0));
    if flags & 0x57 == 0 {
        return String::new();
    }
    let shown = show("showVal", 1) + &show("showCatName", 0x14) + &show("showSerName", 0x40) + &show("showPercent", 6);
    element("dLbls", &shown)
}
