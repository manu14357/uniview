//! The legend: which colour means what.

use std::rc::Rc;

use uniview_opc::Node;

use super::flat::{Marker, LINE};
use super::read::{flag, number, value, Plot, PlotKind};
use super::{Chart, Looks, Manual};
use crate::fill::Fill;
use crate::geometry::{point, Path, Rect};
use crate::line::LineStyle;
use crate::list::List;
use crate::text::{CharStyle, POINT};

/// What stands in front of a name.
enum Key {
    Area(Looks),
    Line(Option<LineStyle>, Option<Marker>),
}

struct Entry {
    name: String,
    key: Key,
}

pub struct Legend {
    entries: Vec<Entry>,
    style: Rc<CharStyle>,
    looks: Looks,
    rect: Rect,
    /// Places of the entries in `rect`.
    places: Vec<(f32, f32)>,
    key: f32,
    line: f32,
    /// Width that a name may have.
    limit: f32,
}

/// More entries than this do not fit on any page.
const MOST_ENTRIES: usize = 300;

impl<'a> Chart<'a, '_> {
    /// Lay out `c:legend` and take its room from `free`.
    pub(super) fn legend(&mut self, chart: Node<'a>, plots: &[Plot<'a>], size: (f32, f32), free: &mut Rect) -> Option<Legend> {
        let node = chart.child("legend")?;
        let (style, _) = self.text(node.child("txPr"), 1.0, None);
        let hidden: Vec<usize> = node
            .all("legendEntry")
            .filter(|entry| flag(*entry, "delete") == Some(true))
            .filter_map(|entry| number(entry, "idx").map(|i| i as usize))
            .collect();
        let mut entries: Vec<Entry> = self.entries(plots);
        let mut i = 0;
        entries.retain(|_| {
            i += 1;
            !hidden.contains(&(i - 1))
        });
        entries.truncate(MOST_ENTRIES);
        if entries.is_empty() {
            return None;
        }
        let line = style.size * POINT * 1.25;
        let has_lines = entries.iter().any(|entry| matches!(entry.key, Key::Line(Some(_), _)));
        let key = if has_lines { line * 1.6 } else { line * 0.5 };
        let position = value(node, "legendPos").unwrap_or("r");
        let beside = matches!(position, "r" | "l" | "tr");
        let manual = Manual::new(Some(node));
        let given = manual.as_ref().and_then(|manual| manual.width).map(|width| width * size.0);
        let limit = given.map_or(if beside { size.0 * 0.4 } else { size.0 * 0.9 }, |width| width.max(10.0)) - key - 10.0;
        let limit = limit.max(10.0);
        let widths: Vec<(f32, f32)> = entries.iter().map(|entry| self.measure(&entry.name, &style, limit)).collect();
        let mut places = Vec::new();
        let (mut width, mut height) = (0.0f32, 0.0f32);
        let across = given.unwrap_or(size.0 * 0.9);
        let column = beside || given.is_some_and(|given| given < size.0 * 0.3);
        if column {
            for (w, h) in &widths {
                places.push((0.0, height));
                width = width.max(key + w + 8.0);
                height += h.max(line) + line * 0.15;
            }
        } else {
            // In rows, every entry as wide as the widest if they do not fit into one.
            let all: f32 = widths.iter().map(|(w, _)| key + w + line).sum();
            let widest = widths.iter().map(|(w, _)| key + w + line).fold(0.0, f32::max);
            let columns = if all <= across { widths.len() } else { ((across / widest) as usize).max(1) };
            let (mut x, mut y, mut tallest) = (0.0, 0.0, line);
            for (i, (w, h)) in widths.iter().enumerate() {
                if i > 0 && i % columns == 0 {
                    (x, y) = (0.0, y + tallest);
                    tallest = line;
                }
                places.push((x, y));
                tallest = tallest.max(*h);
                x += if all <= across { key + w + line } else { widest };
                width = width.max(x - line + 8.0);
            }
            height = y + tallest;
        }
        let (width, height) = (width + 4.0, height + 4.0);
        let x = match position {
            "l" => free.x,
            "r" | "tr" => free.right() - width,
            _ => (size.0 - width) / 2.0,
        };
        let y = match position {
            "t" => free.y,
            "b" => free.bottom() - height,
            "tr" => free.y,
            _ => (free.y + (free.height - height) / 2.0).max(free.y),
        };
        let mut rect = Rect::new(x, y, width, height);
        if let Some(manual) = &manual {
            rect.x = manual.x.map_or(rect.x, |x| x * size.0);
            rect.y = manual.y.map_or(rect.y, |y| y * size.1);
            if let Some(tall) = manual.height.map(|height| height * size.1).filter(|tall| *tall > height) {
                // Spread over the room that the file gives.
                let free = tall - height;
                if column && places.len() > 1 {
                    let step = free / places.len() as f32;
                    places.iter_mut().enumerate().for_each(|(i, place)| place.1 += step * (i as f32 + 0.5));
                } else {
                    places.iter_mut().for_each(|place| place.1 += free / 2.0);
                }
                rect.height = tall;
            }
            if let Some(wide) = given.filter(|wide| *wide > width && !column) {
                places.iter_mut().for_each(|place| place.0 += (wide - width) / 2.0);
                rect.width = wide;
            }
        }
        if flag(node, "overlay") != Some(true) {
            let gap = 6.0;
            let (right, bottom) = (free.right(), free.bottom());
            match position {
                "l" => free.x = (rect.right() + gap).min(right),
                "r" | "tr" => free.width = (rect.x - gap - free.x).max(0.0),
                "t" => free.y = (rect.bottom() + gap).min(bottom),
                _ => free.height = (rect.y - gap - free.y).max(0.0),
            }
            if position == "l" {
                free.width = right - free.x;
            }
            if position == "t" {
                free.height = bottom - free.y;
            }
        }
        let looks = self.looks(node.child("spPr"), Fill::None, None);
        Some(Legend { entries, style, looks, rect, places, key, line, limit })
    }

    fn entries(&self, plots: &[Plot<'a>]) -> Vec<Entry> {
        let mut entries = Vec::new();
        for plot in plots {
            // One entry for every point where they have different colours.
            let varied = plot.is_round() || plot.varied && plot.series.len() == 1 && matches!(plot.kind, PlotKind::Bar { .. });
            if let (true, Some(series)) = (varied, plot.series.first()) {
                let count = series.values.len().max(series.categories.len());
                for i in 0..count.min(MOST_ENTRIES) {
                    let data = &series.categories;
                    let name = match data.number(i) {
                        Some(number) => self.formats.format(&data.format, number),
                        None => data.texts.get(i).cloned().filter(|name| !name.is_empty()).unwrap_or_else(|| (i + 1).to_string()),
                    };
                    entries.push(Entry { name, key: Key::Area(self.area_looks(plot, series, Some(i))) });
                }
                continue;
            }
            for series in &plot.series {
                let is_line = match plot.kind {
                    PlotKind::Line | PlotKind::Scatter => true,
                    PlotKind::Radar { filled } => !filled,
                    _ => false,
                };
                let key = if is_line {
                    let line = self.line_looks(series, None, LINE).filter(|_| plot.lines || series.node.at("spPr/ln").is_some());
                    Key::Line(line, self.marker(plot, series, None))
                } else {
                    Key::Area(self.area_looks(plot, series, None))
                };
                entries.push(Entry { name: series.name.clone(), key });
                for trend in series.node.all("trendline").take(4) {
                    let name = match trend.child("name") {
                        Some(name) => name.text().to_string(),
                        None => format!("{} ({})", super::trend::title(value(trend, "trendlineType")), series.name),
                    };
                    entries.push(Entry { name, key: Key::Line(self.trend_looks(trend, series), None) });
                }
            }
        }
        entries
    }

    pub(super) fn draw_legend(&mut self, list: &mut List, legend: &Legend) {
        self.paint(list, &Path::rect(legend.rect), legend.rect, &legend.looks);
        for (entry, (x, y)) in legend.entries.iter().zip(&legend.places) {
            let (x, y) = (legend.rect.x + 4.0 + x, legend.rect.y + 2.0 + y);
            let middle = y + legend.line / 2.0;
            match &entry.key {
                Key::Area(looks) => {
                    let side = legend.line * 0.45;
                    let rect = Rect::new(x + (legend.key - side) / 2.0, middle - side / 2.0, side, side);
                    self.paint(list, &Path::rect(rect), rect, looks);
                }
                Key::Line(line, marker) => {
                    if let Some(line) = line {
                        line.draw_rule(list, point(x, middle), point(x + legend.key, middle));
                    }
                    if let Some(marker) = marker {
                        self.draw_marker(list, marker, point(x + legend.key / 2.0, middle));
                    }
                }
            }
            self.write(list, &entry.name, &legend.style, point(x + legend.key + 4.0, y), point(0.0, 0.0), legend.limit, 0.0);
        }
    }
}
