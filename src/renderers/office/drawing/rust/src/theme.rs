//! Themes, and the colours and fonts that shapes take from them.

use uniview_opc::{Node, Tree};

use crate::color::Color;

mod color_names;
mod modify;

use color_names::named;
use modify::Mixer;

/// The colours of a theme, in the order of its part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Dark1,
    Light1,
    Dark2,
    Light2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Link,
    VisitedLink,
}

const SLOTS: [(&str, Slot); 12] = [
    ("dk1", Slot::Dark1),
    ("lt1", Slot::Light1),
    ("dk2", Slot::Dark2),
    ("lt2", Slot::Light2),
    ("accent1", Slot::Accent1),
    ("accent2", Slot::Accent2),
    ("accent3", Slot::Accent3),
    ("accent4", Slot::Accent4),
    ("accent5", Slot::Accent5),
    ("accent6", Slot::Accent6),
    ("hlink", Slot::Link),
    ("folHlink", Slot::VisitedLink),
];

fn slot(name: &str) -> Option<Slot> {
    SLOTS.iter().find(|(known, _)| *known == name).map(|(_, slot)| *slot)
}

/// One of the two fonts of a theme, for each kind of writing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeFont {
    pub latin: String,
    pub east_asian: String,
    pub complex: String,
    /// Fonts for single scripts, such as `("Jpan", "Yu Gothic")`.
    pub scripts: Vec<(String, String)>,
}

/// The theme of a document. A default one has the colours and fonts of
/// Office 2013, for files without a theme.
#[derive(Clone, Debug)]
pub struct Theme {
    pub colors: [Color; 12],
    /// For headings.
    pub major: ThemeFont,
    /// For everything else.
    pub minor: ThemeFont,
    tree: Tree,
}

impl Default for Theme {
    fn default() -> Self {
        let colors = [
            0x000000, 0xFFFFFF, 0x44546A, 0xE7E6E6, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47, 0x0563C1,
            0x954F72,
        ];
        let font = |latin: &str| ThemeFont { latin: latin.into(), ..ThemeFont::default() };
        Self {
            colors: colors.map(Color::hex),
            major: font("Calibri Light"),
            minor: font("Calibri"),
            tree: Tree::default(),
        }
    }
}

/// The styles of a theme that shapes refer to by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleList {
    Fill,
    Line,
    Effect,
    Background,
}

impl Theme {
    /// From a theme part. What is missing in it comes from the default theme.
    pub fn new(tree: Tree) -> Self {
        let mut theme = Self::default();
        if let Some(elements) = tree.root().and_then(elements) {
            // Colours inside the scheme can only be plain ones.
            let plain = Colors { theme: &Self::default(), map: &ColorMap::default(), placeholder: None };
            for entry in elements.child("clrScheme").into_iter().flat_map(Node::children) {
                if let (Some(slot), Some(color)) = (slot(entry.name()), plain.inside(entry)) {
                    theme.colors[slot as usize] = color;
                }
            }
            for (name, font) in [("fontScheme/majorFont", &mut theme.major), ("fontScheme/minorFont", &mut theme.minor)] {
                let Some(node) = elements.at(name) else { continue };
                let face = |name| node.child(name).and_then(|n| n.attr("typeface")).unwrap_or("").trim().to_string();
                let scripts = node.all("font").filter_map(|f| Some((f.attr("script")?.into(), f.attr("typeface")?.into())));
                let latin = Some(face("latin")).filter(|name| !name.is_empty()).unwrap_or(std::mem::take(&mut font.latin));
                *font = ThemeFont { latin, east_asian: face("ea"), complex: face("cs"), scripts: scripts.collect() };
            }
        }
        theme.tree = tree;
        theme
    }

    pub fn color(&self, slot: Slot) -> Color {
        self.colors[slot as usize]
    }

    /// The style with this number, as `a:fillRef` and the others give it.
    /// Numbers from 1001 on mean the backgrounds.
    pub fn style(&self, list: StyleList, index: i64) -> Option<Node<'_>> {
        let (name, index) = match list {
            StyleList::Fill if index > 1000 => ("bgFillStyleLst", index - 1000),
            StyleList::Background => ("bgFillStyleLst", if index > 1000 { index - 1000 } else { index }),
            StyleList::Fill => ("fillStyleLst", index),
            StyleList::Line => ("lnStyleLst", index),
            StyleList::Effect => ("effectStyleLst", index),
        };
        let styles = elements(self.tree.root()?)?.child("fmtScheme")?.child(name)?;
        styles.children().nth(usize::try_from(index.checked_sub(1)?).ok()?)
    }

    /// Looks of shapes, lines and text boxes of this document: `spDef`, `lnDef`, `txDef`.
    pub fn defaults(&self, name: &str) -> Option<Node<'_>> {
        self.tree.root()?.child("objectDefaults")?.child(name)
    }

    /// The font a typeface stands for: `+mj-lt` is the Latin font for headings.
    /// Other names are returned as they are. Empty if the theme has none.
    pub fn typeface<'a>(&'a self, name: &'a str) -> &'a str {
        let font = match name.get(..3) {
            Some("+mj") => &self.major,
            Some("+mn") => &self.minor,
            _ => return name,
        };
        match &name[3..] {
            "-ea" => &font.east_asian,
            "-cs" => &font.complex,
            _ => &font.latin,
        }
    }
}

fn elements(root: Node) -> Option<Node> {
    if root.name() == "themeElements" { Some(root) } else { root.child("themeElements").or(Some(root)) }
}

/// Which theme colours the names for text and background mean; a slide master
/// may turn them around.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorMap {
    /// bg1, tx1, bg2, tx2 and then the accents and links.
    slots: [Slot; 12],
}

const MAPPED: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];

impl Default for ColorMap {
    fn default() -> Self {
        let mut slots = SLOTS.map(|(_, slot)| slot);
        slots.swap(0, 1);
        slots.swap(2, 3);
        Self { slots }
    }
}

impl ColorMap {
    /// From `p:clrMap` or `a:overrideClrMapping`.
    pub fn new(node: Node) -> Self {
        let mut map = Self::default();
        for (slot_, name) in map.slots.iter_mut().zip(MAPPED) {
            if let Some(found) = node.attr(name).and_then(slot) {
                *slot_ = found;
            }
        }
        map
    }

    fn slot(&self, name: &str) -> Option<Slot> {
        let mapped = MAPPED.iter().position(|known| *known == name);
        mapped.map(|i| self.slots[i]).or_else(|| slot(name))
    }
}

/// Finds out what a colour in a file is.
#[derive(Clone, Copy, Debug)]
pub struct Colors<'a> {
    pub theme: &'a Theme,
    pub map: &'a ColorMap,
    /// What `phClr` means: the colour a shape gives to a style of the theme.
    pub placeholder: Option<Color>,
}

impl<'a> Colors<'a> {
    pub fn with_placeholder(self, placeholder: Option<Color>) -> Self {
        Self { placeholder: placeholder.or(self.placeholder), ..self }
    }

    /// The colour a name stands for: `tx1`, `accent2`, `lt1`.
    pub fn named(&self, name: &str) -> Option<Color> {
        if name == "phClr" {
            return self.placeholder;
        }
        self.map.slot(name).map(|slot| self.theme.color(slot))
    }

    /// The first colour among the children of `parent`, such as `a:solidFill`.
    pub fn inside(&self, parent: Node) -> Option<Color> {
        parent.children().find_map(|child| self.color(child))
    }

    /// The colour of an element such as `a:srgbClr`, with its changes applied.
    pub fn color(&self, node: Node) -> Option<Color> {
        let value = node.attr("val").unwrap_or("");
        let base = match node.name() {
            "srgbClr" => Color::parse_hex(value)?,
            "schemeClr" => self.named(value)?,
            "sysClr" => {
                let last = node.attr("lastClr").and_then(Color::parse_hex);
                last.unwrap_or(if value.starts_with("window") && value != "windowText" { Color::WHITE } else { Color::BLACK })
            }
            "prstClr" => named(value)?,
            "scrgbClr" => {
                let part = |name| percent(node, name).unwrap_or(0.0);
                return Some(Mixer::from_linear([part("r"), part("g"), part("b")]).change(node));
            }
            "hslClr" => {
                let hue = node.num("hue").unwrap_or(0.0) / 21_600_000.0;
                let part = |name| percent(node, name).unwrap_or(0.0);
                return Some(Mixer::from_hsl(hue, part("sat"), part("lum")).change(node));
            }
            _ => return None,
        };
        Some(Mixer::from_color(base).change(node))
    }
}

/// A share written as `50000` or, in strict files, as `50%`: 0.5.
pub fn percent(node: Node, name: &str) -> Option<f64> {
    parse_percent(node.attr(name)?)
}

pub(crate) fn parse_percent(text: &str) -> Option<f64> {
    let text = text.trim();
    match text.strip_suffix('%') {
        Some(number) => uniview_opc::xml::parse_num(number).map(|n| n / 100.0),
        None => uniview_opc::xml::parse_num(text).map(|n| n / 100_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        Theme::new(Tree::parse(
            "<a:theme><a:themeElements><a:clrScheme><a:dk1><a:sysClr val='windowText' lastClr='010203'/></a:dk1>\
             <a:accent1><a:srgbClr val='FF0000'/></a:accent1><a:accent2><a:huh/></a:accent2></a:clrScheme><a:fontScheme>\
             <a:majorFont><a:latin typeface='Georgia'/><a:ea typeface=''/><a:cs typeface='Arial'/><a:font script='Jpan' typeface='Meiryo'/></a:majorFont>\
             </a:fontScheme><a:fmtScheme><a:fillStyleLst><a:solidFill><a:schemeClr val='phClr'/></a:solidFill><a:noFill/></a:fillStyleLst>\
             <a:bgFillStyleLst><a:gradFill/></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        ))
    }

    fn color(text: &str) -> Option<Color> {
        let (theme, map, tree) = (theme(), ColorMap::default(), Tree::parse(text));
        let colors = Colors { theme: &theme, map: &map, placeholder: Some(Color::hex(0x00FF00)) };
        colors.color(tree.root().unwrap())
    }

    #[test]
    fn reads_a_theme_and_fills_what_is_missing() {
        let theme = theme();
        assert_eq!(theme.color(Slot::Dark1), Color::hex(0x010203));
        assert_eq!(theme.color(Slot::Accent2), Theme::default().color(Slot::Accent2));
        assert_eq!(theme.typeface("+mj-lt"), "Georgia");
        assert_eq!((theme.typeface("+mj-ea"), theme.typeface("+mj-cs")), ("", "Arial"));
        assert_eq!((theme.typeface("+mn-lt"), theme.typeface("Verdana")), ("Calibri", "Verdana"));
        assert_eq!(theme.major.scripts, [("Jpan".into(), "Meiryo".into())]);
        assert_eq!(theme.style(StyleList::Fill, 2).unwrap().name(), "noFill");
        assert_eq!(theme.style(StyleList::Fill, 1001).unwrap().name(), "gradFill");
        for index in [0, -5, 3, i64::MIN, 1000] {
            assert!(theme.style(StyleList::Fill, index).is_none());
        }
        assert!(Theme::default().style(StyleList::Line, 1).is_none());
    }

    #[test]
    fn colours_come_from_names_and_numbers() {
        assert_eq!(color("<a:srgbClr val='4472C4'/>"), Some(Color::hex(0x4472C4)));
        assert_eq!(color("<a:schemeClr val='tx1'/>"), Some(Color::hex(0x010203)));
        assert_eq!(color("<a:schemeClr val='bg1'/>"), Some(Color::WHITE));
        assert_eq!(color("<a:schemeClr val='phClr'/>"), Some(Color::hex(0x00FF00)));
        assert_eq!(color("<a:sysClr val='window'/>"), Some(Color::WHITE));
        assert_eq!(color("<a:prstClr val='dkSeaGreen'/>"), color("<a:prstClr val='darkSeaGreen'/>"));
        assert_eq!(color("<a:prstClr val='lightGray'/>"), Some(Color::hex(0xD3D3D3)));
        assert_eq!(color("<a:scrgbClr r='100%' g='0' b='0'/>"), Some(Color::hex(0xFF0000)));
        assert_eq!(color("<a:hslClr hue='7200000' sat='100000' lum='50000'/>"), Some(Color::hex(0x00FF00)));
        for bad in ["<a:srgbClr val='nope'/>", "<a:schemeClr/>", "<a:prstClr val='x'/>", "<a:other/>"] {
            assert_eq!(color(bad), None, "{bad}");
        }
    }

    #[test]
    fn changes_are_applied_in_order() {
        let changed = |changes: &str| color(&format!("<a:srgbClr val='4472C4'>{changes}</a:srgbClr>")).unwrap();
        // What PowerPoint shows for accent 1 of Office 2013: 40 % lighter, 25 % darker.
        assert_eq!(changed("<a:lumMod val='60000'/><a:lumOff val='40000'/>"), Color::hex(0x8FAADC));
        assert_eq!(changed("<a:lumMod val='75%'/>"), Color::hex(0x2F5597));
        assert_eq!(changed("<a:alpha val='50000'/>").a, 128);
        assert_eq!(changed("<a:alpha val='50000'/><a:alphaMod val='50000'/><a:alphaOff val='-5000'/>").a, 51);
        assert_eq!(changed("<a:tint val='0'/>"), Color::WHITE);
        assert_eq!(changed("<a:shade val='0'/>"), Color::BLACK);
        assert_eq!(changed("<a:tint val='100000'/><a:shade val='100000'/>"), Color::hex(0x4472C4));
        assert_eq!(changed("<a:inv/>").a, 255);
        let gray = changed("<a:gray/>");
        assert!(gray.r == gray.g && gray.g == gray.b);
        assert_eq!(changed("<a:red val='0'/><a:green val='0'/><a:blue val='0'/>"), Color::BLACK);
        assert_eq!(changed("<a:satMod val='1e9'/><a:hueOff val='1e30'/><a:huh/>").a, 255);
    }

    #[test]
    fn a_map_turns_text_and_background_around() {
        let tree = Tree::parse("<p:clrMap bg1='dk1' tx1='lt1' accent1='accent6' hlink='junk'/>");
        let map = ColorMap::new(tree.root().unwrap());
        let theme = Theme::default();
        let colors = Colors { theme: &theme, map: &map, placeholder: None };
        assert_eq!(colors.named("bg1"), Some(Color::BLACK));
        assert_eq!(colors.named("lt1"), Some(Color::WHITE));
        assert_eq!(colors.named("accent1"), Some(theme.color(Slot::Accent6)));
        assert_eq!(colors.named("hlink"), Some(theme.color(Slot::Link)));
        assert_eq!(colors.named("phClr"), None);
    }
}
