//! Draws one slide: background, the shapes of master and layout, its own.

use std::cell::Cell;
use std::rc::Rc;

use uniview_drawing::list::Rule;
use uniview_drawing::shape::{draw_picture, Drawer};
use uniview_drawing::text::{Host, Look};
use uniview_drawing::theme::StyleList;
use uniview_drawing::{Color, ColorMap, Colors, Fill, List, PartLinks, Path, Rect, TextLevels, Theme};
use uniview_opc::{Node, Relationships};
use uniview_text::Fonts;

use super::inherit::Family;
use super::{Part, Pptx};

/// Answers for the slide being drawn.
struct SlideHost<'a> {
    deck: &'a Pptx,
    index: usize,
    /// The text asked for the number: it cannot be used for another slide.
    asked: Cell<bool>,
}

impl Host for SlideHost<'_> {
    fn page_of(&self, part: &str) -> Option<u32> {
        self.deck.numbers.get(part).copied()
    }

    fn jump(&self, action: &str) -> Option<u32> {
        self.asked.set(true);
        let last = self.deck.slides.len() - 1;
        let page = match action {
            "firstslide" => 0,
            "lastslide" => last,
            "nextslide" => (self.index + 1).min(last),
            "previousslide" => self.index.saturating_sub(1),
            _ => return None,
        };
        Some(page as u32)
    }

    fn field(&self, kind: &str) -> Option<String> {
        if kind != "slidenum" {
            return None;
        }
        self.asked.set(true);
        Some(self.deck.first_number.saturating_add(self.index as i64).to_string())
    }
}

/// The colour map that a layout or a slide has of its own.
fn own_map(part: &Part) -> Option<ColorMap> {
    part.tree.root()?.at("clrMapOvr/overrideClrMapping").map(ColorMap::new)
}

fn shows_master(part: &Part) -> bool {
    part.tree.root().and_then(|root| root.flag("showMasterSp")).unwrap_or(true)
}

fn look_around<'a>(deck: &'a Pptx, colors: Colors<'a>, host: &'a SlideHost<'a>, theme_rels: &'a Relationships, part: &'a Part) -> Look<'a> {
    let links = |rels| PartLinks { package: &deck.package, rels, media: &deck.media };
    Look { colors, links: links(&part.rels), theme_links: links(theme_rels), host }
}

pub fn draw(deck: &Pptx, slide: &Part, index: usize, fonts: &mut Fonts) -> List {
    let layout = slide.related("slideLayout").and_then(|name| deck.shared(name));
    let layout = layout.as_deref();
    let master = layout.and_then(|layout| layout.related("slideMaster")).and_then(|name| deck.shared(name));
    let master = master.as_deref();
    let theme = deck.theme(master);
    let (theme, theme_rels): (&Theme, &Relationships) = (&theme.0, &theme.1);
    let map = own_map(slide).or_else(|| own_map(layout?)).or_else(|| {
        master?.tree.root()?.child("clrMap").map(ColorMap::new)
    });
    let map = map.unwrap_or_default();
    let colors = Colors { theme, map: &map, placeholder: None };
    let host = SlideHost { deck, index, asked: Cell::new(false) };
    let look = |part| look_around(deck, colors, &host, theme_rels, part);
    let page = Rect::new(0.0, 0.0, deck.width, deck.height);

    let styles = master.and_then(|master| Some((master.tree.root()?.child("txStyles")?, look(master))));
    let default = deck.presentation.tree.root().and_then(|root| root.child("defaultTextStyle"));
    let levels = |name: &str| {
        let text = colors.named("tx1").unwrap_or(Color::BLACK);
        let mut levels = TextLevels::plain(&theme.minor.latin, 18.0, text);
        if let Some((styles, look)) = &styles {
            if let Some(style) = styles.child(name) {
                levels.apply(style, look);
            }
        }
        if let (Some(default), "otherStyle") = (default, name) {
            levels.apply(default, &look(&deck.presentation));
        }
        Rc::new(levels)
    };
    let family = Family {
        layout: layout.and_then(|part| Some((part.shapes()?, look(part)))),
        master: master.and_then(|part| Some((part.shapes()?, look(part)))),
        title: levels("titleStyle"),
        body: levels("bodyStyle"),
        other: levels("otherStyle"),
    };

    let mut list = List::new();
    let sources = [Some(slide), layout, master];
    let background = sources.iter().flatten().find_map(|part| Some((background(part, &look(part))?, *part)));
    list.fill_rect(page, Color::WHITE);
    if let Some((fill, part)) = &background {
        paint_background(&mut list, fill, page, &look(part));
    }
    let background = background.as_ref().map(|(fill, _)| (fill, page));

    let inherit = |shape| family.inherit(shape);
    let mut draw_shapes = |list: &mut List, (shapes, look), placeholders: bool| {
        let Some(shapes) = shapes else { return };
        let mut drawer = Drawer {
            look,
            fonts: &mut *fonts,
            levels: family.other.clone(),
            inherit: &inherit,
            placeholders,
            table_styles: deck.table_styles.as_ref(),
            background,
        };
        drawer.draw(list, shapes);
    };
    if let Some(layout) = layout.filter(|_| shows_master(slide)) {
        // The same for all slides with this layout, unless they change its colours.
        let known = own_map(slide).is_none().then(|| deck.backdrops.borrow().get(&layout.name).cloned()).flatten();
        let backdrop = known.unwrap_or_else(|| {
            let mut backdrop = List::new();
            host.asked.set(false);
            if let Some(master) = master.filter(|_| shows_master(layout)) {
                draw_shapes(&mut backdrop, (master.shapes(), look(master)), false);
            }
            draw_shapes(&mut backdrop, (layout.shapes(), look(layout)), false);
            let backdrop = Rc::new(backdrop);
            if own_map(slide).is_none() && !host.asked.get() {
                deck.backdrops.borrow_mut().insert(layout.name.clone(), backdrop.clone());
            }
            backdrop
        });
        list.append(&backdrop);
    }
    draw_shapes(&mut list, (slide.shapes(), look(slide)), true);
    list
}

/// The fill of `p:bg`. `None` if the part leaves it to the next one.
fn background(part: &Part, look: &Look) -> Option<Fill> {
    let node = part.tree.root()?.at("cSld/bg")?;
    if let Some(own) = node.child("bgPr") {
        return Fill::inside(own, &look.colors, &look.links);
    }
    let reference: Node = node.child("bgRef")?;
    let colors = look.colors.with_placeholder(look.colors.inside(reference));
    let index = reference.int("idx")?;
    match look.colors.theme.style(StyleList::Background, index) {
        Some(style) => Some(Fill::new(style, &colors, &look.theme_links)),
        None => colors.placeholder.map(Fill::Solid),
    }
}

fn paint_background(list: &mut List, fill: &Fill, page: Rect, look: &Look) {
    match fill {
        Fill::Solid(color) => list.fill_rect(page, *color),
        Fill::Picture(picture) => draw_picture(list, picture, &Path::rect(page), page, &look.links),
        fill => fill.draw(list, &Path::rect(page), page, Rule::NonZero),
    }
}
