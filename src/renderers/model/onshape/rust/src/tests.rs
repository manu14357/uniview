//! Bundles written here and read back; the built-in warm-up file is one of them.

use super::*;

/// A Part Studio's export: the STEP reader's own small file, whose part is "surfaces".
const STUDIO: &[u8] = include_bytes!("../../../step/rust/assets/warm-up.stp");
const DOCUMENT: &str = "d0c0000000000000000000d0";

fn manifest(elements: &[(&str, &str)], root: Option<&str>) -> String {
    let elements: Vec<String> =
        elements.iter().map(|(id, kind)| format!(r#"{{"id": "{id}", "type": "{kind}", "name": "Element {id}"}}"#)).collect();
    let root = root.map(|r| format!(r#", "root_element": "{r}""#)).unwrap_or_default();
    format!(
        r#"{{"schema": "onshape-bundle/1", "consistent": true, "document": {{"id": "{DOCUMENT}", "microversion": "0123456789abcdef01234567", "name": "Test"}}, "elements": [{}]{root}}}"#,
        elements.join(", ")
    )
}

fn instance(id: &str, kind: &str, name: &str, element: &str) -> String {
    format!(r#"{{"id": "{id}", "type": "{kind}", "name": "{name}", "partId": "JHD", "elementId": "{element}", "documentId": "{DOCUMENT}", "suppressed": false}}"#)
}

fn occurrence(path: &[&str], x: f64, y: f64) -> String {
    let path: Vec<String> = path.iter().map(|p| format!("\"{p}\"")).collect();
    format!(r#"{{"path": [{}], "transform": [1, 0, 0, {x}, 0, 1, 0, {y}, 0, 0, 1, 0, 0, 0, 0, 1], "hidden": false, "fixed": false}}"#, path.join(", "))
}

/// Two copies of a part, and a subassembly with a third, all in metres.
fn definition(part: &str) -> String {
    let root = [instance("MA", "Part", "surfaces <1>", "ps"), instance("MB", "Part", "surfaces <2>", "ps"), instance("MS", "Assembly", "Sub <1>", "sub")];
    let occurrences = [occurrence(&["MA"], 0.0, 0.0), occurrence(&["MB"], 0.1, 0.0), occurrence(&["MS"], 0.0, 0.1), occurrence(&["MS", "MC"], 0.05, 0.1)];
    format!(
        r#"{{"rootAssembly": {{"documentId": "{DOCUMENT}", "elementId": "asm", "instances": [{}], "occurrences": [{}], "features": [], "patterns": []}},
        "subAssemblies": [{{"documentId": "{DOCUMENT}", "elementId": "sub", "instances": [{}]}}],
        "parts": [{{"documentId": "{DOCUMENT}", "elementId": "ps", "partId": "JHD", "name": "{part}"}}]}}"#,
        root.join(", "),
        occurrences.join(", "),
        instance("MC", "Part", "surfaces <3>", "ps")
    )
}

fn warm_up() -> Vec<u8> {
    zip::stored(&[
        ("manifest.json", manifest(&[("asm", "ASSEMBLY"), ("ps", "PARTSTUDIO"), ("sub", "ASSEMBLY")], Some("asm")).as_bytes()),
        ("assemblies/asm/definition.json", definition("surfaces").as_bytes()),
        ("partstudios/ps/export.step", STUDIO),
    ])
}

fn node<'a>(scene: &'a Scene, name: &str) -> &'a Node {
    scene.nodes.iter().find(|n| n.name == name).unwrap()
}

#[test]
fn warm_up_file_is_current() {
    let file = warm_up();
    let scene = read(&file).unwrap();
    assert_eq!(scene.version, "Onshape");
    let studio = uniview_step::read(STUDIO).unwrap();
    // The Part Studio's meshes come once, however many times its part is placed.
    assert!(!scene.meshes.is_empty() && scene.meshes.len() <= studio.meshes.len());
    assert_eq!(scene.notes, studio.notes);
    assert_eq!(node(&scene, "surfaces <2>").placement[0][3], 100.0);
    assert_eq!(node(&scene, "Sub <1>").placement[1][3], 100.0);
    // Placed in its subassembly, which is placed already.
    let third = node(&scene, "surfaces <3>");
    assert_eq!((third.placement[0][3], third.placement[1][3]), (50.0, 0.0));
    assert_eq!(scene.nodes.iter().filter(|n| n.name == "surfaces").count(), 3);
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.onshape-bundle");
    if std::fs::read(path).ok() != Some(file.clone()) {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).unwrap();
        std::fs::write(path, &file).unwrap();
    }
}

#[test]
fn shows_the_root_part_studio_and_hides_the_others() {
    let file = zip::stored(&[
        ("manifest.json", manifest(&[("one", "PARTSTUDIO"), ("two", "PARTSTUDIO"), ("three", "PARTSTUDIO")], Some("two")).as_bytes()),
        ("partstudios/one/export.step", STUDIO),
        ("partstudios/two/export.step", STUDIO),
        ("partstudios/three/features.json", b"{\"features\": []}"),
    ]);
    let scene = read(&file).unwrap();
    let tops: Vec<(&str, bool)> = scene.nodes.iter().filter(|n| n.parent.is_none()).map(|n| (n.name.as_str(), n.visible)).collect();
    assert_eq!(tops, [("Element one", false), ("Element two", true)]);
    let studio = uniview_step::read(STUDIO).unwrap();
    assert_eq!(scene.meshes.len(), 2 * studio.meshes.len());
}

#[test]
fn notes_parts_that_are_not_found() {
    let elements = manifest(&[("asm", "ASSEMBLY"), ("ps", "PARTSTUDIO")], Some("asm"));
    let file = zip::stored(&[
        ("manifest.json", elements.as_bytes()),
        ("assemblies/asm/definition.json", definition("Bracket").as_bytes()),
        ("partstudios/ps/export.step", STUDIO),
    ]);
    assert_eq!(read(&file).unwrap_err(), error(NOT_FOUND));
    let elsewhere = definition("surfaces").replacen("\"elementId\": \"ps\"", "\"elementId\": \"gone\"", 2);
    let file = zip::stored(&[
        ("manifest.json", elements.as_bytes()),
        ("assemblies/asm/definition.json", elsewhere.as_bytes()),
        ("partstudios/ps/export.step", STUDIO),
    ]);
    let scene = read(&file).unwrap();
    assert!(scene.notes.contains(&"2 parts of the assembly could not be found in the shapes of their Part Studios.".to_owned()), "{:?}", scene.notes);
}

#[test]
fn says_why_a_bundle_cannot_be_shown() {
    assert_eq!(read(b"").unwrap_err(), error(NOT_BUNDLE));
    assert_eq!(read(&zip::stored(&[("manifest.json", b"{")])).unwrap_err(), error(NOT_BUNDLE));
    let newer = manifest(&[], None).replace("bundle/1", "bundle/2");
    assert_eq!(read(&zip::stored(&[("manifest.json", newer.as_bytes())])).unwrap_err(), error(NEWER));
    let studio = manifest(&[("ps", "PARTSTUDIO")], None);
    assert_eq!(read(&zip::stored(&[("manifest.json", studio.as_bytes())])).unwrap_err(), error(NO_SHAPE));
    let assembly = manifest(&[("asm", "ASSEMBLY")], Some("asm"));
    assert_eq!(read(&zip::stored(&[("manifest.json", assembly.as_bytes())])).unwrap_err(), error(NO_DEFINITION));
    let empty = r#"{"rootAssembly": {"instances": [], "occurrences": []}, "subAssemblies": [], "parts": []}"#;
    let file = zip::stored(&[("manifest.json", assembly.as_bytes()), ("assemblies/asm/definition.json", empty.as_bytes())]);
    assert_eq!(read(&file).unwrap_err(), error(EMPTY));
    let broken = zip::stored(&[("manifest.json", studio.as_bytes()), ("partstudios/ps/export.step", b"ISO-10303-21;")]);
    assert!(read(&broken).is_err());
}

#[test]
fn reads_names_and_transforms() {
    assert_eq!(without_number("Bracket <12>"), "Bracket");
    assert_eq!(without_number("Gear <a>"), "Gear <a>");
    let moved = json::parse(b"[0, -1, 0, 0.001, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]").unwrap();
    let m = transform(&moved).unwrap();
    assert_eq!((m[0][1], m[0][3]), (-1.0, 1.0));
    let back = multiply(&inverse(&m).unwrap(), &m);
    assert!(back.iter().flatten().zip(IDENTITY.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-12));
    assert_eq!(transform(&json::parse(b"[1, 0, 0]").unwrap()), None);
}

#[test]
fn damaged_bundles_give_an_error_or_a_note() {
    let file = warm_up();
    for cut in (0..file.len()).step_by(211) {
        let _ = read(&file[..cut]);
    }
    let mut bytes = file;
    let mut state: u64 = 3;
    for _ in 0..400 {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let at = (state >> 33) as usize % bytes.len();
        let old = bytes[at];
        bytes[at] = b"0123456789-.,;\"[]{}: e"[(state >> 20) as usize % 22];
        let _ = read(&bytes);
        bytes[at] = old;
    }
}
