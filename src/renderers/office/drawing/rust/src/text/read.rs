//! Reads the text elements of DrawingML, with the looks they inherit.

use std::rc::Rc;

use uniview_opc::Node;
use uniview_text::{Caps, TabKind};

use super::*;
use crate::effects::Effects;
use crate::fill::PartLinks;
use crate::outline::EMU;
use crate::theme::{percent, Colors, Theme};

/// What the text of a page asks the document around it.
pub trait Host {
    /// The page that this part of the package is, for links to it.
    fn page_of(&self, _part: &str) -> Option<u32> {
        None
    }
    /// The page a button leads to, such as `nextslide` or `firstslide`.
    fn jump(&self, _action: &str) -> Option<u32> {
        None
    }
    /// What a field such as `slidenum` shows; `None` for the text in the file.
    fn field(&self, _kind: &str) -> Option<String> {
        None
    }
}

/// For documents without pages to lead to.
pub struct NoHost;
impl Host for NoHost {}

/// What is needed to understand an element: colours, and the files and pages
/// around it.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub colors: Colors<'a>,
    pub links: PartLinks<'a>,
    /// Those of the theme, whose styles may have pictures.
    pub theme_links: PartLinks<'a>,
    pub host: &'a dyn Host,
}

impl Look<'_> {
    /// Where a click on something leads, from `a:hlinkClick`.
    pub fn link(&self, click: Node) -> Option<Rc<str>> {
        let action = click.attr("action").unwrap_or("");
        let target = click.rel("id").and_then(|id| self.links.rels.get(id));
        if let Some(jump) = action.strip_prefix("ppaction://hlinkshowjump?jump=") {
            return self.host.jump(jump).map(|page| format!("#{page}").into());
        }
        let target = target?;
        if let Some(part) = target.part() {
            return self.host.page_of(part).map(|page| format!("#{page}").into());
        }
        target.external().map(Into::into)
    }
}

/// The looks of the nine levels of a list, inherited step by step.
#[derive(Clone, Debug)]
pub struct TextLevels(pub [(Rc<ParaStyle>, Rc<CharStyle>); 9]);

impl Default for TextLevels {
    fn default() -> Self {
        let level = (Rc::default(), Rc::default());
        Self(std::array::from_fn(|_| level.clone()))
    }
}

const LEVELS: [&str; 9] =
    ["lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr", "lvl9pPr"];

impl TextLevels {
    /// What is said for everything, for text without any style.
    pub fn plain(latin: &str, size: f32, color: Color) -> Self {
        let chars = CharStyle { latin: latin.into(), size, fill: Fill::Solid(color), ..CharStyle::default() };
        let level = (Rc::default(), Rc::new(chars));
        Self(std::array::from_fn(|_| level.clone()))
    }

    /// Add what an element such as `a:lstStyle` or `p:titleStyle` says.
    pub fn apply(&mut self, styles: Node, look: &Look) {
        for node in styles.children() {
            let name = node.name();
            if name == "defPPr" {
                self.0.iter_mut().for_each(|level| apply_level(level, node, look));
            } else if let Some(level) = LEVELS.iter().position(|known| *known == name) {
                apply_level(&mut self.0[level], node, look);
            }
        }
    }

    /// Change the letters of all levels.
    pub fn change(&mut self, change: impl Fn(&mut CharStyle)) {
        for (_, chars) in &mut self.0 {
            change(Rc::make_mut(chars));
        }
    }

    /// The font and colour that the style of a shape gives to its text.
    pub fn apply_font_ref(&mut self, font: Node, look: &Look) {
        let theme = look.colors.theme;
        let face = match font.attr("idx") {
            Some("major") => Some(&theme.major),
            Some("minor") => Some(&theme.minor),
            _ => None,
        };
        let color = look.colors.inside(font);
        self.change(|chars| {
            if let Some(face) = face {
                chars.latin = face.latin.as_str().into();
                chars.east_asian = face.east_asian.as_str().into();
                chars.complex = face.complex.as_str().into();
            }
            if let Some(color) = color {
                chars.fill = Fill::Solid(color);
            }
        });
    }
}

fn apply_level((para, chars): &mut (Rc<ParaStyle>, Rc<CharStyle>), node: Node, look: &Look) {
    Rc::make_mut(para).apply(node, look);
    if let Some(run) = node.child("defRPr") {
        Rc::make_mut(chars).apply(run, look);
    }
}

fn length(node: Node, name: &str) -> Option<f32> {
    let limit = 20_000.0;
    node.num(name).map(|value| (value / EMU).clamp(-limit, limit) as f32)
}

fn spacing(node: Node) -> Option<Spacing> {
    if let Some(share) = node.child("spcPct") {
        return percent(share, "val").map(|share| Spacing::Lines(share.clamp(0.0, 100.0) as f32));
    }
    let points = node.child("spcPts")?.num("val")? / 100.0;
    Some(Spacing::Exactly(points.clamp(0.0, 10_000.0) as f32 * POINT))
}

impl ParaStyle {
    /// Add what `a:pPr` or `a:lvl1pPr` says.
    pub fn apply(&mut self, node: Node, look: &Look) {
        for (name, value) in node.attrs() {
            match name {
                "algn" => {
                    self.align = match value {
                        "ctr" => TextAlign::Center,
                        "r" => TextAlign::Right,
                        "just" | "justLow" => TextAlign::Justify,
                        "dist" | "thaiDist" => TextAlign::Distribute,
                        _ => TextAlign::Left,
                    }
                }
                "rtl" => self.rtl = node.flag("rtl").unwrap_or(false),
                "marL" => self.left = length(node, name).unwrap_or(0.0).max(0.0),
                "marR" => self.right = length(node, name).unwrap_or(0.0).max(0.0),
                "indent" => self.indent = length(node, name).unwrap_or(0.0),
                "defTabSz" => self.default_tab = length(node, name).filter(|tab| *tab > 0.0).unwrap_or(96.0),
                "hangingPunct" => self.hanging_punctuation = node.flag("hangingPunct").unwrap_or(false),
                _ => {}
            }
        }
        for child in node.children() {
            match child.name() {
                "lnSpc" => self.line = spacing(child).unwrap_or(self.line),
                "spcBef" => self.before = spacing(child).unwrap_or(self.before),
                "spcAft" => self.after = spacing(child).unwrap_or(self.after),
                "buNone" => self.bullet = BulletKind::None,
                "buChar" => self.bullet = BulletKind::Char(child.attr("char").unwrap_or("•").into()),
                "buAutoNum" => {
                    let start = child.int("startAt").unwrap_or(1).clamp(0, 32_767) as u32;
                    self.bullet = BulletKind::Number(child.attr("type").unwrap_or("arabicPeriod").into(), start);
                }
                "buBlip" => {
                    if let Some(picture) = PictureFill::new(child, &look.colors, &look.links) {
                        self.bullet = BulletKind::Picture(Rc::new(picture));
                    }
                }
                "buFontTx" => self.bullet_font = None,
                "buFont" => {
                    self.bullet_font = child.attr("typeface").map(|name| look.colors.theme.typeface(name).into());
                }
                "buClrTx" => self.bullet_color = None,
                "buClr" => self.bullet_color = look.colors.inside(child),
                "buSzTx" => self.bullet_size = Spacing::Lines(1.0),
                "buSzPct" => {
                    let share = percent(child, "val").unwrap_or(1.0).clamp(0.25, 4.0);
                    self.bullet_size = Spacing::Lines(share as f32);
                }
                "buSzPts" => {
                    let points = child.num("val").unwrap_or(1800.0) / 100.0;
                    self.bullet_size = Spacing::Exactly(points.clamp(1.0, 4000.0) as f32 * POINT);
                }
                "tabLst" => {
                    let tabs = child.all("tab").take(64).filter_map(|tab| {
                        let kind = match tab.attr("algn") {
                            Some("ctr") => TabKind::Center,
                            Some("r") => TabKind::End,
                            Some("dec") => TabKind::Decimal,
                            _ => TabKind::Start,
                        };
                        Some(Tab { position: length(tab, "pos")?, kind })
                    });
                    self.tabs = tabs.collect();
                }
                _ => {}
            }
        }
    }
}

/// The East Asian font of the theme for a language, where the theme leaves the
/// choice to it.
fn script_font<'a>(theme: &'a Theme, name: &str, language: &str) -> &'a str {
    let font = if name.starts_with("+mj") { &theme.major } else { &theme.minor };
    let script = match language.get(..2).unwrap_or("") {
        "ja" => "Jpan",
        "ko" => "Hang",
        "zh" if ["zh-TW", "zh-HK", "zh-MO"].contains(&language) => "Hant",
        "zh" => "Hans",
        "ar" | "fa" | "ur" => "Arab",
        "he" => "Hebr",
        "th" => "Thai",
        _ => return "",
    };
    font.scripts.iter().find(|(known, _)| known == script).map_or("", |(_, face)| face)
}

impl CharStyle {
    /// Add what `a:rPr` or `a:defRPr` says.
    pub fn apply(&mut self, node: Node, look: &Look) {
        let theme = look.colors.theme;
        for (name, value) in node.attrs() {
            match name {
                "sz" => self.size = node.num("sz").map_or(self.size, |size| (size / 100.0).clamp(1.0, 4000.0) as f32),
                "b" => self.bold = node.flag("b").unwrap_or(self.bold),
                "i" => self.italic = node.flag("i").unwrap_or(self.italic),
                "u" => {
                    self.underline = match value {
                        "none" => Underline::None,
                        "dbl" | "wavyDbl" => Underline::Double,
                        "heavy" => Underline::Heavy,
                        _ if value.starts_with("wavy") => Underline::Wavy,
                        _ if value.starts_with("dotted") => Underline::Dotted,
                        _ if value.starts_with("d") => Underline::Dashed,
                        _ => Underline::Single,
                    }
                }
                "strike" => {
                    self.strike = match value {
                        "sngStrike" => Strike::Single,
                        "dblStrike" => Strike::Double,
                        _ => Strike::None,
                    }
                }
                "cap" => {
                    self.caps = match value {
                        "all" => Caps::All,
                        "small" => Caps::Small,
                        _ => Caps::None,
                    }
                }
                "spc" => {
                    let points = node.num("spc").unwrap_or(0.0) / 100.0;
                    self.spacing = points.clamp(-4000.0, 4000.0) as f32 * POINT;
                }
                "baseline" => self.raise = percent(node, "baseline").unwrap_or(0.0).clamp(-4.0, 4.0) as f32,
                _ => {}
            }
        }
        if let Some(fill) = Fill::inside(node, &look.colors, &look.links) {
            self.fill = fill;
        }
        let language = node.attr("lang").unwrap_or("");
        let face = |child: Node| {
            let name = child.attr("typeface").unwrap_or("");
            let found = theme.typeface(name);
            if found.is_empty() && name.starts_with('+') { script_font(theme, name, language) } else { found }.into()
        };
        for child in node.children() {
            match child.name() {
                "latin" => self.latin = face(child),
                "ea" => self.east_asian = face(child),
                "cs" => self.complex = face(child),
                "sym" => self.symbol = face(child),
                "ln" => {
                    let line = LineStyle::cascade(&[(child, look.colors, look.links)]).filter(|line| !line.is_none());
                    self.outline = line.map(Rc::new);
                }
                "effectLst" => self.effects = Rc::new(Effects::new(child, &look.colors)),
                "highlight" => self.highlight = look.colors.inside(child),
                "uFill" => {
                    self.underline_color = child.child("solidFill").and_then(|fill| look.colors.inside(fill));
                }
                "hlinkClick" => {
                    self.link = look.link(child);
                    if self.link.is_some() {
                        self.underline = Underline::Single;
                        let keeps = child.descendants().any(|n| n.name() == "hlinkClr" && n.attr("val") == Some("tx"));
                        if let Some(color) = look.colors.named("hlink").filter(|_| !keeps) {
                            self.fill = Fill::Solid(color);
                        }
                    }
                }
                _ => {}
            }
        }
        if !language.is_empty() && self.east_asian.is_empty() {
            let major = *self.latin == *theme.major.latin && theme.major.latin != theme.minor.latin;
            let name = if major { "+mj-ea" } else { "+mn-ea" };
            let alternative = node.attr("altLang").unwrap_or("");
            let found = [language, alternative].map(|language| script_font(theme, name, language));
            self.east_asian = found.iter().find(|name| !name.is_empty()).copied().unwrap_or("").into();
        }
    }
}

/// The text of a shape. `body` has an `a:bodyPr` and paragraphs; `inherited`
/// are the `a:bodyPr` of the placeholders it stands for, the nearest first.
/// The list style of the body itself must be in `levels` already.
pub fn read_body(body: Node, inherited: &[Node], levels: &TextLevels, look: &Look) -> TextBody {
    let own = body.child("bodyPr");
    let sources = || own.iter().chain(inherited).copied();
    let mut text = body_properties(sources);
    text.paragraphs = read_paragraphs(body, levels, look);
    text
}

/// Everything that `a:bodyPr` says, from the nearest one that says it.
fn body_properties<'n, I: Iterator<Item = Node<'n>>>(sources: impl Fn() -> I) -> TextBody {
    let attr = |name: &str| sources().find_map(|node| node.attr(name));
    let side = |name: &str, usual: f32| {
        sources().find_map(|node| length(node, name)).map_or(usual, |value| value.clamp(-5000.0, 5000.0))
    };
    let fit = sources().find_map(|node| {
        node.children().find(|child| matches!(child.name(), "normAutofit" | "noAutofit" | "spAutoFit"))
    });
    let fit_share = |name, usual| fit.and_then(|fit| percent(fit, name)).unwrap_or(usual) as f32;
    let warp = sources().find_map(|node| node.child("prstTxWarp"));
    TextBody {
        insets: [side("lIns", 9.6), side("tIns", 4.8), side("rIns", 9.6), side("bIns", 4.8)],
        anchor: match attr("anchor") {
            Some("ctr" | "dist" | "just") => Anchor::Middle,
            Some("b") => Anchor::Bottom,
            _ => Anchor::Top,
        },
        centered: attr("anchorCtr").is_some_and(|value| value == "1" || value == "true"),
        wrap: attr("wrap") != Some("none"),
        direction: Direction::named(attr("vert")),
        columns: sources().find_map(|node| node.int("numCol")).unwrap_or(1).clamp(1, 16) as u8,
        column_gap: side("spcCol", 0.0).max(0.0),
        rotation: (sources().find_map(|node| node.num("rot")).unwrap_or(0.0) / 60_000.0) as f32,
        upright: attr("upright").is_some_and(|value| value == "1" || value == "true"),
        font_scale: fit_share("fontScale", 1.0).clamp(0.01, 1.0),
        spacing_cut: fit_share("lnSpcReduction", 0.0).clamp(0.0, 0.9),
        warp: warp.and_then(Warp::new),
        paragraphs: Vec::new(),
    }
}

/// More text than this in one shape is cut.
const MOST_PARAGRAPHS: usize = 20_000;

fn read_paragraphs(body: Node, levels: &TextLevels, look: &Look) -> Vec<Paragraph> {
    let mut counters = Counters::default();
    let mut paragraphs = Vec::new();
    for node in body.all("p").take(MOST_PARAGRAPHS) {
        let own = node.child("pPr");
        let level = own.and_then(|own| own.int("lvl")).unwrap_or(0).clamp(0, 8) as usize;
        let (mut style, chars) = levels.0[level].clone();
        if let Some(own) = own {
            Rc::make_mut(&mut style).apply(own, look);
        }
        let mut pieces = Vec::new();
        for piece in node.children() {
            read_piece(piece, &chars, look, &mut pieces);
        }
        let end = match node.child("endParaRPr") {
            Some(end) => with(&chars, Some(end), look),
            None => pieces.last().map_or(chars, |piece| match piece {
                Inline::Text(_, style) | Inline::Break(style) => style.clone(),
            }),
        };
        // An empty paragraph shows no bullet and is not counted.
        let bullet = if pieces.is_empty() { None } else { counters.bullet(level, &style) };
        paragraphs.push(Paragraph { style, bullet, pieces, end });
    }
    paragraphs
}

fn with(base: &Rc<CharStyle>, own: Option<Node>, look: &Look) -> Rc<CharStyle> {
    let mut style = base.clone();
    if let Some(own) = own {
        Rc::make_mut(&mut style).apply(own, look);
    }
    style
}

fn read_piece(node: Node, base: &Rc<CharStyle>, look: &Look, pieces: &mut Vec<Inline>) {
    let style = || with(base, node.child("rPr"), look);
    let text = || node.child("t").map(|t| t.text().to_string()).unwrap_or_default();
    match node.name() {
        "r" => {
            let text = text();
            if !text.is_empty() {
                pieces.push(Inline::Text(text, style()));
            }
        }
        "br" => pieces.push(Inline::Break(style())),
        "fld" => {
            let text = look.host.field(node.attr("type").unwrap_or("")).unwrap_or_else(text);
            if !text.is_empty() {
                pieces.push(Inline::Text(text, style()));
            }
        }
        // An equation without a picture in its place: at least its letters.
        "m" | "oMath" | "oMathPara" => {
            let letters: String = node.descendants().filter(|n| n.name() == "t").map(|t| t.text()).collect();
            if !letters.is_empty() {
                let math = CharStyle { latin: "Cambria Math".into(), ..(**base).clone() };
                pieces.push(Inline::Text(letters, Rc::new(math)));
            }
        }
        _ => {}
    }
}

/// Counts numbered paragraphs on each level.
#[derive(Default)]
pub struct Counters([Option<(Rc<str>, u32, u32)>; 9]);

impl Counters {
    /// What stands in front of the next paragraph. Levels go from 0 to 8.
    pub fn bullet(&mut self, level: usize, style: &ParaStyle) -> Option<Bullet> {
        // Whatever stands further in starts again after this.
        self.0[level + 1..].fill(None);
        let (scheme, start) = match &style.bullet {
            BulletKind::Number(scheme, start) => (scheme, *start),
            other => {
                self.0[level] = None;
                return match other {
                    BulletKind::Char(text) => Some(Bullet::Text(text.to_string())),
                    BulletKind::Picture(picture) => Some(Bullet::Picture(picture.clone())),
                    _ => None,
                };
            }
        };
        let number = match &self.0[level] {
            Some((known, from, last)) if known == scheme && *from == start => last + 1,
            _ => start,
        };
        self.0[level] = Some((scheme.clone(), start, number));
        Some(Bullet::Text(number_text(scheme, number)))
    }
}
