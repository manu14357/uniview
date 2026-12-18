//! The exact shape, for files without a display mesh. SolidWorks keeps its
//! bodies as Parasolid data, packed like its other streams: in the partition
//! of each configuration, or, for bodies that were brought in from other
//! files, in that configuration's list of imported bodies.

use uniview_model::{Node, Scene};

use crate::bytes::{find, u32_at};
use crate::container::{unpack_frames, Container, PACKED};
use crate::{ReadError, NO_BODY};

pub(crate) const DAMAGED: ReadError = ReadError("The shape in this SolidWorks file is damaged and cannot be shown.");
pub(crate) const OLD: ReadError =
    ReadError("This SolidWorks file was saved by an early version in a form that cannot be read yet. Open it in a newer SolidWorks and save it again.");
/// The undo steps of a partition, kept next to it, hold no shape.
const DELTAS: &[u8] = b"(deltas)";
/// Where in a Parasolid header its description ends at the latest.
const HEADER: usize = 128;

/// The bodies of the configuration that was shown last, in `scene`.
pub fn read(file: &Container, mut scene: Scene) -> Result<Scene, ReadError> {
    let mut configurations: Vec<u32> = file.names().filter_map(configuration).collect();
    configurations.sort_unstable();
    configurations.dedup();
    // Without a list that says which one was shown last, the first with
    // bodies is.
    let active = file.stream("swXmlContents", "Features").and_then(|text| active(&text));
    if let Some(active) = active.filter(|active| configurations.contains(active)) {
        configurations = vec![active];
    }
    let root = scene.add_node(Node::new("Part", None));
    let mut found = Found::default();
    for n in configurations {
        found.add(&file.stream("Contents", &format!("Config-{n}-Partition")).unwrap_or_default(), &mut scene, root);
        if scene.meshes.is_empty() {
            found.add(&file.stream(&format!("Config-{n}-FeatureBodies"), "LocalBodies").unwrap_or_default(), &mut scene, root);
        }
        if !scene.meshes.is_empty() {
            single_body(&mut scene);
            return Ok(scene);
        }
    }
    Err(match found {
        Found { damaged: true, .. } => DAMAGED,
        Found { packed: true, streams: 0, .. } => OLD,
        _ => NO_BODY,
    })
}

/// The number of a configuration from the name of one of its streams.
fn configuration(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("Config-")?;
    let (number, kind) = rest.split_once('-')?;
    matches!(kind, "Partition" | "FeatureBodies").then_some(())?;
    number.parse().ok()
}

/// The number of the configuration that was shown last, from the list of them.
fn active(text: &[u8]) -> Option<u32> {
    let mut at = 0;
    while let Some(start) = find(text, b"<swConfiguration ", at, text.len()) {
        let end = find(text, b">", start, text.len())?;
        let element = &text[start..end];
        if find(element, b"swMostRecentConfiguration=\"YES\"", 0, element.len()).is_some() {
            let id = find(element, b" swID=\"", 0, element.len())? + 7;
            let digits = element[id..].iter().take_while(|b| b.is_ascii_digit()).count();
            return std::str::from_utf8(&element[id..id + digits]).ok()?.parse().ok();
        }
        at = end;
    }
    None
}

/// What the streams of a file held.
#[derive(Default)]
struct Found {
    /// Parasolid streams.
    streams: usize,
    /// Streams that are not packed in the way that is known.
    packed: bool,
    damaged: bool,
}

impl Found {
    /// Adds the bodies of every Parasolid stream in `data`. Each starts with
    /// the mark of packed data, after its length.
    fn add(&mut self, data: &[u8], scene: &mut Scene, root: u32) {
        self.packed |= !data.is_empty();
        let mut from = 0;
        while let Some(mark) = find(data, &PACKED, from, data.len()) {
            let length = mark.checked_sub(4).and_then(|at| u32_at(data, at)).map(|n| n as usize);
            let end = length.and_then(|n| mark.checked_add(n)).filter(|end| *end <= data.len() && *end > mark + PACKED.len());
            from = end.unwrap_or(mark + PACKED.len());
            let Some(stream) = unpack_frames(&data[mark + PACKED.len()..end.unwrap_or(data.len())]) else { continue };
            let head = &stream[..stream.len().min(HEADER)];
            if find(head, DELTAS, 0, head.len()).is_some() {
                continue;
            }
            self.streams += 1;
            match uniview_parasolid::read(&stream) {
                Ok(bodies) => add_under(scene, bodies, root),
                Err(_) => self.damaged = true,
            }
        }
    }
}

/// Adds the bodies of one stream below `root`, without the stream's own root.
fn add_under(scene: &mut Scene, bodies: Scene, root: u32) {
    let (meshes, start) = (scene.meshes.len() as u32, scene.nodes.len() as u32);
    let mut numbers = Vec::with_capacity(bodies.nodes.len());
    let mut skipped = 0;
    for mut node in bodies.nodes {
        if node.parent.is_none() && node.meshes.is_empty() {
            numbers.push(root);
            skipped += 1;
            continue;
        }
        numbers.push(start + numbers.len() as u32 - skipped);
        node.parent = Some(node.parent.and_then(|parent| numbers.get(parent as usize).copied()).unwrap_or(root));
        node.meshes.iter_mut().for_each(|mesh| *mesh += meshes);
        scene.nodes.push(node);
    }
    scene.meshes.extend(bodies.meshes);
    scene.notes.extend(bodies.notes);
}

/// A part of one body is shown as that body, as with a display mesh.
fn single_body(scene: &mut Scene) {
    if let [root, body] = &mut scene.nodes[..] {
        if body.placement == uniview_model::IDENTITY && root.meshes.is_empty() {
            root.meshes = std::mem::take(&mut body.meshes);
            root.color = body.color;
            scene.nodes.pop();
        }
    }
}
