//! The types of entities that are read.

macro_rules! kinds {
    ($($kind:ident = $name:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Kind {
            /// A type that nothing here reads.
            Other,
            /// Several types in one, `(A(..) B(..))`.
            Complex,
            $($kind,)*
        }

        const NAMES: &[(&str, Kind)] = &[$(($name, Kind::$kind),)*];

        /// Every kind at the place of its number.
        pub const KINDS: &[Kind] = &[Kind::Other, Kind::Complex, $(Kind::$kind,)*];
    };
}

kinds! {
    AdvancedFace = "ADVANCED_FACE",
    Axis1 = "AXIS1_PLACEMENT",
    Axis2 = "AXIS2_PLACEMENT_3D",
    BezierCurve = "BEZIER_CURVE",
    BezierSurface = "BEZIER_SURFACE",
    BooleanResult = "BOOLEAN_RESULT",
    BoundaryCurve = "BOUNDARY_CURVE",
    BoundedSurfaceCurve = "BOUNDED_SURFACE_CURVE",
    BrepWithVoids = "BREP_WITH_VOIDS",
    CartesianPoint = "CARTESIAN_POINT",
    Circle = "CIRCLE",
    ClosedShell = "CLOSED_SHELL",
    ColourRgb = "COLOUR_RGB",
    ComplexTriangulatedFace = "COMPLEX_TRIANGULATED_FACE",
    ComplexTriangulatedSet = "COMPLEX_TRIANGULATED_SURFACE_SET",
    CompositeCurve = "COMPOSITE_CURVE",
    CompositeOnSurface = "COMPOSITE_CURVE_ON_SURFACE",
    CsgSolid = "CSG_SOLID",
    ConicalSurface = "CONICAL_SURFACE",
    ConnectedEdgeSet = "CONNECTED_EDGE_SET",
    ConnectedFaceSet = "CONNECTED_FACE_SET",
    ConnectedFaceSubSet = "CONNECTED_FACE_SUB_SET",
    ConstructiveGeometry = "CONSTRUCTIVE_GEOMETRY_REPRESENTATION",
    ContextShape = "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION",
    ContextStyledItem = "CONTEXT_DEPENDENT_OVER_RIDING_STYLED_ITEM",
    ConversionUnit = "CONVERSION_BASED_UNIT",
    CurveBoundedSurface = "CURVE_BOUNDED_SURFACE",
    CurveElement = "CURVE_3D_ELEMENT_REPRESENTATION",
    CurveReplica = "CURVE_REPLICA",
    CylindricalSurface = "CYLINDRICAL_SURFACE",
    DefinitionWithDocuments = "PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS",
    DegenerateTorus = "DEGENERATE_TOROIDAL_SURFACE",
    DocumentFile = "DOCUMENT_FILE",
    DocumentReference = "APPLIED_DOCUMENT_REFERENCE",
    DraughtingColour = "DRAUGHTING_PRE_DEFINED_COLOUR",
    EdgeBasedWireframe = "EDGE_BASED_WIREFRAME_MODEL",
    EdgeCurve = "EDGE_CURVE",
    EdgeLoop = "EDGE_LOOP",
    Ellipse = "ELLIPSE",
    ExternalId = "APPLIED_EXTERNAL_IDENTIFICATION_ASSIGNMENT",
    Extrusion = "SURFACE_OF_LINEAR_EXTRUSION",
    Face = "FACE",
    FaceSurface = "FACE_SURFACE",
    FacetedBrep = "FACETED_BREP",
    GeometricCurveSet = "GEOMETRIC_CURVE_SET",
    GeometricSet = "GEOMETRIC_SET",
    Hyperbola = "HYPERBOLA",
    IntersectionCurve = "INTERSECTION_CURVE",
    Invisibility = "INVISIBILITY",
    KnotCurve = "B_SPLINE_CURVE_WITH_KNOTS",
    KnotSurface = "B_SPLINE_SURFACE_WITH_KNOTS",
    Layer = "PRESENTATION_LAYER_ASSIGNMENT",
    LengthUnit = "LENGTH_UNIT",
    Line = "LINE",
    ManifoldSolid = "MANIFOLD_SOLID_BREP",
    MappedItem = "MAPPED_ITEM",
    OffsetCurve = "OFFSET_CURVE_3D",
    OuterBoundaryCurve = "OUTER_BOUNDARY_CURVE",
    OffsetSurface = "OFFSET_SURFACE",
    OpenShell = "OPEN_SHELL",
    Operator = "CARTESIAN_TRANSFORMATION_OPERATOR_3D",
    OrientedClosedShell = "ORIENTED_CLOSED_SHELL",
    OrientedEdge = "ORIENTED_EDGE",
    OrientedFace = "ORIENTED_FACE",
    OrientedOpenShell = "ORIENTED_OPEN_SHELL",
    OverridingStyledItem = "OVER_RIDING_STYLED_ITEM",
    Parabola = "PARABOLA",
    ParameterCurve = "PCURVE",
    Plane = "PLANE",
    PlaneAngleUnit = "PLANE_ANGLE_UNIT",
    PolyLoop = "POLY_LOOP",
    Polyline = "POLYLINE",
    PreDefinedColour = "PRE_DEFINED_COLOUR",
    ProductDefinition = "PRODUCT_DEFINITION",
    ProductShape = "PRODUCT_DEFINITION_SHAPE",
    PropertyDefinition = "PROPERTY_DEFINITION",
    QuasiUniformCurve = "QUASI_UNIFORM_CURVE",
    QuasiUniformSurface = "QUASI_UNIFORM_SURFACE",
    RationalCurve = "RATIONAL_B_SPLINE_CURVE",
    RationalSurface = "RATIONAL_B_SPLINE_SURFACE",
    RectangularTrimmed = "RECTANGULAR_TRIMMED_SURFACE",
    Relationship = "REPRESENTATION_RELATIONSHIP",
    Repositioned = "REPOSITIONED_TESSELLATED_ITEM",
    Revolution = "SURFACE_OF_REVOLUTION",
    SeamCurve = "SEAM_CURVE",
    FillArea = "FILL_AREA_STYLE",
    FillAreaColour = "FILL_AREA_STYLE_COLOUR",
    StyleAssignment = "PRESENTATION_STYLE_ASSIGNMENT",
    StyleFillArea = "SURFACE_STYLE_FILL_AREA",
    StyleOfSide = "SURFACE_SIDE_STYLE",
    StyleRendering = "SURFACE_STYLE_RENDERING",
    StyleRenderingMore = "SURFACE_STYLE_RENDERING_WITH_PROPERTIES",
    StyleUsage = "SURFACE_STYLE_USAGE",
    ShapeDefinition = "SHAPE_DEFINITION_REPRESENTATION",
    ShapeRelationship = "SHAPE_REPRESENTATION_RELATIONSHIP",
    ShellBasedModel = "SHELL_BASED_SURFACE_MODEL",
    ShellBasedWireframe = "SHELL_BASED_WIREFRAME_MODEL",
    SiUnit = "SI_UNIT",
    SphericalSurface = "SPHERICAL_SURFACE",
    SplineCurve = "B_SPLINE_CURVE",
    SplineSurface = "B_SPLINE_SURFACE",
    StyleByContext = "PRESENTATION_STYLE_BY_CONTEXT",
    StyledItem = "STYLED_ITEM",
    SurfaceCurve = "SURFACE_CURVE",
    SurfaceElement = "SURFACE_3D_ELEMENT_REPRESENTATION",
    SurfaceReplica = "SURFACE_REPLICA",
    TessellatedSet = "TESSELLATED_GEOMETRIC_SET",
    TessellatedShell = "TESSELLATED_SHELL",
    TessellatedSolid = "TESSELLATED_SOLID",
    ToroidalSurface = "TOROIDAL_SURFACE",
    TransformedRelationship = "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION",
    Transparent = "SURFACE_STYLE_TRANSPARENT",
    TriangulatedFace = "TRIANGULATED_FACE",
    TriangulatedSet = "TRIANGULATED_SURFACE_SET",
    TrimmedCurve = "TRIMMED_CURVE",
    UniformCurve = "UNIFORM_CURVE",
    UniformSurface = "UNIFORM_SURFACE",
    UnitContext = "GLOBAL_UNIT_ASSIGNED_CONTEXT",
    Usage = "NEXT_ASSEMBLY_USAGE_OCCURRENCE",
    VertexLoop = "VERTEX_LOOP",
    VertexPoint = "VERTEX_POINT",
    VolumeElement = "VOLUME_3D_ELEMENT_REPRESENTATION",
    WireShell = "WIRE_SHELL",
    // Solids built from simple solids and sweeps, which are not read yet.
    ExtrudedSolid = "EXTRUDED_AREA_SOLID",
    RevolvedSolid = "REVOLVED_AREA_SOLID",
    SweptDiskSolid = "SWEPT_DISK_SOLID",
}

// A digest has one more bit beside the kind.
const _: () = assert!(KINDS.len() <= 128);

/// Other names of the same kinds: one that is read in the same way as another,
/// and the short names that ISO 10303 gives long ones. Siemens NX writes files
/// with only these when asked for small ones.
const MORE_NAMES: &[(&str, Kind)] = &[
    ("FACE_BASED_SURFACE_MODEL", Kind::ShellBasedModel),
    ("ADVFC", Kind::AdvancedFace),
    ("AX1PLC", Kind::Axis1),
    ("A2PL3D", Kind::Axis2),
    ("BZRCRV", Kind::BezierCurve),
    ("BZRSRF", Kind::BezierSurface),
    ("BLNRSL", Kind::BooleanResult),
    ("BRWTVD", Kind::BrepWithVoids),
    ("CRTPNT", Kind::CartesianPoint),
    ("CLSSHL", Kind::ClosedShell),
    ("CLRRGB", Kind::ColourRgb),
    ("CMPCRV", Kind::CompositeCurve),
    ("CCOS", Kind::CompositeOnSurface),
    ("CSGSLD", Kind::CsgSolid),
    ("CNCSRF", Kind::ConicalSurface),
    ("CNEDST", Kind::ConnectedEdgeSet),
    ("CNFCST", Kind::ConnectedFaceSet),
    ("CFSS", Kind::ConnectedFaceSubSet),
    ("CDSR", Kind::ContextShape),
    ("CDORSI", Kind::ContextStyledItem),
    ("CNBSUN", Kind::ConversionUnit),
    ("CRBNSR", Kind::CurveBoundedSurface),
    ("CRVRPL", Kind::CurveReplica),
    ("CYLSRF", Kind::CylindricalSurface),
    ("PDWAD", Kind::DefinitionWithDocuments),
    ("DGTRSR", Kind::DegenerateTorus),
    ("DCMFL", Kind::DocumentFile),
    ("APDCRF", Kind::DocumentReference),
    ("DPDC", Kind::DraughtingColour),
    ("EBWM", Kind::EdgeBasedWireframe),
    ("EDGCRV", Kind::EdgeCurve),
    ("EDGLP", Kind::EdgeLoop),
    ("ELLPS", Kind::Ellipse),
    ("AEIA", Kind::ExternalId),
    ("SL", Kind::Extrusion),
    ("FCSRF", Kind::FaceSurface),
    ("FCTBR", Kind::FacetedBrep),
    ("GMCRST", Kind::GeometricCurveSet),
    ("GMTST", Kind::GeometricSet),
    ("HYPRBL", Kind::Hyperbola),
    ("INTCRV", Kind::IntersectionCurve),
    ("INVSBL", Kind::Invisibility),
    ("BSCWK", Kind::KnotCurve),
    ("BSSWK", Kind::KnotSurface),
    ("PRLYAS", Kind::Layer),
    ("LNGUNT", Kind::LengthUnit),
    ("MNSLBR", Kind::ManifoldSolid),
    ("MPPITM", Kind::MappedItem),
    ("OFCR3D", Kind::OffsetCurve),
    ("OFFSRF", Kind::OffsetSurface),
    ("OPNSHL", Kind::OpenShell),
    ("CTO3", Kind::Operator),
    ("ORCLSH", Kind::OrientedClosedShell),
    ("ORNEDG", Kind::OrientedEdge),
    ("ORNFC", Kind::OrientedFace),
    ("OROPSH", Kind::OrientedOpenShell),
    ("ORSI", Kind::OverridingStyledItem),
    ("PRBL", Kind::Parabola),
    ("PLANUN", Kind::PlaneAngleUnit),
    ("PLYLP", Kind::PolyLoop),
    ("PLYLN", Kind::Polyline),
    ("PRDFCL", Kind::PreDefinedColour),
    ("PRDDFN", Kind::ProductDefinition),
    ("PRDFSH", Kind::ProductShape),
    ("PRPDFN", Kind::PropertyDefinition),
    ("QSUNCR", Kind::QuasiUniformCurve),
    ("QSUNSR", Kind::QuasiUniformSurface),
    ("RBSC", Kind::RationalCurve),
    ("RBSS", Kind::RationalSurface),
    ("RCTRSR", Kind::RectangularTrimmed),
    ("RPRRLT", Kind::Relationship),
    ("SROFRV", Kind::Revolution),
    ("SMCRV", Kind::SeamCurve),
    ("FLARST", Kind::FillArea),
    ("FASC", Kind::FillAreaColour),
    ("PRSTAS", Kind::StyleAssignment),
    ("SSFA", Kind::StyleFillArea),
    ("SRSDST", Kind::StyleOfSide),
    ("SRSTUS", Kind::StyleUsage),
    ("SHDFRP", Kind::ShapeDefinition),
    ("SHRPRL", Kind::ShapeRelationship),
    ("SBSM", Kind::ShellBasedModel),
    ("SUNT", Kind::SiUnit),
    ("SPHSRF", Kind::SphericalSurface),
    ("BSPCR", Kind::SplineCurve),
    ("BSPSR", Kind::SplineSurface),
    ("PSBC", Kind::StyleByContext),
    ("STYITM", Kind::StyledItem),
    ("SRFCRV", Kind::SurfaceCurve),
    ("SRFRPL", Kind::SurfaceReplica),
    ("TRDSRF", Kind::ToroidalSurface),
    ("RRWT", Kind::TransformedRelationship),
    ("TRMCRV", Kind::TrimmedCurve),
    ("UNFCRV", Kind::UniformCurve),
    ("UNFSRF", Kind::UniformSurface),
    ("GUAC", Kind::UnitContext),
    ("NAUO", Kind::Usage),
    ("VRTLP", Kind::VertexLoop),
    ("VRTPNT", Kind::VertexPoint),
    ("EXARSL", Kind::ExtrudedSolid),
    ("RVARSL", Kind::RevolvedSolid),
];

/// Finds the kind of a name, which is asked for every entity of a file.
pub struct Names {
    slots: Vec<(&'static [u8], Kind)>,
}

/// Number of slots, a power of two well above the number of names.
const SLOTS: usize = 1024;

fn slot(name: &[u8]) -> usize {
    let n = name.len().min(8);
    let word = |part: &[u8]| part.iter().fold(0u64, |sum, b| sum << 8 | u64::from(*b));
    let mixed = word(&name[..n]) ^ word(&name[name.len() - n..]).rotate_left(23) ^ name.len() as u64;
    (mixed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 54) as usize
}

impl Names {
    pub fn new() -> Self {
        let mut slots = vec![(&b""[..], Kind::Other); SLOTS];
        for (name, kind) in NAMES.iter().chain(MORE_NAMES) {
            let mut at = slot(name.as_bytes());
            while !slots[at].0.is_empty() {
                at = (at + 1) % SLOTS;
            }
            slots[at] = (name.as_bytes(), *kind);
        }
        Self { slots }
    }

    pub fn find(&self, name: &[u8]) -> Kind {
        let mut at = slot(name);
        loop {
            let (known, kind) = self.slots[at];
            if known == name || known.is_empty() {
                return kind;
            }
            at = (at + 1) % SLOTS;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_found() {
        let names = Names::new();
        for (name, kind) in NAMES.iter().chain(MORE_NAMES) {
            assert_eq!(names.find(name.as_bytes()), *kind);
        }
        assert_eq!(names.find(b"CIRCLES"), Kind::Other);
        assert_eq!(names.find(b""), Kind::Other);
    }
}
