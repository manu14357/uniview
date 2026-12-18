//! What a design says about its parts: which bodies each component has, where
//! components are, and how they look.

use std::collections::{HashMap, HashSet};

use uniview_model::Placement;

use crate::segment::{self, is_id, Fields, Link, Segment};

/// A colour by name, and the one stored next to the name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// The asset and, if that is not in the file, the preset it was made from.
    pub asset: String,
    pub preset: String,
    pub color: Option<[u8; 4]>,
}

impl Look {
    /// A look that comes with a material gives way to one that is put on a
    /// part.
    pub fn of_material(&self) -> bool {
        self.preset.contains("physmat_aspects")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Body {
    pub name: String,
    pub hidden: bool,
    pub look: Option<Look>,
    /// Faces that look different, by the name they have in the shape file.
    pub faces: Vec<(String, Look)>,
    /// The shape file and the number of the body in it.
    pub file: String,
    pub key: u64,
    /// The number counts the bodies of the file.
    pub counted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Component {
    pub name: String,
    pub bodies: Vec<u64>,
    pub meshes: Vec<u64>,
    pub occurrences: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct Occurrence {
    /// The component, which is in another document if that has a name.
    pub component: u64,
    pub document: Option<String>,
    pub placement: Placement,
}

#[derive(Debug, Clone)]
pub struct MeshBody {
    pub name: String,
    /// The name that the mesh file has inside.
    pub file: String,
    pub placement: Placement,
    pub look: Option<Look>,
}

#[derive(Debug, Default)]
pub struct Design {
    pub root: u64,
    pub components: HashMap<u64, Component>,
    pub occurrences: HashMap<u64, Occurrence>,
    pub bodies: HashMap<u64, Body>,
    pub meshes: HashMap<u64, MeshBody>,
    /// Where an occurrence is now, by the occurrences that lead to it from the
    /// root. Moving a part changes this and not the occurrence.
    pub poses: HashMap<Vec<u64>, Placement>,
    pub hidden: HashSet<Vec<u64>>,
    /// How occurrences look that were given a look of their own.
    pub looks: HashMap<Vec<u64>, Look>,
    pub y_up: bool,
    /// The design says which shapes are its bodies, if it says that of none.
    pub mapped: bool,
}

/// Reads a design from its segment.
pub fn read(segment: &Segment) -> Design {
    let mut design = Design { y_up: is_y_up(segment), ..Design::default() };
    let mut owners = HashMap::new();
    for record in segment.of(segment::COMPONENT) {
        for space in segment.named_by(record, segment::NAME_SPACE) {
            owners.insert(space, record);
        }
        design.components.insert(record, Component { name: component_name(segment, record), ..Component::default() });
    }
    design.root = design.components.keys().copied().min().unwrap_or(0);
    let mut root = None;
    for record in segment.of(segment::OCCURRENCE) {
        let Some((occurrence, owner)) = occurrence(segment, record) else { continue };
        let Some(owner) = owner else {
            root = root.or(Some((record, occurrence.component)));
            continue;
        };
        let owner = owners.get(&owner).copied().unwrap_or(owner);
        if let Some(component) = design.components.get_mut(&owner) {
            component.occurrences.push(record);
            design.occurrences.insert(record, occurrence);
        }
    }
    let root = root.filter(|(_, component)| design.components.contains_key(component));
    design.root = root.map_or(design.root, |(_, component)| component);
    let root = root.map(|(record, _)| record);
    for record in segment.of(segment::POSE) {
        if let Some((chain, Some(placement))) = chain(segment, record, true, root) {
            design.poses.insert(chain, placement);
        }
    }
    for record in segment.of(segment::HIDDEN) {
        if let Some((chain, _)) = chain(segment, record, false, root) {
            design.hidden.insert(chain);
        }
    }
    for record in segment.of(segment::LOOK) {
        if let Some((chain, look)) = occurrence_look(segment, record, root) {
            design.looks.insert(chain, look);
        }
    }
    bodies(segment, &mut design);
    mesh_bodies(segment, &mut design);
    design
}

/// The document stores its view directions as a front and an upward one.
fn is_y_up(segment: &Segment) -> bool {
    let settings = segment.of(segment::SETTINGS).next().and_then(|record| segment.bytes(record)).unwrap_or_default();
    let wanted = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0];
    (0..settings.len().saturating_sub(47)).any(|at| {
        let mut c = Fields { data: settings, at };
        wanted.iter().all(|value| c.f64() == Some(*value))
    })
}

/// The name stands behind the last number-like name in the record.
fn component_name(segment: &Segment, record: u64) -> String {
    let mut name = String::new();
    for mut c in texts(segment.bytes(record).unwrap_or_default(), 36) {
        if c.id().is_some() {
            name = c.name().unwrap_or_default();
        }
    }
    if name.is_empty() { "Component".to_owned() } else { name }
}

/// All places where a text of two bytes per letter with this length begins.
fn texts(data: &[u8], length: u32) -> impl Iterator<Item = Fields<'_>> {
    let start = length.to_le_bytes();
    (0..data.len().saturating_sub(3)).filter(move |at| data[*at] == start[0] && data[*at..].starts_with(&start)).map(move |at| Fields { data, at })
}

/// An occurrence and the name space of the component that has it.
fn occurrence(segment: &Segment, record: u64) -> Option<(Occurrence, Option<u64>)> {
    let data = segment.bytes(record)?;
    // The component stands twice in the record, the second time followed by
    // the placement. What is before that depends on the version.
    let read = |at: usize| {
        let mut c = Fields { data, at };
        let target = c.link()??;
        let local = segment.is(target.record, segment::COMPONENT) && target.local().is_some();
        if !local && target.document.is_none() {
            return None;
        }
        // Older files store the matrix even where it changes nothing.
        let mut plain = c;
        let placement = match c.placement() {
            Some(placement) => placement,
            None => {
                let placement = plain.matrix()?;
                c = plain;
                placement
            }
        };
        (c.u32()? == 0).then_some(())?;
        // The name of the link to the other document stands here again.
        let role = c.name().filter(|role| if local { role.is_empty() } else { role.len() >= 36 })?;
        (c.u8()? == 0).then_some(())?;
        let owner = c.link()?.and_then(|owner| owner.local());
        if owner.is_some_and(|owner| !segment.is(owner, segment::NAME_SPACE) && !segment.is(owner, segment::COMPONENT)) {
            return None;
        }
        let document = (!local).then_some(role);
        Some((Occurrence { component: target.record, document, placement }, owner))
    };
    (11..data.len()).filter(|at| data[*at] == 1).find_map(read)
}

/// The occurrences that lead to one, and where that is in the document.
fn chain(segment: &Segment, record: u64, placed: bool, root: Option<u64>) -> Option<(Vec<u64>, Option<Placement>)> {
    let mut c = segment.fields(record)?;
    let path = c.path()?;
    c.properties()?;
    let placement = if placed { Some(c.placement()?) } else { c.u8().map(|_| None)? };
    let count = c.count(11)?;
    let mut chain = Vec::with_capacity(count);
    for _ in 0..count {
        let link = c.link()??;
        if Some(link.record) != root || link.document.is_some() {
            chain.push(link.record);
        }
    }
    if chain.is_empty() {
        chain = older_chain(segment, &path);
    }
    (!chain.is_empty()).then_some((chain, placement))
}

/// Older files name the occurrences in front of a record, and nothing after it.
fn older_chain(segment: &Segment, path: &[Link]) -> Vec<u64> {
    let local = path.iter().filter(|link| link.document.is_none() && segment.is(link.record, segment::OCCURRENCE));
    local.map(|link| link.record).collect()
}

/// A look given to an occurrence, and the occurrences that lead to it.
fn occurrence_look(segment: &Segment, record: u64, root: Option<u64>) -> Option<(Vec<u64>, Look)> {
    let data = segment.bytes(record)?;
    let path = segment.fields(record).and_then(|mut c| c.path()).unwrap_or_default();
    (0..data.len()).find_map(|at| {
        let mut c = Fields { data, at };
        let look = look(&mut c)?;
        (c.f32()?, c.f32()?);
        let count = c.count(11)?;
        let mut chain = Vec::with_capacity(count);
        for _ in 0..count {
            let link = c.link()??;
            if Some(link.record) != root || link.document.is_some() {
                chain.push(link.record);
            }
        }
        if chain.is_empty() {
            chain = older_chain(segment, &path);
        }
        (!chain.is_empty()).then_some((chain, look))
    })
}

fn bodies(segment: &Segment, design: &mut Design) {
    // Each list belongs to a component and names its present bodies, or else
    // things that lead to them.
    let mut lists: HashMap<u64, (Option<u64>, Vec<u64>)> = HashMap::new();
    for record in segment.of(segment::BODY_LIST) {
        let owner = segment.named_by(record, segment::COMPONENT).last().copied();
        lists.insert(record, (owner, segment.named_by(record, segment::BODY)));
    }
    // Newer files name the shapes as they are now and, next to them, older
    // states; older files only have the latter.
    let [newer, older] = [segment::BODY_MAP, segment::SNAPSHOT_MAP].map(|kind| segment.of(kind).filter_map(|record| body_map(segment, record)).collect::<Vec<_>>());
    design.mapped = segment.of(segment::BODY_MAP).chain(segment.of(segment::SNAPSHOT_MAP)).next().is_some();
    let used = if newer.iter().any(|map| !map.1.is_empty()) { newer } else { older };
    let mut owned: Vec<(u64, u64)> = Vec::new();
    for (file, pairs, list) in used {
        let (owner, listed) = list.and_then(|list| lists.get(&list)).cloned().unwrap_or_default();
        for (key, body) in pairs {
            // A body that its list leaves out was used up by another one.
            if listed.is_empty() || listed.contains(&body) {
                let mut found = read_body(segment, body);
                (found.file, found.key) = (file.clone(), key);
                design.bodies.insert(body, found);
                owned.push((owner.unwrap_or(design.root), body));
            }
        }
    }
    for record in segment.of(segment::BODY_NODE) {
        if let Some((body, hidden)) = body_node(segment, record) {
            if let Some(body) = design.bodies.get_mut(&body) {
                body.hidden = hidden;
            }
        }
    }
    let mut placed = HashSet::new();
    for (owner, body) in owned {
        let owner = if design.components.contains_key(&owner) { owner } else { design.root };
        if let Some(component) = design.components.get_mut(&owner).filter(|_| placed.insert(body)) {
            component.bodies.push(body);
        }
    }
}

/// The shape file that a map is for, and pairs of a number in it and a body.
fn body_map(segment: &Segment, record: u64) -> Option<(String, Vec<(u64, u64)>, Option<u64>)> {
    let data = segment.bytes(record)?;
    let start = segment.fields(record)?.at;
    // Before the pairs are zeros, in older files also another reference.
    let read = |at: usize| {
        let mut c = Fields { data, at };
        let count = c.count(16)?;
        let mut pairs = Vec::with_capacity(count);
        for _ in 0..count {
            let pair = (c.u64()?, c.u64()?);
            segment.is(pair.1, segment::BODY).then_some(())?;
            pairs.push(pair);
        }
        // The list of bodies, zeros and the name.
        for zeros in 0..8 {
            let mut c = c;
            let list = c.link().flatten().and_then(|link| link.local())?;
            if c.bytes(zeros).is_some_and(|b| b.iter().all(|b| *b == 0)) {
                if let Some(file) = c.name().filter(|name| name.contains('.')) {
                    return Some((file, pairs, Some(list)));
                }
            }
        }
        None
    };
    (start..data.len().min(start + 80)).filter(|at| data[*at] != 0).find_map(read)
}

fn body_node(segment: &Segment, record: u64) -> Option<(u64, bool)> {
    let mut c = segment.fields(record)?;
    c.u8()?;
    c.properties()?;
    c.id()?;
    let hidden = c.flag()?;
    c.flag()?;
    Some((c.link()??.local()?, hidden))
}

fn read_body(segment: &Segment, record: u64) -> Body {
    let mut body = Body::default();
    let data = segment.bytes(record).unwrap_or_default();
    if let Some((name, mut c)) = named(segment, data) {
        body.name = name;
        body.look = look(&mut c);
    }
    for mut c in texts(data, 36) {
        if let Some((face, look)) = c.id().and_then(|face| Some((face, look(&mut c)?))) {
            body.faces.push((face, look));
        }
    }
    body
}

/// How something looks: a colour, some switches, and the name of an asset and
/// its library.
fn look(c: &mut Fields) -> Option<Look> {
    let color = [c.f32()?, c.f32()?, c.f32()?, c.f32()?];
    if !color.iter().all(|part| (0.0..=1.0).contains(part)) || c.bytes(2)? != [1, 1] {
        return None;
    }
    c.bytes(9)?;
    c.u8()?;
    let asset = c.id_like()?;
    (c.name()?, c.name()?);
    let preset = c.name()?;
    // Black stands for a colour that only the asset has.
    let color = (color[..3] != [0.0; 3]).then(|| color.map(|part| (part * 255.0).round() as u8));
    Some(Look { asset, preset, color })
}

fn mesh_bodies(segment: &Segment, design: &mut Design) {
    for list in segment.of(segment::MESH_LIST) {
        let Some(owner) = segment.named_by(list, segment::COMPONENT).last().and_then(|owner| design.components.get_mut(owner)) else { continue };
        for record in segment.named_by(list, segment::MESH_BODY) {
            if let Some(body) = mesh_body(segment, record) {
                design.meshes.insert(record, body);
                owner.meshes.push(record);
            }
        }
    }
}

fn mesh_body(segment: &Segment, record: u64) -> Option<MeshBody> {
    let data = segment.bytes(record)?;
    // The placement stands there twice, from a place that depends on the
    // version.
    let placed = |at: usize| {
        let mut c = Fields { data, at };
        let placement = c.placement()?;
        (c.placement()? == placement && c.f32()? == 1.0 && c.bytes(11).is_some()).then_some((placement, c))
    };
    let (placement, mut c) = (30..60).find_map(placed)?;
    let look = c.id_like().and_then(|asset| {
        (c.name()?, c.name()?);
        Some(Look { asset, preset: c.name()?, color: None })
    });
    let id = segment.named_by(record, segment::MESH_ID).into_iter().next()?;
    let id = segment.bytes(id)?;
    let id = id.windows(40).find_map(|w| w.strip_prefix(&[36, 0, 0, 0]).and_then(|id| std::str::from_utf8(id).ok()).filter(|id| is_id(id)))?;
    let name = named(segment, data).map(|found| found.0).unwrap_or_default();
    Some(MeshBody { name, file: id.to_owned(), placement, look })
}

/// The name that stands behind the reference to a body's node in the scene,
/// and what follows it.
fn named<'a>(segment: &Segment, data: &'a [u8]) -> Option<(String, Fields<'a>)> {
    let behind = |at: usize, scene: bool| {
        let mut c = Fields { data, at };
        let node = c.link()??.local()?;
        (!scene || segment.is(node, segment::SCENE_NODE)).then_some(())?;
        let name = c.name().filter(|name| !name.get(..36).is_some_and(is_id))?;
        Some((name, c))
    };
    let links = || (0..data.len()).filter(|at| data[*at] == 1);
    // Older files do not list that node among the records, but have an id
    // before the reference.
    links().find_map(|at| behind(at, true)).or_else(|| {
        texts(data, 36).find_map(|mut c| {
            c.id().filter(|id| !id.bytes().any(|b| b.is_ascii_uppercase()))?;
            behind(c.at, false)
        })
    })
}
