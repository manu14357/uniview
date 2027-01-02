//! The components of an assembly: the stream `COMPINSTANCETREE`, which lists
//! files, models (a file in one of its configurations) with the components in
//! them, and the configurations of the assembly itself.

use std::borrow::Cow;
use std::collections::HashMap;

use uniview_model::{Placement, IDENTITY};

const METRE: f64 = 1000.0;
/// Assemblies in assemblies in assemblies.
const DEEPEST: usize = 64;
/// A few components can stand for a great many when they are used in turn.
const MOST_COMPONENTS: usize = 200_000;

/// One part or assembly in the assembly, after the one it is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub parent: Option<usize>,
    /// Its name with the number of this use, such as `Bolt-2`.
    pub name: String,
    /// The same of all it is in and itself, with `/` in between.
    pub path: String,
    /// The path of its file on the computer it was saved on.
    pub file: String,
    pub configuration: String,
    /// In what it is in, in millimetres.
    pub placement: Placement,
    pub is_visible: bool,
    /// Whether it has components itself.
    pub is_group: bool,
}

pub struct Tree {
    /// What the assembly is called.
    pub name: String,
    pub components: Vec<Component>,
    /// The paths of those that are not loaded.
    pub suppressed: Vec<String>,
}

struct Use<'a> {
    name: Cow<'a, str>,
    number: &'a str,
    configuration: Cow<'a, str>,
    model: &'a str,
    placement: Placement,
    is_visible: bool,
    is_suppressed: bool,
}

#[derive(Default)]
struct Model<'a> {
    file: &'a str,
    uses: Vec<Use<'a>>,
}

/// The components of the configuration the assembly was saved in. Those that
/// are suppressed there are left out. `None` when the list cannot be read.
pub fn read(text: &[u8]) -> Option<Tree> {
    let text = std::str::from_utf8(text).ok()?;
    let mut files = HashMap::new();
    let mut models: HashMap<&str, Model> = HashMap::new();
    let mut open = "";
    let (mut first, mut current) = (None, None);
    for tag in Tags(text) {
        match tag.name {
            "swFile" => {
                files.insert(tag.get("id")?, decode(tag.get("swPath").unwrap_or_default()));
            }
            "swModel" => {
                open = tag.get("id")?;
                let file = tag.get("swFileRef").unwrap_or_default();
                models.insert(open, Model { file, uses: Vec::new() });
            }
            "swReference" => {
                let get = |key| tag.get(key).unwrap_or_default();
                models.get_mut(open)?.uses.push(Use {
                    name: decode(get("swName")),
                    number: get("swReferenceNumber"),
                    configuration: decode(get("swConfigurationName")),
                    model: get("swModelRef"),
                    placement: placement(get("swTransform")),
                    is_visible: get("swHidden") != "YES",
                    is_suppressed: get("swSuppressed") == "YES",
                });
            }
            "swConfiguration" => {
                let model = Some((tag.get("swModelRef")?, tag.get("swReference")));
                first = first.or(model);
                if tag.get("swMostRecentConfiguration") == Some("YES") {
                    current = model;
                }
            }
            _ => {}
        }
    }
    let (model, name) = current.or(first)?;
    let mut tree = Tree { name: decode(name.unwrap_or_default()).into_owned(), components: Vec::new(), suppressed: Vec::new() };
    add(&mut tree, &models, &files, model, None, 0);
    Some(tree)
}

fn add(tree: &mut Tree, models: &HashMap<&str, Model>, files: &HashMap<&str, Cow<str>>, model: &str, parent: Option<usize>, depth: usize) {
    let Some(model) = models.get(model).filter(|_| depth < DEEPEST) else { return };
    for one in &model.uses {
        let to = &mut tree.components;
        if to.len() + tree.suppressed.len() >= MOST_COMPONENTS {
            return;
        }
        let name = format!("{}-{}", one.name, one.number);
        let path = match parent {
            Some(parent) => format!("{}/{name}", to[parent].path),
            None => name.clone(),
        };
        if one.is_suppressed {
            tree.suppressed.push(path);
            continue;
        }
        let file = models.get(one.model).and_then(|model| files.get(model.file)).map(Cow::to_string).unwrap_or_default();
        let index = to.len();
        to.push(Component {
            parent,
            name,
            path,
            file,
            configuration: one.configuration.to_string(),
            placement: one.placement,
            is_visible: one.is_visible,
            is_group: false,
        });
        add(tree, models, files, one.model, Some(index), depth + 1);
        tree.components[index].is_group = tree.components.len() > index + 1;
    }
}

/// The 16 numbers of a transform: the images of the axes, and the place in
/// metres.
fn placement(text: &str) -> Placement {
    let mut values = [0.0; 16];
    let mut numbers = text.split(' ').map(str::parse::<f64>);
    for value in &mut values {
        match numbers.next() {
            Some(Ok(number)) if number.is_finite() => *value = number,
            _ => return IDENTITY,
        }
    }
    let row = |i: usize| [values[i], values[4 + i], values[8 + i], values[12 + i] * METRE];
    [row(0), row(1), row(2)]
}

struct Tag<'a> {
    name: &'a str,
    attributes: &'a str,
}

impl<'a> Tag<'a> {
    fn get(&self, key: &str) -> Option<&'a str> {
        let mut rest = self.attributes;
        loop {
            let (name, after) = rest.split_once("=\"")?;
            let (value, after) = after.split_once('"')?;
            if name.trim_start() == key {
                return Some(value);
            }
            rest = after;
        }
    }
}

/// The tags that open an element.
struct Tags<'a>(&'a str);

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    fn next(&mut self) -> Option<Tag<'a>> {
        loop {
            let (_, rest) = self.0.split_once('<')?;
            // A value can have this character in it.
            let mut is_value = false;
            let end = rest.bytes().position(|byte| {
                is_value ^= byte == b'"';
                byte == b'>' && !is_value
            })?;
            let tag = &rest[..end];
            self.0 = &rest[end..];
            if !tag.starts_with(['/', '?', '!']) {
                let (name, attributes) = tag.split_once(' ').unwrap_or((tag, ""));
                return Some(Tag { name, attributes });
            }
        }
    }
}

/// Puts characters in for the names that XML has for them.
fn decode(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        decoded.push_str(before);
        let known = after.split_once(';').and_then(|(name, after)| {
            let character = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let number = number.strip_prefix('x').map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                    char::from_u32(number?)?
                }
            };
            Some((character, after))
        });
        match known {
            Some((character, after)) => {
                decoded.push(character);
                rest = after;
            }
            None => {
                decoded.push('&');
                rest = after;
            }
        }
    }
    decoded.push_str(rest);
    Cow::Owned(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TREE: &str = r#"<?xml version="1.0"?><swSolidWorks><swHeader>
        <swFile id="1" swDocType="ASSEMBLY" swPath="a.sldasm"/>
        <swFile id="2" swDocType="ASSEMBLY" swPath="C:\w\Sub &amp; &#x3e;.SLDASM"/>
        <swFile id="3" swDocType="PART" swPath="C:\w\bolt.sldprt"/></swHeader><swModelList>
        <swModel id="5" swFileRef="3"/>
        <swModel id="6" swFileRef="2"><swReference id="9" swName="bolt" swReferenceNumber="2" swModelRef="5" swConfigurationName="M4>3"
            swHidden="YES" swTransform="0 1 0 0 -1 0 0 0 0 0 1 0 0.001 0.002 0.003 1"/></swModel>
        <swModel id="7" swFileRef="1">
            <swReference id="10" swName="sub" swReferenceNumber="1" swModelRef="6" swTransform="broken"/>
            <swReference id="11" swName="gone" swReferenceNumber="1" swModelRef="5" swSuppressed="YES"/></swModel>
        <swModel id="8" swFileRef="1"/></swModelList><swConfigurationList>
        <swConfiguration id="12" swModelRef="8"/>
        <swConfiguration id="13" swMostRecentConfiguration="YES" swModelRef="7"/></swConfigurationList></swSolidWorks>"#;

    #[test]
    fn lists_the_components_of_the_saved_configuration() {
        let Tree { components, suppressed, .. } = read(TREE.as_bytes()).unwrap();
        assert_eq!(suppressed, ["gone-1"]);
        assert_eq!(components.iter().map(|c| &*c.path).collect::<Vec<_>>(), ["sub-1", "sub-1/bolt-2"]);
        let [sub, bolt] = &components[..] else { panic!() };
        assert_eq!((sub.is_group, sub.is_visible, sub.placement, &*sub.file), (true, true, IDENTITY, "C:\\w\\Sub & >.SLDASM"));
        assert_eq!((bolt.is_group, bolt.is_visible, bolt.parent, &*bolt.configuration), (false, false, Some(0), "M4>3"));
        assert_eq!(bolt.placement, [[0.0, -1.0, 0.0, 1.0], [1.0, 0.0, 0.0, 2.0], [0.0, 0.0, 1.0, 3.0]]);
    }

    #[test]
    fn ends_on_a_tree_in_a_tree() {
        let text = r#"<swModel id="1" swFileRef="1"><swReference swName="a" swReferenceNumber="1" swModelRef="1"/>
            <swReference swName="b" swReferenceNumber="1" swModelRef="1"/></swModel><swConfiguration swModelRef="1"/>"#;
        assert_eq!(read(text.as_bytes()).unwrap().components.len(), MOST_COMPONENTS);
        for end in 0..TREE.len() {
            read(&TREE.as_bytes()[..end]);
        }
        assert_eq!(decode("&#xffffffff; & &x;"), "&#xffffffff; & &x;");
    }
}
