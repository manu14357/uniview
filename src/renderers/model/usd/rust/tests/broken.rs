//! Files that break the rules end in a sentence, not in a panic.

mod support;

use support::*;
use uniview_model::Scene;

const BODY: &str = "
def Xform \"A\" ( prepend variantSets = \"v\"\n variants = { string v = \"one\" } ) {
    double3 xformOp:translate = (1, 2.5e1, -3)
    uniform token[] xformOpOrder = [\"xformOp:translate\"]
    variantSet \"v\" = { \"one\" { def Cube \"C\" { double size.timeSamples = { 0: 1, 2: 3 } } } }
    def Mesh \"M\" (
        doc = \"\"\"text in
            lines\"\"\"
    ) {
        point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
        int[] faceVertexCounts = [4]
        int[] faceVertexIndices = [0, 1, 2, 3]
        color3f[] primvars:displayColor = [(1, 0, 0)]
    }
}
def \"B\" ( references = [@b.usda@</X>, </A>] ) {}
def PointInstancer \"P\" {
    rel prototypes = </A/M>
    int[] protoIndices = [0, 0, 0]
    point3f[] positions = [(0, 0, 0), (1, 0, 0), (2, 0, 0)]
}
";

fn binary(version: [u8; 3]) -> Vec<u8> {
    let mut file = Crate::scene(version, vec!["A", "B"]);
    file.prim("/A", "Mesh", &[]);
    file.attribute("/A.points", Value::Floats((0..40).map(|i| [i as f32, (i % 2) as f32, 0.0]).collect()));
    file.attribute("/A.faceVertexCounts", Value::Ints(vec![3; 38]));
    file.attribute("/A.faceVertexIndices", Value::Ints((0..38).flat_map(|i| [i, i + 1, i + 2]).collect()));
    file.attribute("/A.primvars:displayOpacity", Value::Scalars((0..40).map(|i| (i % 3) as f32 / 2.0).collect()));
    file.attribute("/A.xformOp:translate", Value::Samples(vec![(0.0, Value::Vector([0.1, 0.2, 0.3]))]));
    file.attribute("/A.xformOpOrder", Value::Tokens(vec!["xformOp:translate"]));
    file.spec("/B", 6, &[("specifier", Value::Specifier(0)), ("references", Value::Reference("", "/A"))]);
    file.bytes()
}

/// Numbers that look like chance but are the same each time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) as usize % sides
    }
}

/// What comes out of a damaged file can be shown, or it is a sentence.
fn check(result: Result<Scene, uniview_usd::ReadError>) {
    match result {
        Ok(scene) => {
            for mesh in &scene.meshes {
                assert!(mesh.triangles.iter().flatten().all(|i| (*i as usize) < mesh.positions.len()));
            }
            drop(scene.pack());
        }
        Err(error) => assert!(error.to_string().ends_with('.'), "{error}"),
    }
}

fn damage(good: &[u8], rounds: usize) {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    for _ in 0..rounds {
        let mut file = good.to_vec();
        for _ in 0..=dice.roll(4) {
            let at = dice.roll(file.len());
            match dice.roll(5) {
                0 => file[at] = 0xff,
                1 => file[at] = file[at].wrapping_add(1),
                2 => file[at] ^= 1 << dice.roll(8),
                3 => {
                    let end = (at + dice.roll(20)).min(file.len());
                    file.drain(at..end);
                }
                _ => {
                    let end = (at + dice.roll(8)).min(file.len());
                    file[at..end].fill(0xff);
                }
            }
            if file.is_empty() {
                break;
            }
        }
        check(uniview_usd::read(&file));
    }
}

#[test]
fn the_files_are_good_before_they_are_damaged() {
    assert_eq!(parts(&read(BODY)).len(), 8);
    assert_eq!(parts(&uniview_usd::read(&binary([0, 8, 0])).unwrap()).len(), 2);
}

#[test]
fn survives_damaged_text() {
    damage(&text(BODY), 20_000);
}

#[test]
fn survives_damaged_binaries() {
    for version in [[0, 0, 1], [0, 4, 0], [0, 8, 0]] {
        damage(&binary(version), 20_000);
    }
}

#[test]
fn survives_damaged_packages() {
    damage(&zip(&[("a.usda", &text(BODY)), ("b.usda", &text("def Cube \"X\" {}")), ("c.usdc", &binary([0, 8, 0]))]), 10_000);
}

#[test]
fn survives_files_that_end_early() {
    for file in [text(BODY), binary([0, 8, 0]), binary([0, 1, 0]), zip(&[("a.usda", &text(BODY))])] {
        (0..file.len()).for_each(|end| check(uniview_usd::read(&file[..end])));
    }
}

#[test]
fn says_what_is_wrong() {
    let error = |bytes: &[u8]| uniview_usd::read(bytes).unwrap_err().to_string();
    assert!(error(b"solid cube").contains("not a USD file"));
    assert!(error(b"").contains("not a USD file"));
    assert_eq!(error(b"#usda 1.0\ndef Cube \"A\"\n{\n  double = = 3\n}\n"), "This USD file is damaged: line 4 cannot be read.");
    assert!(error(&text("def Volume \"V\" {}")).contains("only volumes"));
    assert!(error(&text("def Material \"M\" {}")).contains("only materials"));
    assert!(error(&text("def SkelAnimation \"A\" {}")).contains("only an animation"));
    assert!(error(&text("over \"A\" { int x = 1 }")).contains("only adds to a model in other files"));
    assert!(error(&text("def Xform \"P\" {}")).contains("no 3D shape"));
    assert!(error(&zip(&[("a.png", b"123")])).contains("no USD scene"));
}

#[test]
fn survives_deep_files() {
    let deep = |open: &str, close: &str| text(&format!("{}{}", open.repeat(100_000), close.repeat(100_000)));
    check(uniview_usd::read(&deep("def \"A\" {\n", "}\n")));
    check(uniview_usd::read(&deep("( ", ")")));
    let lists = format!("def Cube \"C\" {{ double size = {}{} }}", "[".repeat(100_000), "]".repeat(100_000));
    check(uniview_usd::read(&text(&lists)));
    let tables = format!("def Cube \"C\" ( customData = {}{} ) {{}}", "{ dictionary a = ".repeat(50_000), "}".repeat(50_000));
    check(uniview_usd::read(&text(&tables)));
}

#[test]
fn ends_when_references_multiply() {
    // Each part holds the next one ten times.
    let body: String = (0..30)
        .map(|i| format!("class \"K{i}\" {{\n{}}}\n", (0..10).map(|k| format!("def \"P{k}\" ( references = </K{}> ) {{}}\n", i + 1)).collect::<String>()))
        .collect();
    check(uniview_usd::read(&text(&format!("{body}class Cube \"K30\" {{}}\ndef \"A\" ( references = </K0> ) {{}}"))));
}
