//! The binary form (`.usdc`) in all its versions.

mod support;

use support::*;

const VERSIONS: [[u8; 3]; 8] = [[0, 0, 1], [0, 1, 0], [0, 4, 0], [0, 5, 0], [0, 6, 0], [0, 7, 0], [0, 8, 0], [0, 10, 0]];

/// A strip of squares along X, each with a place of its own.
fn strip(file: &mut Crate, count: i32) {
    let at = |i: i32| [[i as f32, 0.0, 0.0], [i as f32, 1.0, 0.0]];
    file.prim("/Strip", "Mesh", &[]);
    file.attribute("/Strip.points", Value::Floats((0..=count).flat_map(at).collect()));
    file.attribute("/Strip.faceVertexCounts", Value::Ints(vec![4; count as usize]));
    let corners = (0..count).flat_map(|i| [2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1]).collect();
    file.attribute("/Strip.faceVertexIndices", Value::Ints(corners));
}

#[test]
fn reads_every_version() {
    for version in VERSIONS {
        for count in [1, 40] {
            let mut file = Crate::scene(version, vec!["Strip"]);
            strip(&mut file, count);
            let scene = uniview_usd::read(&file.bytes()).unwrap_or_else(|e| panic!("{version:?}: {e}"));
            let (low, high, area) = measure(&scene);
            assert!(near(low, [0.0; 3]) && near(high, [f64::from(count), 1.0, 0.0]), "{version:?} {low:?} {high:?}");
            assert!((area - f64::from(count)).abs() < 1e-6, "{version:?}");
            assert_eq!(scene.nodes[0].name, "Strip");
            assert!(!scene.y_up);
        }
    }
}

#[test]
fn reads_every_number_form() {
    let place = [2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 5.0, 6.0, 7.1, 1.0];
    let half = 0.5f32.sqrt();
    for (order, value, low) in [
        ("xformOp:translate", Value::Vector([0.1, 2.0, 3.0]), [0.1, 2.0, 3.0]),
        ("xformOp:translate", Value::Small([-3, 2, 1]), [-3.0, 2.0, 1.0]),
        ("xformOp:transform", Value::Matrix(place), [5.0, 6.0, 7.1]),
        ("xformOp:rotateZ", Value::Double(90.0), [-1.0, 0.0, 0.0]),
        ("xformOp:orient", Value::Quaternion([half, 0.0, 0.0, half]), [-1.0, 0.0, 0.0]),
        ("xformOp:translate", Value::Samples(vec![(1.0, Value::Vector([4.0, 0.0, 0.1])), (2.0, Value::Small([9, 9, 9]))]), [4.0, 0.0, 0.1]),
    ] {
        let mut file = Crate::scene([0, 8, 0], vec!["Strip"]);
        strip(&mut file, 1);
        match order {
            _ if matches!(value, Value::Samples(_)) => file.spec(&format!("/Strip.{order}"), 1, &[("timeSamples", value.clone())]),
            _ => file.attribute(&format!("/Strip.{order}"), value.clone()),
        }
        file.attribute("/Strip.xformOpOrder", Value::Tokens(vec![order]));
        let scene = uniview_usd::read(&file.bytes()).unwrap();
        let found = measure(&scene).0;
        assert!((0..3).all(|k| (found[k] - low[k]).abs() < 1e-5), "{value:?} {found:?}");
        assert_eq!(scene.notes.iter().any(|n| n.contains("animation")), matches!(value, Value::Samples(_)));
    }
}

#[test]
fn reads_short_and_pressed_numbers() {
    let mut file = Crate::scene([0, 8, 0], vec!["Strip"]);
    file.prim("/Strip", "Mesh", &[]);
    // 0, 1 and -2 as halves.
    file.attribute("/Strip.points", Value::Halves(vec![[0; 3], [0x3c00, 0, 0], [0x3c00, 0xc000, 0]]));
    file.attribute("/Strip.faceVertexCounts", Value::Ints(vec![3]));
    file.attribute("/Strip.faceVertexIndices", Value::Ints(vec![0, 1, 2]));
    assert!(near(measure(&uniview_usd::read(&file.bytes()).unwrap()).0, [0.0, -2.0, 0.0]));

    // An opacity for each square, as whole numbers and from a table.
    for opacity in [[0.0, 1.0], [0.25, 1.0]] {
        let mut file = Crate::scene([0, 8, 0], vec!["Strip"]);
        strip(&mut file, 20);
        file.spec("/Strip.primvars:displayColor", 1, &[("default", Value::Floats(vec![[1.0, 0.0, 0.0]; 20])), ("interpolation", Value::Token("uniform"))]);
        let values = (0..20).map(|i| opacity[i % 2]).collect();
        file.spec("/Strip.primvars:displayOpacity", 1, &[("default", Value::Scalars(values)), ("interpolation", Value::Token("uniform"))]);
        let scene = uniview_usd::read(&file.bytes()).unwrap();
        let mesh = &scene.meshes[0];
        let found: Vec<[u8; 4]> = mesh.triangles.iter().step_by(2).map(|t| mesh.colors[t[0] as usize]).collect();
        assert_eq!(found.len(), 20);
        assert!(found.iter().all(|c| c[..3] == [255, 0, 0]));
        assert!(found.chunks(2).all(|c| c[0][3] < 70 && c[1][3] == 255), "{found:?}");
    }
}

#[test]
fn follows_references_and_instances() {
    let mut file = Crate::scene([0, 8, 0], vec!["Kind", "A", "B"]);
    file.spec("/Kind", 6, &[("specifier", Value::Specifier(2)), ("primChildren", Value::Names(vec!["Strip"]))]);
    file.prim("/Kind/Strip", "Mesh", &[]);
    file.attribute("/Kind/Strip.points", Value::Floats(vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]));
    file.attribute("/Kind/Strip.faceVertexCounts", Value::Ints(vec![3]));
    file.attribute("/Kind/Strip.faceVertexIndices", Value::Ints(vec![0, 1, 2]));
    let more = |v: Value| [("instanceable", Value::Bool(true)), v_name(v)];
    file.prim("/A", "Xform", &more(Value::Reference("", "/Kind")));
    file.prim("/B", "Xform", &more(Value::Paths(vec!["/Kind"])));
    file.attribute("/B.xformOp:translate", Value::Small([5, 0, 0]));
    file.attribute("/B.xformOpOrder", Value::Tokens(vec!["xformOp:translate"]));
    let scene = uniview_usd::read(&file.bytes()).unwrap();
    assert_eq!((scene.meshes.len(), parts(&scene).len()), (1, 2));
    assert!(near(measure(&scene).1, [6.0, 1.0, 0.0]));
}

fn v_name(value: Value) -> (&'static str, Value) {
    (if matches!(value, Value::Reference(..)) { "references" } else { "inheritPaths" }, value)
}

#[test]
fn opens_the_chosen_variant() {
    let mut file = Crate::scene([0, 8, 0], vec!["A"]);
    let fields = [("variantSetNames", Value::Names(vec!["size"])), ("variantSelection", Value::Choice("size", "big"))];
    file.prim("/A", "Cube", &fields);
    file.spec("/A{size=}", 11, &[("variantChildren", Value::Names(vec!["big", "small"]))]);
    for (path, size) in [("/A{size=small}", 1.0), ("/A{size=big}", 3.0)] {
        file.spec(path, 10, &[]);
        file.attribute(&format!("{path}.size"), Value::Double(size));
    }
    assert!(near(measure(&uniview_usd::read(&file.bytes()).unwrap()).1, [1.5; 3]));
}
