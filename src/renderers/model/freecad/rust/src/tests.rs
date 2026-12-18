//! Documents written here and read back; the built-in warm-up file is one of them.

use super::*;

const TURN: f64 = std::f64::consts::TAU;

/// Writes OpenCASCADE's text format. Shapes are added before the shapes that
/// hold them, as in the files.
#[derive(Default)]
struct Writer {
    curves2d: Vec<String>,
    curves: Vec<String>,
    surfaces: Vec<String>,
    /// The head of each shape, and the shapes it holds: reversed or not, and which.
    shapes: Vec<(String, Vec<(bool, usize)>)>,
}

fn add(list: &mut Vec<String>, text: String) -> usize {
    list.push(text);
    list.len()
}

fn words(numbers: &[f64]) -> String {
    numbers.iter().map(f64::to_string).collect::<Vec<_>>().join(" ")
}

impl Writer {
    fn shape(&mut self, head: String, parts: Vec<(bool, usize)>) -> usize {
        self.shapes.push((head, parts));
        self.shapes.len()
    }

    fn vertex(&mut self, p: [f64; 3]) -> usize {
        self.shape(format!("Ve\n1e-07\n{}\n0 0\n", words(&p)), Vec::new())
    }

    fn line(&mut self, a: (usize, [f64; 3]), b: (usize, [f64; 3])) -> usize {
        let d = [b.1[0] - a.1[0], b.1[1] - a.1[1], b.1[2] - a.1[2]];
        let length = d.iter().map(|v| v * v).sum::<f64>().sqrt();
        let curve = add(&mut self.curves, format!("1 {} {}", words(&a.1), words(&d.map(|v| v / length))));
        self.shape(format!("Ed\n 1e-07 1 1 0\n1  {curve} 0 0 {length}\n0\n"), vec![(false, a.0), (true, b.0)])
    }

    fn face(&mut self, surface: usize, wire: Vec<(bool, usize)>) -> usize {
        let wire = self.shape("Wi\n".to_owned(), wire);
        self.shape(format!("Fa\n0  1e-07 {surface} 0\n"), vec![(false, wire)])
    }

    fn solid(&mut self, faces: Vec<usize>) -> usize {
        let shell = self.shape("Sh\n".to_owned(), faces.into_iter().map(|f| (false, f)).collect());
        self.shape("So\n".to_owned(), vec![(false, shell)])
    }

    /// A box between two corners, its faces in the order FreeCAD's boxes have.
    fn block(&mut self, low: [f64; 3], high: [f64; 3]) -> usize {
        let corner = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 0 { low[k] } else { high[k] });
        let vertices: Vec<usize> = (0..8).map(|i| self.vertex(corner(i))).collect();
        // Corners of each face, anticlockwise seen from outside.
        const FACES: [[usize; 4]; 6] = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
        let mut edges = HashMap::new();
        let mut faces = Vec::new();
        for cycle in FACES {
            let mut wire = Vec::new();
            for k in 0..4 {
                let (p, q) = (cycle[k], cycle[(k + 1) % 4]);
                let (a, b) = (p.min(q), p.max(q));
                let edge = match edges.get(&(a, b)) {
                    Some(&e) => e,
                    None => {
                        let e = self.line((vertices[a], corner(a)), (vertices[b], corner(b)));
                        edges.insert((a, b), e);
                        e
                    }
                };
                wire.push((p > q, edge));
            }
            let [p, q, r] = [corner(cycle[0]), corner(cycle[1]), corner(cycle[2])];
            let unit = |v: [f64; 3]| v.map(|c| c / v.iter().map(|c| c * c).sum::<f64>().sqrt());
            let x = unit([q[0] - p[0], q[1] - p[1], q[2] - p[2]]);
            let s = [r[0] - q[0], r[1] - q[1], r[2] - q[2]];
            let n = unit([x[1] * s[2] - x[2] * s[1], x[2] * s[0] - x[0] * s[2], x[0] * s[1] - x[1] * s[0]]);
            let y = [n[1] * x[2] - n[2] * x[1], n[2] * x[0] - n[0] * x[2], n[0] * x[1] - n[1] * x[0]];
            let plane = add(&mut self.surfaces, format!("1 {} {} {} {}", words(&p), words(&n), words(&x), words(&y)));
            faces.push(self.face(plane, wire));
        }
        self.solid(faces)
    }

    /// An upright cylinder with its two caps.
    fn cylinder(&mut self, base: [f64; 3], radius: f64, height: f64) -> usize {
        let [x, y, z] = base;
        let top = z + height;
        let v0 = self.vertex([x + radius, y, z]);
        let v1 = self.vertex([x + radius, y, top]);
        let axes = format!("0 0 1 1 0 0 0 1 0 {radius}");
        let side = add(&mut self.surfaces, format!("2 {x} {y} {z} {axes}"));
        let below = add(&mut self.surfaces, format!("1 {x} {y} {z} 0 0 -1 1 0 0 0 -1 0"));
        let above = add(&mut self.surfaces, format!("1 {x} {y} {top} 0 0 1 1 0 0 0 1 0"));
        let circle = |w: &mut Self, at: f64, v: usize, cap: usize| {
            let curve = add(&mut w.curves, format!("2 {x} {y} {at} {axes}"));
            let around = add(&mut w.curves2d, format!("1 0 {} 1 0", at - z));
            let flat = add(&mut w.curves2d, format!("2 0 0 1 0 0 {} {radius}", if cap == below { -1 } else { 1 }));
            let reps = format!("1  {curve} 0 0 {TURN}\n2  {around} {side} 0 0 {TURN}\n2  {flat} {cap} 0 0 {TURN}\n");
            w.shape(format!("Ed\n 1e-07 1 1 0\n{reps}0\n"), vec![(false, v), (true, v)])
        };
        let low = circle(self, z, v0, below);
        let high = circle(self, top, v1, above);
        let line = add(&mut self.curves, format!("1 {} {y} {z} 0 0 1", x + radius));
        let late = add(&mut self.curves2d, format!("1 {TURN} 0 0 1"));
        let early = add(&mut self.curves2d, "1 0 0 0 1".to_owned());
        let seam = self.shape(
            format!("Ed\n 1e-07 1 1 0\n1  {line} 0 0 {height}\n3  {late} {early}CN {side} 0 0 {height}\n0\n"),
            vec![(false, v0), (true, v1)],
        );
        let faces = vec![
            self.face(side, vec![(false, low), (false, seam), (true, high), (true, seam)]),
            self.face(below, vec![(true, low)]),
            self.face(above, vec![(false, high)]),
        ];
        self.solid(faces)
    }

    fn finish(self) -> String {
        let table = |name: &str, list: &[String]| format!("{name} {}\n{}", list.len(), list.iter().map(|l| format!("{l}\n")).collect::<String>());
        let mut text = String::from("DBRep_DrawableShape\n\nCASCADE Topology V1, (c) Matra-Datavision\nLocations 0\n");
        text += &table("Curve2ds", &self.curves2d);
        text += &table("Curves", &self.curves);
        text += "Polygon3D 0\nPolygonOnTriangulations 0\n";
        text += &table("Surfaces", &self.surfaces);
        text += &format!("Triangulations 0\n\nTShapes {}\n", self.shapes.len());
        let count = self.shapes.len();
        for (head, parts) in &self.shapes {
            let flags = if head.starts_with("Ve") { "0101101" } else { "0101000" };
            let parts: String = parts.iter().map(|(back, i)| format!("{}{} 0 ", if *back { '-' } else { '+' }, count - i + 1)).collect();
            text += &format!("{head}\n{flags}\n{parts}*\n");
        }
        text + "\n+1 0\n"
    }
}

/// One object of `Document.xml` or `GuiDocument.xml`: its kind (empty for a
/// view), its name and the text of its properties.
type Entry<'a> = (&'a str, &'a str, Vec<String>);

fn property(name: &str, kind: &str, value: &str) -> String {
    format!("<Property name=\"{name}\" type=\"{kind}\">{value}</Property>")
}

fn placed(name: &str, p: [f64; 3]) -> String {
    let at = format!("Px=\"{}\" Py=\"{}\" Pz=\"{}\" Q0=\"0\" Q1=\"0\" Q2=\"0\" Q3=\"1\" A=\"0\" Ox=\"0\" Oy=\"0\" Oz=\"1\"", p[0], p[1], p[2]);
    property(name, "App::PropertyPlacement", &format!("<PropertyPlacement {at}/>"))
}

fn shown(visible: bool) -> String {
    property("Visibility", "App::PropertyBool", &format!("<Bool value=\"{visible}\"/>"))
}

fn shape(file: &str) -> String {
    property("Shape", "Part::PropertyPartShape", &format!("<Part file=\"{file}\"/>"))
}

fn color(packed: u32) -> String {
    property("ShapeColor", "App::PropertyColor", &format!("<PropertyColor value=\"{packed}\"/>"))
}

fn document(objects: &[Entry]) -> String {
    let mut text = String::from("<?xml version='1.0' encoding='utf-8'?>\n<Document SchemaVersion=\"4\" ProgramVersion=\"1.0R39319 (Git)\" FileVersion=\"1\">\n");
    text += &property("Label", "App::PropertyString", "<String value=\"Warm-up\"/>");
    text += &format!("\n<Objects Count=\"{}\">\n", objects.len());
    for (kind, name, _) in objects {
        text += &format!("<Object type=\"{kind}\" name=\"{name}\"/>\n");
    }
    text += &format!("</Objects>\n<ObjectData Count=\"{}\">\n", objects.len());
    for (_, name, properties) in objects {
        text += &format!("<Object name=\"{name}\"><Properties Count=\"{}\">\n{}\n</Properties></Object>\n", properties.len(), properties.join("\n"));
    }
    text + "</ObjectData>\n</Document>\n"
}

fn gui(views: &[Entry]) -> String {
    let mut text = format!("<?xml version='1.0' encoding='utf-8'?>\n<Document SchemaVersion=\"1\"><ViewProviderData Count=\"{}\">\n", views.len());
    for (_, name, properties) in views {
        text += &format!("<ViewProvider name=\"{name}\"><Properties Count=\"{}\">\n{}\n</Properties></ViewProvider>\n", properties.len(), properties.join("\n"));
    }
    text + "</ViewProviderData></Document>\n"
}

/// A part with a block and a boss, a link showing it again, a hidden sketch,
/// and faces coloured one by one.
fn warm_up() -> Vec<u8> {
    let mut block = Writer::default();
    block.block([0.0, 0.0, 0.0], [40.0, 30.0, 10.0]);
    let mut boss = Writer::default();
    boss.cylinder([20.0, 15.0, 10.0], 8.0, 15.0);
    let mut plain = Writer::default();
    plain.block([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);

    let link = "<XLink file=\"\" stamp=\"\" name=\"Part\" count=\"0\"/>";
    let objects = [
        ("App::Part", "Part", vec![property("Group", "App::PropertyLinkList", "<LinkList count=\"2\"><Link value=\"Block\"/><Link value=\"Boss\"/></LinkList>"), placed("Placement", [0.0, 0.0, 5.0])]),
        ("Part::Feature", "Block", vec![shape("Block.brp")]),
        ("Part::Feature", "Boss", vec![shape("Boss.brp")]),
        ("Part::Feature", "Sketch", vec![shape("Sketch.brp"), shown(false)]),
        ("App::Link", "Link", vec![property("LinkedObject", "App::PropertyXLink", link), placed("LinkPlacement", [60.0, 0.0, 0.0])]),
    ];
    let mut faces = 6u32.to_le_bytes().to_vec();
    for packed in [0x4f81_bd00u32, 0x4f81_bd00, 0xc050_4d00, 0x4f81_bd00, 0x4f81_bd00, 0x4f81_bd00] {
        faces.extend(packed.to_le_bytes());
    }
    let views = [
        ("", "Block", vec![property("DiffuseColor", "App::PropertyColorList", "<ColorList file=\"Block.colors\"/>"), shown(true)]),
        ("", "Boss", vec![color(0x9bbb_5900), property("Transparency", "App::PropertyPercent", "<Integer value=\"20\"/>")]),
        ("", "Sketch", vec![shown(false)]),
    ];
    zip::stored(&[
        ("Document.xml", document(&objects).as_bytes()),
        ("GuiDocument.xml", gui(&views).as_bytes()),
        ("Block.brp", block.finish().as_bytes()),
        ("Boss.brp", boss.finish().as_bytes()),
        ("Sketch.brp", plain.finish().as_bytes()),
        ("Block.colors", &faces),
    ])
}

fn area(mesh: &Mesh) -> f64 {
    let cross = |u: [f64; 3], v: [f64; 3]| [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let n = cross([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            n.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.0
        })
        .sum()
}

#[test]
fn warm_up_file_is_current() {
    let file = warm_up();
    let scene = read(&file).unwrap();
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    assert_eq!(scene.version, "FreeCAD 1.0");
    // The block and the boss, each meshed once and shown twice.
    assert_eq!(scene.meshes.len(), 2);
    let uses = |m: u32| scene.nodes.iter().filter(|n| n.meshes.contains(&m)).count();
    assert_eq!((uses(0), uses(1)), (2, 2));
    assert!(!scene.nodes.iter().any(|n| n.name == "Sketch"));
    let block = (2.0 * (40.0 * 30.0 + 40.0 * 10.0 + 30.0 * 10.0), &scene.meshes[0]);
    let boss = (TURN * 8.0 * 15.0 + TURN * 64.0, &scene.meshes[1]);
    for (expected, mesh) in [block, boss] {
        assert!((area(mesh) - expected).abs() < expected * 0.01, "{} against {expected}", area(mesh));
    }
    // Faces coloured one by one, and a see-through boss.
    assert!(block.1.colors.contains(&[0xc0, 0x50, 0x4d, 255]));
    assert_eq!(boss.1.colors.first(), Some(&[0x9b, 0xbb, 0x59, 204]));
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.FCStd");
    if std::fs::read(path).ok() != Some(file.clone()) {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).unwrap();
        std::fs::write(path, &file).unwrap();
    }
}

#[test]
fn skips_construction_planes_and_empty_shapes() {
    let mut block = Writer::default();
    block.block([0.0; 3], [2.0, 2.0, 2.0]);
    let mut plane = Writer::default();
    let surface = add(&mut plane.surfaces, "1 0 0 0 0 0 1 1 0 0 0 1 0".to_owned());
    plane.shape(format!("Fa\n1  1e-07 {surface} 0\n"), Vec::new());
    let objects = [
        ("Part::Feature", "Block", vec![shape("Block.brp")]),
        ("PartDesign::Plane", "DatumPlane", vec![shape("Plane.brp")]),
        ("Part::Feature", "Empty", vec![shape("Empty.brp")]),
    ];
    let file = zip::stored(&[
        ("Document.xml", document(&objects).as_bytes()),
        ("Block.brp", block.finish().as_bytes()),
        ("Plane.brp", plane.finish().as_bytes()),
        ("Empty.brp", b""),
    ]);
    let scene = read(&file).unwrap();
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    assert_eq!(scene.meshes.len(), 1);
}

#[test]
fn shows_hidden_parts_when_all_are_hidden() {
    let mut block = Writer::default();
    block.block([0.0; 3], [2.0, 2.0, 2.0]);
    let objects = [("Part::Feature", "Block", vec![shape("Block.brp"), shown(false)])];
    let file = zip::stored(&[("Document.xml", document(&objects).as_bytes()), ("Block.brp", block.finish().as_bytes())]);
    let scene = read(&file).unwrap();
    assert_eq!(scene.meshes.len(), 1);
    assert_eq!(scene.notes, ["Every part of this file is hidden in it; all are shown here."]);
}

#[test]
fn damaged_files_give_an_error_or_a_note() {
    assert_eq!(read(b"").unwrap_err(), NOT_FREECAD);
    assert_eq!(read(&zip::stored(&[("Document.xml", b"<Document/>")])).unwrap_err(), NO_SHAPE);
    let file = warm_up();
    for cut in (0..file.len()).step_by(301) {
        let _ = read(&file[..cut]);
    }
    let mut bytes = file;
    let mut state: u64 = 7;
    for _ in 0..400 {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let at = (state >> 33) as usize % bytes.len();
        let old = bytes[at];
        bytes[at] = b"0123456789-.+* \n<>\"e"[(state >> 20) as usize % 20];
        let _ = read(&bytes);
        bytes[at] = old;
    }
}
