//! Fills, lines and shadows of old shapes.

use super::{Found, Props};
use crate::color::Color;
use crate::data::Data;
use crate::effects::Effects;
use crate::fill::{Fill, Gradient, GradientShape, PictureFill, Spread};
use crate::geometry::{point, Rect};
use crate::line::{preset_dashes, Arrow, ArrowKind, Compound, LineStyle};
use crate::list::LayerEffect;
use crate::media::{PictureInfo, PictureKind};
use crate::outline::EMU;
use crate::paint::{Cap, GradientStop, Join};

/// What the document says about colours and pictures.
pub trait Palette {
    /// A colour of the scheme of the page.
    fn scheme(&self, index: u8) -> Color;
    fn picture(&self, number: u32) -> Option<Found>;
}

/// Colours that stand for another one of the same shape are followed this far.
const MOST_STEPS: u8 = 4;

/// Looks up the colours and pictures of one shape.
#[derive(Clone, Copy)]
pub struct Looker<'s, 'a> {
    pub props: &'s Props<'a>,
    pub palette: &'s dyn Palette,
}

impl Looker<'_, '_> {
    fn color(&self, value: u32, steps: u8) -> Color {
        let [red, green, blue, kind] = value.to_le_bytes();
        if kind & 0x08 != 0 {
            return self.palette.scheme(red);
        }
        if kind & 0x10 == 0 {
            return Color::rgb(red, green, blue);
        }
        let other = |id, usual| match self.props.get(id) {
            Some(value) if steps > 0 => self.color(value, steps - 1),
            _ => usual,
        };
        let (fill, line) = ((0x181, Color::WHITE), (0x1C0, Color::BLACK));
        let base = match red {
            0xF0 | 0xF7 => other(fill.0, fill.1),
            0xF1 | 0xF2 => other(line.0, line.1),
            0xF3 => other(0x201, Color::rgb(128, 128, 128)),
            0xF5 => other(0x183, Color::WHITE),
            0xF6 => other(0x1C2, Color::WHITE),
            _ => return system(red),
        };
        let share = f32::from(blue) / 255.0;
        let each = |change: fn(u8, u8) -> u8| Color::rgb(change(base.r, blue), change(base.g, blue), change(base.b, blue));
        let changed = match green & 0xF {
            1 => Color::BLACK.mix(base, share),
            2 => Color::WHITE.mix(base, share),
            3 => each(u8::saturating_add),
            4 => each(u8::saturating_sub),
            5 => each(|own, level| level.saturating_sub(own)),
            6 if base.luminance() < share => Color::BLACK,
            6 => Color::WHITE,
            _ => base,
        };
        if green & 0x20 != 0 {
            return Color::rgb(255 - changed.r, 255 - changed.g, 255 - changed.b);
        }
        changed
    }

    /// The colour in one property, with the opacity in another.
    fn colored(&self, id: u16, opacity: u16, usual: Color) -> Color {
        let color = self.props.get(id).map_or(usual, |value| self.color(value, MOST_STEPS));
        color.faded(self.props.fixed(opacity).unwrap_or(1.0))
    }

    /// `None` if the fill is the one of the page.
    pub fn fill(&self) -> Option<Fill> {
        let props = self.props;
        if !props.flag(0x1BF, 0x10).unwrap_or(true) {
            return Some(Fill::None);
        }
        let front = self.colored(0x181, 0x182, Color::WHITE);
        let picture = || props.get(0x186).and_then(|number| self.palette.picture(number));
        Some(match props.get(0x180).unwrap_or(0) {
            1 => {
                let back = self.colored(0x183, 0x184, Color::WHITE);
                match picture().and_then(|found| found.rows) {
                    Some(rows) => Fill::Pattern { rows, front, back },
                    None => Fill::Solid(front.mix(back, 0.5)),
                }
            }
            kind @ (2 | 3) => picture().map_or(Fill::Solid(front), |Found { number, info, .. }| {
                let spread = if kind == 2 && info.width > 0 && info.height > 0 {
                    let (width, height) = (info.width as f32 / info.density, info.height as f32 / info.density);
                    Spread::Tile { width, height, dx: 0.0, dy: 0.0, anchor: point(0.0, 0.0) }
                } else {
                    Spread::Stretch([0.0; 4])
                };
                Fill::Picture(PictureFill {
                    picture: number,
                    part: Rect::new(0.0, 0.0, 1.0, 1.0),
                    spread,
                    opacity: props.fixed(0x182).unwrap_or(1.0).clamp(0.0, 1.0),
                    effects: Vec::new(),
                    metafile: is_metafile(&info),
                })
            }),
            4..=8 => Fill::Gradient(self.gradient(front)),
            9 => return None,
            _ => Fill::Solid(front),
        })
    }

    fn gradient(&self, front: Color) -> Gradient {
        let props = self.props;
        let back = self.colored(0x183, 0x184, Color::WHITE);
        let focus = props.int(0x18C).unwrap_or(0).clamp(-100, 100) as f32 / 100.0;
        let listed = props.items(0x197);
        let mut stops: Vec<GradientStop> = if listed.len() > 1 {
            let stop = |item: &Data| GradientStop {
                offset: (item.i32(4) as f32 / 65536.0).clamp(0.0, 1.0),
                color: self.color(item.u32(0), MOST_STEPS),
            };
            listed.iter().take(256).map(stop).collect()
        } else {
            vec![GradientStop { offset: 0.0, color: front }, GradientStop { offset: 1.0, color: back }]
        };
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        let kind = props.get(0x180);
        let shape = if matches!(kind, Some(5 | 6 | 8)) {
            let side = |id| props.fixed(id).unwrap_or(0.0).clamp(0.0, 1.0);
            let (left, top) = (side(0x18D), side(0x18E));
            let (right, bottom) = (side(0x18F).max(left), side(0x190).max(top));
            // The list starts at the edge, new files start in the middle.
            reverse(&mut stops);
            GradientShape::Box { focus: Rect::new(left, top, right - left, bottom - top) }
        } else {
            // The last colour is at the focus, and it fades back from there.
            fold(&mut stops, focus);
            GradientShape::Linear { angle: 90.0 - props.fixed(0x18B).unwrap_or(0.0), scaled: false }
        };
        Gradient { stops, shape, turns: true }
    }

    pub fn line(&self) -> Option<LineStyle> {
        let props = self.props;
        if !props.flag(0x1FF, 0x08).unwrap_or(true) {
            return None;
        }
        let cap = match props.get(0x1D7) {
            Some(0) => Cap::Round,
            Some(1) => Cap::Square,
            _ => Cap::Flat,
        };
        let dashes = match props.get(0x1CE).unwrap_or(0) {
            1 => preset_dashes("sysDash", cap),
            2 => preset_dashes("sysDot", cap),
            3 => preset_dashes("sysDashDot", cap),
            4 => preset_dashes("sysDashDotDot", cap),
            5 => preset_dashes("dot", cap),
            6 => preset_dashes("dash", cap),
            7 => preset_dashes("lgDash", cap),
            8 => preset_dashes("dashDot", cap),
            9 => preset_dashes("lgDashDot", cap),
            10 => preset_dashes("lgDashDotDot", cap),
            _ => Vec::new(),
        };
        let arrow = |kind, width, length| {
            let kind = match props.get(kind)? {
                1 => ArrowKind::Triangle,
                2 => ArrowKind::Stealth,
                3 => ArrowKind::Diamond,
                4 => ArrowKind::Oval,
                5 => ArrowKind::Open,
                _ => return None,
            };
            let size = |id| props.get(id).unwrap_or(1).min(2) as u8;
            Some(Arrow { kind, width: size(width), length: size(length) })
        };
        Some(LineStyle {
            fill: Fill::Solid(self.colored(0x1C0, 0x1C1, Color::BLACK)),
            width: (f64::from(props.int(0x1CB).unwrap_or(9525)) / EMU).clamp(0.0, 2112.0) as f32,
            cap,
            join: match props.get(0x1D6) {
                Some(0) => Join::Bevel,
                Some(1) => Join::Miter,
                _ => Join::Round,
            },
            dashes,
            compound: match props.get(0x1CD) {
                Some(1..=3) => Compound::Double,
                Some(4) => Compound::Triple,
                _ => Compound::Single,
            },
            head: arrow(0x1D0, 0x1D2, 0x1D3),
            tail: arrow(0x1D1, 0x1D4, 0x1D5),
        })
    }

    pub fn effects(&self) -> Effects {
        let props = self.props;
        if !props.flag(0x23F, 0x02).unwrap_or(false) {
            return Effects::default();
        }
        let length = |id, usual| (f64::from(props.int(id).unwrap_or(usual)) / EMU).clamp(-2000.0, 2000.0) as f32;
        let shadow = LayerEffect::Shadow {
            color: self.colored(0x201, 0x204, Color::rgb(128, 128, 128)),
            blur: length(0x21C, 0).max(0.0),
            dx: length(0x205, 25400),
            dy: length(0x206, 25400),
            scale_x: 1.0,
            scale_y: 1.0,
        };
        Effects { list: vec![shadow], shadow_stays: true }
    }
}

pub fn is_metafile(info: &PictureInfo) -> bool {
    matches!(info.kind, PictureKind::Emf | PictureKind::Wmf)
}

fn reverse(stops: &mut [GradientStop]) {
    stops.reverse();
    stops.iter_mut().for_each(|stop| stop.offset = 1.0 - stop.offset);
}

/// A gradient that reaches its last colour at `focus` and goes back. Negative:
/// the same with the first and the last colour changed.
fn fold(stops: &mut Vec<GradientStop>, focus: f32) {
    if focus < 0.0 {
        reverse(stops);
    }
    let focus = focus.abs();
    let there = stops.iter().map(|stop| GradientStop { offset: stop.offset * focus, ..*stop });
    let back = stops.iter().rev().map(|stop| GradientStop { offset: 1.0 - stop.offset * (1.0 - focus), ..*stop });
    *stops = match focus {
        0.0 => back.collect(),
        1.0 => there.collect(),
        _ => there.chain(back.skip(1)).collect(),
    };
}

/// The colours that Windows has for its own things, as they usually are.
fn system(index: u8) -> Color {
    Color::hex(match index {
        0 | 5 | 9 | 14 | 20 => 0xFFFFFF,
        1 | 6 | 7 | 8 | 18 | 23 => 0x000000,
        2 | 13 => 0x0A246A,
        3 | 16 | 17 => 0x808080,
        24 => 0xFFFFE1,
        _ => 0xD4D0C8,
    })
}
