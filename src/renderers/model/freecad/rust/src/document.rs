//! What `Document.xml` and `GuiDocument.xml` say about the objects of a
//! FreeCAD document: their kind, name, placement, shape file, the objects they
//! hold or link to, whether they are shown and in which colour.

use std::collections::HashMap;

use crate::occ::{Matrix, IDENTITY};
use crate::xml::{Tag, Tags};

#[derive(Debug, Default, Clone)]
pub struct Object {
    pub name: String,
    pub kind: String,
    pub label: String,
    pub placement: Option<Matrix>,
    pub visible: Option<bool>,
    /// File of the shape in the archive.
    pub shape: Option<String>,
    pub group: Vec<String>,
    pub linked: Option<String>,
    pub link_placement: Option<Matrix>,
    /// A link puts its placement after the linked object's, not in its place.
    pub link_transform: bool,
    pub elements: Vec<String>,
    pub element_count: usize,
    pub placement_list: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct View {
    pub visible: Option<bool>,
    pub color: Option<[u8; 3]>,
    pub transparency: u8,
    /// Files with colours of the faces: the older list and the newer one of
    /// materials, with its version.
    pub diffuse: Option<String>,
    pub appearance: Option<(String, u32)>,
}

#[derive(Debug, Default)]
pub struct Document {
    pub label: String,
    pub objects: Vec<Object>,
    pub by_name: HashMap<String, usize>,
    pub views: HashMap<String, View>,
    pub has_views: bool,
}

/// FreeCAD's placement: a position and a rotation as a quaternion.
fn placement(tag: &Tag) -> Option<Matrix> {
    let value = |key: &str| tag.attribute(key)?.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let p = [value("Px")?, value("Py")?, value("Pz")?];
    Some(rotation([value("Q0")?, value("Q1")?, value("Q2")?, value("Q3")?], p))
}

/// The matrix of a rotation `[x, y, z, w]` followed by a move.
pub fn rotation(q: [f64; 4], p: [f64; 3]) -> Matrix {
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n.is_nan() || n <= 1e-12 {
        let mut m = IDENTITY;
        (0..3).for_each(|k| m[k][3] = p[k]);
        return m;
    }
    let [x, y, z, w] = q.map(|v| v / n);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w), p[0]],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w), p[1]],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y), p[2]],
    ]
}

fn flag(tag: &Tag) -> Option<bool> {
    tag.attribute("value").map(|v| v == "true" || v == "1")
}

impl Document {
    pub fn read(document: &[u8], gui: Option<&[u8]>) -> Self {
        let mut doc = Document::default();
        doc.read_objects(document);
        if let Some(gui) = gui {
            doc.has_views = true;
            doc.read_views(gui);
        }
        doc
    }

    pub fn object(&self, name: &str) -> Option<&Object> {
        self.objects.get(*self.by_name.get(name)?)
    }

    fn read_objects(&mut self, data: &[u8]) {
        let (mut in_list, mut in_data) = (false, false);
        let mut current: Option<usize> = None;
        let mut property: Option<String> = None;
        for tag in Tags::new(data) {
            match (tag.name, tag.closing) {
                (b"Objects", closing) => in_list = !closing && !tag.empty,
                (b"ObjectData", closing) => in_data = !closing && !tag.empty,
                (b"Object", false) if property.is_none() => {
                    let Some(name) = tag.attribute("name") else { continue };
                    if in_list {
                        let kind = tag.attribute("type").unwrap_or_default().into_owned();
                        self.by_name.entry(name.to_string()).or_insert(self.objects.len());
                        self.objects.push(Object { name: name.into_owned(), kind, ..Object::default() });
                    } else if in_data {
                        current = self.by_name.get(&*name).copied();
                    }
                }
                (b"Object", true) if property.is_none() => current = None,
                (b"Property", false) => property = tag.attribute("name").map(|n| n.into_owned()).filter(|_| !tag.empty),
                (b"Property", true) => property = None,
                (_, false) => {
                    let Some(name) = property.as_deref() else { continue };
                    match current {
                        Some(i) => set(&mut self.objects[i], name, &tag),
                        None if name == "Label" && tag.name == b"String" => {
                            self.label = tag.attribute("value").unwrap_or_default().into_owned();
                        }
                        None => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn read_views(&mut self, data: &[u8]) {
        let mut current: Option<String> = None;
        let mut property: Option<String> = None;
        for tag in Tags::new(data) {
            match (tag.name, tag.closing) {
                (b"ViewProvider", false) => current = tag.attribute("name").map(|n| n.into_owned()),
                (b"ViewProvider", true) => current = None,
                (b"Property", false) => property = tag.attribute("name").map(|n| n.into_owned()).filter(|_| !tag.empty),
                (b"Property", true) => property = None,
                (_, false) => {
                    let (Some(object), Some(name)) = (current.as_deref(), property.as_deref()) else { continue };
                    let view = self.views.entry(object.to_owned()).or_default();
                    match (name, tag.name) {
                        ("Visibility", b"Bool") => view.visible = flag(&tag),
                        ("ShapeColor", b"PropertyColor") => {
                            view.color = tag.attribute("value").and_then(|v| v.parse::<u32>().ok()).map(rgb);
                        }
                        ("Transparency", b"Integer") => {
                            view.transparency = tag.attribute("value").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0).min(100);
                        }
                        ("DiffuseColor", b"ColorList") => view.diffuse = tag.attribute("file").map(|f| f.into_owned()),
                        ("ShapeAppearance", b"MaterialList") => {
                            let version = tag.attribute("version").and_then(|v| v.parse().ok()).unwrap_or(0);
                            view.appearance = tag.attribute("file").map(|f| (f.into_owned(), version));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
}

/// Red, green and blue of a colour FreeCAD packs as `0xRRGGBBAA`.
pub fn rgb(packed: u32) -> [u8; 3] {
    [(packed >> 24) as u8, (packed >> 16) as u8, (packed >> 8) as u8]
}

fn set(object: &mut Object, property: &str, tag: &Tag) {
    let link = || tag.attribute("value").or_else(|| tag.attribute("name")).map(|v| v.into_owned()).filter(|v| !v.is_empty());
    match (property, tag.name) {
        ("Label", b"String") => object.label = tag.attribute("value").unwrap_or_default().into_owned(),
        ("Placement", b"PropertyPlacement") => object.placement = placement(tag),
        ("LinkPlacement", b"PropertyPlacement") => object.link_placement = placement(tag),
        ("Visibility", b"Bool") => object.visible = flag(tag),
        ("LinkTransform", b"Bool") => object.link_transform = flag(tag).unwrap_or(false),
        ("Shape", b"Part") => object.shape = tag.attribute("file").map(|f| f.into_owned()).filter(|f| !f.is_empty()),
        ("Group", b"Link") => object.group.extend(link()),
        ("ElementList", b"Link") => object.elements.extend(link()),
        // A link to an object of another file names that file; it is not here.
        ("LinkedObject", b"Link") => object.linked = link(),
        ("LinkedObject", b"XLink") if tag.attribute("file").is_none_or(|f| f.is_empty()) => object.linked = link(),
        ("ElementCount", b"Integer") => object.element_count = tag.attribute("value").and_then(|v| v.parse().ok()).unwrap_or(0),
        ("PlacementList", b"PlacementList") => object.placement_list = tag.attribute("file").map(|f| f.into_owned()),
        _ => {}
    }
}

/// Little-endian numbers of the binary files FreeCAD writes next to its XML.
pub struct Binary<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Binary<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = self.data.get(self.at..self.at.checked_add(N)?)?.try_into().ok()?;
        self.at += N;
        Some(bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    pub fn f32(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes)
    }

    pub fn f64(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes)
    }

    /// A count of things of at least `size` bytes each that follow.
    pub fn count(&mut self, size: usize) -> Option<usize> {
        let count = self.u32()? as usize;
        (count.checked_mul(size)? <= self.data.len() - self.at).then_some(count)
    }

    pub fn skip(&mut self, n: usize) -> Option<()> {
        self.at = self.at.checked_add(n).filter(|end| *end <= self.data.len())?;
        Some(())
    }
}

/// Colours of the faces with their opacity: `DiffuseColor` of FreeCAD before
/// 1.0, whose fourth byte is the transparency.
pub fn diffuse_colors(data: &[u8]) -> Option<Vec<[u8; 4]>> {
    let mut b = Binary::new(data);
    let count = b.count(4)?;
    (0..count).map(|_| b.u32().map(|v| { let [r, g, bl] = rgb(v); [r, g, bl, 255 - v as u8] })).collect()
}

/// Colours of the faces from `ShapeAppearance` of FreeCAD 1.0: per face a
/// material with four colours, shininess, transparency and, in newer
/// versions, texts.
pub fn appearance_colors(data: &[u8], version: u32) -> Option<Vec<[u8; 4]>> {
    let mut b = Binary::new(data);
    let count = b.count(24)?;
    let mut colors = Vec::with_capacity(count);
    for _ in 0..count {
        b.u32()?;
        let diffuse = b.u32()?;
        b.u32()?;
        b.u32()?;
        b.f32()?;
        let transparency = b.f32()?.clamp(0.0, 1.0);
        let texts = match version {
            0 | 1 => 0,
            2 => 1,
            _ => 3,
        };
        for _ in 0..texts {
            let length = b.u32()? as usize;
            b.skip(length)?;
        }
        let [r, g, bl] = rgb(diffuse);
        colors.push([r, g, bl, (255.0 * (1.0 - transparency)).round() as u8]);
    }
    Some(colors)
}

/// The placements of `PlacementList`: position, then rotation as `[x, y, z, w]`.
pub fn placement_list(data: &[u8]) -> Option<Vec<Matrix>> {
    let mut b = Binary::new(data);
    let count = b.count(56)?;
    (0..count)
        .map(|_| {
            let p = [b.f64()?, b.f64()?, b.f64()?];
            let q = [b.f64()?, b.f64()?, b.f64()?, b.f64()?];
            p.iter().chain(&q).all(|v| v.is_finite()).then(|| rotation(q, p))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"<?xml version='1.0' encoding='utf-8'?>
<Document SchemaVersion="4"><Properties Count="1"><Property name="Label" type="App::PropertyString"><String value="Doc &amp; Co"/></Property></Properties>
<Objects Count="2"><Object type="App::Part" name="Part" /><Object type="Part::Feature" name="Box" /></Objects>
<ObjectData Count="2">
<Object name="Part"><Properties Count="3">
<Property name="Group" type="App::PropertyLinkList"><LinkList count="1"><Link value="Box"/></LinkList></Property>
<Property name="Label" type="App::PropertyString"><String value="My part"/></Property>
<Property name="Placement" type="App::PropertyPlacement"><PropertyPlacement Px="1" Py="2" Pz="3" Q0="0" Q1="0" Q2="0.7071067811865476" Q3="0.7071067811865476" A="1.57" Ox="0" Oy="0" Oz="1"/></Property>
</Properties></Object>
<Object name="Box"><Properties Count="2">
<Property name="Shape" type="Part::PropertyPartShape"><Part file="Box.Shape.brp"/></Property>
<Property name="Visibility" type="App::PropertyBool"><Bool value="false"/></Property>
</Properties></Object>
</ObjectData></Document>"#;

    const GUI: &str = r#"<Document SchemaVersion="1"><ViewProviderData Count="1"><ViewProvider name="Box" expanded="0"><Properties Count="3">
<Property name="ShapeColor" type="App::PropertyColor"><PropertyColor value="4278190080"/></Property>
<Property name="Transparency" type="App::PropertyPercent"><Integer value="40"/></Property>
<Property name="Visibility" type="App::PropertyBool"><Bool value="true"/></Property>
</Properties></ViewProvider></ViewProviderData></Document>"#;

    #[test]
    fn reads_objects_and_views() {
        let doc = Document::read(DOC.as_bytes(), Some(GUI.as_bytes()));
        assert_eq!(doc.label, "Doc & Co");
        let part = doc.object("Part").unwrap();
        assert_eq!((part.kind.as_str(), part.label.as_str(), part.group.as_slice()), ("App::Part", "My part", &["Box".to_owned()][..]));
        let m = part.placement.unwrap();
        // A quarter turn around Z: X becomes Y.
        assert!((m[1][0] - 1.0).abs() < 1e-12 && m[0][3] == 1.0 && m[2][3] == 3.0);
        let b = doc.object("Box").unwrap();
        assert_eq!((b.shape.as_deref(), b.visible), (Some("Box.Shape.brp"), Some(false)));
        let view = &doc.views["Box"];
        assert_eq!((view.visible, view.color, view.transparency), (Some(true), Some([255, 0, 0]), 40));
    }

    #[test]
    fn reads_binary_lists() {
        let mut data = 1u32.to_le_bytes().to_vec();
        data.extend(0xff33_3333u32.to_le_bytes());
        data.extend(0x6699_ccffu32.to_le_bytes());
        data.extend([0; 8]);
        data.extend(0.2f32.to_le_bytes());
        data.extend(0.5f32.to_le_bytes());
        data.extend([0; 12]);
        assert_eq!(appearance_colors(&data, 3), Some(vec![[0x66, 0x99, 0xcc, 128]]));
        assert_eq!(appearance_colors(&data[..30], 3), None);
        let colors = [2u32.to_le_bytes(), 0xcccc_cc00u32.to_le_bytes(), 0x0000_ff33u32.to_le_bytes()].concat();
        assert_eq!(diffuse_colors(&colors), Some(vec![[204, 204, 204, 255], [0, 0, 255, 204]]));
    }
}
