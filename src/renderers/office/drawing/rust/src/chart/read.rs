//! Reads what a chart shows: its series with the values Office saved next to
//! them, its axes and its labels.

use std::collections::BTreeMap;

use uniview_opc::Node;

/// More points than this in one series are left out: they would not be told apart.
const MOST_POINTS: usize = 100_000;
const MOST_SERIES: usize = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// Side by side for bars, independent for lines.
    #[default]
    Standard,
    Stacked,
    Percent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlotKind {
    Bar { level: bool, gap: f32, overlap: f32 },
    Line,
    Area,
    /// `hole`: share of the radius that is left out in the middle.
    Pie { start: f32, hole: f32 },
    Scatter,
    Bubble { scale: f32, by_area: bool },
    Radar { filled: bool },
}

/// One `c:barChart` or the like; a chart may have several on top of each other.
pub struct Plot<'a> {
    pub node: Node<'a>,
    pub kind: PlotKind,
    pub grouping: Grouping,
    pub series: Vec<Series<'a>>,
    pub axes: Vec<i64>,
    /// Every point in another colour, if there is one series.
    pub varied: bool,
    /// Lines have markers unless a series says otherwise.
    pub markers: bool,
    pub lines: bool,
}

/// Values or texts with the gaps between them.
#[derive(Clone, Debug, Default)]
pub struct Data {
    pub numbers: Vec<Option<f64>>,
    /// Only for categories that are texts.
    pub texts: Vec<String>,
    pub format: String,
    /// Texts of the outer levels of nested categories: where each begins.
    pub outer: Vec<Vec<(usize, String)>>,
}

impl Data {
    pub fn len(&self) -> usize {
        self.numbers.len().max(self.texts.len())
    }

    pub fn number(&self, i: usize) -> Option<f64> {
        self.numbers.get(i).copied().flatten()
    }
}

pub struct Series<'a> {
    pub node: Node<'a>,
    /// Decides the automatic colour.
    pub index: usize,
    pub name: String,
    pub categories: Data,
    pub values: Data,
    pub sizes: Data,
    /// `c:dPt`, the looks of single points.
    pub points: BTreeMap<usize, Node<'a>>,
    pub smooth: bool,
}

pub struct Axis<'a> {
    pub node: Node<'a>,
    pub id: i64,
    pub kind: AxisKind,
    pub hidden: bool,
    pub reversed: bool,
    /// `b`, `l`, `r` or `t`.
    pub side: char,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisKind {
    Category,
    Date,
    Value,
}

/// `c:val` of a child element.
pub fn value<'a>(node: Node<'a>, name: &str) -> Option<&'a str> {
    node.child(name)?.attr("val")
}

pub fn number(node: Node, name: &str) -> Option<f64> {
    node.child(name)?.num("val")
}

/// A switch: an element without a value means yes.
pub fn flag(node: Node, name: &str) -> Option<bool> {
    let child = node.child(name)?;
    Some(child.attr("val").is_none() || child.flag("val").unwrap_or(false))
}

impl Data {
    /// From `c:val`, `c:cat` and the like.
    pub fn new(holder: Option<Node>) -> Self {
        let mut data = Self::default();
        let Some(holder) = holder else { return data };
        let found = |name: &str| holder.descendants().find(|node| node.name() == name);
        if let Some(levels) = found("multiLvlStrCache") {
            let count = point_count(levels);
            let mut all = levels.all("lvl");
            if let Some(inner) = all.next() {
                data.texts = texts(inner, count);
            }
            for level in all.take(8) {
                let starts = points(level).map(|(i, text)| (i, text.to_string()));
                data.outer.push(starts.take_while(|(i, _)| *i < count).collect());
            }
        } else if let Some(cache) = found("strCache").or_else(|| found("strLit")) {
            data.texts = texts(cache, point_count(cache));
        } else if let Some(cache) = found("numCache").or_else(|| found("numLit")) {
            data.numbers = vec![None; point_count(cache)];
            data.format = cache.child("formatCode").map_or("", |code| code.text()).to_string();
            for (i, text) in points(cache) {
                if let Some(slot) = data.numbers.get_mut(i) {
                    *slot = uniview_opc::xml::parse_num(text).filter(|n| n.is_finite());
                }
            }
        }
        data
    }
}

fn point_count(cache: Node) -> usize {
    let told = number(cache, "ptCount").unwrap_or(0.0).max(0.0) as usize;
    let last = points(cache).map(|(i, _)| i + 1).max().unwrap_or(0);
    // Nobody reserves room for points that the file only claims to have.
    told.min(last + 10_000).max(last).min(MOST_POINTS)
}

fn points<'a>(cache: Node<'a>) -> impl Iterator<Item = (usize, &'a str)> {
    cache.all("pt").filter_map(|pt| {
        let i = usize::try_from(pt.int("idx")?).ok().filter(|i| *i < MOST_POINTS)?;
        Some((i, pt.child("v")?.text()))
    })
}

fn texts(cache: Node, count: usize) -> Vec<String> {
    let mut texts = vec![String::new(); count];
    for (i, text) in points(cache) {
        if let Some(slot) = texts.get_mut(i) {
            *slot = text.to_string();
        }
    }
    texts
}

/// Text of `c:tx` that comes from a cell.
pub fn cell_text(tx: Node) -> Option<String> {
    let cache = tx.descendants().find(|node| node.name() == "strCache");
    match cache {
        Some(cache) => Some(points(cache).map(|(_, text)| text).collect::<Vec<_>>().join(" ")),
        None => tx.child("v").map(|v| v.text().to_string()),
    }
}

impl<'a> Series<'a> {
    fn new(node: Node<'a>, position: usize) -> Self {
        let index = number(node, "idx").map_or(position, |i| i.max(0.0) as usize);
        let points = node.all("dPt").filter_map(|pt| Some((number(pt, "idx")? as usize, pt)));
        Self {
            node,
            index,
            name: node.child("tx").and_then(cell_text).unwrap_or_else(|| format!("Series{}", position + 1)),
            categories: Data::new(node.child("cat").or_else(|| node.child("xVal"))),
            values: Data::new(node.child("val").or_else(|| node.child("yVal"))),
            sizes: Data::new(node.child("bubbleSize")),
            points: points.take(MOST_POINTS).collect(),
            smooth: flag(node, "smooth").unwrap_or(false),
        }
    }
}

impl<'a> Plot<'a> {
    /// From an element of `c:plotArea`; `None` if it is not a kind of chart.
    /// Charts with depth are shown flat.
    pub fn new(node: Node<'a>) -> Option<Self> {
        let kind = match node.name() {
            "barChart" | "bar3DChart" => PlotKind::Bar {
                level: value(node, "barDir") == Some("bar"),
                gap: number(node, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) as f32 / 100.0,
                overlap: number(node, "overlap").unwrap_or(0.0).clamp(-100.0, 100.0) as f32 / 100.0,
            },
            "lineChart" | "line3DChart" | "stockChart" => PlotKind::Line,
            "areaChart" | "area3DChart" | "surfaceChart" | "surface3DChart" => PlotKind::Area,
            "pieChart" | "pie3DChart" | "ofPieChart" | "doughnutChart" => {
                let hole = if node.name() == "doughnutChart" { number(node, "holeSize").unwrap_or(50.0) } else { 0.0 };
                let start = number(node, "firstSliceAng").unwrap_or(0.0) as f32;
                PlotKind::Pie { start, hole: hole.clamp(0.0, 90.0) as f32 / 100.0 }
            }
            "scatterChart" => PlotKind::Scatter,
            "bubbleChart" => PlotKind::Bubble {
                scale: number(node, "bubbleScale").unwrap_or(100.0).clamp(1.0, 300.0) as f32 / 100.0,
                by_area: value(node, "sizeRepresents") != Some("w"),
            },
            "radarChart" => PlotKind::Radar { filled: value(node, "radarStyle") == Some("filled") },
            _ => return None,
        };
        let grouping = match value(node, "grouping") {
            Some("stacked") => Grouping::Stacked,
            Some("percentStacked") => Grouping::Percent,
            _ => Grouping::Standard,
        };
        let mut series: Vec<(i64, Series)> = node
            .all("ser")
            .take(MOST_SERIES)
            .enumerate()
            .map(|(i, ser)| (number(ser, "order").map_or(i as i64, |order| order as i64), Series::new(ser, i)))
            .collect();
        series.sort_by_key(|(order, _)| *order);
        let style = value(node, "scatterStyle").unwrap_or("");
        Some(Self {
            node,
            kind,
            grouping,
            series: series.into_iter().map(|(_, series)| series).collect(),
            axes: node.all("axId").filter_map(|id| id.int("val")).collect(),
            varied: flag(node, "varyColors").unwrap_or(false),
            markers: match kind {
                PlotKind::Scatter => !matches!(style, "line" | "smooth"),
                PlotKind::Radar { .. } => value(node, "radarStyle") == Some("marker"),
                _ => flag(node, "marker").unwrap_or(false),
            },
            lines: style != "marker" || kind != PlotKind::Scatter,
        })
    }

    pub fn is_round(&self) -> bool {
        matches!(self.kind, PlotKind::Pie { .. })
    }
}

impl<'a> Axis<'a> {
    pub fn new(node: Node<'a>) -> Option<Self> {
        let kind = match node.name() {
            "catAx" | "serAx" => AxisKind::Category,
            "dateAx" => AxisKind::Date,
            "valAx" => AxisKind::Value,
            _ => return None,
        };
        let reversed = node.child("scaling").and_then(|scaling| value(scaling, "orientation")) == Some("maxMin");
        Some(Self {
            node,
            id: node.child("axId")?.int("val")?,
            kind,
            hidden: flag(node, "delete").unwrap_or(false),
            reversed,
            side: value(node, "axPos").and_then(|side| side.chars().next()).unwrap_or('b'),
        })
    }
}
