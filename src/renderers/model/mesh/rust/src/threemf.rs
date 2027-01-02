//! 3MF files: an archive with one or more models in XML. A model has objects,
//! which are meshes or are put together from other objects, and says which of
//! them are on the build plate of the printer, and where.

use std::collections::HashMap;

use uniview_model::{Mesh, Node, Placement, Scene, DEFAULT_COLOR, IDENTITY};

use crate::corners::Corners;
use crate::tags::{Tag, Tags};
use crate::zip::{entries, Entry};
use crate::{number, ReadError, MANY_TRIANGLES};

const DAMAGED: ReadError = ReadError("This is not a 3MF file, or it is damaged.");
const EMPTY: ReadError = ReadError("This 3MF file holds no triangles.");
/// Objects in objects; a file that goes deeper leads in circles.
const DEEPEST: usize = 32;
/// The viewer could not show more.
const MOST_NODES: usize = 200_000;

/// Where an object is used.
struct Use {
    /// The file it is in, if that is another one.
    path: Option<String>,
    object: u32,
    placement: Placement,
}

enum Shape {
    /// The number of the mesh in the scene.
    Mesh(u32),
    Uses(Vec<Use>),
}

struct Object {
    name: String,
    shape: Shape,
    color: Option<[u8; 4]>,
}

/// An object whose end has not come yet.
struct Open {
    number: u32,
    name: String,
    /// The group of its colour and the number in that.
    color: Option<(u32, u32)>,
    body: Body,
    uses: Vec<Use>,
}

#[derive(Default)]
struct Model {
    objects: HashMap<u32, Object>,
    plate: Vec<Use>,
    has_textures: bool,
}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let files = entries(bytes).ok_or(DAMAGED)?;
    let main = main_model(&files).ok_or(DAMAGED)?;
    let mut scene = Scene { version: "3MF".into(), ..Scene::default() };
    scene.pack_early();
    let root = scene.add_node(Node::new("Model", None));
    let mut builder = Builder { files: &files, models: HashMap::new(), scene, triangles: 0, is_cut: false };
    builder.open(&main).ok_or(DAMAGED)?;
    let model = &builder.models[&main];
    let mut plate: Vec<(u32, Placement)> = model.plate.iter().filter(|one| one.path.is_none()).map(|one| (one.object, one.placement)).collect();
    let elsewhere: Vec<(String, u32, Placement)> = model.plate.iter().filter_map(|one| Some((one.path.clone()?, one.object, one.placement))).collect();
    if plate.is_empty() && elsewhere.is_empty() {
        // Nothing is on the plate: all that is not part of something else.
        let used = |object: &Object| match &object.shape {
            Shape::Uses(uses) => uses.iter().filter(|one| one.path.is_none()).map(|one| one.object).collect(),
            Shape::Mesh(_) => Vec::new(),
        };
        let inside: Vec<u32> = model.objects.values().flat_map(used).collect();
        plate = model.objects.keys().filter(|number| !inside.contains(number)).map(|number| (*number, IDENTITY)).collect();
        plate.sort_unstable_by_key(|(number, _)| *number);
    }
    for (object, placement) in plate {
        builder.place(&main, object, placement, root, 0);
    }
    for (path, object, placement) in elsewhere {
        builder.place(&path, object, placement, root, 0);
    }
    builder.finish()
}

/// The name of the first model: a list in the archive has it.
fn main_model(files: &[Entry]) -> Option<String> {
    let is_model = |name: &str| name.to_ascii_lowercase().ends_with(".model");
    let list = files.iter().find(|file| file.name == "_rels/.rels").and_then(Entry::read);
    let named = list.and_then(|list| {
        let mut targets = Tags(&list).filter(|tag| tag.name == b"Relationship").filter_map(|tag| tag.text("Target"));
        targets.find(|target| is_model(target))
    });
    let named = named.map(|name| clean(&name)).filter(|name| files.iter().any(|file| clean(&file.name) == *name));
    named.or_else(|| files.iter().map(|file| clean(&file.name)).find(|name| is_model(name)))
}

/// Paths can start with a slash, and capitals do not count.
fn clean(path: &str) -> String {
    path.trim_start_matches('/').to_lowercase()
}

struct Builder<'a> {
    files: &'a [Entry<'a>],
    models: HashMap<String, Model>,
    scene: Scene,
    triangles: usize,
    is_cut: bool,
}

impl Builder<'_> {
    /// Reads a model of the archive, if that was not done before.
    fn open(&mut self, path: &str) -> Option<()> {
        if !self.models.contains_key(path) {
            let data = self.files.iter().find(|file| clean(&file.name) == path)?.read()?;
            let model = self.model(&data);
            self.models.insert(path.to_owned(), model);
        }
        Some(())
    }

    fn model(&mut self, data: &[u8]) -> Model {
        let mut model = Model::default();
        let mut colors = Colors::default();
        let mut scale = 1.0;
        let mut open: Option<Open> = None;
        for tag in Tags(data) {
            match tag.name {
                b"object" if tag.is_end => {
                    let Some(Open { number, name, color, body, uses }) = open.take() else { continue };
                    let mut color = color.and_then(|(group, index)| colors.get(group, index));
                    let shape = if uses.is_empty() {
                        let Some(mesh) = body.finish(color, scale) else { continue };
                        if !mesh.colors.is_empty() {
                            color = None;
                        }
                        self.triangles += mesh.triangles.len();
                        if self.triangles > MANY_TRIANGLES && !self.scene.without_edges {
                            self.scene.drop_found_edges();
                        }
                        Shape::Mesh(self.scene.add_mesh(mesh))
                    } else {
                        Shape::Uses(uses)
                    };
                    model.objects.insert(number, Object { name, shape, color });
                }
                _ if tag.is_end => {}
                b"model" => scale = unit(tag.get("unit").unwrap_or(b"millimeter")),
                b"base" => colors.add(tag.get("displaycolor")),
                b"color" => colors.add(tag.get("color")),
                b"basematerials" | b"colorgroup" => colors.start(tag.number("id")),
                b"texture2dgroup" => model.has_textures = true,
                b"object" => {
                    let color = tag.number("pid").map(|group| (group, tag.number("pindex").unwrap_or(0)));
                    let name = tag.text("name").unwrap_or_default();
                    open = tag.number("id").map(|number| Open { number, name, color, body: Body::default(), uses: Vec::new() });
                }
                b"vertex" => {
                    if let Some(open) = &mut open {
                        open.body.add_point(&tag);
                    }
                }
                b"triangle" => {
                    if let Some(open) = &mut open {
                        open.body.add_triangle(&tag, open.color, &colors);
                    }
                }
                b"component" => {
                    if let Some(open) = &mut open {
                        open.uses.extend(used(&tag, scale));
                    }
                }
                b"item" => model.plate.extend(used(&tag, scale)),
                _ => {}
            }
        }
        model
    }

    /// Adds an object as a part of `parent`, with all that is in it.
    fn place(&mut self, path: &str, number: u32, placement: Placement, parent: u32, depth: usize) {
        if depth >= DEEPEST || self.scene.nodes.len() >= MOST_NODES {
            self.is_cut = true;
            return;
        }
        if self.open(path).is_none() {
            return;
        }
        let Some(object) = self.models[path].objects.get(&number) else { return };
        let name = if object.name.is_empty() { format!("Object {number}") } else { object.name.clone() };
        let mut node = Node { placement, color: object.color, ..Node::new(name, Some(parent)) };
        let uses: Vec<(String, u32, Placement)> = match &object.shape {
            Shape::Mesh(mesh) => {
                node.meshes.push(*mesh);
                Vec::new()
            }
            Shape::Uses(uses) => uses.iter().map(|one| (one.path.clone().unwrap_or_else(|| path.to_owned()), one.object, one.placement)).collect(),
        };
        let node = self.scene.add_node(node);
        self.scene.look();
        for (path, number, placement) in uses {
            self.place(&path, number, placement, node, depth + 1);
        }
    }

    fn finish(self) -> Result<Scene, ReadError> {
        let Self { mut scene, models, is_cut, .. } = self;
        if scene.nodes.iter().all(|node| node.meshes.is_empty()) {
            return Err(EMPTY);
        }
        if models.values().any(|model| model.has_textures) {
            scene.notes.push("Textures are not shown.".into());
        }
        if is_cut {
            scene.notes.push("The file has more parts in parts than can be shown; some are left out.".into());
        }
        Ok(scene)
    }
}

/// Millimetres for one unit of the file.
fn unit(name: &[u8]) -> f64 {
    match name {
        b"micron" => 0.001,
        b"centimeter" => 10.0,
        b"inch" => 25.4,
        b"foot" => 304.8,
        b"meter" => 1000.0,
        _ => 1.0,
    }
}

fn used(tag: &Tag, scale: f64) -> Option<Use> {
    let placement = tag.get("transform").and_then(|text| placement(text, scale)).unwrap_or(IDENTITY);
    Some(Use { path: tag.text("path").map(|path| clean(&path)), object: tag.number("objectid")?, placement })
}

/// The images of the axes, one after the other, and the place.
fn placement(text: &[u8], scale: f64) -> Option<Placement> {
    let mut values = [0.0; 12];
    let mut words = text.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty());
    for value in &mut values {
        *value = number(words.next()?).map(f64::from).filter(|v| v.is_finite())?;
    }
    let row = |i: usize| [values[i], values[3 + i], values[6 + i], values[9 + i] * scale];
    Some([row(0), row(1), row(2)])
}

/// The colours of each group of materials.
#[derive(Default)]
struct Colors {
    groups: HashMap<u32, Vec<[u8; 4]>>,
    open: u32,
}

impl Colors {
    fn start(&mut self, group: Option<u32>) {
        self.open = group.unwrap_or(0);
    }

    fn add(&mut self, color: Option<&[u8]>) {
        self.groups.entry(self.open).or_default().push(color.and_then(read_color).unwrap_or(DEFAULT_COLOR));
    }

    fn get(&self, group: u32, index: u32) -> Option<[u8; 4]> {
        self.groups.get(&group)?.get(index as usize).copied().filter(|color| *color != DEFAULT_COLOR)
    }
}

/// `#RRGGBB`, with or without `AA`.
fn read_color(text: &[u8]) -> Option<[u8; 4]> {
    let digits = std::str::from_utf8(text.trim_ascii().strip_prefix(b"#")?).ok()?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some((value << 8 | 0xff).to_be_bytes()),
        // An opacity of 0 would mean that there is no colour.
        8 => Some((value | 1).to_be_bytes()),
        _ => None,
    }
}

/// The mesh of an object.
struct Body {
    points: Vec<[f32; 3]>,
    mesh: Mesh,
    corners: Corners,
    has_colors: bool,
}

impl Default for Body {
    fn default() -> Self {
        Self { points: Vec::new(), mesh: Mesh::default(), corners: Corners::new(0), has_colors: false }
    }
}

impl Body {
    fn add_point(&mut self, tag: &Tag) {
        let mut point = [0.0; 3];
        for (name, value) in tag.attributes() {
            if let Some(axis) = [b"x", b"y", b"z"].iter().position(|axis| name == *axis) {
                point[axis] = number(value.trim_ascii()).filter(|v| v.is_finite()).unwrap_or(0.0);
            }
        }
        self.points.push(point);
    }

    fn add_triangle(&mut self, tag: &Tag, own: Option<(u32, u32)>, colors: &Colors) {
        // The points, the group of colours, and the colours of the corners.
        let (mut points, mut group, mut looks) = ([u32::MAX; 3], None, [None; 3]);
        for (name, value) in tag.attributes() {
            let value = std::str::from_utf8(value).ok().and_then(|value| value.trim().parse().ok());
            match name {
                b"v1" => points[0] = value.unwrap_or(u32::MAX),
                b"v2" => points[1] = value.unwrap_or(u32::MAX),
                b"v3" => points[2] = value.unwrap_or(u32::MAX),
                b"pid" => group = value,
                b"p1" => looks[0] = value,
                b"p2" => looks[1] = value,
                b"p3" => looks[2] = value,
                _ => {}
            }
        }
        if points.iter().any(|point| *point as usize >= self.points.len()) || points[0] == points[1] || points[1] == points[2] || points[0] == points[2] {
            return;
        }
        let group = group.or(own.map(|own| own.0));
        let color = |look: Option<u32>| colors.get(group?, look.or(looks[0])?);
        let looks = if looks[0].is_some() { looks.map(color) } else { [None; 3] };
        self.has_colors |= looks.iter().any(Option::is_some);
        let triangle = [0, 1, 2].map(|i| {
            let color = looks[i].unwrap_or(DEFAULT_COLOR);
            let (number, is_new) = self.corners.number([points[i], u32::from_le_bytes(color), 0, 0]);
            if is_new {
                self.mesh.positions.push(self.points[points[i] as usize].map(f64::from));
                self.mesh.colors.push(color);
            }
            number
        });
        self.mesh.triangles.push(triangle);
    }

    /// `color` is that of the object, for all that has none of its own.
    fn finish(self, color: Option<[u8; 4]>, scale: f64) -> Option<Mesh> {
        let mut mesh = self.mesh;
        if mesh.triangles.is_empty() {
            return None;
        }
        mesh.positions.iter_mut().flatten().for_each(|v| *v *= scale);
        if !self.has_colors {
            mesh.colors = Vec::new();
        } else if let Some(color) = color {
            mesh.colors.iter_mut().filter(|own| **own == DEFAULT_COLOR).for_each(|own| *own = color);
        }
        Some(mesh)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::stl::tests::cube;
    use crate::zip::stored;

    const LIST: &str = r#"<Relationships><Relationship Id="a" Target="/Metadata/a.png"/><Relationship Target="/3D/Main.model" Id="b"/></Relationships>"#;

    fn mesh(more: impl Fn(usize) -> &'static str) -> String {
        let cube = cube();
        let vertices: String = cube.iter().flatten().map(|[x, y, z]| format!(r#"<vertex x="{x}" y="{y}" z="{z}" />"#)).collect();
        let triangles: String = (0..cube.len()).map(|i| format!(r#"<triangle v1="{}" v2="{}" v3="{}"{}/>"#, 3 * i, 3 * i + 1, 3 * i + 2, more(i))).collect();
        format!("<mesh><vertices>{vertices}</vertices><triangles>{triangles}</triangles></mesh>")
    }

    fn model(unit: &str, resources: &str, build: &str) -> String {
        format!(r#"<?xml version="1.0"?><model unit="{unit}" xml:lang="en-US"><resources>{resources}</resources><build>{build}</build></model>"#)
    }

    fn archive(models: &[(&str, &str)]) -> Vec<u8> {
        let files: Vec<(&str, &[u8])> = [("_rels/.rels", LIST)].iter().chain(models).map(|(name, text)| (*name, text.as_bytes())).collect();
        stored(&files)
    }

    /// Two cubes in a group, with colours.
    pub fn sample() -> Vec<u8> {
        let materials = r##"<basematerials id="1"><base name="Red" displaycolor="#FF0000"/><base name="Glass" displaycolor="#0000FF80"/></basematerials>"##;
        let first = format!(r#"<object id="2" name="Lid &amp; box" type="model" pid="1" pindex="0">{}</object>"#, mesh(|i| if i < 2 { r#" pid="1" p1="1""# } else { "" }));
        let second = format!(r#"<object id="3" pid="1" pindex="1">{}</object>"#, mesh(|_| ""));
        let group = r#"<object id="4" name="Both"><components><component objectid="2"/><component objectid="3" transform="0 1 0 -1 0 0 0 0 1 20 0 0"/></components></object>"#;
        archive(&[("3D/Main.model", &model("millimeter", &[materials, &first, &second, group].concat(), r#"<item objectid="4" transform="1 0 0 0 1 0 0 0 1 5 6 7"/>"#))])
    }

    #[test]
    fn reads_objects_with_their_places_and_colors() {
        let scene = read(&sample()).unwrap();
        let nodes: Vec<_> = scene.nodes.iter().map(|node| (&*node.name, node.parent, node.color)).collect();
        assert_eq!(nodes, [("Model", None, None), ("Both", Some(0), None), ("Lid & box", Some(1), None), ("Object 3", Some(1), Some([0, 0, 255, 0x81]))]);
        assert_eq!(scene.nodes[1].placement, [[1.0, 0.0, 0.0, 5.0], [0.0, 1.0, 0.0, 6.0], [0.0, 0.0, 1.0, 7.0]]);
        assert_eq!(scene.nodes[3].placement, [[0.0, -1.0, 0.0, 20.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        let lid = &scene.meshes[0];
        assert_eq!((lid.triangles.len(), lid.colors[0], lid.colors[35]), (12, [0, 0, 255, 0x81], [255, 0, 0, 255]));
        assert!(scene.meshes[1].colors.is_empty());
    }

    #[test]
    fn follows_objects_into_other_files() {
        let main = model("inch", r#"<object id="1"><components><component p:path="/3D/Objects/a.model" objectid="7"/></components></object>"#, r#"<item objectid="1"/>"#);
        let other = model("inch", &format!(r#"<object id="7" name="Inside">{}</object>"#, mesh(|_| "")), "");
        let scene = read(&archive(&[("3D/Objects/a.model", &other), ("3D/main.model", &main)])).unwrap();
        assert_eq!((scene.nodes.len(), &*scene.nodes[2].name), (3, "Inside"));
        assert!(scene.meshes[0].positions.contains(&[254.0; 3]));
    }

    #[test]
    fn shows_all_objects_when_the_plate_is_empty() {
        let objects = [1, 2].map(|id| format!(r#"<object id="{id}">{}</object>"#, mesh(|_| ""))).concat();
        let scene = read(&archive(&[("3D/main.model", &model("meter", &objects, ""))])).unwrap();
        assert_eq!(scene.nodes.len(), 3);
    }

    #[test]
    fn ends_on_objects_in_themselves_and_on_damage() {
        let circle = model("", r#"<object id="1"><components><component objectid="1"/><component objectid="1"/></components></object>"#, r#"<item objectid="1"/>"#);
        assert_eq!(read(&archive(&[("3D/main.model", &circle)])).unwrap_err(), EMPTY);
        assert_eq!(read(&archive(&[("3D/main.model", "<model><resources/></model>")])).unwrap_err(), EMPTY);
        assert_eq!(read(&stored(&[("word/document.xml", b"<a/>")])).unwrap_err(), DAMAGED);
        let whole = sample();
        for at in (0..whole.len()).step_by(5) {
            let _ = read(&whole[..at]);
            let mut damaged = whole.clone();
            damaged[at] ^= 0x15;
            let _ = read(&damaged);
        }
    }
}
