//! What the nodes of each type consist of.
//!
//! A file names the number of the schema its nodes follow. Newer files also
//! hold, where a type of node comes up first, how it differs from an old
//! schema that every reader knows, or all of it if the old one lacks it.

/// The node types of the published schemas: a line has the type, the first
/// schema with this list of fields, and the fields. A field is a letter for
/// its kind of value, after its name if this reader asks for it. A number says
/// how many values there are, `*` that each node says so itself, and `!` that
/// files leave the field out. The lists follow `records/base.rs` of cadmpeg
/// (Apache-2.0, see `THIRD_PARTY_NOTICES.md`).
const TABLE: &str = include_str!("layouts.txt");

/// The last schema that the differences in newer files refer to.
pub const BASE: u32 = 13_006;

/// Where each stored type of node keeps a value that this reader asks for.
macro_rules! fields {
    ($($id:ident $name:literal)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Name { $($id),* }
        const NAMES: &[&str] = &[$($name),*];
        const ALL: &[Name] = &[$(Name::$id),*];
    };
}

fields! {
    Number "number" Owner "owner" BodyType "body_type" Region "region" Shell "shell" Body "body" Face "face" Edge "edge" Vertex "vertex"
    Next "next" Loop "loop" Surface "surface" Sense "sense" Halfedge "halfedge" Forward "forward" Backward "backward" Other "other" Curve "curve"
    Point "point" Type "type" Part "part" Transform "transform" Assembly "assembly"
    Rotation "rotation_matrix" Translation "translation_vector" Scale "scale"
    Position "pvec" Direction "direction" Centre "centre" Normal "normal" XAxis "x_axis" Axis "axis" Radius "radius"
    Major "major_radius" Minor "minor_radius" Sin "sin_half_angle" Cos "cos_half_angle"
    Chart "chart" Start "start" End "end" Points "hvec" ChordError "chordal_error"
    Spine "spine" Range "range" Offset "offset"
    Section "section" Sweep "sweep" Profile "profile" Base "base"
    Basis "basis_curve" From "parm_1" To "parm_2" FromPoint "point_1" ToPoint "point_2" BCurve "b_curve" Nurbs "nurbs"
    UDegree "u_degree" VDegree "v_degree" UVertices "n_u_vertices" VVertices "n_v_vertices" UKnots "u_knots" VKnots "v_knots"
    UMult "u_knot_mult" VMult "v_knot_mult" UKnotCount "n_u_knots" VKnotCount "n_v_knots"
    Degree "degree" Vertices "n_vertices" Knots "knots" Mult "knot_mult" KnotCount "n_knots"
    Rational "rational" Dimension "vertex_dim" Poles "bspline_vertices" PoleValues "vertices" Mults "mult"
    Definition "definition" Fields "fields" Identifier "identifier" Values "values" Text "string"
    Data "data" Closed "closed" Mesh "psm_imesh" Places "position_pool" Corners "position_indices"
    Encoding "encoding" Teeth "teeth" Shift "shift" IntegerCount "n_integers" VectorCount "n_vectors" Bits "n_bits_per_integer"
}

/// Stands for a field that a node does not have.
const ABSENT: u16 = u16::MAX;

/// A kind of value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Byte,
    Letter,
    Flag,
    Short,
    Integer,
    Link,
    Real,
    /// This many real numbers that a text file may leave out together.
    Reals(u8),
}

impl Value {
    fn of(letter: u8) -> Option<Self> {
        Some(match letter {
            b'u' => Self::Byte,
            b'c' => Self::Letter,
            b'l' => Self::Flag,
            b'n' | b'w' => Self::Short,
            b'd' | b't' => Self::Integer,
            b'p' => Self::Link,
            b'f' => Self::Real,
            b'i' => Self::Reals(2),
            b'v' | b'h' => Self::Reals(3),
            b'b' => Self::Reals(6),
            _ => return None,
        })
    }

    fn width(self) -> u32 {
        if let Self::Reals(count) = self { u32::from(count) } else { 1 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    Fixed(u32),
    /// The node says how many there are.
    Stated,
    /// The field is not in the file.
    Absent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// `None` for a kind that is not known, which is an error only in a file
    /// that has such a node.
    pub value: Option<Value>,
    pub count: Count,
    pub name: Option<Name>,
}

/// The fields of one type of node.
#[derive(Debug, Clone)]
pub struct Layout {
    pub kind: u16,
    pub fields: Vec<Field>,
    pub is_stated: bool,
    places: [u16; NAMES.len()],
}

impl Layout {
    pub fn new(kind: u16, fields: Vec<Field>) -> Self {
        let mut places = [ABSENT; NAMES.len()];
        let mut at = 0;
        for field in &fields {
            if let Some(place) = field.name.and_then(|name| places.get_mut(name as usize)) {
                *place = u16::try_from(at).unwrap_or(ABSENT);
            }
            match field.count {
                Count::Fixed(count) => at += count.saturating_mul(field.value.map_or(1, Value::width)),
                // Nothing that is asked for comes after such a field.
                Count::Stated => break,
                Count::Absent => {}
            }
        }
        let is_stated = fields.iter().any(|field| field.count == Count::Stated);
        Self { kind, fields, is_stated, places }
    }

    /// Where the values of a field start among those of the node.
    pub fn place(&self, name: Name) -> Option<usize> {
        let place = self.places[name as usize];
        (place != ABSENT).then_some(place as usize)
    }
}

pub fn field(name: &str, letter: Option<u8>, count: u32, is_sent: bool) -> Field {
    let count = match count {
        _ if !is_sent => Count::Absent,
        0 => Count::Fixed(1),
        1 => Count::Stated,
        more => Count::Fixed(more),
    };
    Field { value: letter.and_then(Value::of), count, name: name_of(name) }
}

fn name_of(text: &str) -> Option<Name> {
    ALL.get(NAMES.iter().position(|name| *name == text)?).copied()
}

/// The fields of a type of node in a schema, if it has that type. Types that
/// came after the schema files refer to are only in newer ones.
pub fn fields(kind: u16, schema: u32) -> Option<Vec<Field>> {
    let mut best: Option<(u32, &str)> = None;
    for line in TABLE.lines() {
        let mut words = line.splitn(3, ' ');
        let mut number = || words.next()?.parse::<u32>().ok();
        let (of, from) = (number()?, number()?);
        if of == u32::from(kind) && (from <= schema || (best.is_none() && from <= BASE)) {
            best = Some((from, words.next().unwrap_or("")));
        }
    }
    let (_, list) = best?;
    list.split_ascii_whitespace().map(|word| {
        let (name, value) = word.split_once(':').unwrap_or(("", word));
        let letter = value.bytes().next();
        let (count, is_sent) = match value.get(1..)? {
            "" => (0, true),
            "*" => (1, true),
            "*!" => (1, false),
            number => (number.parse().ok()?, true),
        };
        Some(field(name, letter, count, is_sent))
    }).collect()
}
