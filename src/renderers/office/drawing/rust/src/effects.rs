//! Shadows, glow, soft edges and reflections.

use uniview_opc::Node;

use crate::list::LayerEffect;
use crate::outline::EMU;
use crate::theme::{percent, Colors};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub list: Vec<LayerEffect>,
    /// The shadow stays where it is when the shape is turned.
    pub shadow_stays: bool,
}

impl Effects {
    /// From `a:effectLst`, or an element that has one, such as `a:effectStyle`.
    pub fn new(node: Node, colors: &Colors) -> Self {
        let list = if node.name() == "effectLst" { Some(node) } else { node.child("effectLst") };
        let mut found = Self::default();
        for effect in list.into_iter().flat_map(Node::children) {
            let length = |name| (effect.num(name).unwrap_or(0.0) / EMU).clamp(0.0, 2000.0) as f32;
            let share = |name, usual| percent(effect, name).unwrap_or(usual).clamp(-10.0, 10.0) as f32;
            let distance = length("dist");
            let (sin, cos) = (effect.num("dir").unwrap_or(0.0) / 60_000.0).to_radians().sin_cos();
            let (dx, dy) = (distance * cos as f32, distance * sin as f32);
            match (effect.name(), colors.inside(effect)) {
                ("outerShdw", Some(color)) => {
                    found.shadow_stays = !effect.flag("rotWithShape").unwrap_or(true);
                    let (scale_x, scale_y) = (share("sx", 1.0), share("sy", 1.0));
                    found.list.push(LayerEffect::Shadow { color, blur: length("blurRad"), dx, dy, scale_x, scale_y });
                }
                ("prstShdw", Some(color)) => {
                    found.list.push(LayerEffect::Shadow { color, blur: 0.0, dx, dy, scale_x: 1.0, scale_y: 1.0 });
                }
                ("innerShdw", Some(color)) => {
                    found.list.push(LayerEffect::InnerShadow { color, blur: length("blurRad"), dx, dy });
                }
                ("glow", Some(color)) => found.list.push(LayerEffect::Glow { color, radius: length("rad") }),
                ("softEdge", _) => found.list.push(LayerEffect::SoftEdge { radius: length("rad") }),
                ("reflection", _) => found.list.push(LayerEffect::Reflection {
                    from: share("stA", 1.0).clamp(0.0, 1.0),
                    to: share("endA", 0.0).clamp(0.0, 1.0),
                    distance,
                    length: share("endPos", 1.0).clamp(0.0, 1.0),
                    blur: length("blurRad"),
                }),
                _ => {}
            }
        }
        // What cannot be seen would cost a picture of its own.
        found.list.retain(|effect| match effect {
            LayerEffect::Shadow { color, .. } | LayerEffect::InnerShadow { color, .. } => color.a > 0,
            LayerEffect::Glow { color, radius } => color.a > 0 && *radius > 0.0,
            LayerEffect::SoftEdge { radius } => *radius > 0.0,
            LayerEffect::Reflection { from, length, .. } => *from > 0.0 && *length > 0.0,
        });
        found
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;
    use crate::theme::{ColorMap, Theme};
    use uniview_opc::Tree;

    #[test]
    fn reads_effects_that_can_be_seen() {
        let tree = Tree::parse(
            "<a:effectStyle><a:effectLst><a:outerShdw blurRad='95250' dist='19050' dir='5400000' rotWithShape='0'>\
             <a:srgbClr val='000000'><a:alpha val='50000'/></a:srgbClr></a:outerShdw>\
             <a:glow rad='0'><a:srgbClr val='FF0000'/></a:glow><a:innerShdw/><a:softEdge rad='9525'/>\
             <a:reflection stA='52000' endPos='35000' dist='9525'/></a:effectLst></a:effectStyle>",
        );
        let (theme, map) = (Theme::default(), ColorMap::default());
        let colors = Colors { theme: &theme, map: &map, placeholder: None };
        let effects = Effects::new(tree.root().unwrap(), &colors);
        assert!(effects.shadow_stays);
        assert_eq!(effects.list.len(), 3);
        let LayerEffect::Shadow { color, blur, dx, dy, .. } = effects.list[0] else { panic!() };
        assert_eq!((color, blur, dy), (Color { a: 128, ..Color::BLACK }, 10.0, 2.0));
        assert!(dx.abs() < 1e-6);
        assert_eq!(effects.list[1], LayerEffect::SoftEdge { radius: 1.0 });
        assert!(matches!(effects.list[2], LayerEffect::Reflection { to: 0.0, length: 0.35, .. }));
    }
}
