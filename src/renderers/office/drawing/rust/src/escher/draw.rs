//! Paints old shapes: places them, and gives their looks to the code that
//! paints new ones.

use std::rc::Rc;

use uniview_text::Fonts;

use super::looks::{is_metafile, Looker};
use super::{geometry, presets, Found, Palette, Props, Shape};
use crate::color::Color;
use crate::fill::{Fill, PictureFill, Spread};
use crate::geometry::Rect;
use crate::line::LineStyle;
use crate::list::{List, Rule};
use crate::media::PictureSource;
use crate::paint::PictureEffect;
use crate::shape::{draw_picture, text_place, Group, Looks, Placing};
use crate::text::{body_bounds, draw_body, Anchor, CharStyle, Direction, TextAlign, TextBody, Warp};

/// What the program that wrote the shapes says about them.
pub trait Host<'a>: Palette {
    /// Where a shape that is not in a group is on the page.
    fn anchor(&self, shape: &Shape<'a>) -> Option<Rect>;
    /// The properties that a shape takes from elsewhere.
    fn inherited(&self, shape: &Shape<'a>) -> Props<'a>;
    /// Its text. Margins and the like are set from the properties of the shape.
    fn text(&self, shape: &Shape<'a>) -> Option<TextBody>;
    fn link(&self, shape: &Shape<'a>) -> Option<Rc<str>>;
    fn is_shown(&self, shape: &Shape<'a>) -> bool;
    /// The fill of the page, and its size.
    fn page(&self) -> (Fill, Rect);
}

/// Paint shapes in their order.
pub fn draw<'a>(list: &mut List, fonts: &mut Fonts, shapes: &[Shape<'a>], host: &dyn Host<'a>, from: PictureSource) {
    Painter { fonts, host, from }.shapes(list, shapes, &Group::default(), false);
}

/// The fill of a page from the shape that stands for its background.
pub fn page_fill(background: &Shape, palette: &dyn Palette) -> Option<Fill> {
    Looker { props: &background.props, palette }.fill()
}

struct Painter<'h, 'a> {
    fonts: &'h mut Fonts,
    host: &'h dyn Host<'a>,
    from: PictureSource<'h>,
}

impl<'a> Painter<'_, 'a> {
    fn shapes(&mut self, list: &mut List, shapes: &[Shape<'a>], group: &Group, inside: bool) {
        for shape in shapes.iter().filter(|shape| !shape.has(0x08) && self.host.is_shown(shape)) {
            let props = shape.props.over(&self.host.inherited(shape));
            let hidden = props.flag(0x3BF, 0x02).unwrap_or(false);
            let rect = if inside { shape.child_anchor } else { self.host.anchor(shape) };
            let Some(rect) = rect.filter(|_| !hidden) else { continue };
            let place = placing(rect, &props, shape);
            match shape.inner.filter(|_| shape.is_group()) {
                Some(inner) => {
                    let inner = if inner.width > 0.0 || inner.height > 0.0 { inner } else { rect };
                    self.shapes(list, &shape.children, &group.around(place, inner, None), true);
                }
                None => self.shape(list, shape, &props, &group.place(place)),
            }
        }
    }

    fn shape(&mut self, list: &mut List, shape: &Shape<'a>, props: &Props<'a>, place: &Placing) {
        let (width, height) = (place.rect.width, place.rect.height);
        let bounds = Rect::new(0.0, 0.0, width, height);
        let outline = geometry::outline(shape.kind, props, width, height);
        let looker = Looker { props, palette: self.host };
        let picture = props.get(0x104).and_then(|number| self.host.picture(number));
        let word_art = presets::is_word_art(shape.kind) && props.data(0xC0).is_some();
        // Pictures have a fill or a line only if they say so themselves.
        let plain = picture.is_some() && shape.kind == 75;
        let says = |id, bit| !plain || shape.props.flag(id, bit).is_some();
        let mut looks = Looks {
            fill: if says(0x1BF, 0x10) { looker.fill().unwrap_or_else(|| self.host.page().0) } else { Fill::None },
            line: if says(0x1FF, 0x08) { looker.line() } else { None },
            effects: looker.effects(),
        };
        let body = if word_art {
            let body = word_art_body(shape.kind, props, &looks);
            (looks.fill, looks.line) = (Fill::None, None);
            Some(body)
        } else {
            self.host.text(shape).map(|body| boxed(body, props))
        };
        let body = body.filter(|body| !body.is_empty());
        let only_text = body.is_some() && picture.is_none() && looks.fill.is_none() && looks.line.is_none();
        if !only_text {
            looks.around(list, place, bounds, |list| match &picture {
                Some(found) => {
                    let picture = picture_fill(found, props);
                    for part in &outline.parts {
                        looks.fill.draw(list, &part.path, bounds, Rule::EvenOdd);
                        draw_picture(list, &picture, &part.path, bounds, self.from);
                        if let Some(line) = &looks.line {
                            line.draw(list, &part.path, bounds);
                        }
                    }
                }
                None => looks.draw(list, &outline, bounds, self.from),
            });
        }
        if let Some(body) = body {
            let (rect, matrix) = text_place(place, if word_art { bounds } else { outline.text }, false);
            // A shadow falls from the text if there is nothing else.
            let shadow = only_text && !looks.effects.is_empty();
            if shadow {
                let covered = matrix.apply_rect(body_bounds(&body, self.fonts, rect));
                list.layer(covered.grown(8.0), 1.0, &looks.effects.list);
            }
            list.scope(|list| {
                list.transform(matrix);
                draw_body(&body, list, self.fonts, rect);
            });
            if shadow {
                list.end_layer();
            }
        }
        if let Some(address) = self.host.link(shape) {
            list.scope(|list| {
                list.transform(place.matrix());
                list.link(bounds, &address);
            });
        }
    }
}

/// Shapes that lie on their side are written with width and height changed.
fn placing(rect: Rect, props: &Props, shape: &Shape) -> Placing {
    let turn = props.fixed(0x04).unwrap_or(0.0).rem_euclid(360.0);
    let on_side = (45.0..135.0).contains(&turn.rem_euclid(180.0));
    let rect = Rect { width: rect.width.max(0.0), height: rect.height.max(0.0), ..rect };
    let rect = if on_side {
        let middle = rect.center();
        Rect::new(middle.x - rect.height / 2.0, middle.y - rect.width / 2.0, rect.height, rect.width)
    } else {
        rect
    };
    Placing { rect, turn, flip_x: shape.has(0x40), flip_y: shape.has(0x80) }
}

/// Margins, direction and place of a text in its shape.
fn boxed(mut body: TextBody, props: &Props) -> TextBody {
    let margin = |id, usual: i32| (f64::from(props.int(id).unwrap_or(usual)) / crate::EMU).clamp(0.0, 1e4) as f32;
    body.insets = [margin(0x81, 91440), margin(0x82, 45720), margin(0x83, 91440), margin(0x84, 45720)];
    let anchor = props.get(0x87).unwrap_or(0);
    body.anchor = match anchor {
        1 | 4 => Anchor::Middle,
        2 | 5 | 7 | 9 => Anchor::Bottom,
        _ => Anchor::Top,
    };
    body.centered = matches!(anchor, 3 | 4 | 5 | 8 | 9);
    body.wrap = props.get(0x85) != Some(2);
    body.direction = match props.get(0x88) {
        Some(1) => Direction::EastAsian,
        Some(2) => Direction::Up,
        Some(3 | 5) => Direction::Down,
        _ => Direction::Across,
    };
    body.rotation = props.get(0x89).map_or(0.0, |quarters| (quarters & 3) as f32 * 90.0);
    body
}

fn picture_fill(found: &Found, props: &Props) -> PictureFill {
    let crop = |id| props.fixed(id).unwrap_or(0.0).clamp(-10.0, 10.0);
    let [top, bottom, left, right] = [0x100, 0x101, 0x102, 0x103].map(crop);
    let part = Rect::new(left, top, 1.0 - left - right, 1.0 - top - bottom);
    let mut effects = Vec::new();
    if let Some(hole) = props.get(0x107).filter(|color| color >> 24 == 0) {
        let [red, green, blue, _] = hole.to_le_bytes();
        effects.push(PictureEffect::Replace(Color::rgb(red, green, blue), Color::CLEAR));
    }
    let brightness = (props.int(0x109).unwrap_or(0) as f32 / 32768.0).clamp(-1.0, 1.0);
    // 1 leaves it as it is; from there it goes to 0, or far up.
    let contrast = props.fixed(0x108).unwrap_or(1.0).max(0.0);
    let contrast = if contrast <= 1.0 { contrast - 1.0 } else { 1.0 - 1.0 / contrast };
    if brightness != 0.0 || contrast != 0.0 {
        effects.push(PictureEffect::Brightness(brightness, contrast));
    }
    if props.flag(0x13F, 0x04).unwrap_or(false) {
        effects.push(PictureEffect::Gray);
    }
    if props.flag(0x13F, 0x02).unwrap_or(false) {
        effects.push(PictureEffect::BlackWhite(0.5));
    }
    PictureFill {
        picture: found.number,
        part: if part.is_empty() { Rect::new(0.0, 0.0, 1.0, 1.0) } else { part },
        spread: Spread::Stretch([0.0; 4]),
        opacity: 1.0,
        effects,
        metafile: is_metafile(&found.info),
    }
}

/// Text that fills its shape, in the fill and the line of the shape.
fn word_art_body(kind: u16, props: &Props, looks: &Looks) -> TextBody {
    let text = props.text(0xC0).unwrap_or_default().replace('\r', "\n").replace('\u{b}', "\n");
    let yes = |bit| props.flag(0xFF, bit).unwrap_or(false);
    let style = CharStyle {
        latin: props.text(0xC5).filter(|name| !name.is_empty()).unwrap_or_else(|| "Arial".into()).into(),
        size: props.fixed(0xC3).unwrap_or(36.0).clamp(1.0, 4000.0),
        bold: yes(0x20),
        italic: yes(0x10),
        fill: looks.fill.clone(),
        outline: looks.line.clone().map(Rc::<LineStyle>::new),
        ..CharStyle::default()
    };
    let mut body = TextBody::plain(text.trim_end(), Rc::new(style), TextAlign::Center);
    body.warp = Some(match kind {
        144 => Warp::Arc { start: 180.0, sweep: 180.0 },
        145 => Warp::Arc { start: 180.0, sweep: -180.0 },
        146 => Warp::Arc { start: 180.0, sweep: 360.0 },
        _ => Warp::Fill,
    });
    body
}
