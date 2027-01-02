//! The exact shape, for files without a display mesh. SolidWorks keeps its
//! bodies as Parasolid data, packed like its other streams: in the partition
//! of each configuration, or, for bodies that were brought in from other
//! files, in that configuration's list of imported bodies.

use uniview_model::{Node, Scene};

use crate::bytes::{find, u32_at};
use crate::container::{unpack_frames, Container, PACKED};
use crate::explode::{explode, is_packed};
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
    scene.pack_early();
    let root = scene.add_node(Node::new("Part", None));
    let mut found = Found::default();
    for n in configurations {
        found.add(&file.stream("Contents", &format!("Config-{n}-Partition")).unwrap_or_default(), &mut scene, root);
        if scene.mesh_count() == 0 {
            found.add(&file.stream(&format!("Config-{n}-FeatureBodies"), "LocalBodies").unwrap_or_default(), &mut scene, root);
        }
        if scene.mesh_count() > 0 {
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
        if self.add_old(data, scene, root).is_some() {
            return;
        }
        let mut from = 0;
        while let Some(mark) = find(data, &PACKED, from, data.len()) {
            let length = mark.checked_sub(4).and_then(|at| u32_at(data, at)).map(|n| n as usize);
            let end = length.and_then(|n| mark.checked_add(n)).filter(|end| *end <= data.len() && *end > mark + PACKED.len());
            from = end.unwrap_or(mark + PACKED.len());
            let Some(stream) = unpack_frames(&data[mark + PACKED.len()..end.unwrap_or(data.len())]) else { continue };
            self.add_stream(&stream, scene, root);
        }
    }

    /// The same in files from before about 2007, which pack them differently:
    /// each after its length. `None` when the data is of another kind.
    fn add_old(&mut self, data: &[u8], scene: &mut Scene, root: u32) -> Option<()> {
        let part = |at: usize| {
            let start = at.checked_add(4)?;
            let end = start.checked_add(u32_at(data, at)? as usize)?;
            data.get(start..end).filter(|part| is_packed(part)).map(|part| (part, end))
        };
        let (mut stream, mut next) = part(0)?;
        loop {
            match explode(stream) {
                Some(stream) => self.add_stream(&stream, scene, root),
                None => self.damaged = true,
            }
            (stream, next) = match part(next) {
                Some(more) => more,
                None => return Some(()),
            };
        }
    }

    fn add_stream(&mut self, stream: &[u8], scene: &mut Scene, root: u32) {
        let head = &stream[..stream.len().min(HEADER)];
        if find(head, DELTAS, 0, head.len()).is_some() {
            return;
        }
        self.streams += 1;
        self.damaged |= uniview_parasolid::add_to(stream, scene, Some(root)).is_err();
    }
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
