//! STEP files (`.stp`, `.step`, ISO 10303-21) for the 3D viewer.

mod digest;
mod elements;
mod file;
mod geometry;
mod kind;
mod packed;
mod plan;
mod style;
mod tessellated;
mod tree;

#[cfg(feature = "engine")]
use uniview_model::PackedModel;
use uniview_model::Scene;
#[cfg(feature = "engine")]
use wasm_bindgen::prelude::*;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

/// What is in the file, before its shapes are made into triangles.
fn plan(bytes: &[u8]) -> Result<plan::Plan, ReadError> {
    let bytes = packed::unpack(bytes)?;
    plan_of(&file::File::new(&bytes).ok_or_else(not_step)?)
}

fn not_step() -> ReadError {
    ReadError("This is not a STEP file.".to_owned())
}

fn plan_of(file: &file::File) -> Result<plan::Plan, ReadError> {
    let styles = style::Styles::new(file);
    let mut plan = tree::Builder::new(file, &styles).build();
    let scene = plan.scene();
    scene.version = format!("STEP {}", file.schema).trim_end().to_owned();
    if scene.nodes.iter().any(|node| !node.meshes.is_empty() || node.missing.is_some()) {
        return Ok(plan);
    }
    if !scene.notes.is_empty() {
        return Err(ReadError(format!("No 3D shape could be drawn. {}", scene.notes.join(" "))));
    }
    Err(ReadError("No 3D shape was found in this STEP file. It may hold only sketches, or a kind of shape that cannot be read yet.".to_owned()))
}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    Ok(plan(bytes)?.finish())
}

/// WebAssembly memory is slow to grow in the many small steps the allocator
/// takes, so it grows once, to what most files need.
#[cfg(feature = "engine")]
fn make_room(bytes: usize) {
    drop(Vec::<u8>::new().try_reserve_exact(bytes.min(1 << 29)));
}

#[cfg(feature = "engine")]
#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    make_room(bytes.len().saturating_mul(6));
    let mut plan = plan(bytes)?;
    plan.scene().pack_early();
    Ok(plan.finish().pack())
}

/// A file that was read, but not drawn yet.
#[cfg(feature = "engine")]
#[wasm_bindgen]
pub struct Opened {
    plan: plan::Plan,
}

#[cfg(feature = "engine")]
#[wasm_bindgen]
impl Opened {
    /// Gives shares of the work away to at most so many other workers: calls
    /// `give` with the bytes for `openShare` of each. A small file has none.
    #[wasm_bindgen(js_name = shareOut)]
    pub fn share_out(&mut self, helpers: usize, give: &js_sys::Function) {
        self.plan.share_out(helpers, |share| {
            let _ = give.call1(&JsValue::NULL, &js_sys::Uint8Array::from(share.as_slice()));
        });
    }

    /// Draws what was not given away.
    pub fn finish(mut self) -> PackedModel {
        self.plan.scene().pack_early();
        self.plan.finish().pack()
    }
}

/// The first half of `open`.
#[cfg(feature = "engine")]
#[wasm_bindgen]
pub fn begin(bytes: &[u8]) -> Result<Opened, JsError> {
    make_room(bytes.len().saturating_mul(4));
    Ok(Opened { plan: plan(bytes)? })
}

/// The pieces of a file that is too large to be in the memory as a whole.
#[derive(Default)]
#[cfg_attr(feature = "engine", wasm_bindgen)]
pub struct Pieces {
    /// Each at the place of its number, as they come in any order.
    digests: Vec<Vec<u8>>,
    /// Of a file whose pieces have to be read one after the other.
    chain: Option<digest::Chain>,
}

/// How the message begins if the pieces have to be given again, now to `addNext`.
const AGAIN: &str = "ONE_BY_ONE:";

impl Pieces {
    fn file(&mut self) -> Result<file::File<'static>, ReadError> {
        let digests = match self.chain.take() {
            Some(chain) => chain.finish(),
            None => Some(digest::join(std::mem::take(&mut self.digests)).ok_or_else(|| ReadError(AGAIN.to_owned()))?),
        };
        digests.and_then(file::File::from_digests).ok_or_else(|| ReadError("This STEP file is too large for the memory of this browser.".to_owned()))
    }

    /// The scene of a file in such pieces.
    pub fn read(&mut self) -> Result<Scene, ReadError> {
        Ok(plan_of(&self.file()?)?.finish())
    }
}

#[cfg_attr(feature = "engine", wasm_bindgen)]
impl Pieces {
    #[cfg_attr(feature = "engine", wasm_bindgen(constructor))]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes what [`digest_piece`] made of the piece with this number.
    pub fn add(&mut self, number: usize, digest: Vec<u8>) {
        if self.digests.len() <= number {
            self.digests.resize(number + 1, Vec::new());
        }
        self.digests[number] = digest;
    }

    /// Takes the next piece as it is in the file.
    #[cfg_attr(feature = "engine", wasm_bindgen(js_name = addNext))]
    pub fn add_next(&mut self, piece: &[u8]) {
        // It is damaged if it does not fit into the memory: `file` says so.
        let _ = self.chain.get_or_insert_with(digest::Chain::new).add(piece);
    }

    /// The first half of `open` for them, which uses them up.
    #[cfg(feature = "engine")]
    pub fn begin(&mut self) -> Result<Opened, JsError> {
        Ok(Opened { plan: plan_of(&self.file()?)? })
    }
}

/// Makes a piece of a file compact for [`Pieces::add`]. It can begin and end
/// anywhere, but the start of the file has to be whole in the first one.
pub fn digest_piece(piece: &[u8], is_first: bool) -> Result<Vec<u8>, ReadError> {
    if is_first && file::start(piece).is_none() {
        return Err(not_step());
    }
    Ok(digest::digest(piece, &kind::Names::new(), is_first))
}

#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = digest)]
pub fn digest_js(piece: &[u8], is_first: bool) -> Result<Vec<u8>, JsError> {
    make_room(piece.len().saturating_mul(3));
    Ok(digest_piece(piece, is_first)?)
}

/// Draws one share of a file.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = openShare)]
pub fn open_share(bytes: &[u8]) -> Result<PackedModel, JsError> {
    make_room(bytes.len().saturating_mul(4));
    let (scene, numbers) = plan::open_share(bytes).ok_or_else(|| JsError::new("A share of this STEP file is damaged."))?;
    let mut model = scene.pack();
    model.renumber(&numbers);
    Ok(model)
}

/// Opens a small file with every kind of surface, so that the engine's code is
/// compiled before the first real file comes.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.stp")).map(Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::read;

    /// A file around `data`, with a part `tetra` whose shape is `#70`.
    fn file(data: &str) -> String {
        let head = "ISO-10303-21;HEADER;FILE_DESCRIPTION((''),'2;1');FILE_NAME('','',(''),(''),'','','');\
            FILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));ENDSEC;DATA;";
        let tetra = "#1=CARTESIAN_POINT('',(0.,0.,0.));#2=CARTESIAN_POINT('',(10.,0.,0.));\
            #3=CARTESIAN_POINT('',(0.,10.,0.));#4=CARTESIAN_POINT('',(0.,0.,10.));\
            #11=POLY_LOOP('',(#1,#3,#2));#12=POLY_LOOP('',(#1,#2,#4));#13=POLY_LOOP('',(#2,#3,#4));#14=POLY_LOOP('',(#3,#1,#4));\
            #21=FACE_OUTER_BOUND('',#11,.T.);#22=FACE_OUTER_BOUND('',#12,.T.);#23=FACE_OUTER_BOUND('',#13,.T.);\
            #24=FACE_OUTER_BOUND('',#14,.T.);#31=FACE('',(#21));#32=FACE('',(#22));#33=FACE('',(#23));#34=FACE('',(#24));\
            #40=CLOSED_SHELL('',(#31,#32,#33,#34));#41=FACETED_BREP('tetra',#40);\
            #50=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));#51=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#50);\
            #52=(CONVERSION_BASED_UNIT('INCH',#51)LENGTH_UNIT()NAMED_UNIT(#53));#53=DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.);\
            #54=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\
            #60=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#52,#54))REPRESENTATION_CONTEXT('',''));\
            #61=AXIS2_PLACEMENT_3D('',#1,$,$);\
            #80=PRODUCT('tetra','tetra','',());#81=PRODUCT_DEFINITION_FORMATION('','',#80);\
            #82=PRODUCT_DEFINITION('','',#81,$);#83=PRODUCT_DEFINITION_SHAPE('','',#82);#84=SHAPE_DEFINITION_REPRESENTATION(#83,#70);";
        format!("{head}{tetra}{data}ENDSEC;END-ISO-10303-21;")
    }

    #[test]
    fn a_part_in_inches_with_a_colour() {
        let text = file(
            "#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#61),#60);\
             #90=COLOUR_RGB('',0.,0.,1.);#91=FILL_AREA_STYLE_COLOUR('',#90);#92=FILL_AREA_STYLE('',(#91));\
             #93=SURFACE_STYLE_FILL_AREA(#92);#94=SURFACE_SIDE_STYLE('',(#93));#95=SURFACE_STYLE_USAGE(.BOTH.,#94);\
             #96=PRESENTATION_STYLE_ASSIGNMENT((#95));#97=STYLED_ITEM('',(#96),#41);",
        );
        let scene = read(text.as_bytes()).unwrap();
        assert_eq!(scene.meshes.len(), 1);
        let mesh = &scene.meshes[0];
        assert_eq!(mesh.triangles.len(), 4);
        let far = mesh.positions.iter().flatten().fold(0.0f64, |a, b| a.max(*b));
        assert!((far - 254.0).abs() < 1e-9, "{far}");
        assert!(mesh.colors.iter().all(|c| *c == [0, 0, 255, 255]));
        assert_eq!(scene.nodes.iter().find(|n| !n.meshes.is_empty()).map(|n| n.name.as_str()), Some("tetra"));
    }

    #[test]
    fn short_names_mean_the_same() {
        // Some programs write only the short names of ISO 10303-214.
        let mut text = file("#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#61),#60);");
        let names = [
            ("=CARTESIAN_POINT(", "=CRTPNT("),
            ("=POLY_LOOP(", "=PLYLP("),
            ("=FACE_OUTER_BOUND(", "=FCOTBN("),
            ("=CLOSED_SHELL(", "=CLSSHL("),
            ("=FACETED_BREP(", "=FCTBR("),
            ("=PRODUCT(", "=PRDCT("),
            ("=PRODUCT_DEFINITION(", "=PRDDFN("),
            ("=SHAPE_DEFINITION_REPRESENTATION(", "=SHDFRP("),
        ];
        for (long, short) in names {
            assert!(text.contains(long), "{long}");
            text = text.replace(long, short);
        }
        let scene = read(text.as_bytes()).unwrap();
        assert_eq!(scene.meshes[0].triangles.len(), 4);
        assert_eq!(scene.nodes.iter().find(|n| !n.meshes.is_empty()).map(|n| n.name.as_str()), Some("tetra"));
    }

    #[test]
    fn surfaces_inside_curves_without_topology() {
        // A half disc with a hole, as Creo writes a surface model: its sides are
        // curves on the surface of several types, one of them the wrong way round.
        let on_surface = |curve: u32| format!("(BOUNDED_CURVE()CURVE()GEOMETRIC_REPRESENTATION_ITEM()REPRESENTATION_ITEM('')SURFACE_CURVE(#{curve},(),.PCURVE_S2.))");
        let text = file(&format!(
            "#70=GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION('',(#71),#75);#71=GEOMETRIC_SET('',(#72));\
             #72=CURVE_BOUNDED_SURFACE('',#73,(#74,#79),.F.);#73=PLANE('',#61);\
             #75=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#50,#77))REPRESENTATION_CONTEXT('',''));\
             #76=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(1.74532925199433E-2),#54);\
             #77=(CONVERSION_BASED_UNIT('DEGREE',#76)NAMED_UNIT(#53)PLANE_ANGLE_UNIT());\
             #74=OUTER_BOUNDARY_CURVE('',(#100,#110),.F.);\
             #100=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.T.,#101);#101={};\
             #102=TRIMMED_CURVE('',#103,(PARAMETER_VALUE(0.)),(PARAMETER_VALUE(1.)),.T.,.UNSPECIFIED.);\
             #103=LINE('',#1,#104);#104=VECTOR('',#105,10.);#105=DIRECTION('',(1.,0.,0.));\
             #110=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.F.,#111);#111={};\
             #112=TRIMMED_CURVE('',#113,(PARAMETER_VALUE(180.)),(PARAMETER_VALUE(0.)),.F.,.UNSPECIFIED.);\
             #113=CIRCLE('',#114,5.);#114=AXIS2_PLACEMENT_3D('',#115,$,$);#115=CARTESIAN_POINT('',(5.,0.,0.));\
             #79=BOUNDARY_CURVE('',(#120),.F.);#120=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.T.,#121);\
             #121=TRIMMED_CURVE('',#122,(PARAMETER_VALUE(0.)),(PARAMETER_VALUE(360.)),.T.,.UNSPECIFIED.);\
             #122=CIRCLE('',#123,1.);#123=AXIS2_PLACEMENT_3D('',#124,$,$);#124=CARTESIAN_POINT('',(5.,2.,0.));",
            on_surface(102),
            on_surface(112)
        ));
        let scene = read(text.as_bytes()).unwrap();
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
        // The other body belongs to no product.
        let mesh = scene.meshes.iter().find(|mesh| mesh.edges.is_some()).unwrap();
        assert_eq!(mesh.edges.as_ref().unwrap().len(), 3);
        let area = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
        };
        let whole: f64 = mesh.triangles.iter().map(area).sum();
        let exact = std::f64::consts::PI * (12.5 - 1.0);
        assert!((whole - exact).abs() < exact * 0.02, "{whole} instead of {exact}");
    }

    #[test]
    fn the_mesh_of_a_calculation() {
        // Two boxes that share a side, a plate and a beam; in metres.
        let mut text = String::from("ISO-10303-21;HEADER;FILE_SCHEMA(('AP209'));ENDSEC;DATA;#1=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));\
            #2=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#1))REPRESENTATION_CONTEXT('',''));");
        for i in 0..12 {
            let (x, y, z) = (i % 2, i / 2 % 2, i / 4);
            text += &format!("#{}=CARTESIAN_POINT('',({x}.,{y}.,{z}.));#{}=NODE('',(#{0}),#2,#3);", 10 + i, 30 + i);
        }
        let nodes = |of: &[usize]| of.iter().map(|i| format!("#{}", 30 + i)).collect::<Vec<_>>().join(",");
        text += "#50=VOLUME_3D_ELEMENT_DESCRIPTOR(.LINEAR_ORDER.,'',(ENUMERATED_VOLUME_ELEMENT_PURPOSE(.STRESS_DISPLACEMENT.)),.HEXAHEDRON.);\
            #51=SURFACE_3D_ELEMENT_DESCRIPTOR(.QUADRATIC_ORDER.,'',((ENUMERATED_SURFACE_ELEMENT_PURPOSE(.BENDING_DIRECT.))),.TRIANGLE.);";
        for (at, first) in [(60, 0), (61, 4)] {
            let corners = [0, 1, 3, 2, 4, 5, 7, 6].map(|i| i + first);
            text += &format!("#{at}=VOLUME_3D_ELEMENT_REPRESENTATION('',(),#2,({}),#3,#50,#4);", nodes(&corners));
        }
        text += &format!("#62=SURFACE_3D_ELEMENT_REPRESENTATION('',(),#2,({}),#3,#51,#4,#5);", nodes(&[0, 3, 8, 1, 5, 4]));
        text += &format!("#63=CURVE_3D_ELEMENT_REPRESENTATION('',(),#2,({}),#3,#52,#4,#5);ENDSEC;END-ISO-10303-21;", nodes(&[0, 11]));
        let scene = read(text.as_bytes()).unwrap();
        assert_eq!(scene.meshes.len(), 1);
        let mesh = &scene.meshes[0];
        // Ten sides of the boxes are outside; the points between the corners of the plate are left out.
        assert_eq!(mesh.triangles.len(), 10 * 2 + 1);
        // Twelve lines of the first box, eight more of the second, three of the plate and the beam.
        assert_eq!(mesh.edges.as_ref().unwrap().len(), 12 + 8 + 3 + 1);
        assert_eq!(mesh.positions.iter().flatten().fold(0.0f64, |a, b| a.max(*b)), 2000.0);
    }

    #[test]
    fn hidden_bodies_stay_hidden() {
        let text = file(
            "#42=FACETED_BREP('ghost',#40);#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#42,#61),#60);\
             #97=STYLED_ITEM('',(),#42);#98=INVISIBILITY((#97));",
        );
        let scene = read(text.as_bytes()).unwrap();
        // Hidden, but in the tree, where it can be shown.
        let looks: Vec<(&str, bool)> = scene.nodes.iter().filter(|n| !n.meshes.is_empty()).map(|n| (n.name.as_str(), n.visible)).collect();
        assert_eq!(looks, [("tetra", true), ("ghost", false)]);
    }

    #[test]
    fn construction_geometry_is_hidden() {
        let text = file(
            "#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#61),#60);#42=SHELL_BASED_SURFACE_MODEL('section',(#40));\
             #43=SHELL_BASED_SURFACE_MODEL('loose',(#40));#71=CONSTRUCTIVE_GEOMETRY_REPRESENTATION('supplemental geometry',(#61,#42),#60);",
        );
        let scene = read(text.as_bytes()).unwrap();
        let root = |name: &str| scene.nodes.iter().find(|n| n.parent.is_none() && n.name == name).map(|n| n.visible);
        assert_eq!((root("Construction geometry"), root("Part")), (Some(false), Some(true)));
        assert_eq!(scene.nodes.iter().filter(|n| !n.meshes.is_empty()).count(), 3);
    }

    #[test]
    fn an_assembly_with_a_part_twice_and_one_in_another_file() {
        let text = file(
            "#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#61),#60);\
             #100=PRODUCT('top','top','',());#101=PRODUCT_DEFINITION_FORMATION('','',#100);#102=PRODUCT_DEFINITION('','',#101,$);\
             #103=PRODUCT_DEFINITION_SHAPE('','',#102);#104=SHAPE_REPRESENTATION('',(#61,#105),#60);#106=SHAPE_DEFINITION_REPRESENTATION(#103,#104);\
             #105=AXIS2_PLACEMENT_3D('',#2,$,$);\
             #110=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','a','',#102,#82,$);#111=PRODUCT_DEFINITION_SHAPE('','',#110);\
             #112=ITEM_DEFINED_TRANSFORMATION('','',#61,#61);\
             #113=(REPRESENTATION_RELATIONSHIP('','',#70,#104)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#112)SHAPE_REPRESENTATION_RELATIONSHIP());\
             #114=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#113,#111);\
             #120=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','b','',#102,#82,$);#121=PRODUCT_DEFINITION_SHAPE('','',#120);\
             #122=ITEM_DEFINED_TRANSFORMATION('','',#61,#105);\
             #123=(REPRESENTATION_RELATIONSHIP('','',#70,#104)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#122)SHAPE_REPRESENTATION_RELATIONSHIP());\
             #124=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#123,#121);\
             #130=PRODUCT('bolt','bolt','',());#131=PRODUCT_DEFINITION_FORMATION('','',#130);\
             #132=PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS('','',#131,$,(#133));\
             #133=DOCUMENT_FILE('bolt.stp','',$,#134,'',$);#134=DOCUMENT_TYPE('');\
             #140=NEXT_ASSEMBLY_USAGE_OCCURRENCE('3','c','',#102,#132,$);",
        );
        let scene = read(text.as_bytes()).unwrap();
        // The part is meshed once and placed twice.
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(scene.nodes.iter().filter(|n| n.meshes == [0]).count(), 2);
        assert!(scene.nodes.iter().any(|n| n.missing.as_deref() == Some("bolt.stp")));
    }

    #[test]
    fn a_placement_with_its_items_the_other_way_round() {
        let assembly = |items: &str| {
            file(&format!(
                "#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#61),#60);\
                 #100=PRODUCT('top','top','',());#101=PRODUCT_DEFINITION_FORMATION('','',#100);#102=PRODUCT_DEFINITION('','',#101,$);\
                 #103=PRODUCT_DEFINITION_SHAPE('','',#102);#104=SHAPE_REPRESENTATION('',(#61,#105),#60);#106=SHAPE_DEFINITION_REPRESENTATION(#103,#104);\
                 #105=AXIS2_PLACEMENT_3D('',#107,$,$);#107=CARTESIAN_POINT('',(0.,20.,0.));\
                 #110=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','a','',#102,#82,$);#111=PRODUCT_DEFINITION_SHAPE('','',#110);\
                 #112=ITEM_DEFINED_TRANSFORMATION('','',{items});\
                 #113=(REPRESENTATION_RELATIONSHIP('','',#70,#104)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#112)SHAPE_REPRESENTATION_RELATIONSHIP());\
                 #114=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#113,#111);"
            ))
        };
        let place = |items| read(assembly(items).as_bytes()).unwrap().nodes.iter().find(|n| !n.meshes.is_empty()).unwrap().placement.map(|row| row[3]);
        assert_eq!(place("#61,#105")[1], place("#105,#61")[1]);
        assert!(place("#61,#105")[1] > 0.0);
    }

    #[test]
    fn solids_that_are_not_read_are_named() {
        let text = file("#70=SHAPE_REPRESENTATION('',(#71,#61),#60);#71=CSG_SOLID('',#72);#72=BLOCK('',#61,1.,2.,3.);");
        let notes = read(text.as_bytes()).unwrap().notes;
        assert_eq!(notes, ["1 solid made of simple solids or sweeps (CSG) cannot be drawn yet."]);
    }

    #[test]
    fn broken_files_give_a_sentence() {
        assert!(read(b"not a step file").is_err());
        let text = file("#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#61),#60);");
        for end in (0..text.len()).step_by(37) {
            let _ = read(&text.as_bytes()[..end]);
        }
        // A shell that holds itself.
        let text = file("#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#41,#61),#60);").replace("#40=CLOSED_SHELL('',(#31", "#40=CLOSED_SHELL('',(#40");
        let _ = read(text.as_bytes());
    }

    #[test]
    fn shares_give_the_same_as_the_whole() {
        // Four boxes' worth of bodies from one file, placed by their products.
        let bodies: String = (0..4).map(|i| format!("#{}=FACETED_BREP('b{i}',#40);", 200 + i)).collect();
        let text = file(&format!("{bodies}#70=FACETED_BREP_SHAPE_REPRESENTATION('',(#200,#201,#202,#203,#61),#60);"));
        let whole = read(text.as_bytes()).unwrap();
        let mut plan = super::plan(text.as_bytes()).unwrap();
        let mut shares = Vec::new();
        plan.share_out_by(2, 1, |share| shares.push(share));
        assert_eq!(shares.len(), 3);
        let mut found = Vec::new();
        let mut collect = |scene: &uniview_model::Scene, numbers: &dyn Fn(usize) -> u32| {
            for (i, node) in scene.nodes.iter().enumerate() {
                found.extend(node.meshes.iter().map(|mesh| (numbers(i), scene.meshes[*mesh as usize].positions.clone())));
            }
        };
        for share in &shares {
            let (scene, numbers) = crate::plan::open_share(share).unwrap();
            assert_eq!(scene.share, Some([0, scene.meshes.len() * 4]));
            collect(&scene, &|i| numbers[i]);
        }
        collect(&plan.finish(), &|i| i as u32);
        found.sort_by_key(|(node, _)| *node);
        let wanted: Vec<_> = whole.nodes.iter().enumerate()
            .flat_map(|(i, node)| node.meshes.iter().map(|mesh| (i as u32, whole.meshes[*mesh as usize].positions.clone())).collect::<Vec<_>>())
            .collect();
        assert_eq!(wanted.len(), 5); // and the tetra of the file itself
        assert_eq!(found, wanted);
    }

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(include_bytes!("../assets/warm-up.stp")).unwrap();
        assert!(scene.notes.is_empty(), "{:?}", scene.notes); eprintln!("{:?} {:?}", scene.meshes.iter().map(|m| (m.triangles.len(), m.edges.as_ref().map(Vec::len), m.positions.first().copied())).collect::<Vec<_>>(), scene.nodes.iter().map(|n| (n.name.clone(), n.meshes.clone())).collect::<Vec<_>>());
        // One part, used twice.
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(scene.nodes.iter().filter(|n| !n.meshes.is_empty()).count(), 2);
        let mesh = &scene.meshes[0];
        assert!(mesh.triangles.len() > 2000);
        assert!(mesh.colors.iter().any(|c| *c == [204, 51, 26, 255]));
    }
}
