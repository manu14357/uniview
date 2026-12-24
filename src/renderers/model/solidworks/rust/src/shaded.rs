//! The models a drawing keeps for its shaded views, after the outlines of all
//! views: each with the path of its file, lights, and the display data that a
//! part or an assembly has as well.

use std::borrow::Cow;

use uniview_model::{Node, Placement, Scene, IDENTITY};

use crate::bytes::{find, u16_at, u32_at, utf16, Reader};
use crate::display::Display;
use crate::looks::Objects;
use crate::window::Window;

const TEXT: [u8; 3] = [0xff, 0xfe, 0xff];

/// The models from `at` on. Every node of a scene is one use of a part, with
/// its place in the whole model.
pub fn models(data: &[u8], at: usize, version: u32) -> Vec<Scene> {
    let starts = starts(data, at);
    let ends = starts.iter().skip(1).map(|start| start.at).chain([data.len()]);
    let mut objects = Objects::default();
    let models = starts.iter().zip(ends).map(|(start, end)| {
        if objects.knows_bodies() {
            objects.skip_model(start.lights, start.is_assembly);
        }
        model(&data[start.at..end], version, &mut objects)
    });
    models.collect()
}

fn model(data: &[u8], version: u32, objects: &mut Objects) -> Scene {
    let mut scene = Scene::default();
    let display = Display::read_next(None, Window::whole(Cow::Borrowed(data)), version, &mut scene, None, objects);
    let mut add = |part: usize, placement: Placement, color| {
        let Some(meshes) = display.parts[part].meshes.as_ref().filter(|meshes| !meshes.is_empty()) else { return };
        let node = Node { placement, color, ..Node::new("", None) };
        scene.nodes.extend(meshes.iter().map(|(mesh, own)| Node { meshes: vec![*mesh], color: color.or(*own), ..node.clone() }));
    };
    display.own.iter().for_each(|part| add(*part, IDENTITY, None));
    display.uses.iter().filter_map(|one| Some((one.part?, one))).for_each(|(part, one)| add(part, one.placement, one.color));
    scene
}

struct Start {
    at: usize,
    /// Those that no model before it has.
    lights: u16,
    is_assembly: bool,
}

/// Where each model starts: the path of its file, then two numbers, how many
/// lights there are, and the first of these. A model with the lights of one
/// before it only has their numbers.
fn starts(data: &[u8], mut at: usize) -> Vec<Start> {
    let mut starts = Vec::new();
    while let Some(start) = find(data, &TEXT, at, data.len()) {
        at = start + 1;
        let mut reader = Reader::new(data, start);
        let Some(text) = reader.raw_text() else { continue };
        let path = utf16(&text[text.len().saturating_sub(14)..]).to_lowercase();
        let is_assembly = path.ends_with(".sldasm");
        let end = reader.at;
        // A part that was imported has no path, and then what comes next has to be clear.
        let is_imported = path.is_empty() && u16_at(data, end + 8).is_some_and(|first| first & 0x8000 != 0);
        if !(is_assembly || path.ends_with(".sldprt") || is_imported) || u16_at(data, end) != Some(0) || u32_at(data, end + 2) != Some(1) {
            continue;
        }
        let (Some(lights), Some(first)) = (u16_at(data, end + 6), u16_at(data, end + 8)) else { continue };
        let is_new = first & 0x8000 != 0;
        if is_new || (first != 0 && lights < 100) {
            starts.push(Start { at: end, lights: if is_new { lights } else { 0 }, is_assembly });
        }
    }
    starts
}
