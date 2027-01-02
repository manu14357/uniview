//! What the kinds of shapes look like, and where they are.

mod support;

use support::*;
use uniview_model::Scene;

const PLACED: &str = "def Cube \"Box\" { double size = 2";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01 * b.abs().max(1.0)
}

/// The colour of each triangle of the only mesh.
fn colors(scene: &Scene) -> Vec<[u8; 4]> {
    let (node, _) = parts(scene)[0];
    let mesh = &scene.meshes[node.meshes[0] as usize];
    mesh.triangles.iter().map(|t| node.color.unwrap_or_else(|| mesh.colors.get(t[0] as usize).copied().unwrap_or_default())).collect()
}

#[test]
fn polygons_with_notches_holes_and_either_turn() {
    // An L of area 3, and a face that is a hole.
    let body = |more: &str| {
        read(&format!(
            "def Mesh \"L\" {{
                point3f[] points = [(0, 0, 0), (2, 0, 0), (2, 1, 0), (1, 1, 0), (1, 2, 0), (0, 2, 0), (0, 0, 5)]
                int[] faceVertexCounts = [6, 3]
                int[] faceVertexIndices = [0, 1, 2, 3, 4, 5, 0, 1, 6]
                int[] holeIndices = [1]\n {more} }}"
        ))
    };
    let up = |scene: &Scene| {
        let mesh = &scene.meshes[0];
        let [a, b, c] = mesh.triangles[0].map(|i| mesh.positions[i as usize]);
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0
    };
    let scene = body("");
    assert!(close(measure(&scene).2, 3.0) && up(&scene));
    assert!(near(measure(&scene).1, [2.0, 2.0, 0.0]), "the unused point is gone");
    assert!(!up(&body("uniform token orientation = \"leftHanded\"")));
}

#[test]
fn colours_spread_in_every_way() {
    let two = |how: &str, values: &str, more: &str| {
        colors(&read(&format!(
            "def Mesh \"M\" {{
                point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 0, 1)]
                int[] faceVertexCounts = [3, 3]
                int[] faceVertexIndices = [0, 1, 2, 0, 1, 3]
                color3f[] primvars:displayColor = [{values}] ( interpolation = \"{how}\" )\n {more} }}"
        )))
    };
    let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
    assert_eq!(two("constant", "(1, 0, 0)", ""), [red; 2]);
    assert_eq!(two("uniform", "(1, 0, 0), (0, 0, 1)", ""), [red, blue]);
    assert_eq!(two("uniform", "(0, 0, 1), (1, 0, 0)", "int[] primvars:displayColor:indices = [1, 0]"), [red, blue]);
    assert_eq!(two("vertex", "(1, 0, 0), (0, 0, 1), (0, 0, 1), (0, 0, 1)", ""), [red; 2]);
    assert_eq!(two("faceVarying", "(1, 0, 0), (1, 0, 0), (1, 0, 0), (0, 0, 1), (0, 0, 1), (0, 0, 1)", ""), [red, blue]);
    let clear = two("constant", "(1, 0, 0)", "float[] primvars:displayOpacity = [0.5]");
    assert!(clear[0][3] > 120 && clear[0][3] < 135);
    // A count that fits nothing leaves the mesh without colours.
    assert_eq!(two("vertex", "(1, 0, 0), (0, 0, 1), (0, 0, 1)", ""), [[0; 4]; 2]);
}

#[test]
fn normals_follow_the_file() {
    let scene = read(&format!("def Mesh \"M\" {{ {SQUARE}\n normal3f[] normals = [(0, 3, 4)] ( interpolation = \"constant\" ) }}"));
    let found = scene.meshes[0].normals[0];
    assert!((found[1] - 0.6).abs() < 1e-6 && (found[2] - 0.8).abs() < 1e-6);
    // Primvars win; corners with different normals are different vertices.
    let scene = read(
        "def Mesh \"M\" {
            point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 1)]
            int[] faceVertexCounts = [3, 3]
            int[] faceVertexIndices = [0, 1, 2, 2, 1, 3]
            normal3f[] normals = [(0, 0, 1), (0, 0, 1), (0, 0, 1), (0, 0, 1)]
            normal3f[] primvars:normals = [(1, 0, 0), (0, 1, 0)] ( interpolation = \"faceVarying\" )
            int[] primvars:normals:indices = [0, 0, 0, 1, 1, 0]
        }",
    );
    assert_eq!(scene.meshes[0].positions.len(), 6);
    assert_eq!(scene.meshes[0].normals.iter().filter(|n| **n == [0.0, 1.0, 0.0]).count(), 2);
}

#[test]
fn materials_colour_parts_and_faces() {
    let material = |name: &str, inputs: &str| {
        format!(
            "def Material \"{name}\" {{
                token outputs:surface.connect = </Looks/{name}/S.outputs:surface>
                def Shader \"S\" {{ uniform token info:id = \"UsdPreviewSurface\"\n {inputs}\n token outputs:surface }}
                def Shader \"T\" {{ uniform token info:id = \"UsdUVTexture\"\n asset inputs:file = @wood.png@\n float3 outputs:rgb }}
            }}"
        )
    };
    let looks = [
        material("Red", "color3f inputs:diffuseColor = (1, 0, 0)"),
        material("Glass", "color3f inputs:diffuseColor = (0, 1, 0)\n float inputs:opacity = 0.5"),
        material("Wood", "color3f inputs:diffuseColor.connect = </Looks/Wood/T.outputs:rgb>"),
    ];
    let looks = format!("def Scope \"Looks\" {{ {} }}", looks.join("\n"));
    let scene = read(&format!(
        "{looks}
        def Xform \"A\" ( prepend apiSchemas = [\"MaterialBindingAPI\"] ) {{
            rel material:binding = </Looks/Red>
            def Cube \"Below\" {{}}
            def Cube \"Grain\" ( prepend apiSchemas = [\"MaterialBindingAPI\"] ) {{
                rel material:binding = </Looks/Wood>
                color3f[] primvars:displayColor = [(0, 0, 0)]
            }}
            def Cube \"Lined\" ( prepend apiSchemas = [\"MaterialBindingAPI\"] ) {{
                rel material:binding = </Looks/Wood>
                color3f[] primvars:displayColor = [(0, 0, 1)]
            }}
            def Cube \"Own\" ( prepend apiSchemas = [\"MaterialBindingAPI\"] ) {{ rel material:binding = </Looks/Glass> }}
            def Mesh \"Faces\" {{
                point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 0, 1)]
                int[] faceVertexCounts = [3, 3]
                int[] faceVertexIndices = [0, 1, 2, 0, 1, 3]
                def GeomSubset \"Some\" ( prepend apiSchemas = [\"MaterialBindingAPI\"] ) {{
                    uniform token elementType = \"face\"
                    uniform token familyName = \"materialBind\"
                    int[] indices = [1]
                    rel material:binding = </Looks/Glass>
                }}
            }}
        }}"
    ));
    let found = parts(&scene);
    assert_eq!(found[0].0.color, Some([255, 0, 0, 255]));
    // A texture leaves the colour to the mesh, unless that is black.
    assert_eq!((found[1].0.color, found[2].0.color), (None, Some([0, 0, 255, 255])));
    assert!(scene.notes.iter().any(|n| n.starts_with("Textures")));
    let glass = found[3].0.color.unwrap();
    assert!(glass[..3] == [0, 255, 0] && (120..135).contains(&glass[3]));
    let mesh = &scene.meshes[found[4].0.meshes[0] as usize];
    let faces: Vec<_> = mesh.triangles.iter().map(|t| mesh.colors[t[0] as usize]).collect();
    assert_eq!(faces, [[255, 0, 0, 255], glass]);
}

#[test]
fn simple_shapes_have_their_size() {
    use std::f64::consts::PI;
    for (body, size, area) in [
        ("Cube \"S\" { double size = 3 }", [3.0, 3.0, 3.0], 54.0),
        ("Cube \"S\" {}", [2.0, 2.0, 2.0], 24.0),
        ("Sphere \"S\" { double radius = 2 }", [4.0, 4.0, 4.0], 16.0 * PI),
        ("Cylinder \"S\" { double radius = 1\n double height = 5\n uniform token axis = \"X\" }", [5.0, 2.0, 2.0], 12.0 * PI),
        ("Cone \"S\" { double radius = 1\n double height = 2 }", [2.0, 2.0, 2.0], PI * (1.0 + 5f64.sqrt())),
        ("Capsule \"S\" { double radius = 1\n double height = 2\n uniform token axis = \"Y\" }", [2.0, 4.0, 2.0], 8.0 * PI),
        ("Plane \"S\" { double width = 3\n double length = 2 }", [3.0, 2.0, 0.0], 6.0),
    ] {
        let scene = read(&format!("def {body}"));
        let (low, high, found) = measure(&scene);
        assert!((0..3).all(|k| (high[k] - low[k] - size[k]).abs() < 0.03), "{body} {low:?} {high:?}");
        assert!(close(found, area) || (found - area).abs() < 0.02 * area, "{body} {found} {area}");
    }
}

#[test]
fn curves_are_lines() {
    let curve = |body: &str| read(&format!("def BasisCurves \"C\" {{ point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]\n {body} }}"));
    let scene = curve("int[] curveVertexCounts = [4]\n uniform token type = \"linear\"");
    assert_eq!(scene.meshes[0].edges.as_ref().unwrap().len(), 1);
    assert!(near(measure(&scene).1, [1.0, 1.0, 0.0]));
    let scene = curve("int[] curveVertexCounts = [2, 2]\n uniform token type = \"linear\"");
    assert_eq!(scene.meshes[0].edges.as_ref().unwrap().len(), 2);
    // A Bezier curve stays inside its points.
    let scene = curve("int[] curveVertexCounts = [4]\n uniform token type = \"cubic\"\n uniform token basis = \"bezier\"");
    let (low, high, _) = measure(&scene);
    assert!(near(low, [0.0; 3]) && (high[0] - 0.75).abs() < 0.01, "{high:?}");
}

#[test]
fn smooth_surfaces_shrink_from_their_cage() {
    let cube = |scheme: &str| {
        read(&format!(
            "def Mesh \"M\" {{ {scheme}
                point3f[] points = [(-1, -1, -1), (1, -1, -1), (-1, 1, -1), (1, 1, -1), (-1, -1, 1), (1, -1, 1), (-1, 1, 1), (1, 1, 1)]
                int[] faceVertexCounts = [4, 4, 4, 4, 4, 4]
                int[] faceVertexIndices = [0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5]
            }}"
        ))
    };
    assert!(close(measure(&cube("uniform token subdivisionScheme = \"none\"")).2, 24.0));
    assert!(close(measure(&cube("")).2, 24.0), "what is not stated stays as it is");
    let smooth = cube("uniform token subdivisionScheme = \"catmullClark\"");
    assert!(measure(&smooth).2 < 15.0);
    assert_eq!(smooth.meshes[0].edges.as_deref(), Some(&[][..]));
}

#[test]
fn steps_are_taken_in_their_order() {
    let place = |steps: &str, order: &str| measure(&read(&format!("{PLACED}\n {steps}\n uniform token[] xformOpOrder = [{order}] }}")));
    let steps = "double3 xformOp:translate = (10, 0, 0)\n float3 xformOp:scale = (2, 1, 1)\n float xformOp:rotateZ = 90\n double3 xformOp:translate:pivot = (1, 0, 0)";
    assert!(near(place(steps, "\"xformOp:translate\", \"xformOp:scale\"").1, [12.0, 1.0, 1.0]));
    assert!(near(place(steps, "\"xformOp:scale\", \"xformOp:translate\"").1, [22.0, 1.0, 1.0]));
    assert!(near(place(steps, "\"xformOp:rotateZ\", \"xformOp:translate\"").1, [1.0, 11.0, 1.0]));
    let pivot = "\"xformOp:translate:pivot\", \"xformOp:rotateZ\", \"!invert!xformOp:translate:pivot\"";
    assert!(near(place(steps, pivot).1, [2.0, 0.0, 1.0]));
    let turns = "double3 xformOp:rotateXYZ = (90, 0, 90)\n double3 xformOp:translate = (0, 3, 0)";
    // Y goes to Z by the first turn, and stays there in the second.
    assert!(near(place(turns, "\"xformOp:rotateXYZ\", \"xformOp:translate\"").1, [1.0, 1.0, 4.0]));
    // A step that is not listed does not count.
    assert!(near(place(steps, "").1, [1.0; 3]));
}

#[test]
fn a_reset_leaves_those_above_behind() {
    let up = "double3 xformOp:translate = (10, 0, 0)\n uniform token[] xformOpOrder = [\"xformOp:translate\"]";
    let scene = read(&format!(
        "def Xform \"A\" {{ {up}\n {PLACED}\n double3 xformOp:translate = (0, 5, 0)\n uniform token[] xformOpOrder = [\"!resetXformStack!\", \"xformOp:translate\"] }} }}"
    ));
    assert!(near(measure(&scene).1, [1.0, 6.0, 1.0]));
}

#[test]
fn units_and_up_are_those_of_the_file() {
    let scene = uniview_usd::read(b"#usda 1.0\ndef Cube \"A\" { double size = 2 }").unwrap();
    assert!(scene.y_up && near(measure(&scene).1, [0.01; 3]));
    let scene = uniview_usd::read(b"#usda 1.0\n(metersPerUnit = 0.001\nupAxis = \"Z\")\ndef Cube \"A\" { double size = 2 }").unwrap();
    assert!(!scene.y_up && near(measure(&scene).1, [0.001; 3]));
}

#[test]
fn bones_bend_their_mesh() {
    let scene = read(&format!(
        "def SkelRoot \"Root\" {{
            def Skeleton \"Bones\" {{
                uniform token[] joints = [\"a\", \"a/b\"]
                uniform matrix4d[] bindTransforms = [((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,0,1)), ((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,0,1))]
                uniform matrix4d[] restTransforms = [((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,0,1)), ((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,7,1))]
            }}
            def Mesh \"Skin\" ( prepend apiSchemas = [\"SkelBindingAPI\"] ) {{ {SQUARE}
                rel skel:skeleton = </Root/Bones>
                int[] primvars:skel:jointIndices = [0, 0, 1, 1] ( interpolation = \"vertex\"\n elementSize = 1 )
                float[] primvars:skel:jointWeights = [1, 1, 1, 1] ( interpolation = \"vertex\"\n elementSize = 1 )
            }}
        }}"
    ));
    let (low, high, _) = measure(&scene);
    assert!(near(low, [0.0; 3]) && near(high, [1.0, 1.0, 7.0]), "{low:?} {high:?}");
}

#[test]
fn bones_carry_whole_shapes_and_mix_in_others() {
    let bones = "def Skeleton \"Bones\" {
        uniform token[] joints = [\"a\"]
        uniform matrix4d[] bindTransforms = [((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,0,1))]
        uniform matrix4d[] restTransforms = [((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,7,1))]
        rel skel:animationSource = <Moves>
        def SkelAnimation \"Moves\" { uniform token[] blendShapes = [\"far\", \"up\"]\n float[] blendShapeWeights = [0, 0.5] }
    }";
    let scene = read(&format!(
        "def SkelRoot \"Root\" {{ {bones}\n def Cube \"Eye\" {{ rel skel:skeleton = </Root/Bones>
            int[] primvars:skel:jointIndices = [0] ( interpolation = \"constant\" )
            float[] primvars:skel:jointWeights = [1] ( interpolation = \"constant\" ) }} }}"
    ));
    assert!(near(measure(&scene).1, [1.0, 1.0, 8.0]));
    let scene = read(&format!(
        "def SkelRoot \"Root\" {{ {bones}\n def Mesh \"Face\" {{ {SQUARE}\n rel skel:skeleton = </Root/Bones>
            uniform token[] skel:blendShapes = [\"up\"]\n rel skel:blendShapeTargets = <Up>
            def BlendShape \"Up\" {{ uniform vector3f[] offsets = [(0, 0, 4)]\n uniform int[] pointIndices = [2] }} }} }}"
    ));
    let (low, high, _) = measure(&scene);
    assert!(near(low, [0.0; 3]) && near(high, [1.0, 1.0, 2.0]), "{low:?} {high:?}");
    // On its way the shape comes by another one.
    let scene = read(&format!(
        "def SkelRoot \"Root\" {{ {bones}\n def Mesh \"Face\" {{ {SQUARE}\n rel skel:skeleton = </Root/Bones>
            uniform token[] skel:blendShapes = [\"up\"]\n rel skel:blendShapeTargets = <Up>
            def BlendShape \"Up\" {{ uniform vector3f[] offsets = [(0, 0, 4)]\n uniform int[] pointIndices = [2]
                uniform point3f[] inbetweens:early = [(0, 0, 3)] ( weight = 0.25 ) }} }} }}"
    ));
    assert!((measure(&scene).1[2] - 10.0 / 3.0).abs() < 1e-6);
}

#[test]
fn clouds_are_small_solids() {
    let points = "point3f[] points = [(0, 0, 0), (10, 0, 0), (0, 10, 0)]";
    let scene = read(&format!("def Points \"P\" {{ {points}\n float[] widths = [2, 2, 4] }}"));
    let (low, high, _) = measure(&scene);
    assert!(near(low, [-2.0, -1.0, -2.0]) && near(high, [11.0, 12.0, 2.0]), "{low:?} {high:?}");
    let scene = read(&format!("def Points \"P\" {{ {points}\n color3f[] primvars:displayColor = [(1, 0, 0), (0, 1, 0), (0, 0, 1)] ( interpolation = \"vertex\" ) }}"));
    assert_eq!((colors(&scene)[0], colors(&scene)[8], colors(&scene).len()), ([255, 0, 0, 255], [0, 255, 0, 255], 24));
    // Of very many a part is enough.
    let many: String = (0..250_000).map(|i| format!("({}, {}, 0),", i % 500, i / 500)).collect();
    let scene = read(&format!("def Points \"P\" {{ point3f[] points = [{many}] }}"));
    assert!(colors(&scene).len() <= 800_000 && scene.notes[0].contains("250000 points"), "{:?}", scene.notes);
}

#[test]
fn bodies_of_tetrahedra_show_their_outside() {
    let scene = read(
        "def TetMesh \"T\" { point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1), (1, 1, 1)]
            int4[] tetVertexIndices = [(0, 1, 2, 3), (1, 2, 3, 4)] }",
    );
    assert_eq!(scene.meshes[0].triangles.len(), 6);
}

#[test]
fn values_between_two_moments_are_mixed() {
    let body = format!(
        "{PLACED}\n double3 xformOp:translate.timeSamples = {{ 0: (0, 0, 0), 4: (8, 0, 0), 9: None }}
            uniform token[] xformOpOrder = [\"xformOp:translate\"] }}"
    );
    for (start, middle) in [("1", 2.0), ("4", 8.0), ("7", 8.0), ("-3", 0.0)] {
        let data = format!("#usda 1.0\n(\n metersPerUnit = 1\n startTimeCode = {start}\n)\n{body}");
        let scene = uniview_usd::read(data.as_bytes()).unwrap();
        assert!(near(measure(&scene).1, [middle + 1.0, 1.0, 1.0]), "{start}");
    }
}

#[test]
fn only_what_can_move_has_a_place() {
    let moved = "double3 xformOp:translate = (5, 0, 0)\n uniform token[] xformOpOrder = [\"xformOp:translate\"]";
    for (kind, at) in [("Xform", 5.0), ("Scope", 0.0), ("", 0.0)] {
        let scene = read(&format!("def {kind} \"A\" {{ {moved}\n {PLACED} }} }}"));
        assert!(near(measure(&scene).1, [at + 1.0, 1.0, 1.0]), "{kind}");
    }
}

#[test]
fn guides_and_stand_ins_are_hidden() {
    let scene = read(
        "def Xform \"A\" { uniform token purpose = \"guide\"
            def Cube \"Inside\" {}
            def Xform \"B\" { def Cube \"Seen\" { uniform token purpose = \"render\" }\n def Cube \"Aside\" {} }
            def Cube \"After\" {} }
        def Cube \"Stand\" { uniform token purpose = \"proxy\" }",
    );
    assert_eq!(parts(&scene).iter().map(|(n, _)| &*n.name).collect::<Vec<_>>(), ["Seen"]);
    // What is no thing by itself has no purpose either.
    let scene = read(&format!("def \"A\" {{ uniform token purpose = \"guide\"\n {PLACED} }} }}"));
    assert_eq!(parts(&scene).len(), 1);
}

#[test]
fn a_ground_without_end_is_hidden() {
    let body = |size: i32| format!("def Plane \"Ground\" {{ double width = {size}\n double length = {size} }}\n{PLACED} }}");
    assert_eq!(parts(&read(&body(50))).len(), 2);
    let scene = read(&body(500));
    assert!(parts(&scene).len() == 1 && scene.nodes.len() == 2 && scene.notes[0].contains("ground"), "{:?}", scene.notes);
    assert_eq!(parts(&read("def Plane \"Ground\" { double width = 9000 }")).len(), 1);
    let wall = format!("def Plane \"Wall\" {{ uniform token axis = \"X\"\n double width = 500\n double length = 500 }}\n{PLACED} }}");
    assert_eq!(parts(&read(&wall)).len(), 2);
}

#[test]
fn leaves_have_no_lines() {
    let leaves = |count: usize, apart: f64| {
        let points: String = (0..count).map(|i| format!("({0}, 0, 0), ({1}, 0, 0), ({0}, 1, 0), ({1}, 1, 0),", i as f64 * apart, i as f64 * apart + 1.0)).collect();
        let corners: String = (0..count).map(|i| i * 4).map(|i| format!("{}, {}, {}, {},", i, i + 1, i + 3, i + 2)).collect();
        read(&format!("def Mesh \"M\" {{ point3f[] points = [{points}]\n int[] faceVertexCounts = [{}]\n int[] faceVertexIndices = [{corners}] }}", "4, ".repeat(count)))
    };
    assert!(leaves(1500, 2.0).meshes[0].edges.as_ref().is_some_and(Vec::is_empty));
    assert!(leaves(5, 2.0).meshes[0].edges.is_none());
}

#[test]
fn incomplete_curves_are_drawn_as_far_as_they_go() {
    let length = |kind: &str, more: &str| {
        let scene = read(&format!("def {kind} \"C\" {{ point3f[] points = [(0, 0, 0), (1, 0, 0), (2, 1, 0)]\n int[] curveVertexCounts = [3]\n {more} }}"));
        scene.meshes[0].edges.as_ref().unwrap()[0].len()
    };
    assert_eq!(length("BasisCurves", ""), 3);
    assert_eq!(length("NurbsCurves", "int[] order = [3]"), 9);
    assert_eq!(length("HermiteCurves", "vector3f[] tangents = [(0, 1, 0), (0, 1, 0), (0, 1, 0)]"), 17);
    assert_eq!(length("HermiteCurves", ""), 3);
}

#[test]
fn old_files_may_say_more() {
    let scene = read(
        "def Cube \"A\" ( symmetryFunction = ) {
            custom double a.connect = </B.c>
            double a.mapper[ </B.c> ] = Mapper { double x = 1 } ( doc = \"d\" )
            rel to = </B.c> { uniform int[] indices = [0, 1] }
            rel many = [</B.c> { int x = 1 }, </B.d>]
            double size = 4
        }
        __END__
        } whatever {",
    );
    assert!(near(measure(&scene).1, [2.0; 3]));
}
