//! Files written here, read back; the built-in warm-up file is one of them.

use std::f64::consts::TAU;

use uniview_model::Scene;

use crate::read;

/// Writes IGES files entity by entity.
#[derive(Default)]
struct Writer {
    entities: Vec<Entity>,
}

struct Entity {
    kind: u16,
    form: i32,
    params: Vec<String>,
    matrix: u32,
    color: i32,
    status: &'static str,
}

/// Parameters: numbers, pointers and texts.
enum P {
    N(f64),
    T(&'static str),
}

const TOP: &str = "00000000";
const PART: &str = "00010000";
const HIDDEN: &str = "01000000";

impl Writer {
    /// Adds an entity drawn by another one and returns its pointer.
    fn add(&mut self, kind: u16, form: i32, params: &[P]) -> f64 {
        let params = params
            .iter()
            .map(|p| match p {
                P::N(v) => format!("{v}"),
                P::T(t) => format!("{}H{t}", t.len()),
            })
            .collect();
        self.entities.push(Entity { kind, form, params, matrix: 0, color: 0, status: PART });
        (2 * self.entities.len() - 1) as f64
    }

    fn numbers(&mut self, kind: u16, form: i32, values: &[f64]) -> f64 {
        self.add(kind, form, &values.iter().map(|v| P::N(*v)).collect::<Vec<_>>())
    }

    fn set(&mut self, pointer: f64, status: &'static str, matrix: f64, color: i32) {
        let entity = &mut self.entities[(pointer as usize - 1) / 2];
        (entity.status, entity.matrix, entity.color) = (status, matrix as u32, color);
    }

    fn finish(&self, unit: u8) -> String {
        let mut out = format!("{:<72}S{:>7}\n", "Written by the tests of UniView's IGES reader", 1);
        let global = format!(
            "1H,,1H;,4Htest,8Htest.igs,7HUniView,3H1.0,32,38,6,308,15,4Htest,1.0,{unit},2HMM,1,1.0,15H20261218.120000,1.0E-6,100.0,4Htest,4Htest,11,0;"
        );
        let g: Vec<&str> = global.as_bytes().chunks(72).map(|c| std::str::from_utf8(c).unwrap()).collect();
        for (i, line) in g.iter().enumerate() {
            out += &format!("{line:<72}G{:>7}\n", i + 1);
        }
        let (mut d, mut p) = (String::new(), Vec::new());
        for (i, e) in self.entities.iter().enumerate() {
            let text = format!("{},{};", e.kind, e.params.join(","));
            let mut lines: Vec<String> = vec![String::new()];
            for (k, token) in text.split_inclusive([',', ';']).enumerate() {
                let line = lines.last_mut().unwrap();
                if k > 0 && line.len() + token.len() > 64 {
                    lines.push(String::new());
                }
                *lines.last_mut().unwrap() += token;
            }
            let start = p.len() + 1;
            for line in &lines {
                p.push(format!("{line:<64}{:>8}P{:>7}\n", 2 * i + 1, p.len() + 1));
            }
            d += &format!("{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}D{:>7}\n", e.kind, start, 0, 0, 0, 0, e.matrix, 0, e.status, 2 * i + 1);
            d += &format!("{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}D{:>7}\n", e.kind, 0, e.color, lines.len(), e.form, "", "", "", 0, 2 * i + 2);
        }
        out += &d;
        out += &p.concat();
        out += &format!("S{:>7}G{:>7}D{:>7}P{:>7}{:>40}T{:>7}\n", 1, g.len(), 2 * self.entities.len(), p.len(), "", 1);
        out
    }

    fn line(&mut self, a: [f64; 3], b: [f64; 3]) -> f64 {
        self.numbers(110, 0, &[a[0], a[1], a[2], b[0], b[1], b[2]])
    }

    fn point(&mut self, p: [f64; 3]) -> f64 {
        self.numbers(116, 0, &p)
    }

    fn direction(&mut self, d: [f64; 3]) -> f64 {
        self.numbers(123, 0, &d)
    }

    /// A trimmed plane through four corners, its boundary in model space.
    fn square(&mut self, corners: [[f64; 3]; 4]) -> f64 {
        let [a, b, c, _] = corners;
        let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let d = normal[0] * a[0] + normal[1] * a[1] + normal[2] * a[2];
        let plane = self.numbers(108, 0, &[normal[0], normal[1], normal[2], d, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let sides: Vec<f64> = (0..4).map(|i| self.line(corners[i], corners[(i + 1) % 4])).collect();
        let mut composite = vec![4.0];
        composite.extend(sides);
        let composite = self.numbers(102, 0, &composite);
        let boundary = self.numbers(142, 0, &[1.0, plane, 0.0, composite, 2.0]);
        self.numbers(144, 0, &[plane, 1.0, 0.0, boundary])
    }

    /// The six faces of a cube as trimmed surfaces.
    fn cube(&mut self, size: f64) -> Vec<f64> {
        let c = |i: usize| [(i & 1) as f64 * size, (i >> 1 & 1) as f64 * size, (i >> 2 & 1) as f64 * size];
        CUBE.iter().map(|f| self.square(f.map(c))).collect()
    }

    /// A cube as a solid (186) with analytic planes (190).
    fn solid_cube(&mut self, size: f64) -> f64 {
        let c = |i: usize| [(i & 1) as f64 * size, (i >> 1 & 1) as f64 * size, (i >> 2 & 1) as f64 * size];
        let mut vertices = vec![8.0];
        vertices.extend((0..8).flat_map(c));
        let vertices = self.numbers(502, 1, &vertices);
        let mut pairs: Vec<[usize; 2]> = Vec::new();
        let mut edge_of = |a: usize, b: usize| -> (usize, bool) {
            if let Some(i) = pairs.iter().position(|p| *p == [a, b]) {
                return (i + 1, true);
            }
            if let Some(i) = pairs.iter().position(|p| *p == [b, a]) {
                return (i + 1, false);
            }
            pairs.push([a, b]);
            (pairs.len(), true)
        };
        let loops: Vec<Vec<(usize, bool)>> = CUBE.iter().map(|f| (0..4).map(|i| edge_of(f[i], f[(i + 1) % 4])).collect()).collect();
        let mut list = vec![pairs.len() as f64];
        for [a, b] in pairs.clone() {
            let curve = self.line(c(a), c(b));
            list.extend([curve, vertices, a as f64 + 1.0, vertices, b as f64 + 1.0]);
        }
        let edges = self.numbers(504, 1, &list);
        let mut shell = vec![6.0];
        for (f, sides) in CUBE.iter().zip(&loops) {
            let mut l = vec![4.0];
            for (index, agrees) in sides {
                l.extend([0.0, edges, *index as f64, f64::from(u8::from(*agrees)), 0.0]);
            }
            let loop_ = self.numbers(508, 1, &l);
            let [a, b, _, d] = f.map(c);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| d[k] - a[k]));
            let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let (origin, normal, reference) = (self.point(a), self.direction(normal), self.direction(u));
            let plane = self.numbers(190, 1, &[origin, normal, reference]);
            let face = self.numbers(510, 1, &[plane, 1.0, 1.0, loop_]);
            shell.extend([face, 1.0]);
        }
        let shell = self.numbers(514, 1, &shell);
        self.numbers(186, 0, &[shell, 1.0, 0.0])
    }

    /// The side of a cylinder as a surface of revolution with no boundary of its own.
    fn cylinder(&mut self, radius: f64, height: f64) -> f64 {
        let axis = self.line([0.0; 3], [0.0, 0.0, 1.0]);
        let side = self.line([radius, 0.0, 0.0], [radius, 0.0, height]);
        let surface = self.numbers(120, 0, &[axis, side, 0.0, TAU]);
        self.numbers(144, 0, &[surface, 0.0, 0.0, 0.0])
    }

    /// The middle of a flat B-spline patch, its boundary given only as a
    /// curve in its parameters.
    fn patch(&mut self, size: f64) -> f64 {
        let mut values = vec![1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0];
        values.extend([1.0; 4]);
        values.extend([0.0, 0.0, 0.0, size, 0.0, 0.0, 0.0, size, 0.0, size, size, 0.0]);
        values.extend([0.0, 1.0, 0.0, 1.0]);
        let surface = self.numbers(128, 0, &values);
        let square = [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75], [0.25, 0.25]];
        let mut curve = vec![4.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 4.0];
        curve.extend([1.0; 5]);
        curve.extend(square.iter().flat_map(|p| [p[0], p[1], 0.0]));
        curve.extend([0.0, 4.0, 0.0, 0.0, 1.0]);
        let curve = self.numbers(126, 0, &curve);
        self.set(curve, "00010500", 0.0, 0);
        let boundary = self.numbers(142, 0, &[1.0, surface, curve, 0.0, 1.0]);
        self.numbers(144, 0, &[surface, 1.0, 0.0, boundary])
    }
}

/// The corners of the faces of a cube, anticlockwise seen from outside.
const CUBE: [[usize; 4]; 6] = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];

fn shown(scene: &Scene) -> Vec<(usize, &uniview_model::Mesh)> {
    scene.nodes.iter().flat_map(|n| n.meshes.iter().map(|m| (*m as usize, &scene.meshes[*m as usize]))).collect()
}

fn area(mesh: &uniview_model::Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
        })
        .sum()
}

fn volume(mesh: &uniview_model::Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        })
        .sum()
}

fn one(build: impl FnOnce(&mut Writer) -> Vec<f64>, unit: u8) -> Scene {
    let mut w = Writer::default();
    for top in build(&mut w) {
        w.set(top, TOP, 0.0, 0);
    }
    read(w.finish(unit).as_bytes()).expect("the file reads")
}

#[test]
fn trimmed_planes_meet_as_a_closed_cube() {
    let scene = one(|w| w.cube(10.0), 2);
    let meshes = shown(&scene);
    assert_eq!(meshes.len(), 1);
    let mesh = meshes[0].1;
    assert_eq!(mesh.triangles.len(), 12);
    assert!((area(mesh) - 600.0).abs() < 1e-9);
    // Neighbouring faces share their edge, which is drawn once.
    assert_eq!(mesh.edges.as_ref().unwrap().len(), 12);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
}

#[test]
fn solids_face_outwards() {
    let scene = one(|w| vec![w.solid_cube(10.0)], 2);
    let mesh = shown(&scene)[0].1;
    assert!((area(mesh) - 600.0).abs() < 1e-9);
    assert!((volume(mesh) - 1000.0).abs() < 1e-6, "{}", volume(mesh));
    assert_eq!(scene.nodes[1].name, "Solid 1");
}

#[test]
fn inches_become_millimetres() {
    let scene = one(|w| w.cube(1.0), 1);
    assert!((area(shown(&scene)[0].1) - 6.0 * 25.4 * 25.4).abs() < 1e-6);
}

#[test]
fn untrimmed_revolutions_end_where_their_parameters_do() {
    let scene = one(|w| vec![w.cylinder(5.0, 10.0)], 2);
    let a = area(shown(&scene)[0].1);
    assert!((a - TAU * 50.0).abs() < 0.01 * a, "{a}");
}

#[test]
fn whole_spheres_and_tori_close() {
    let scene = one(
        |w| {
            let (centre, axis, reference) = (w.point([0.0; 3]), w.direction([0.0, 0.0, 1.0]), w.direction([1.0, 0.0, 0.0]));
            let sphere = w.numbers(196, 1, &[centre, 2.0, axis, reference]);
            let (centre, axis, reference) = (w.point([10.0, 0.0, 0.0]), w.direction([0.0, 0.0, 1.0]), w.direction([1.0, 0.0, 0.0]));
            let torus = w.numbers(198, 1, &[centre, axis, 3.0, 1.0, reference]);
            vec![sphere, torus]
        },
        2,
    );
    let a = area(shown(&scene)[0].1);
    let expected = 4.0 * std::f64::consts::PI * 4.0 + TAU * 3.0 * TAU * 1.0;
    assert!((a - expected).abs() < 0.01 * expected, "{a} {expected}");
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
}

#[test]
fn boundaries_in_parameters_alone_trim() {
    let scene = one(|w| vec![w.patch(10.0)], 2);
    let a = area(shown(&scene)[0].1);
    assert!((a - 25.0).abs() < 1e-6, "{a}");
}

#[test]
fn subfigures_place_one_mesh_twice() {
    let mut w = Writer::default();
    let faces = w.cube(1.0);
    for face in &faces {
        // Not marked as part of the subfigure, as some files have it.
        w.set(*face, TOP, 0.0, 0);
    }
    let mut members = vec![P::N(0.0), P::T("Block"), P::N(6.0)];
    members.extend(faces.iter().map(|f| P::N(*f)));
    let definition = w.add(308, 0, &members);
    for (x, scale) in [(0.0, 1.0), (5.0, 2.0)] {
        let instance = w.numbers(408, 0, &[definition, x, 0.0, 0.0, scale]);
        w.set(instance, TOP, 0.0, 0);
    }
    let scene = read(w.finish(2).as_bytes()).unwrap();
    let blocks: Vec<_> = scene.nodes.iter().filter(|n| n.name == "Block").collect();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[1].placement[0], [2.0, 0.0, 0.0, 5.0]);
    assert_eq!((scene.meshes.len(), scene.nodes.iter().filter(|n| !n.meshes.is_empty()).count()), (1, 2));
}

#[test]
fn hidden_surfaces_stay_hidden_and_curves_are_noted() {
    let mut w = Writer::default();
    let faces = w.cube(1.0);
    w.set(faces[0], HIDDEN, 0.0, 0);
    for f in &faces[1..] {
        w.set(*f, TOP, 0.0, 0);
    }
    let line = w.line([0.0; 3], [1.0; 3]);
    w.set(line, TOP, 0.0, 0);
    let scene = read(w.finish(2).as_bytes()).unwrap();
    let hidden: Vec<_> = scene.nodes.iter().filter(|n| !n.visible).map(|n| n.name.as_str()).collect();
    assert_eq!(hidden, ["Hidden surfaces", "Curves"]);
    assert_eq!(scene.notes, ["The file also holds 1 curve without surfaces, which is hidden. It can be shown in the parts list."]);
}

#[test]
fn curves_are_shown_where_there_is_nothing_else() {
    let mut w = Writer::default();
    let line = w.line([0.0; 3], [3.0, 4.0, 0.0]);
    let circle = w.numbers(100, 0, &[1.0, 0.0, 0.0, 2.0, 0.0, 2.0, 0.0]);
    let path = w.numbers(106, 12, &[2.0, 3.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 5.0]);
    let points = w.numbers(106, 2, &[2.0, 2.0, 0.0, 0.0, 0.0, 90.0, 0.0, 0.0]);
    let both = w.numbers(102, 0, &[2.0, line, path]);
    for curve in [line, circle, path, points, both] {
        w.set(curve, TOP, 0.0, 0);
    }
    let scene = read(w.finish(10).as_bytes()).unwrap();
    assert_eq!(scene.nodes.iter().map(|n| (n.name.as_str(), n.visible)).collect::<Vec<_>>(), [("Model", true), ("Curves", true)]);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    // The line and the path are part of another curve, and are drawn once.
    let edges = scene.meshes[0].edges.as_ref().unwrap();
    assert_eq!(edges.len(), 3);
    assert!(edges.contains(&vec![[0.0; 3], [30.0, 40.0, 0.0]]));
    assert!(edges.contains(&vec![[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 50.0]]));
    let circle = edges.iter().find(|line| line.len() > 8).unwrap();
    for end in [circle[0], circle[circle.len() - 1]] {
        assert!((0..3).all(|k| (end[k] - [20.0, 0.0, 10.0][k]).abs() < 1e-9));
    }
    assert!(circle.iter().all(|p| (p[0].hypot(p[1]) - 20.0).abs() < 1e-9));

    let mut w = Writer::default();
    let line = w.line([0.0; 3], [1.0; 3]);
    w.set(line, HIDDEN, 0.0, 0);
    let scene = read(w.finish(2).as_bytes()).unwrap();
    assert!(scene.nodes.iter().all(|n| n.visible));
}

#[test]
fn damaged_files_give_an_error_or_a_note() {
    assert!(read(b"").is_err());
    assert!(read(b"not an IGES file at all").is_err());
    let file = warm_up();
    for cut in (0..file.len()).step_by(997) {
        let _ = read(&file.as_bytes()[..cut]);
    }
    let mut bytes = file.into_bytes();
    let mut state: u64 = 7;
    for _ in 0..300 {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let at = (state >> 33) as usize % bytes.len();
        let old = bytes[at];
        bytes[at] = b"0123456789-.,;D "[(state >> 20) as usize % 16];
        let _ = read(&bytes);
        bytes[at] = old;
    }
}

/// A little of everything a usual file holds.
fn warm_up() -> String {
    let mut w = Writer::default();
    let red = w.add(314, 0, &[P::N(80.0), P::N(10.0), P::N(10.0), P::T("RED")]);
    let shift = w.numbers(124, 0, &[1.0, 0.0, 0.0, 20.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    for face in w.cube(10.0) {
        w.set(face, TOP, 0.0, -(red as i32));
    }
    let solid = w.solid_cube(10.0);
    w.set(solid, TOP, shift, 0);
    let cylinder = w.cylinder(5.0, 10.0);
    let up = w.numbers(124, 0, &[1.0, 0.0, 0.0, -20.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    w.set(cylinder, TOP, up, 4);
    let patch = w.patch(10.0);
    let below = w.numbers(124, 0, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, -20.0]);
    w.set(patch, TOP, below, 0);
    let arc = w.numbers(100, 0, &[0.0, 0.0, 0.0, 2.0, 0.0, 2.0, 0.0]);
    let mut spline = vec![3.0, 2.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0];
    spline.extend([1.0; 4]);
    spline.extend([0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 2.0, -1.0, 0.0, 3.0, 0.0, 0.0, 0.0, 1.0]);
    let spline = w.numbers(126, 0, &spline);
    let extrusion = w.numbers(122, 0, &[spline, 0.0, 0.0, 5.0]);
    let ruled = w.numbers(118, 0, &[arc, spline, 0.0, 1.0]);
    for (surface, z) in [(extrusion, 30.0), (ruled, 40.0)] {
        let lift = w.numbers(124, 0, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, z]);
        w.set(surface, TOP, lift, 0);
    }
    let mut members = vec![P::N(0.0), P::T("Block"), P::N(6.0)];
    members.extend(w.cube(2.0).iter().map(|f| P::N(*f)));
    let definition = w.add(308, 0, &members);
    let instance = w.numbers(408, 0, &[definition, 0.0, 30.0, 0.0, 1.0]);
    w.set(instance, TOP, 0.0, 0);
    w.finish(2)
}

#[test]
fn warm_up_file_is_current() {
    let file = warm_up();
    let scene = read(file.as_bytes()).unwrap();
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    assert_eq!(scene.version, "IGES 5.3");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.igs");
    if std::fs::read_to_string(path).ok().as_deref() != Some(file.as_str()) {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).unwrap();
        std::fs::write(path, &file).unwrap();
    }
}
