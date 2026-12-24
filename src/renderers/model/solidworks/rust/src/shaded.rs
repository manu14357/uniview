//! The models a drawing keeps for its shaded views, after the outlines of all
//! views: each with the path of its file, lights, and the display data that a
//! part or an assembly has as well.

use std::borrow::Cow;

use uniview_model::{Node, Placement, Scene, IDENTITY};

use crate::bytes::{find, u16_at, u32_at, utf16, Reader};
use crate::display::Display;
use crate::window::Window;

const TEXT: [u8; 3] = [0xff, 0xfe, 0xff];

/// The models from `at` on. Every node of a scene is one use of a part, with
/// its place in the whole model.
pub fn models(data: &[u8], at: usize, version: u32) -> Vec<Scene> {
    let starts = starts(data, at);
    let ends = starts.iter().skip(1).copied().chain([data.len()]);
    starts.iter().zip(ends).map(|(start, end)| model(&data[*start..end], version)).collect()
}

fn model(data: &[u8], version: u32) -> Scene {
    let mut scene = Scene::default();
    let display = Display::read(None, Window::whole(Cow::Borrowed(data)), version, &mut scene, None);
    let mut add = |part: usize, placement: Placement, color| {
        let Some(meshes) = display.parts[part].meshes.as_ref().filter(|meshes| !meshes.is_empty()) else { return };
        let node = Node { placement, color, ..Node::new("", None) };
        scene.nodes.extend(meshes.iter().map(|(mesh, own)| Node { meshes: vec![*mesh], color: color.or(*own), ..node.clone() }));
    };
    display.own.iter().for_each(|part| add(*part, IDENTITY, None));
    display.uses.iter().filter_map(|one| Some((one.part?, one))).for_each(|(part, one)| add(part, one.placement, one.color));
    scene
}

/// Where each model starts: the path of its file, then two numbers, how many
/// lights there are, and the first of these.
fn starts(data: &[u8], mut at: usize) -> Vec<usize> {
    let mut starts = Vec::new();
    while let Some(start) = find(data, &TEXT, at, data.len()) {
        at = start + 1;
        let mut reader = Reader::new(data, start);
        let is_model = reader.raw_text().is_some_and(|text| {
            let path = utf16(&text[text.len().saturating_sub(14)..]).to_lowercase();
            path.ends_with(".sldprt") || path.ends_with(".sldasm")
        });
        let end = reader.at;
        let is_light = |tag: u16| tag & 0x8000 != 0;
        if is_model && u16_at(data, end) == Some(0) && u32_at(data, end + 2) == Some(1) && u16_at(data, end + 8).is_some_and(is_light) {
            starts.push(end);
        }
    }
    starts
}
