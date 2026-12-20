//! Charts of `.xls` files ([MS-XLS] 2.1.7.20.1): they are rewritten the way
//! newer files describe a chart, so that the same code paints both.

mod axes;
mod looks;
mod series;
#[cfg(test)]
pub mod tests;

use super::records::{records, EOF};
use super::references::Cells;
use super::text::Encoding;
use crate::bytes::{u16_at, u32_at, Bytes};
use crate::numfmt;
use crate::style::Styles;

use looks::{element, escape, Text};

const BEGIN: u16 = 0x1033;
const END: u16 = 0x1034;
const CHART: u16 = 0x1002;
const SERIES: u16 = 0x1003;
const DATA_FORMAT: u16 = 0x1006;
const LINE_FORMAT: u16 = 0x1007;
const AREA_FORMAT: u16 = 0x100A;
const SERIES_TEXT: u16 = 0x100D;
const GROUP: u16 = 0x1014;
const LEGEND: u16 = 0x1015;
const DEFAULT_TEXT: u16 = 0x1024;
const TEXT: u16 = 0x1025;
const FONT: u16 = 0x1026;
const LINK: u16 = 0x1027;
const FRAME: u16 = 0x1032;
const PLOT_AREA: u16 = 0x1035;
const AXES: u16 = 0x1041;
/// Which values the cells behind it are: 1 values, 2 categories, 3 sizes.
const KEPT: u16 = 0x1065;

/// Parts of a chart inside others are followed this far.
const DEEPEST: usize = 24;
/// More values or records than these in one chart are left out.
const MOST: usize = 200_000;

/// A record with those that stand between `Begin` and `End` behind it.
#[derive(Debug, Default)]
struct Item<'a> {
    id: u16,
    data: &'a [u8],
    inside: Vec<Item<'a>>,
}

impl<'a> Item<'a> {
    fn all(&self, id: u16) -> impl Iterator<Item = &Item<'a>> {
        self.inside.iter().filter(move |item| item.id == id)
    }

    fn one(&self, id: u16) -> Option<&Item<'a>> {
        self.all(id).next()
    }

    fn u16(&self, at: usize) -> u16 {
        u16_at(self.data, at)
    }

    /// Whether it is the text that belongs to a certain part of the chart.
    fn is_text_of(&self, part: u16) -> bool {
        self.id == TEXT && self.one(LINK).is_some_and(|link| link.u16(0) == part)
    }
}

/// A value that the chart has kept from a cell.
#[derive(Clone, Debug, PartialEq)]
enum Kept {
    Number(f64),
    Text(String),
}

/// Everything that is read of a chart.
struct Chart<'a> {
    root: Item<'a>,
    /// What each kept value is, and the series and point it belongs to.
    kept: Vec<(u16, u16, u16, Kept)>,
    encoding: Encoding,
    styles: &'a Styles,
    /// Which cells a formula means.
    cells: &'a dyn Fn(&[u8]) -> Option<Cells>,
}

/// The size of a chart in pixels, which chart sheets need.
pub fn size(stream: &[u8], at: usize) -> Option<(f64, f64)> {
    let chart = records(stream, at).take_while(|r| r.id != EOF).take(200).find(|r| r.id == CHART)?;
    let side = |at| f64::from(u32_at(chart.data, at) as i32) / 65536.0 * 96.0 / 72.0;
    let (width, height) = (side(8), side(12));
    let is_fine = |side| (20.0..20_000.0).contains(&side);
    (is_fine(width) && is_fine(height)).then_some((width, height))
}

/// The chart whose part of the stream begins at `at`, as a `chartSpace`. Its
/// values may be missing; then it only says which `cells` have them.
pub fn chart_space(
    stream: &[u8],
    at: usize,
    encoding: Encoding,
    styles: &Styles,
    cells: &dyn Fn(&[u8]) -> Option<Cells>,
) -> Option<String> {
    let mut chart = Chart { root: Item::default(), kept: Vec::new(), encoding, styles, cells };
    let mut open = vec![Item::default()];
    let mut kind = 0;
    // The first record only says that a chart begins.
    for r in records(stream, at).skip(1).take_while(|r| r.id != EOF).take(MOST) {
        match r.id {
            BEGIN => {
                let last = open.last_mut().and_then(|item| item.inside.pop());
                open.push(last.unwrap_or_default());
                if open.len() > DEEPEST {
                    return None;
                }
            }
            END => close(&mut open),
            KEPT => kind = u16_at(r.data, 0),
            0x203 | 0x204 => {
                let mut b = Bytes(r.data);
                let (Some(point), Some(series), Some(_)) = (b.u16(), b.u16(), b.u16()) else { continue };
                let value = match r.id {
                    0x203 => b.f64().filter(|n| n.is_finite()).map(Kept::Number),
                    _ => encoding.text(&mut b, true).map(Kept::Text),
                };
                chart.kept.extend(value.map(|value| (kind, series, point, value)));
            }
            _ => open.last_mut()?.inside.push(Item { id: r.id, data: r.data, inside: Vec::new() }),
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    chart.root = open.pop()?.inside.into_iter().find(|item| item.id == CHART)?;
    Some(chart.write())
}

fn close(open: &mut Vec<Item>) {
    if open.len() > 1 {
        let done = open.pop().unwrap_or_default();
        if let Some(outer) = open.last_mut() {
            outer.inside.push(done);
        }
    }
}

impl Chart<'_> {
    fn write(&self) -> String {
        let root = &self.root;
        let title = root.inside.iter().find(|item| item.is_text_of(1)).map_or(String::new(), |text| self.title(text, 0));
        let (mut plots, mut legend, mut area, mut group) = (String::new(), String::new(), String::new(), 0);
        for (number, axes) in root.all(AXES).enumerate() {
            let groups: Vec<&Item> = axes.all(GROUP).collect();
            plots += &self.axes(axes, &groups, number, &mut group);
            if legend.is_empty() {
                legend = groups.iter().find_map(|group| group.one(LEGEND)).map_or(String::new(), |item| self.legend(item));
            }
            if number == 0 && axes.one(PLOT_AREA).is_some() {
                area = self.frame(axes.one(FRAME));
            }
        }
        let no_title = if title.is_empty() { "<autoTitleDeleted val='1'/>" } else { "" };
        let (frame, text) = (self.frame(root.one(FRAME)), self.default_text());
        format!(
            "<chartSpace><chart>{title}{no_title}<plotArea>{plots}{area}</plotArea>{legend}<plotVisOnly val='1'/></chart>{frame}{text}</chartSpace>"
        )
    }

    /// How text looks that says nothing about itself.
    fn default_text(&self) -> String {
        let both = self.root.inside.windows(2).find(|both| both[0].id == DEFAULT_TEXT && both[1].id == TEXT);
        both.map_or(String::new(), |both| element("txPr", &self.text_looks(&both[1], None).write()))
    }

    /// The looks of a `Text` record. `turned`: degrees clockwise if the file does not say.
    fn text_looks(&self, text: &Item, turned: Option<i32>) -> Text {
        let font = text.one(FONT).map_or(0, |font| font.u16(0));
        let is_automatic = text.u16(24) & 1 != 0;
        let color = (!is_automatic).then(|| u32_at(text.data, 4).swap_bytes() >> 8);
        Text { font: self.styles.font(font.into()).clone(), color, turn: looks::turn(text.u16(30)).or(turned) }
    }

    /// The text written in a record.
    fn words(&self, item: &Item) -> Option<String> {
        let data = item.one(SERIES_TEXT)?.data;
        self.encoding.text(&mut Bytes(data.get(2..)?), false).filter(|words| !words.trim().is_empty())
    }

    /// A title of the chart or of an axis.
    fn title(&self, text: &Item, turned: i32) -> String {
        let is_deleted = text.u16(24) & 0x40 != 0;
        let Some(words) = self.words(text).filter(|_| !is_deleted) else { return String::new() };
        let looks = self.text_looks(text, Some(turned));
        let run = looks.run();
        let lines = words.lines().map(|line| format!("<p><r><rPr{run}</rPr><t>{}</t></r></p>", escape(line)));
        let rich = looks.body() + &lines.collect::<String>();
        format!("<title><tx><rich>{rich}</rich></tx>{}</title>", self.frame(text.one(FRAME)))
    }

    fn legend(&self, item: &Item) -> String {
        let place = match item.data.get(16) {
            Some(0) => "b",
            Some(1) => "tr",
            Some(2) => "t",
            Some(4) => "l",
            _ => "r",
        };
        let looks = item.one(TEXT).map_or(String::new(), |text| element("txPr", &self.text_looks(text, None).write()));
        format!("<legend><legendPos val='{place}'/>{}{looks}</legend>", self.frame(item.one(FRAME)))
    }

    /// The code of a number format; `None` for the general one.
    fn code(&self, format: u16) -> Option<&str> {
        let format = u32::from(format);
        self.styles.code(format).or_else(|| numfmt::builtin(format)).filter(|code| !code.eq_ignore_ascii_case("general"))
    }
}
