//! The parts an assembly is made of, the files they are in and where it puts
//! them.

use std::collections::{HashMap, HashSet};

use uniview_model::{Node, Placement, Scene};

use crate::bytes::{matrix_at, placement_at, text, u16_at, u32_at, utf16};
use crate::container::Container;
use crate::display::{State, States};

/// The viewer could not show more.
const MAX_NODES: usize = 200_000;
/// The word every object and attribute starts with.
const MARK: u16 = 0x5151;

/// The parts of an assembly, or `None` for a file that has none.
pub(crate) fn read(container: &Container) -> Option<Scene> {
    let parts = parts(&container.stream("JAsmRefAttr")?);
    if parts.is_empty() {
        return None;
    }
    let placements = placements(container, &parts);
    if placements.is_empty() {
        return None;
    }
    let states = container.stream("IOT/Default").map(|stream| States::read(&stream));
    let states: HashMap<u32, &State> = states.iter().flat_map(|s| &s.parts).map(|s| (s.part, s)).collect();
    let structure = container.stream("Preview/Structure/IDS").map(|stream| Structure::read(&stream)).unwrap_or_default();
    let suppressed = suppressed(container, &parts);

    let mut scene = Scene { version: "Solid Edge".into(), ..Scene::default() };
    scene.pack_early();
    let root = scene.add_node(Node::new("Assembly", None));
    let mut files: HashMap<u32, Option<String>> = HashMap::new();
    let mut inside = Inside::default();
    let (mut unplaced, mut stored_inside) = (0, 0);
    for part in &parts {
        let Some(placement) = placements.get(&part.number) else {
            unplaced += 1;
            continue;
        };
        let file = files.entry(part.site).or_insert_with(|| file(container, part.site)).clone();
        let state = states.get(&part.number);
        let mut node = Node::new(&part.name, Some(root));
        node.placement = *placement;
        node.visible = state.map_or(!suppressed.contains(&part.number), |state| !state.is_hidden);
        match state.and_then(|state| Some((structure.adjusted(TOP, state)?, state))) {
            Some((file, state)) => {
                let node = scene.add_node(node);
                unplaced += structure.add_parts(&mut scene, node, file, &state.parts);
            }
            None if file.is_none() => {
                let node = scene.add_node(node);
                stored_inside += usize::from(!inside.add(container, part.site, &mut scene, node));
            }
            None => {
                node.missing = file;
                scene.add_node(node);
            }
        }
        scene.look();
    }
    let nodes = &mut scene.nodes[1..];
    if nodes.iter().filter(|node| node.parent == Some(root)).all(|node| !node.visible) {
        nodes.iter_mut().for_each(|node| node.visible = true);
    }
    note(&mut scene, unplaced, "could not be placed and");
    note(&mut scene, stored_inside, "stored inside the assembly");
    Some(scene)
}

/// Parts kept inside the assembly, each read once.
#[derive(Default)]
struct Inside {
    /// The nodes of each part, with their meshes already in the scene.
    parts: HashMap<u32, Option<Vec<Node>>>,
}

impl Inside {
    /// Puts a part under a node; false if there is none to show.
    fn add(&mut self, container: &Container, site: u32, scene: &mut Scene, under: u32) -> bool {
        let nodes = self.parts.entry(site).or_insert_with(|| {
            let mut part = Scene::default();
            crate::part(container, &format!("JSite{site}/"), &mut part)?;
            let meshes = scene.mesh_count() as u32;
            for mesh in part.meshes {
                scene.add_mesh(mesh);
            }
            scene.notes.extend(part.notes);
            let shifted = |mut node: Node| {
                node.meshes.iter_mut().for_each(|mesh| *mesh += meshes);
                node
            };
            Some(part.nodes.into_iter().map(shifted).collect())
        });
        let Some(nodes) = nodes else { return false };
        let first = scene.nodes.len() as u32;
        for node in nodes.iter() {
            let parent = Some(node.parent.map_or(under, |parent| parent + first));
            scene.add_node(Node { parent, ..node.clone() });
        }
        true
    }
}

fn note(scene: &mut Scene, count: usize, what: &str) {
    match count {
        0 => {}
        1 => scene.notes.push(format!("1 part {what} is not shown.")),
        n => scene.notes.push(format!("{n} parts {what} are not shown.")),
    }
}

/// Longest name of a file in bytes. A name is copied for every use of the
/// file, and a broken file could ask for more memory than there is.
const MAX_NAME: usize = 1024;

/// One use of a part in the assembly.
#[derive(Debug, PartialEq, Eq)]
struct Part {
    number: u32,
    /// The link to its file. All uses of a file share it.
    site: u32,
    /// For example "Wheel.par:2".
    name: String,
}

/// The attributes every part has: its number, its link and its name.
fn parts(stream: &[u8]) -> Vec<Part> {
    let mut at = 8;
    let count = u32_at(stream, 4).unwrap_or(0) as usize;
    let next = || {
        let length = u32_at(stream, at + 14)? as usize;
        let values = stream.get(at + 18..)?.get(..length)?;
        let is_attribute = u16_at(stream, at)? == MARK;
        at += 18 + length;
        is_attribute.then_some(values)
    };
    std::iter::from_fn(next).take(count).filter_map(part).collect()
}

fn part(values: &[u8]) -> Option<Part> {
    // The values start with the places of all of them.
    let place = |i: usize| u16_at(values, 2 * i).map(usize::from);
    let number = |i: usize| u32_at(values, place(i)?);
    let name = text(values.get(place(4)?..place(5)?)?);
    Some(Part { number: number(0)?, site: number(1)?, name })
}

/// Where the assembly puts its parts. A part is an object in `PSMcluster0`,
/// and the maps say where in it an object is.
fn placements(container: &Container, parts: &[Part]) -> HashMap<u32, Placement> {
    let objects = container.stream("PSMcluster0").unwrap_or_default();
    let sites: HashMap<u32, u32> = parts.iter().map(|part| (part.number, part.site)).collect();
    let maps = container.folder("PSMSPACEMAP/");
    maps.flat_map(|(_, map)| places(&map).collect::<Vec<_>>())
        .filter_map(|(number, place)| {
            let object = objects.get(place..)?;
            let is_object = u16_at(object, 0)? == MARK && u32_at(object, 4)? == number;
            let placement = placement(object, *sites.get(&number)?)?;
            is_object.then_some((number, placement))
        })
        .collect()
}

/// The number of every object and its place.
fn places(map: &[u8]) -> impl Iterator<Item = (u32, usize)> + '_ {
    let free = u16_at(map, 10).unwrap_or(0);
    let mut at = 12 + 2 * usize::from(free);
    std::iter::from_fn(move || {
        let entry = map.get(at..)?;
        at += 2 + usize::from(u16_at(entry, 0)?);
        Some((u32_at(entry, 6)?, u32_at(entry, 2)? as usize))
    })
}

/// The link of the part comes 12 bytes before its placement. Both start at
/// one of two places, which depends on the version.
fn placement(object: &[u8], site: u32) -> Option<Placement> {
    let link = [113, 101].into_iter().find(|at| u32_at(object, *at) == Some(site))?;
    placement_at(object, link + 12)
}

/// The name of the file that a link leads to.
fn file(container: &Container, site: u32) -> Option<String> {
    let path = path(&container.stream(&format!("JSite{site}/\u{1}Ole"))?)?;
    let name = path.rsplit(['\\', '/']).next()?;
    (1..=MAX_NAME).contains(&name.len()).then(|| name.to_owned())
}

/// The path in an OLE file moniker: first in one byte a character and with
/// long names cut short, and then, if there is need, in full.
fn path(link: &[u8]) -> Option<String> {
    const FILE_MONIKER: [u8; 16] = [3, 3, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
    let moniker = link.get(12..)?;
    moniker.starts_with(&FILE_MONIKER).then_some(())?;
    let length = u32_at(moniker, 18)? as usize;
    let rest = moniker.get(22..)?.get(length..)?;
    let short = text(&moniker[22..22 + length]);
    let full = u32_at(rest, 24).filter(|size| *size > 0).and_then(|_| {
        let length = u32_at(rest, 28)? as usize;
        rest.get(34..)?.get(..length).map(utf16)
    });
    Some(full.unwrap_or(short))
}

/// Parts that are missing in the list newer versions store for previews. One
/// that `IOT/Default` does not have either is switched off.
fn suppressed(container: &Container, parts: &[Part]) -> HashSet<u32> {
    let Some(states) = container.stream("Preview/Structure/IOT").map(|stream| States::read(&stream)) else { return HashSet::new() };
    let used: HashSet<u32> = states.parts.iter().map(|state| state.part).collect();
    let all: HashSet<u32> = parts.iter().map(|part| part.number).collect();
    // Some lists are empty or older than the parts.
    let is_current = states.is_whole && !used.is_empty() && used.is_subset(&all);
    if is_current { &all - &used } else { HashSet::new() }
}

/// The assembly itself among the files of [`Structure`].
const TOP: u32 = 1;

/// The parts of the assembly and of all its subassemblies, by the file they
/// are used in. Newer versions store it for previews.
#[derive(Default)]
struct Structure {
    files: HashMap<u32, Uses>,
}

#[derive(Default)]
struct Uses {
    parts: Vec<Use>,
    /// Where in `parts` the part with a number is.
    index: HashMap<u32, usize>,
}

struct Use {
    number: u32,
    /// The file of the part, as a number of this list.
    file: u32,
    placement: Placement,
    /// The name of the file, with or without ":1" for the first use.
    name: String,
}

impl Structure {
    fn read(stream: &[u8]) -> Self {
        let mut structure = Self::default();
        structure.fill(stream);
        structure
    }

    fn fill(&mut self, stream: &[u8]) -> Option<()> {
        const FILE: usize = 64;
        let mut at = 16;
        expect(stream, &mut at, "Sites")?;
        let files = u32_at(stream, at)?;
        at += 12;
        for _ in 0..files {
            expect(stream, &mut at, "Site")?;
            at += FILE;
        }
        expect(stream, &mut at, "Atts")?;
        while let (Some(file), Some(count)) = (u32_at(stream, at), u32_at(stream, at + 4)) {
            at += 8;
            let mut uses = Uses::default();
            for _ in 0..count {
                expect(stream, &mut at, "Att")?;
                let (file, number) = (u32_at(stream, at)?, u32_at(stream, at + 4)?);
                let placement = matrix_at(stream, at + 12)?;
                at += 12 + 128;
                uses.index.insert(number, uses.parts.len());
                uses.parts.push(Use { number, file, placement, name: string(stream, &mut at)? });
            }
            self.files.insert(file, uses);
        }
        Some(())
    }

    /// The file of a subassembly, if its parts are not where that file has
    /// them. This list leaves out a few parts. If it does not have most of
    /// them, it is older than the assembly.
    fn adjusted(&self, assembly: u32, state: &State) -> Option<u32> {
        let uses = self.files.get(&assembly)?;
        let file = uses.parts[*uses.index.get(&state.part)?].file;
        let parts = &self.files.get(&file)?.index;
        let known = state.parts.iter().filter(|state| parts.contains_key(&state.part)).count();
        (state.is_adjusted() && 2 * known > state.parts.len()).then_some(file)
    }

    /// Adds the parts of a subassembly the way `states` has them and returns
    /// how many of them are not in this list.
    fn add_parts(&self, scene: &mut Scene, parent: u32, file: u32, states: &[State]) -> usize {
        let Some(uses) = self.files.get(&file) else { return 0 };
        let mut unknown = states.iter().filter(|state| !uses.index.contains_key(&state.part)).count();
        let states: HashMap<u32, &State> = states.iter().map(|state| (state.part, state)).collect();
        for part in &uses.parts {
            if scene.nodes.len() >= MAX_NODES {
                break;
            }
            let state = states.get(&part.number);
            let mut node = Node::new(&part.name, Some(parent));
            node.placement = state.and_then(|state| state.placement).unwrap_or(part.placement);
            node.visible = state.is_none_or(|state| !state.is_hidden);
            match state.and_then(|state| Some((self.adjusted(file, state)?, state))) {
                Some((file, state)) => {
                    let node = scene.add_node(node);
                    unknown += self.add_parts(scene, node, file, &state.parts);
                }
                None => {
                    node.missing = Some(part.name.split(':').next().unwrap_or_default().to_owned());
                    scene.add_node(node);
                }
            }
        }
        unknown
    }
}

fn expect(stream: &[u8], at: &mut usize, name: &str) -> Option<()> {
    (string(stream, at)? == name).then_some(())
}

/// Text with the number of its characters in front.
fn string(stream: &[u8], at: &mut usize) -> Option<String> {
    let length = 2 * (u32_at(stream, *at)? as usize).min(MAX_NAME);
    let text = stream.get(*at + 4..)?.get(..length)?;
    *at += 4 + length;
    Some(utf16(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::tests::file as compound;

    const WHEEL: u32 = 20;
    const FRAME: u32 = 21;

    fn numbers(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// The attribute every part has.
    fn attributes(parts: &[(u32, u32, &str)]) -> Vec<u8> {
        let mut bytes = numbers(&[0x6c90_f544, parts.len() as u32]);
        for (number, site, name) in parts {
            let mut name = wide(name);
            name.extend([0, 0]);
            let end = 34 + name.len() as u16;
            let mut values: Vec<u8> = [18, 22, 26, 30, 34, end, end, end, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
            values.extend(numbers(&[*number, *site, 0xa000_0016, 1]));
            values.extend(name);
            bytes.extend([0x51, 0x51, 0x0d, 0]);
            bytes.extend(numbers(&[0x8001, *number]));
            bytes.extend([2, 0]);
            bytes.extend(numbers(&[values.len() as u32]));
            bytes.extend(values);
        }
        bytes
    }

    /// The objects of the parts, `tail` bytes before their links, and the map.
    fn objects(parts: &[(u32, u32, f64)], tail: usize) -> (Vec<u8>, Vec<u8>) {
        let mut objects = numbers(&[0x6c90_f544, parts.len() as u32]);
        let mut map = b"sseg".to_vec();
        for value in [parts.len() as u16, 0, 9, 1, 77] {
            map.extend(value.to_le_bytes());
        }
        for (number, site, shift) in parts {
            map.extend([24, 0]);
            map.extend(numbers(&[objects.len() as u32, *number, 0, 0x40, 0, 0]));
            let start = objects.len();
            objects.extend([0x51, 0x51, 1, 0]);
            objects.extend(numbers(&[*number]));
            objects.resize(start + tail, 0);
            objects.extend(numbers(&[*site, 0, 0]));
            for value in [1., 0., 0., 0., 1., 0., 0., 0., 1., *shift, 0., 0., 1.] {
                objects.extend(f64::to_le_bytes(value));
            }
        }
        (objects, map)
    }

    /// A link to a file, with its long name when it has one.
    fn link(short: &str, long: Option<&str>) -> Vec<u8> {
        let mut bytes = vec![0; 12];
        bytes.extend([3, 3, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46, 0, 0]);
        bytes.extend(numbers(&[short.len() as u32 + 1]));
        bytes.extend(short.as_bytes());
        bytes.extend([0, 0xff, 0xff, 0xad, 0xde]);
        bytes.extend([0; 20]);
        match long.map(wide) {
            Some(long) => {
                bytes.extend(numbers(&[long.len() as u32 + 6, long.len() as u32]));
                bytes.extend([3, 0]);
                bytes.extend(long);
            }
            None => bytes.extend(numbers(&[0])),
        }
        bytes
    }

    fn list(entries: &[[u32; 3]]) -> Vec<u8> {
        let mut words = vec![2, 0x8000_0000, 0, 0, entries.len() as u32];
        words.extend(entries.as_flattened());
        numbers(&words)
    }

    /// Two wheels and a frame.
    fn bike(tail: usize) -> Vec<(&'static str, Vec<u8>)> {
        let (objects, map) = objects(&[(5, WHEEL, 0.0), (6, WHEEL, 0.5), (7, FRAME, -0.25)], tail);
        vec![
            ("JAsmRefAttr", attributes(&[(5, WHEEL, "Wheel.par:1"), (6, WHEEL, "Wheel.par:2"), (7, FRAME, "Främe.asm:1")])),
            ("PSMcluster0", objects),
            ("PSMspacemap/0x00000000", map),
            ("JSite20/\u{1}Ole", link("C:\\Bike\\WHEEL~1.PAR", Some("C:\\Bike\\Wheel round.par"))),
            ("JSite21/\u{1}Ole", link("\\\\server\\Frame.asm", None)),
            ("IOT/Default", list(&[[0x4000_0000, 0, 5], [0x4000_0002, 0, 6], [0x4000_0000, 0, 7]])),
        ]
    }

    fn open(streams: &[(&str, Vec<u8>)]) -> Option<Scene> {
        read(&Container::open(&compound(streams))?)
    }

    #[test]
    fn places_the_files_of_the_parts() {
        for tail in [113, 101] {
            let scene = open(&bike(tail)).unwrap();
            let parts: Vec<_> = scene.nodes[1..]
                .iter()
                .map(|n| (n.name.as_str(), n.parent, n.missing.as_deref(), n.placement[0][3], n.visible))
                .collect();
            assert_eq!(
                parts,
                [
                    ("Wheel.par:1", Some(0), Some("Wheel round.par"), 0.0, true),
                    ("Wheel.par:2", Some(0), Some("Wheel round.par"), 500.0, false),
                    ("Främe.asm:1", Some(0), Some("Frame.asm"), -250.0, true),
                ]
            );
            assert!(scene.notes.is_empty());
        }
    }

    #[test]
    fn parts_that_are_switched_off_are_hidden() {
        let shown = |known: &[[u32; 3]], previewed: &[[u32; 3]]| {
            let mut streams = bike(113);
            streams[5].1 = list(known);
            streams.push(("Preview/Structure/IOT", list(previewed)));
            open(&streams).unwrap().nodes[1..].iter().map(|n| n.visible).collect::<Vec<_>>()
        };
        let [wheel, hidden, frame] = [[0x4000_0000, 0, 5], [0x4000_0002, 0, 6], [0x4000_0000, 0, 7]];
        assert_eq!(shown(&[hidden], &[wheel, hidden]), [true, false, false]);
        assert_eq!(shown(&[hidden, frame], &[wheel, hidden]), [true, false, true]);
        // A list that is empty or of other parts says nothing.
        assert_eq!(shown(&[hidden], &[]), [true, false, true]);
        assert_eq!(shown(&[hidden], &[wheel, [0x4000_0000, 0, 99]]), [true, false, true]);
    }

    #[test]
    fn all_hidden_parts_are_shown() {
        let mut streams = bike(113);
        streams[5].1 = list(&[[2, 0, 5], [2, 0, 6], [2, 0, 7]]);
        assert!(open(&streams).unwrap().nodes.iter().all(|n| n.visible));
    }

    #[test]
    fn an_adjustable_subassembly_has_its_parts_where_they_are_here() {
        let matrix = |shift: f64| {
            let rows = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [shift, 0., 0., 1.]];
            rows.as_flattened().iter().flat_map(|n: &f64| n.to_le_bytes()).collect::<Vec<_>>()
        };
        let string = |text: &str| [numbers(&[text.len() as u32]), wide(text)].concat();
        let part = |site: u32, number: u32, name: &str| {
            [string("Att"), numbers(&[site, number, 0]), matrix(0.1), string(name)].concat()
        };
        let file = || [string("Site"), vec![0; 64]].concat();
        let structure = [
            numbers(&[1, 3, 2, 1]),
            string("Sites"),
            numbers(&[2, 1, 1]),
            file(),
            file(),
            string("Atts"),
            numbers(&[1, 1]),
            part(3, 7, "Frame.asm:1"),
            numbers(&[3, 2]),
            part(4, 30, "Tube.par:1"),
            part(4, 31, "tube.par"),
        ];
        let states = [
            numbers(&[2, 0x8000_0000, 0, 0, 1, 0x8000_0000, 0, 7, 3, 0x4000_0400, 0, 30]),
            matrix(0.7),
            numbers(&[0x4000_0002, 0, 31, 0x4000_0000, 0, 32]),
        ];
        let mut streams = bike(113);
        streams[5].1 = states.concat();
        streams.push(("Preview/Structure/IDS", structure.concat()));
        let scene = open(&streams).unwrap();
        assert_eq!((scene.nodes.len(), scene.nodes[3].missing.as_deref()), (6, None));
        assert_eq!(scene.notes, ["1 part could not be placed and is not shown."]);
        let tubes: Vec<_> = scene.nodes[4..]
            .iter()
            .map(|n| (n.name.as_str(), n.parent, n.missing.as_deref(), n.placement[0][3], n.visible))
            .collect();
        assert_eq!(
            tubes,
            [
                ("Tube.par:1", Some(3), Some("Tube.par"), 700.0, true),
                ("tube.par", Some(3), Some("tube.par"), 100.0, false),
            ]
        );
    }

    #[test]
    fn says_which_parts_are_left_out() {
        let mut streams = bike(113);
        streams.remove(4);
        let map = streams[2].1.clone();
        // Without the last entry of the map, the frame has no place.
        streams[2].1 = map[..map.len() - 26].to_vec();
        assert_eq!(open(&streams).unwrap().notes, ["1 part could not be placed and is not shown."]);
        streams[2].1 = map;
        assert_eq!(open(&streams).unwrap().notes, ["1 part stored inside the assembly is not shown."]);
    }

    #[test]
    fn broken_streams_do_no_harm() {
        let streams = bike(113);
        for (i, (_, bytes)) in streams.iter().enumerate() {
            for end in 0..bytes.len() {
                let mut streams = streams.clone();
                streams[i].1.truncate(end);
                open(&streams);
                streams[i].1.resize(bytes.len(), 0xff);
                open(&streams);
            }
        }
        assert!(open(&streams[1..]).is_none());
        assert!(open(&streams[..1]).is_none());
    }
}
