//! Names and colours, which are attributes of bodies and faces.

use std::collections::HashMap;

use crate::layout::Name;
use crate::nodes::{kind, Node, Nodes};

/// Colours and names by the number of the node that has them.
#[derive(Debug, Default)]
pub struct Looks {
    pub colors: HashMap<u32, [u8; 4]>,
    pub names: HashMap<u32, String>,
}

enum Class {
    Color,
    Opacity,
    Name,
}

impl Looks {
    pub fn read(nodes: &Nodes) -> Self {
        let mut looks = Self::default();
        let mut opacity = HashMap::new();
        let mut classes = HashMap::new();
        for attribute in nodes.of(kind::ATTRIBUTE) {
            let definition = attribute.link(Name::Definition);
            let class = classes.entry(definition).or_insert_with(|| class(nodes.get(definition)?));
            let (Some(class), owner) = (class, attribute.link(Name::Owner)) else { continue };
            let values = attribute.list(Name::Fields).iter().filter_map(|link| nodes.get(*link as u32));
            let mut filled = values.filter(|value| !value.list(value_of(value)).is_empty());
            let Some(value) = filled.next() else { continue };
            match class {
                Class::Color => {
                    if let Some([r, g, b]) = value.list(Name::Values).first_chunk() {
                        looks.colors.insert(owner, [share(*r), share(*g), share(*b), 255]);
                    }
                }
                Class::Opacity => drop(opacity.insert(owner, 255 - share(value.number(Name::Values)))),
                Class::Name => {
                    let name = text(&value);
                    if !name.is_empty() {
                        looks.names.insert(owner, name);
                    }
                }
            }
        }
        for (owner, opacity) in opacity {
            if let Some(color) = looks.colors.get_mut(&owner) {
                color[3] = opacity;
            }
        }
        looks
    }
}

fn value_of(_: &Node) -> Name {
    Name::Values
}

/// From 0 to 1 as a byte.
fn share(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The first number in each attribute of a kind, by the node that has it.
pub fn numbers(nodes: &Nodes, kind: &str) -> HashMap<u32, u32> {
    let is_wanted = |definition: &Node| identifier(definition).is_some_and(|name| name == kind);
    let wanted: Vec<u32> = nodes.of(kind::DEFINITION).filter(is_wanted).map(|definition| definition.index).collect();
    let attributes = nodes.of(kind::ATTRIBUTE).filter(|attribute| wanted.contains(&attribute.link(Name::Definition)));
    let number = |attribute: Node| {
        let value = nodes.get(*attribute.list(Name::Fields).first()? as u32).filter(|value| value.kind() == kind::INTEGERS)?;
        Some((attribute.link(Name::Owner), *value.list(Name::Values).first()? as u32))
    };
    attributes.filter_map(number).collect()
}

fn identifier(definition: &Node) -> Option<String> {
    Some(definition.follow(Name::Identifier)?.list(Name::Text).iter().map(|c| char::from(*c as u8)).collect())
}

/// What an attribute of this definition says, if the viewer shows that.
fn class(definition: Node) -> Option<Class> {
    Some(match identifier(&definition)?.as_str() {
        "SDL/TYSA_COLOUR" | "SDL/TYSA_COLOUR_2" => Class::Color,
        "SDL/TYSA_TRANSLUCENCY" | "SDL/TYSA_TRANSLUCENCY_2" => Class::Opacity,
        "SDL/TYSA_NAME" | "SDL/TYSA_UNAME" => Class::Name,
        _ => return None,
    })
}

fn text(value: &Node) -> String {
    let letters = value.list(Name::Values);
    let text = if value.kind() == kind::WIDE_LETTERS {
        String::from_utf16_lossy(&letters.iter().map(|c| *c as i32 as u16).collect::<Vec<_>>())
    } else {
        String::from_utf8_lossy(&letters.iter().map(|c| *c as u8).collect::<Vec<_>>()).into_owned()
    };
    text.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_owned()
}
