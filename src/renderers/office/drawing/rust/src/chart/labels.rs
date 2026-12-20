//! The labels next to points: values, names and shares.

use std::rc::Rc;

use uniview_opc::Node;

use super::read::{flag, number, value, Plot, Series};
use super::{Chart, Manual};
use crate::color::Color;
use crate::fill::Fill;
use crate::geometry::{point, Path, Point, Rect};
use crate::line::LineStyle;
use crate::list::List;
use crate::text::{read_body, TextAlign, TextBody, TextLevels};

/// Where the outer end of something is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Where {
    /// Above (1) or below (-1): bars that stand.
    Up(f32),
    /// To the right (1) or left (-1): bars that lie.
    Side(f32),
    /// Labels go to the right of points.
    Right,
    Inside,
    /// Away from the middle of a pie, at this angle in degrees.
    Out { angle: f32, middle: Point, radius: f32, inner: f32 },
}

/// A point that may have a label.
pub struct Spot<'p, 'a> {
    pub plot: &'p Plot<'a>,
    pub series: &'p Series<'a>,
    pub i: usize,
    pub value: f64,
    /// Part of the whole, 0 to 1.
    pub share: f64,
    pub rect: Rect,
    pub end: Where,
}

impl<'p, 'a> Spot<'p, 'a> {
    pub fn at(plot: &'p Plot<'a>, series: &'p Series<'a>, i: usize, value: f64, share: f64, at: Point) -> Self {
        Self { plot, series, i, value, share, rect: Rect::new(at.x - 3.0, at.y - 3.0, 6.0, 6.0), end: Where::Right }
    }
}

/// More labels than this only make a black spot.
const MOST_LABELS: usize = 5000;

impl<'a> Chart<'a, '_> {
    pub(super) fn labels(&mut self, list: &mut List, spots: &[Spot<'_, 'a>], area: Rect) {
        for spot in spots.iter().take(MOST_LABELS) {
            self.label(list, spot, area);
        }
    }

    fn label(&mut self, list: &mut List, spot: &Spot<'_, 'a>, area: Rect) {
        let whole = spot.series.node.child("dLbls");
        let single = whole.and_then(|all| all.all("dLbl").find(|own| number(*own, "idx") == Some(spot.i as f64)));
        // What a point says comes before its series, and that before its plot.
        let sources: Vec<Node> = [single, whole, spot.plot.node.child("dLbls")].into_iter().flatten().collect();
        let Some(first) = sources.first() else { return };
        if flag(*first, "delete") == Some(true) {
            return;
        }
        let shows = |name: &str| sources.iter().find_map(|node| flag(*node, name)).unwrap_or(false);
        let mut parts = Vec::new();
        if shows("showSerName") {
            parts.push(spot.series.name.clone());
        }
        if shows("showCatName") {
            let data = &spot.series.categories;
            parts.push(match data.number(spot.i) {
                Some(number) => self.formats.format(&data.format, number),
                None => data.texts.get(spot.i).cloned().unwrap_or_else(|| (spot.i + 1).to_string()),
            });
        }
        let format = sources.iter().find_map(|node| node.child("numFmt"));
        let code = format.filter(|format| !format.flag("sourceLinked").unwrap_or(false)).and_then(|format| format.attr("formatCode"));
        let is_percent = shows("showPercent");
        if shows("showVal") {
            let code = code.filter(|_| !is_percent).unwrap_or(&spot.series.values.format);
            parts.push(self.formats.format(code, spot.value));
        }
        if is_percent {
            parts.push(self.formats.format(code.unwrap_or("0%"), spot.share));
        }
        if shows("showBubbleSize") {
            let sizes = &spot.series.sizes;
            parts.extend(sizes.number(spot.i).map(|size| self.formats.format(&sizes.format, size)));
        }
        let rich = single.and_then(|single| single.at("tx/rich"));
        if parts.is_empty() && rich.is_none() {
            return;
        }
        let separator = sources.iter().find_map(|node| node.child("separator")).map(|node| node.text());
        let separator = separator.unwrap_or(if parts.len() > 2 || spot.plot.is_round() { "\n" } else { "; " });
        let text = parts.join(separator);

        let told = rich.filter(|rich| rich.at("p/pPr/defRPr").is_some());
        let texts = told.or_else(|| sources.iter().find_map(|node| node.child("txPr")));
        let (style, turn) = self.text(texts, 1.0, None);
        let body = match rich {
            Some(rich) => {
                let mut levels = TextLevels(std::array::from_fn(|_| (Rc::default(), style.clone())));
                levels.0.iter_mut().for_each(|(para, _)| Rc::make_mut(para).align = TextAlign::Center);
                let mut body = read_body(rich, &[], &levels, &self.look);
                body.insets = [0.0; 4];
                body
            }
            None => TextBody::plain(&text, style.clone(), TextAlign::Center),
        };
        let limit = (area.width * 0.3).max(60.0);
        let size = crate::text::Laid::new(&body, self.fonts, limit, f32::INFINITY);
        let (width, height) = (size.width, size.height);

        let place = sources.iter().find_map(|node| value(*node, "dLblPos"));
        let mut middle = position(spot, place, (width, height));
        if let Some(manual) = Manual::new(single) {
            // Moved by hand, as shares of the whole chart.
            let (x, y) = (manual.x.unwrap_or(0.0), manual.y.unwrap_or(0.0));
            let moved = point(middle.x + x * (area.width * 1.15), middle.y + y * (area.height * 1.25));
            if let (Where::Out { angle, middle: center, radius, .. }, true) = (spot.end, x.hypot(y) > 0.05) {
                let edge = point(center.x + radius * angle.to_radians().cos(), center.y + radius * angle.to_radians().sin());
                LineStyle::solid(Color::hex(0xA6A6A6), 1.0).draw_rule(list, edge, moved);
            }
            middle = moved;
        }
        let rect = Rect::new(middle.x - width / 2.0, middle.y - height / 2.0, width, height).grown(2.0);
        if let Some(shape) = sources.iter().find_map(|node| node.child("spPr")) {
            let looks = self.looks(Some(shape), Fill::None, None);
            self.paint(list, &Path::rect(rect), rect, &looks);
        }
        self.write_body(list, &body, middle, point(0.5, 0.5), limit, turn.unwrap_or(0.0));
    }
}

/// The middle of a label of this size.
fn position(spot: &Spot, place: Option<&str>, (width, height): (f32, f32)) -> Point {
    let Rect { x, y, .. } = spot.rect;
    let (right, bottom, center) = (spot.rect.right(), spot.rect.bottom(), spot.rect.center());
    let gap = 3.0;
    let stacked = spot.plot.grouping != super::read::Grouping::Standard;
    match spot.end {
        Where::Up(_) | Where::Side(_) => {
            let place = place.unwrap_or(if stacked { "ctr" } else { "outEnd" });
            let (sign, level) = match spot.end {
                Where::Side(sign) => (sign, true),
                Where::Up(sign) => (-sign, false),
                _ => (1.0, false),
            };
            // Along the bar: where it ends and starts, and half the label.
            let (low, high, half) = if level { (x, right, width / 2.0 + gap) } else { (y, bottom, height / 2.0 + gap * 0.3) };
            let (end, start) = if sign > 0.0 { (high, low) } else { (low, high) };
            let along = match place {
                "ctr" => (low + high) / 2.0,
                "inEnd" => end - sign * half,
                "inBase" => start + sign * half,
                _ => end + sign * half,
            };
            if level { point(along, center.y) } else { point(center.x, along) }
        }
        Where::Right => {
            match place.unwrap_or("r") {
                "t" => point(center.x, y - height / 2.0 - 1.0),
                "b" => point(center.x, bottom + height / 2.0 + 1.0),
                "l" => point(x - width / 2.0 - gap, center.y),
                "ctr" => center,
                _ => point(right + width / 2.0 + gap, center.y),
            }
        }
        Where::Inside => center,
        Where::Out { angle, middle, radius, inner } => {
            let (sin, cos) = angle.to_radians().sin_cos();
            // How far the label reaches towards the middle.
            let half = (width / 2.0 * cos.abs()).hypot(height / 2.0 * sin.abs());
            // It fits inside a slice that is wide enough.
            let room = radius * 2.0 * (spot.share as f32 * std::f32::consts::PI).min(1.5).sin();
            let fits = room > width.min(height * 2.0) * 1.1 && radius - inner > half * 2.0;
            let place = match place.unwrap_or("bestFit") {
                "bestFit" if inner > 0.0 => "ctr",
                "bestFit" if fits => "inEnd",
                "bestFit" => "outEnd",
                place => place,
            };
            let distance = match place {
                "inEnd" => radius - half - 4.0,
                "ctr" if inner > 0.0 => (radius + inner) / 2.0,
                "ctr" => radius * 0.55,
                _ => radius + half + 4.0,
            };
            point(middle.x + cos * distance, middle.y + sin * distance)
        }
    }
}
