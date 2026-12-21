//! Colours, and what the file hides.

use uniview_brep::{QuickMap, QuickSet};

use crate::file::{Entity, File};
use crate::kind::Kind;

/// Red, green, blue and opacity.
pub type Color = [u8; 4];

#[derive(Default)]
pub struct Styles {
    colors: QuickMap<Entity, Color>,
    hidden: QuickSet<Entity>,
    /// Colours that hold only for one placement of a part. The key is how the
    /// file names the placement.
    placed: QuickMap<Entity, Color>,
    placed_hidden: QuickSet<Entity>,
}

/// What a style says about faces.
#[derive(Debug, Clone, Copy, Default)]
struct Look {
    color: Option<[u8; 3]>,
    transparency: Option<f64>,
}

impl Styles {
    pub fn new(file: &File) -> Self {
        let mut styles = Self::default();
        let mut looks = QuickMap::default();
        let mut overrides = Vec::new();
        for (entity, kind) in file.all() {
            match kind {
                Kind::StyledItem => {
                    let mut args = file.args(entity);
                    let (list, Some(item)) = (args.skip_many(1).list(), args.entity()) else { continue };
                    if let Some(color) = color_of(file, &list, &mut looks) {
                        styles.colors.entry(item).or_insert(color);
                    }
                }
                Kind::OverridingStyledItem | Kind::ContextStyledItem => overrides.push(entity),
                _ => {}
            }
        }
        for entity in overrides {
            let mut args = file.args(entity);
            let (list, Some(item)) = (args.skip_many(1).list(), args.entity()) else { continue };
            let Some(color) = color_of(file, &list, &mut looks) else { continue };
            let mut contexts = args.skip_many(1).list();
            contexts.extend(list.iter().filter(|s| file.kind(**s) == Kind::StyleByContext).filter_map(|s| file.args(*s).skip_many(1).entity()));
            let is_face = matches!(file.kind(item), Kind::AdvancedFace | Kind::FaceSurface);
            if contexts.is_empty() {
                styles.colors.insert(item, color);
            } else if !is_face {
                contexts.into_iter().for_each(|context| {
                    styles.placed.insert(context, color);
                });
            }
        }
        for (entity, kind) in file.all() {
            if kind == Kind::Invisibility {
                file.args(entity).list().into_iter().for_each(|item| styles.hide(file, item));
            }
        }
        styles
    }

    fn hide(&mut self, file: &File, entity: Entity) {
        match file.kind(entity) {
            Kind::StyledItem | Kind::OverridingStyledItem => self.hidden.extend(file.args(entity).skip_many(2).entity()),
            Kind::ContextStyledItem => self.placed_hidden.extend(file.args(entity).skip_many(4).list()),
            Kind::Layer => {
                for item in file.args(entity).skip_many(2).list() {
                    // A layer holds shapes or their styles, no other layers.
                    if file.kind(item) != Kind::Layer {
                        self.hide(file, item);
                    }
                }
            }
            _ => drop(self.hidden.insert(entity)),
        }
    }

    /// The colour the file gives an entity itself.
    pub fn color(&self, entity: Entity) -> Option<Color> {
        self.colors.get(&entity).copied()
    }

    pub fn is_hidden(&self, entity: Entity) -> bool {
        self.hidden.contains(&entity)
    }

    /// The colour of a placement that goes by any of these names.
    pub fn color_of_placement(&self, names: &[Entity]) -> Option<Color> {
        names.iter().find_map(|name| self.placed.get(name)).copied()
    }

    pub fn is_placement_hidden(&self, names: &[Entity]) -> bool {
        names.iter().any(|name| self.placed_hidden.contains(name) || self.hidden.contains(name))
    }
}

fn color_of(file: &File, styles: &[Entity], looks: &mut QuickMap<Entity, Look>) -> Option<Color> {
    let mut look = Look::default();
    for style in styles {
        let found = *looks.entry(*style).or_insert_with(|| {
            let mut look = Look::default();
            read(file, *style, &mut look, 0);
            look
        });
        look.color = look.color.or(found.color);
        look.transparency = look.transparency.or(found.transparency);
    }
    let [r, g, b] = look.color?;
    // Opacity 0 would stand for "no colour".
    let opacity = ((1.0 - look.transparency.unwrap_or(0.0)).clamp(0.0, 1.0) * 255.0).round().max(1.0) as u8;
    Some([r, g, b, opacity])
}

/// Follows a style to its colour. Styles of lines and points are not followed.
fn read(file: &File, entity: Entity, look: &mut Look, depth: usize) {
    if depth > 8 {
        return;
    }
    let mut args = file.args(entity);
    match file.kind(entity) {
        Kind::ColourRgb => {
            let mut channel = || args.number();
            let [_, r, g, b] = [channel(), channel(), channel(), channel()];
            if let (Some(r), Some(g), Some(b)) = (r, g, b) {
                look.color = look.color.or(Some([r, g, b].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)));
            }
        }
        Kind::DraughtingColour | Kind::PreDefinedColour => {
            look.color = look.color.or(args.text().and_then(|name| by_name(&name)));
        }
        Kind::Transparent => look.transparency = look.transparency.or(args.number()),
        Kind::StyleAssignment | Kind::StyleByContext => args.list().into_iter().for_each(|e| read(file, e, look, depth + 1)),
        Kind::StyleOfSide | Kind::FillArea => args.skip_many(1).list().into_iter().for_each(|e| read(file, e, look, depth + 1)),
        Kind::StyleUsage | Kind::FillAreaColour => {
            args.skip_many(1).list().into_iter().for_each(|e| read(file, e, look, depth + 1));
        }
        Kind::StyleFillArea => args.list().into_iter().for_each(|e| read(file, e, look, depth + 1)),
        Kind::StyleRendering | Kind::StyleRenderingMore => {
            args.skip();
            args.list().into_iter().for_each(|e| read(file, e, look, depth + 1));
            args.list().into_iter().for_each(|e| read(file, e, look, depth + 1));
        }
        _ => {}
    }
}

fn by_name(name: &str) -> Option<[u8; 3]> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        "red" => [255, 0, 0],
        "green" => [0, 255, 0],
        "blue" => [0, 0, 255],
        "yellow" => [255, 255, 0],
        "magenta" => [255, 0, 255],
        "cyan" => [0, 255, 255],
        _ => return None,
    })
}
