//! Files built here: a box with a round hole, in text.

use std::fmt::Write;

use crate::layout::{self, Count, Name, Value, BASE};
use crate::nodes::kind;
use crate::read;

/// A value of a field that the test sets.
#[derive(Clone)]
enum V {
    N(f64),
    L(char),
    List(Vec<f64>),
    Text(&'static str),
}

/// Writes nodes in the order of the fields of the base schema.
struct Writer {
    out: String,
    /// Types whose fields are said to be those of the schema, where they first come up.
    stated: Option<Vec<u16>>,
}

impl Writer {
    fn new() -> Self {
        let mut out = String::from("**ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz**************************\n");
        out += "**PART1;\n**END_OF_HEADER*****************************************************\n";
        out += "T10 : test box17 SCH_1300000_13006 0 ";
        Self { out, stated: None }
    }

    /// As xtopen writes files: without the base schema, and without the sides of edges.
    fn stating() -> Self {
        let out = Self::new().out.replace("17 SCH_1300000_13006", "9 sch_12000");
        Self { out, stated: Some(Vec::new()) }
    }

    fn node(&mut self, kind: u16, index: u32, set: &[(Name, V)]) {
        let find = |name: Name| set.iter().find(|(n, _)| *n == name).map(|(_, value)| value);
        let fields = layout::fields(kind, BASE).expect("a type of the base schema");
        let mut values = String::new();
        let mut stated = None;
        let is_left_out = |name| self.stated.is_some() && matches!((kind, name), (kind::EDGE | kind::VERTEX, Name::Halfedge));
        for field in &fields {
            let given = field.name.filter(|name| !is_left_out(*name)).and_then(find);
            let width = match field.value {
                Some(Value::Reals(count)) => usize::from(count),
                _ => 1,
            };
            let count = match field.count {
                Count::Fixed(count) => count as usize * width,
                Count::Absent => continue,
                Count::Stated => {
                    let list = match given {
                        Some(V::List(list)) => list.iter().map(f64::to_string).collect(),
                        Some(V::Text(text)) => text.chars().map(String::from).collect::<Vec<_>>(),
                        _ => Vec::new(),
                    };
                    stated = Some(list.len() / width);
                    let joiner = if field.value == Some(Value::Letter) { "" } else { " " };
                    write!(values, "{} ", list.join(joiner)).unwrap();
                    continue;
                }
            };
            let list: Vec<String> = match given {
                Some(V::N(n)) => vec![n.to_string()],
                Some(V::L(c)) => vec![c.to_string()],
                Some(V::List(list)) => list.iter().map(f64::to_string).collect(),
                _ => vec![
                    match field.value {
                        Some(Value::Letter) => "+".into(),
                        Some(Value::Flag) => "F".into(),
                        _ => "0".into(),
                    };
                    count
                ],
            };
            assert_eq!(list.len(), count, "type {kind}");
            write!(values, "{} ", list.join(" ")).unwrap();
        }
        write!(self.out, "{kind} ").unwrap();
        if let Some(kinds) = self.stated.as_mut().filter(|kinds| !kinds.contains(&kind)) {
            kinds.push(kind);
            self.out += "255 ";
        }
        match stated {
            Some(count) => write!(self.out, "{count} {index} {values}").unwrap(),
            None => write!(self.out, "{index} {values}").unwrap(),
        }
    }

    fn finish(mut self) -> String {
        self.out += "1 0";
        // Lines of 80 columns, as the files have them.
        let (head, body) = self.out.split_at(self.out.find("T10").unwrap());
        let mut text = head.to_owned();
        for line in body.as_bytes().chunks(80) {
            text += std::str::from_utf8(line).unwrap();
            text.push('\n');
        }
        text
    }
}

fn v(p: [f64; 3]) -> V {
    V::List(p.iter().map(|c| c / 1000.0).collect())
}

/// A box of 40 x 30 x 10 mm with a hole of radius 5 through it, and a red face.
pub(crate) fn holed_box() -> String {
    write_box(Writer::new())
}

fn write_box(mut w: Writer) -> String {
    use Name as N;
    let corners: Vec<[f64; 3]> = (0..8).map(|i| [[0.0, 40.0, 40.0, 0.0][i % 4], [0.0, 0.0, 30.0, 30.0][i % 4], if i < 4 { 0.0 } else { 10.0 }]).collect();
    // Nodes are numbered in blocks.
    let (body, shell, region) = (1, 2, 3);
    let face = |i: u32| 10 + i;
    let surface = |i: u32| 20 + i;
    let loop_ = |i: u32| 30 + i;
    let edge = |i: u32| 50 + i;
    let curve = |i: u32| 70 + i;
    let vertex = |i: u32| 90 + i;
    let point = |i: u32| 100 + i;
    let fin = |i: u32| 200 + i;
    // Edges: start, end and curve; the last two are the rims of the hole.
    let rings = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];
    let edges: Vec<(Option<(usize, usize)>, u32)> = rings.iter().map(|e| Some(*e)).chain([None, None]).zip(0..).collect();
    // Faces: surface, sense and loops of (edge, forward).
    let faces: Vec<(u32, char, Vec<Vec<(u32, bool)>>)> = vec![
        (0, '+', vec![vec![(3, false), (2, false), (1, false), (0, false)], vec![(12, true)]]),
        (1, '+', vec![vec![(4, true), (5, true), (6, true), (7, true)], vec![(13, false)]]),
        (2, '+', vec![vec![(0, true), (9, true), (4, false), (8, false)]]),
        (3, '+', vec![vec![(1, true), (10, true), (5, false), (9, false)]]),
        (4, '+', vec![vec![(2, true), (11, true), (6, false), (10, false)]]),
        (5, '+', vec![vec![(3, true), (8, true), (7, false), (11, false)]]),
        (6, '-', vec![vec![(12, false)], vec![(13, true)]]),
    ];
    let planes = [([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]), ([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]), ([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ([40.0, 0.0, 0.0], [1.0, 0.0, 0.0]), ([0.0, 30.0, 0.0], [0.0, 1.0, 0.0]), ([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0])];
    let across = |n: [f64; 3]| if n[2] != 0.0 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    w.node(kind::BODY, body, &[(N::Shell, V::N(f64::from(shell))), (N::Region, V::N(f64::from(region))), (N::BodyType, V::N(1.0))]);
    w.node(kind::REGION, region, &[(N::Body, V::N(f64::from(body))), (N::Shell, V::N(f64::from(shell))), (N::Type, V::L('S'))]);
    w.node(kind::SHELL, shell, &[(N::Body, V::N(f64::from(body))), (N::Face, V::N(f64::from(face(0)))), (N::Region, V::N(f64::from(region)))]);
    for (i, (at, normal)) in planes.iter().enumerate() {
        let x = v(across(*normal)).clone();
        w.node(kind::PLANE, surface(i as u32), &[(N::Position, v(*at)), (N::Normal, V::List(normal.to_vec())), (N::XAxis, match x { V::List(l) => V::List(l.iter().map(|c| c * 1000.0).collect()), other => other })]);
    }
    w.node(kind::CYLINDER, surface(6), &[(N::Position, v([20.0, 15.0, 0.0])), (N::Axis, V::List(vec![0.0, 0.0, 1.0])), (N::Radius, V::N(0.005)), (N::XAxis, V::List(vec![1.0, 0.0, 0.0]))]);
    for (i, p) in corners.iter().enumerate() {
        let i = i as u32;
        w.node(kind::POINT, point(i), &[(N::Position, v(*p))]);
    }
    // Every side of every loop, to find the other side of each edge.
    let mut sides: Vec<(u32, u32, u32, bool)> = Vec::new();
    for (f, (_, _, loops)) in faces.iter().enumerate() {
        for (l, list) in loops.iter().enumerate() {
            for (e, forward) in list {
                sides.push((f as u32, l as u32, *e, *forward));
            }
        }
    }
    let loop_number = |f: u32, l: u32| loop_(f * 2 + l);
    for (n, (f, l, e, forward)) in sides.iter().enumerate() {
        let list: Vec<usize> = (0..sides.len()).filter(|k| sides[*k].0 == *f && sides[*k].1 == *l).collect();
        let at = list.iter().position(|k| *k == n).unwrap();
        let after = list[(at + 1) % list.len()] as u32;
        let before = list[(at + list.len() - 1) % list.len()] as u32;
        let other = (0..sides.len()).find(|k| *k != n && sides[*k].2 == *e).unwrap() as u32;
        let end = edges[*e as usize].0.map(|(a, b)| if *forward { b } else { a });
        w.node(kind::FIN, fin(n as u32), &[
            (N::Loop, V::N(f64::from(loop_number(*f, *l)))),
            (N::Forward, V::N(f64::from(fin(after)))),
            (N::Backward, V::N(f64::from(fin(before)))),
            (N::Vertex, V::N(end.map_or(0.0, |end| f64::from(vertex(end as u32))))),
            (N::Other, V::N(f64::from(fin(other)))),
            (N::Edge, V::N(f64::from(edge(*e)))),
            (N::Sense, V::L(if *forward { '+' } else { '-' })),
        ]);
    }
    for (i, (ends, number)) in edges.iter().enumerate() {
        let first = sides.iter().position(|s| s.2 == *number && s.3).unwrap();
        w.node(kind::EDGE, edge(i as u32), &[(N::Halfedge, V::N(f64::from(fin(first as u32)))), (N::Curve, V::N(f64::from(curve(i as u32)))), (N::Owner, V::N(f64::from(body)))]);
        match ends {
            Some((a, b)) => {
                let d = [0, 1, 2].map(|k| (corners[*b][k] - corners[*a][k]) / 1000.0);
                w.node(kind::LINE, curve(i as u32), &[(N::Position, v(corners[*a])), (N::Direction, V::List(d.to_vec()))]);
            }
            None => {
                let z = if i == 12 { 0.0 } else { 10.0 };
                w.node(kind::CIRCLE, curve(i as u32), &[(N::Centre, v([20.0, 15.0, z])), (N::Normal, V::List(vec![0.0, 0.0, 1.0])), (N::XAxis, V::List(vec![1.0, 0.0, 0.0])), (N::Radius, V::N(0.005))]);
            }
        }
    }
    for i in 0..8 {
        let fin_at = sides.iter().position(|s| edges[s.2 as usize].0.is_some_and(|(a, b)| if s.3 { b == i } else { a == i })).unwrap();
        w.node(kind::VERTEX, vertex(i as u32), &[(N::Halfedge, V::N(f64::from(fin(fin_at as u32)))), (N::Point, V::N(f64::from(point(i as u32)))), (N::Owner, V::N(f64::from(body)))]);
    }
    for (f, (on, sense, loops)) in faces.iter().enumerate() {
        let f = f as u32;
        for l in 0..loops.len() as u32 {
            let first = sides.iter().position(|s| s.0 == f && s.1 == l).unwrap();
            let next = if l + 1 < loops.len() as u32 { loop_number(f, l + 1) } else { 0 };
            w.node(kind::LOOP, loop_number(f, l), &[(N::Halfedge, V::N(f64::from(fin(first as u32)))), (N::Face, V::N(f64::from(face(f)))), (N::Next, V::N(f64::from(next)))]);
        }
        let next = if f < 6 { face(f + 1) } else { 0 };
        w.node(kind::FACE, face(f), &[(N::Next, V::N(f64::from(next))), (N::Loop, V::N(f64::from(loop_number(f, 0)))), (N::Shell, V::N(f64::from(shell))), (N::Surface, V::N(f64::from(surface(*on)))), (N::Sense, V::L(*sense))]);
    }
    // The top is red.
    w.node(kind::IDENTIFIER, 300, &[(N::Text, V::Text("SDL/TYSA_COLOUR"))]);
    w.node(kind::DEFINITION, 301, &[(N::Identifier, V::N(300.0)), (N::Fields, V::List(vec![2.0]))]);
    w.node(kind::REALS, 302, &[(N::Values, V::List(vec![1.0, 0.0, 0.0]))]);
    w.node(kind::ATTRIBUTE, 303, &[(N::Definition, V::N(301.0)), (N::Owner, V::N(f64::from(face(1)))), (N::Fields, V::List(vec![302.0]))]);
    w.finish()
}

#[test]
fn reads_a_box_with_a_hole() {
    let scene = read(holed_box().as_bytes()).unwrap();
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let mesh = &scene.meshes[0];
    let (mut area, mut volume) = (0.0, 0.0);
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        let (u, w) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        area += (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0;
        volume += (a[0] * n[0] + a[1] * n[1] + a[2] * n[2]) / 6.0;
    }
    let hole = std::f64::consts::PI * 25.0;
    let (want_area, want_volume) = (2.0 * (1200.0 - hole) + 2.0 * 400.0 + 2.0 * 300.0 + 2.0 * std::f64::consts::PI * 5.0 * 10.0, (1200.0 - hole) * 10.0);
    assert!((area - want_area).abs() < want_area * 0.01, "{area} {want_area}");
    assert!((volume - want_volume).abs() < want_volume * 0.01, "{volume} {want_volume}");
    assert!(mesh.colors.contains(&[255, 0, 0, 255]));
    assert_eq!(mesh.edges.as_ref().map(Vec::len), Some(14));
}

#[test]
fn reads_files_that_state_fields_without_a_base_schema() {
    let text = write_box(Writer::stating());
    let scene = read(text.as_bytes()).unwrap();
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let usual = read(holed_box().as_bytes()).unwrap();
    assert_eq!(scene.meshes[0].triangles, usual.meshes[0].triangles);
    assert_eq!(scene.meshes[0].positions, usual.meshes[0].positions);
    assert_eq!(scene.meshes[0].edges, usual.meshes[0].edges);
}

#[test]
fn broken_files_give_errors_and_no_panics() {
    let text = holed_box();
    let bytes = text.as_bytes();
    for end in (0..bytes.len()).step_by(37) {
        let _ = read(&bytes[..end]);
    }
    let mut changed = bytes.to_vec();
    for i in (300..changed.len()).step_by(97) {
        changed[i] = b"9-?+ x"[i % 6];
        let _ = read(&changed);
    }
    assert!(read(b"").is_err());
    assert!(read(b"PS\0\0\0\x05hello").is_err());
}

#[test]
fn the_warm_up_file_is_the_box() {
    // To make it anew: UPDATE=1 cargo test
    if std::env::var_os("UPDATE").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.x_t"), holed_box()).unwrap();
    }
    assert_eq!(include_str!("../assets/warm-up.x_t"), holed_box());
}
