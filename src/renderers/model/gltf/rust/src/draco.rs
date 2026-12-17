//! KHR_draco_mesh_compression: triangles and vertex data in a Draco stream.

use draco_core::{DataType, DecodeLimits, DecoderBuffer, Mesh, MeshDecoder, PointAttribute};

use crate::accessor::{Component, Data, Elements};
use crate::error::ReadError;

pub struct Unpacked(Mesh);

fn broken(error: impl std::fmt::Display) -> ReadError {
    ReadError::damaged(format_args!("its Draco geometry cannot be decoded ({error})"))
}

impl Unpacked {
    pub fn new(data: &Data, view: usize) -> Result<Self, ReadError> {
        let limits = DecodeLimits::default().with_max_decoded_bytes(data.left() as u64).with_max_faces(data.left() as u64 / 12);
        let mut buffer = DecoderBuffer::new(data.view(view)?).with_limits(limits);
        let mut mesh = Mesh::new();
        MeshDecoder::new().decode(&mut buffer, &mut mesh).map_err(broken)?;
        data.charge(mesh.num_faces(), 12)?;
        Ok(Self(mesh))
    }

    pub fn triangles(&self) -> Vec<[u32; 3]> {
        self.0.faces().iter().map(|face| face.map(|point| point.0)).collect()
    }

    pub fn points(&self) -> usize {
        self.0.num_points()
    }

    /// The attribute the file calls `id`, one element per point.
    pub fn floats<const N: usize>(&self, data: &Data, id: usize, normalized: bool) -> Result<Vec<[f32; N]>, ReadError> {
        let attribute = u32::try_from(id).ok().and_then(|id| self.0.attribute_by_unique_id(id));
        let attribute: &PointAttribute = attribute.ok_or_else(|| broken("a vertex attribute is missing"))?;
        let kind = match attribute.data_type() {
            DataType::Int8 => Component::I8,
            DataType::Uint8 => Component::U8,
            DataType::Int16 => Component::I16,
            DataType::Uint16 => Component::U16,
            DataType::Int32 => Component::I32,
            DataType::Uint32 => Component::U32,
            DataType::Float32 => Component::F32,
            _ => return Err(broken("a vertex attribute has an unknown number type")),
        };
        let (count, components) = (self.points(), usize::from(attribute.num_components()));
        data.charge(count, N * 4)?;
        let bytes = attribute.read_packed_bytes(count).map_err(broken)?;
        let stride = components * attribute.data_type().byte_length();
        let elements = Elements { data: &bytes, stride, count, components, kind, normalized };
        Ok(elements.checked().ok_or_else(|| broken("a vertex attribute is too short"))?.floats())
    }
}
