//! Reads files that the tests write themselves, laid out as eDrawings does.

use miniz_oxide::deflate::compress_to_vec_zlib;
use uniview_edrawings::read;
use uniview_model::Scene;

const MOUNT: &str = "/include library/model_0_include";

/// The records of a HOOPS stream.
#[derive(Default)]
struct Stream(Vec<u8>);

impl Stream {
    fn put(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    fn text(self, opcode: u8, text: &str) -> Self {
        self.put(&[opcode, text.len() as u8]).put(text.as_bytes())
    }

    fn numbers(self, numbers: &[f32]) -> Self {
        numbers.iter().fold(self, |stream, n| stream.put(&n.to_le_bytes()))
    }

    fn segment(self, name: &str, inside: impl FnOnce(Self) -> Self) -> Self {
        inside(self.text(b'(', name)).put(b")")
    }

    fn include(self, path: &str) -> Self {
        self.text(b'<', path)
    }

    fn shift(self, x: f32, y: f32, z: f32) -> Self {
        let rows = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, y, z];
        self.put(b"%").numbers(&rows)
    }

    fn color(self, color: [u8; 3]) -> Self {
        self.put(b"~\x01").put(&color)
    }

    /// How much light passes, as one channel of a colour record.
    fn transmission(self, share: u8) -> Self {
        self.put(b"\"\x01\x08\0").put(&[share; 3])
    }

    /// Keeps the colours below from applying to faces.
    fn lock(self) -> Self {
        let options = [0x10_0000u32, 0x10_0000, 4, 4, 1, 1];
        options.iter().fold(self.put(b"R"), |stream, n| stream.put(&n.to_le_bytes())).put(&[1, 0, 1, 0])
    }

    fn hide(self) -> Self {
        self.put(b"V\x01\x00")
    }

    fn options(self, list: &str) -> Self {
        self.put(b"U").put(&(list.len() as u16).to_le_bytes()).put(list.as_bytes())
    }

    /// An empty shell, to be filled at the end of the stream.
    fn place_for_shell(self) -> Self {
        self.put(b"S\x80\x02\0\0q")
    }

    /// A square of 1 by 1 as one strip, with normals as packed angles.
    fn square(self, tag: u32) -> Self {
        let points = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0];
        // 12 bits each: 3/4 of the way around Y and half the way down from it.
        let angles = (0..4).flat_map(|_| [3071u32, 2048]);
        let bits = angles.fold(0u128, |bits, angle| bits << 12 | u128::from(angle));
        let words = (0..3).map(|i| (bits >> (64 - 32 * i)) as u32);
        let stream = self.put(b"S\x0c").put(&tag.to_le_bytes()).put(b"\0\x04\0\0\0").numbers(&points);
        let stream = stream.put(b"\x01\x06\0\0\0\x08\x04\x00\x01\x02\x03").put(b"\x01\x07\x0c\x0c\0\0\0");
        words.fold(stream, |stream, word| stream.put(&word.to_le_bytes())).put(b"\0")
    }

    /// The compressed stream, with the record eDrawings starts its own with.
    fn stream(self) -> Vec<u8> {
        let mut own = vec![0xbe, 0, 0, 0, 0];
        own.extend([0; 1 + 64 + 4 + 1 + 16]);
        own.push(MOUNT.len() as u8);
        own.extend(MOUNT.as_bytes());
        let inner = Self::default().put(b"[").put(&(own.len() as u32).to_le_bytes()).put(&own).put(b"]").put(&self.0).put(b"z");
        Self::default().put(b";; HSF V19.10 \nI\0\0\0\0Z").put(&compress_to_vec_zlib(&inner.0, 6)).put(b"\0").0
    }

    fn file(self) -> Vec<u8> {
        zip(&[("preview.jpg", b"no picture"), ("eModel", &self.stream())])
    }

    fn scene(self) -> Scene {
        read(&self.file()).unwrap()
    }
}

/// A ZIP container with stored entries.
fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut file, mut directory) = (Vec::new(), Vec::new());
    for (name, data) in entries {
        let offset = file.len() as u32;
        let size = (data.len() as u32).to_le_bytes();
        // Method, time and checksum, then the sizes and an empty extra field.
        let common = [&[0; 10], &size[..], &size, &(name.len() as u16).to_le_bytes(), &[0, 0]].concat();
        file.extend([&b"PK\x03\x04\x14\0\0\0"[..], &common, name.as_bytes(), data].concat());
        directory.extend([&b"PK\x01\x02\x14\0\x14\0\0\0"[..], &common].concat());
        directory.extend([0; 10]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (start, size) = (file.len() as u32, directory.len() as u32);
    file.extend(&directory);
    file.extend([b"PK\x05\x06\0\0\0\0", &[entries.len() as u8, 0, entries.len() as u8, 0][..]].concat());
    file.extend([size.to_le_bytes(), start.to_le_bytes()].concat());
    file.extend([0, 0]);
    file
}

/// What a configuration shows, inside the segments around it.
fn model(components: impl FnOnce(Stream) -> Stream) -> Stream {
    Stream::default().segment("config0", |s| {
        s.segment("sheet0", |s| s.segment("view0", |s| s.segment("3dModel", |s| s.segment("includes", components))))
    })
}

fn component(stream: Stream, index: usize, name: &str, x: f32, attributes: impl FnOnce(Stream) -> Stream) -> Stream {
    stream.segment(&format!("assempart{index}"), |s| {
        attributes(s.options(&format!("name={name},path=`C:\\a, b`")))
            .segment("part", |s| s.shift(x, 0.0, 0.0).include(&format!("{MOUNT}/shared/body0")))
    })
}

/// The body all components show, and its triangles at the end.
fn with_body(stream: Stream, attributes: impl FnOnce(Stream) -> Stream) -> Stream {
    stream
        .segment("shared", |s| s.segment("body0", |s| attributes(s).segment("body0sub0", Stream::place_for_shell)))
        .segment("?Include Library/references", |s| s.square(0))
}

fn names(scene: &Scene) -> Vec<(&str, Option<u32>, bool)> {
    scene.nodes.iter().map(|node| (node.name.as_str(), node.parent, node.visible)).collect()
}

#[test]
fn places_one_body_twice() {
    let parts = model(|s| component(component(s, 1, "Lid-2", 3.0, |s| s), 0, "Lid-1", 1.0, |s| s));
    let parts = parts.segment("reference", |s| s.options("refname=C:\\work\\Box.SLDASM"));
    let scene = with_body(parts, |s| s.color([10, 20, 30])).scene();
    assert_eq!(names(&scene), [("Box", None, true), ("Lid-1", Some(0), true), ("Lid-2", Some(0), true)]);
    assert_eq!(scene.nodes.iter().map(|node| node.placement[0][3]).collect::<Vec<_>>(), [0.0, 1000.0, 3000.0]);
    assert_eq!((&scene.nodes[1].meshes[..], &scene.nodes[2].meshes[..]), (&[0][..], &[0][..]));

    let [mesh] = &scene.meshes[..] else { panic!("{} meshes", scene.meshes.len()) };
    assert_eq!(mesh.positions, [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 1000.0, 0.0], [1000.0, 1000.0, 0.0]]);
    assert_eq!(mesh.triangles, [[0, 1, 2], [2, 1, 3]]);
    assert_eq!(mesh.colors, [[10, 20, 30, 255]; 4]);
    for normal in &mesh.normals {
        assert!(normal[2].abs() > 0.999, "{normal:?}");
    }
    // The diagonal is inside the face.
    let lines = mesh.edges.as_ref().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].len(), 5);
    assert!(scene.y_up && scene.notes.is_empty(), "{:?}", scene.notes);
    assert_eq!(scene.version, "eDrawings (HSF 19.10)");
}

#[test]
fn a_component_hides_and_recolours_its_bodies() {
    let parts = model(|s| {
        let s = component(s, 2, "Plain", 0.0, |s| s.color([1, 1, 1]));
        let s = component(s, 1, "Red", 0.0, |s| s.color([255, 0, 0]).lock());
        component(s, 0, "Hidden", 0.0, Stream::hide)
    });
    let scene = with_body(parts, |s| s.color([10, 20, 30]).transmission(0xbf)).scene();
    let shown: Vec<_> = scene.nodes[1..].iter().map(|node| (&*node.name, node.visible, node.color)).collect();
    assert_eq!(shown, [("Hidden", false, None), ("Red", true, Some([255, 0, 0, 64])), ("Plain", true, None)]);
    assert_eq!(scene.meshes.len(), 1);
    assert_eq!(scene.meshes[0].colors[0], [10, 20, 30, 64]);
}

#[test]
fn a_body_without_a_colour_takes_that_of_its_component() {
    let parts = model(|s| {
        let s = component(s, 1, "Green", 0.0, |s| s.color([0, 255, 0]));
        component(s, 0, "Blue", 0.0, |s| s.color([0, 0, 255]))
    });
    let scene = with_body(parts, |s| s).scene();
    let colors: Vec<_> = scene.nodes[1..].iter().map(|node| scene.meshes[node.meshes[0] as usize].colors[0]).collect();
    assert_eq!(colors, [[0, 0, 255, 255], [0, 255, 0, 255]]);
}

#[test]
fn units_configurations_and_bodies_have_names() {
    let shape = |s: Stream| s.place_for_shell();
    let part = |s: Stream| {
        s.segment("sheet0", |s| s.segment("part", |s| s.segment("b", |s| shape(s.options("name=Pad"))).segment("a", |s| shape(s.options("name=Rib")))))
    };
    let stream = Stream::default()
        .options("model_units=25.4")
        .segment("config1", |s| part(s.options("name=Large")))
        .segment("config0", |s| s.hide().segment("sheet0", shape))
        .segment("?Include Library/references", |s| s.square(0).square(1));
    let scene = stream.scene();
    assert_eq!(names(&scene), [("Model", None, true), ("Rib", Some(0), true), ("Pad", Some(0), true)]);
    assert!((scene.meshes[0].positions[1][0] - 25.4).abs() < 1e-6);
    assert_eq!(scene.notes, ["The file holds 2 configurations. The first that is not hidden, \"Large\" is shown."]);
}

#[test]
fn an_include_of_itself_ends() {
    let stream = model(|s| component(s, 0, "Loop", 1.0, |s| s.include("../includes")));
    let scene = with_body(stream, |s| s).scene();
    assert!(scene.nodes.len() < 10);
}

#[test]
fn says_what_a_file_is_not() {
    let reason = |bytes: &[u8]| read(bytes).unwrap_err().to_string();
    assert_eq!(reason(b"PK\x03\x04"), "This file is not an eDrawings file, or it is damaged.");
    let drawing = model(|s| s).segment("2dModel", |s| s.put(b"l").numbers(&[0.0; 6]));
    assert_eq!(reason(&drawing.file()), "This eDrawings file holds a drawing and no 3D model.");
    assert_eq!(reason(&model(|s| s).file()), "This eDrawings file holds no 3D shape that can be shown.");
    let unknown = model(|s| s).put(b"\x7f");
    assert_eq!(reason(&unknown.file()), "This eDrawings file uses records that are not supported yet, so it cannot be shown.");
}

#[test]
fn opens_a_stream_without_a_container() {
    let stream = with_body(model(|s| component(s, 0, "Lid-1", 0.0, |s| s)), |s| s).stream();
    assert_eq!(read(&stream).unwrap().meshes.len(), 1);
}

/// Three components showing one body in three looks: the engine's built-in
/// file, which it reads before the first real one.
fn warm_up() -> Vec<u8> {
    let parts = model(|s| {
        let s = component(s, 2, "Lid-3", 4.0, |s| s.color([200, 30, 30]).lock());
        let s = component(s, 1, "Lid-2", 2.0, |s| s.transmission(0x40));
        component(s, 0, "Lid-1", 0.0, |s| s)
    });
    let parts = parts.segment("reference", |s| s.options("refname=C:\\work\\Box.SLDASM"));
    with_body(parts, |s| s.color([10, 20, 30])).file()
}

#[test]
fn warm_up_file_is_current() {
    let file = warm_up();
    let scene = read(&file).unwrap();
    assert_eq!(scene.nodes.len(), 4);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.easm");
    if std::fs::read(path).ok() != Some(file.clone()) {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).unwrap();
        std::fs::write(path, &file).unwrap();
    }
}

#[test]
fn survives_damage() {
    let build = || with_body(model(|s| component(s, 0, "Lid-1", 0.0, |s| s.color([1, 2, 3]).lock())), |s| s.transmission(9));
    let file = build().file();
    for length in 0..file.len() {
        let _ = read(&file[..length]);
    }
    // Damage inside the compressed part, which its checksum would catch.
    let inner = build().0;
    for at in 0..inner.len() {
        for value in [0, 1, 0x7f, 0x80, 0xff, inner[at] ^ 4] {
            let mut damaged = inner.clone();
            damaged[at] = value;
            let _ = read(&Stream(damaged).file());
        }
    }
}
