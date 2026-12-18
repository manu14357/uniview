//! Makes the small file the engine opens before the first real one:
//! `cargo test -p uniview-usd --test warm_up -- --ignored`

mod support;

use support::*;

#[test]
#[ignore = "writes into the sources"]
fn makes_the_warm_up_file() {
    let mut file = Crate::scene([0, 8, 0], vec!["Part"]);
    let n = 16i32;
    file.prim("/Part", "Xform", &[("primChildren", Value::Names(vec!["Skin", "Ball"]))]);
    file.attribute("/Part.xformOp:translate", Value::Vector([0.1, 0.0, 0.0]));
    file.attribute("/Part.xformOpOrder", Value::Tokens(vec!["xformOp:translate"]));
    let points: Vec<[f32; 3]> = (0..=n).flat_map(|i| (0..=n).map(move |j| [i as f32 / 8.0, j as f32 / 8.0, ((i * j) % 5) as f32 / 16.0])).collect();
    let at = |i: i32, j: i32| i * (n + 1) + j;
    let (mut counts, mut idx) = (Vec::new(), Vec::new());
    for (i, j) in (0..n * n).map(|k| (k / n, k % n)) {
        let [a, b, c, d] = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
        if (i + j) % 3 == 0 {
            counts.extend([3, 3]);
            idx.extend([a, b, c, a, c, d]);
        } else {
            counts.push(4);
            idx.extend([a, b, c, d]);
        }
    }
    file.prim("/Part/Skin", "Mesh", &[("primChildren", Value::Names(vec!["Some"]))]);
    file.attribute("/Part/Skin.points", Value::Floats(points));
    file.attribute("/Part/Skin.faceVertexCounts", Value::Ints(counts));
    file.spec("/Part/Skin.primvars:normals", 1, &[("default", Value::Floats(vec![[0.0, 0.0, 1.0], [0.0, 0.6, 0.8], [0.6, 0.0, 0.8]])), ("interpolation", Value::Token("faceVarying"))]);
    file.attribute("/Part/Skin.primvars:normals:indices", Value::Ints(idx.iter().map(|i| i % 3).collect()));
    file.attribute("/Part/Skin.faceVertexIndices", Value::Ints(idx));
    file.attribute("/Part/Skin.subdivisionScheme", Value::Token("none"));
    file.prim("/Part/Skin/Some", "GeomSubset", &[]);
    file.attribute("/Part/Skin/Some.elementType", Value::Token("face"));
    file.attribute("/Part/Skin/Some.familyName", Value::Token("materialBind"));
    file.attribute("/Part/Skin/Some.indices", Value::Ints((0..40).collect()));
    file.spec("/Part/Skin/Some.material:binding", 8, &[("targetPaths", Value::Paths(vec!["/Part/Red"]))]);
    file.spec("/Part/Red", 6, &[("specifier", Value::Specifier(0)), ("typeName", Value::Token("Material")), ("primChildren", Value::Names(vec!["S"]))]);
    file.spec("/Part/Red.outputs:surface", 1, &[("connectionPaths", Value::Paths(vec!["/Part/Red/S.outputs:surface"]))]);
    file.prim("/Part/Red/S", "Shader", &[]);
    file.attribute("/Part/Red/S.info:id", Value::Token("UsdPreviewSurface"));
    file.attribute("/Part/Red/S.inputs:diffuseColor", Value::Vector([0.8, 0.1, 0.1]));
    file.attribute("/Part/Red/S.inputs:opacity", Value::Double(1.0));
    file.prim("/Part/Ball", "Mesh", &[]);
    file.attribute("/Part/Ball.points", Value::Floats((0..8).map(|i| [0, 1, 2].map(|k| (i >> k & 1) as f32)).collect()));
    file.attribute("/Part/Ball.faceVertexCounts", Value::Ints(vec![4; 6]));
    file.attribute("/Part/Ball.faceVertexIndices", Value::Ints(vec![0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5]));
    file.attribute("/Part/Ball.subdivisionScheme", Value::Token("catmullClark"));
    let body = "def Xform \"Root\" {
  def \"A\" ( prepend references = @part.usdc@</Part> ) { double3 xformOp:translate = (0, 0, 0) }
  def \"B\" ( instanceable = true\n prepend references = @part.usdc@</Part> ) { double3 xformOp:translate = (3, 0, 0)\n uniform token[] xformOpOrder = [\"xformOp:translate\"] }
  def Mesh \"Plate\" {
    point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1.5, 0), (0.5, 0.25, 0), (0, 1e0, -0.125)]
    int[] faceVertexCounts = [5]
    int[] faceVertexIndices = [0, 1, 2, 3, 4]
    normal3f[] normals = [(0, 0, 1), (0, 0, 1), (0, 0, 1), (0, 0, 1), (0, 0, 1)] ( interpolation = \"vertex\" )
    color3f[] primvars:displayColor = [(0.5, 0.5, 0.5)]
  }
}";
    let part = file.bytes();
    let file = zip(&[("warm-up.usda", &text(body)), ("part.usdc", &part)]);
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.usdz"), file).unwrap();
}
