//! Scenes put together from layers, references and the like.

mod support;

use support::*;

const CUBE: &str = "def Cube \"Box\" { double size = 2 }";

fn package(files: &[(&str, &str)]) -> uniview_model::Scene {
    let files: Vec<_> = files.iter().map(|(name, body)| (*name, text(body))).collect();
    let files: Vec<_> = files.iter().map(|(name, data)| (*name, &data[..])).collect();
    uniview_usd::read(&zip(&files)).unwrap()
}

/// How wide everything shown is.
fn width(scene: &uniview_model::Scene) -> f64 {
    let (low, high, _) = measure(scene);
    high[0] - low[0]
}

#[test]
fn stronger_layers_win() {
    let root = b"#usda 1.0\n(\n subLayers = [@./parts/strong.usda@, @parts/weak.usda@]\n metersPerUnit = 1\n)\n";
    let strong = text("over \"Box\" { double size = 4 }");
    let weak = text("def Cube \"Box\" { double size = 9 }\ndef Cube \"Far\" { double3 xformOp:translate = (20, 0, 0)\n uniform token[] xformOpOrder = [\"xformOp:translate\"] }");
    let scene = uniview_usd::read(&zip(&[("root.usda", root), ("parts/strong.usda", &strong), ("parts/weak.usda", &weak)])).unwrap();
    assert_eq!(parts(&scene).len(), 2);
    assert!(near(measure(&scene).0, [-2.0; 3]));
    assert!((width(&scene) - 23.0).abs() < 1e-6);
}

#[test]
fn references_and_payloads_bring_parts_in() {
    for arc in ["references = @a/part.usda@", "prepend payload = @a/part.usda@</Box>", "prepend references = [@a/part.usda@</Box>]"] {
        let body = format!("def \"Here\" ( {arc} ) {{ double size = 6 }}");
        let data = format!("#usda 1.0\n(\n defaultPrim = \"Box\"\n)\n{CUBE}").into_bytes();
        let scene = uniview_usd::read(&zip(&[("root.usda", &text(&body)), ("a/part.usda", &data)])).unwrap();
        assert!(near(measure(&scene).1, [3.0; 3]), "{arc}");
        assert_eq!(scene.nodes[0].name, "Here");
    }
}

#[test]
fn names_parts_that_are_not_in_the_file() {
    let scene = read(&format!("{CUBE}\ndef Xform \"Wheel\" ( references = @../parts/wheel.usd@ ) {{}}"));
    let missing: Vec<_> = scene.nodes.iter().filter_map(|n| Some((&*n.name, n.missing.as_deref()?))).collect();
    assert_eq!(missing, [("Wheel", "wheel.usd")]);
    // Materials are no parts.
    let scene = read(&format!("{CUBE}\ndef \"Looks\" ( references = @looks.mtlx@</Looks> ) {{}}"));
    assert!(scene.nodes.len() == 1 && scene.notes[0].contains("MaterialX"));
    let scene = read(&format!("{CUBE}\ndef \"Looks\" ( references = @looks.usd@</Looks> ) {{}}"));
    assert!(scene.nodes.len() == 1 && scene.notes[0].contains("looks.usd"));
    let scene = uniview_usd::read(format!("#usda 1.0\n(subLayers = [@other.usda@])\n{CUBE}").as_bytes()).unwrap();
    assert!(scene.notes.iter().any(|n| n.contains("other.usda")), "{:?}", scene.notes);
}

#[test]
fn classes_give_what_is_not_stated() {
    let scene = read("class \"_big\" { double size = 8 }\ndef Cube \"A\" ( inherits = </_big> ) {}\ndef Cube \"B\" ( specializes = </_big> ) { double size = 1 }");
    let sizes: Vec<f64> = parts(&scene).iter().map(|(n, _)| scene.meshes[n.meshes[0] as usize].positions[0][0].abs()).collect();
    assert_eq!(sizes, [4000.0, 500.0]);
}

#[test]
fn shows_the_chosen_variant() {
    let body = |choice: &str| {
        format!(
            "def Xform \"A\" ( prepend variantSets = \"kind\"\n {choice} ) {{
                variantSet \"kind\" = {{
                    \"box\" {{ def Cube \"Shape\" {{ double size = 2 }} }}
                    \"ball\" {{ def Sphere \"Shape\" {{ double radius = 5 }} }}
                }}
            }}"
        )
    };
    let scene = read(&body("variants = { string kind = \"ball\" }"));
    assert!((width(&scene) - 10.0).abs() < 0.1);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    // Nothing is chosen: an empty view helps nobody.
    let scene = read(&body(""));
    assert!((width(&scene) - 2.0).abs() < 1e-6);
    assert!(scene.notes[0].contains("variants"), "{:?}", scene.notes);
}

#[test]
fn instances_share_their_shapes() {
    let thing = format!("class Xform \"Thing\" {{ {CUBE}\n def Xform \"In\" {{ def Mesh \"Plate\" {{ {SQUARE} }} }} }}");
    let copies: String = (0..4)
        .map(|i| format!("def \"C{i}\" ( instanceable = true\n inherits = </Thing> ) {{ double3 xformOp:translate = ({}, 0, 0)\n uniform token[] xformOpOrder = [\"xformOp:translate\"] }}\n", i * 10))
        .collect();
    let scene = read(&format!("{thing}\n{copies}"));
    assert_eq!((scene.meshes.len(), parts(&scene).len()), (2, 8));
    assert!((width(&scene) - 32.0).abs() < 1e-6);
    let last = scene.nodes.iter().rposition(|n| n.name == "Plate").unwrap();
    let above = |i: usize| scene.nodes[i].parent.unwrap() as usize;
    assert_eq!(scene.nodes[above(above(last))].name, "C3");
}

#[test]
fn point_instancers_place_their_copies() {
    let scene = read(
        "def PointInstancer \"Many\" {
            rel prototypes = [</Many/Kinds/Box>, </Many/Kinds/Ball>]
            int[] protoIndices = [0, 1, 0, 0, 7]
            point3f[] positions = [(0, 0, 0), (10, 0, 0), (20, 0, 0), (90, 0, 0), (0, 0, 0)]
            quath[] orientations = [(1, 0, 0, 0), (1, 0, 0, 0), (0.7071, 0, 0, 0.7071), (1, 0, 0, 0), (1, 0, 0, 0)]
            float3[] scales = [(1, 1, 1), (1, 1, 1), (1, 3, 1), (1, 1, 1), (1, 1, 1)]
            int64[] invisibleIds = [3]
            over \"Kinds\" {
                def Cube \"Box\" { double size = 2 }
                def Sphere \"Ball\" { double radius = 1 }
            }
        }",
    );
    let found = parts(&scene);
    let names: Vec<_> = found.iter().map(|(n, _)| &*n.name).collect();
    assert_eq!(names, ["Box 1", "Ball 2", "Box 3"]);
    assert_eq!(scene.meshes.len(), 2);
    // The last box is long in Y before it is turned.
    let (low, high, _) = measure(&scene);
    assert!((low[0] + 1.0).abs() < 1e-3 && (high[0] - 23.0).abs() < 1e-2, "{low:?} {high:?}");
}

#[test]
fn hides_what_is_not_to_be_seen() {
    let scene = read(&format!(
        "def Xform \"A\" {{ {CUBE}\n def Cube \"Help\" {{ uniform token purpose = \"guide\"\n double size = 50 }} }}
         def Xform \"B\" {{ token visibility = \"invisible\"\n def Cube \"Big\" {{ double size = 60 }} }}
         def Cube \"Off\" ( active = false ) {{ double size = 70 }}
         over \"Nothing\" {{ def Cube \"C\" {{ double size = 80 }} }}"
    ));
    assert_eq!(parts(&scene).len(), 1);
    assert!((width(&scene) - 2.0).abs() < 1e-6);
    let names: Vec<_> = scene.nodes.iter().map(|n| &*n.name).collect();
    assert_eq!(names, ["A", "Box", "Help", "B", "Big"]);
}

#[test]
fn opens_packages_inside_packages() {
    let inner = zip(&[("part.usda", &text(CUBE)[..])]);
    let root = text("def \"A\" ( references = @sub/inner.usdz@</Box> ) {}\ndef \"B\" ( references = @sub/inner.usdz[part.usda]@</Box> ) {}");
    let scene = uniview_usd::read(&zip(&[("root.usda", &root), ("sub/inner.usdz", &inner)])).unwrap();
    assert_eq!(parts(&scene).len(), 2);
}

#[test]
fn ends_when_parts_hold_themselves() {
    let scene = package(&[("a.usda", &format!("def \"A\" ( references = @b.usda@</B> ) {{ {CUBE} }}")), ("b.usda", "def \"B\" { def \"In\" ( references = @a.usda@</A> ) {} }")]);
    assert!(!parts(&scene).is_empty());
    let scene = read(&format!("def \"A\" ( references = </A> ) {{ {CUBE} }}"));
    assert_eq!(parts(&scene).len(), 1);
    let scene = read(&format!("{CUBE}\ndef PointInstancer \"P\" {{ rel prototypes = [</P/In>]\n int[] protoIndices = [0]\n point3f[] positions = [(0, 0, 0)]\n def Xform \"In\" {{ def \"Out\" ( references = </P> ) {{}} }} }}"));
    assert!(!parts(&scene).is_empty());
}
