//! Solids and surfaces (Rhino's "Brep"): the triangles Rhino stored with them.

use uniview_model::{Mesh, DEFAULT_COLOR};

use crate::archive::Reader;
use crate::document::opaque;
use crate::mesh::{finish, read_mesh};

const MESH: u32 = 0x4ED7_D4E4;

/// What a file stores to show a solid with.
pub struct Stored {
    pub mesh: Mesh,
    /// Faces without triangles.
    pub missing: usize,
}

/// `None` if the solid is of a kind or state that has no triangles.
pub fn stored(mut data: Reader, writer: i64) -> Option<Stored> {
    let version = data.u8()?;
    if version >> 4 != 3 || version & 15 == 0 {
        return None;
    }
    for _ in 0..7 {
        data.chunk()?; // curves, surfaces, vertices, edges, trims, loops
    }
    let mut faces = data.chunk()?.body;
    let face_version = faces.u8()?;
    let count = faces.count(24)?;
    data.skip(48)?;
    // The second list is for analysis, finer or coarser than the first.
    let sides = [data.chunk()?.body, data.chunk()?.body];
    let colors = face_colors(faces, face_version & 15, count).unwrap_or_default();
    let shown = read_side(sides[0], count, writer, &colors);
    if shown.missing == 0 {
        return Some(shown);
    }
    let other = read_side(sides[1], count, writer, &colors);
    Some(if shown.missing <= other.missing { shown } else { other })
}

fn read_side(mut data: Reader, count: usize, writer: i64, colors: &[Option<[u8; 4]>]) -> Stored {
    let mut mesh = Mesh::default();
    let mut missing = 0;
    for face in 0..count {
        let start = mesh.positions.len();
        let mut read = || {
            let object = (data.u8()? != 0).then(|| data.object())??.filter(|o| o.class == MESH)?;
            read_mesh(object.data, writer, &mut mesh)
        };
        if read().is_none() {
            missing += 1;
        }
        if let Some(Some(color)) = colors.get(face) {
            mesh.colors.resize(start, DEFAULT_COLOR);
            mesh.colors.resize(mesh.positions.len(), *color);
        }
    }
    Stored { mesh: finish(mesh), missing }
}

/// Colours of single faces, which Rhino has since version 7.
fn face_colors(mut data: Reader, minor: u8, count: usize) -> Option<Vec<Option<[u8; 4]>>> {
    if minor < 2 {
        return None;
    }
    for _ in 0..count {
        data.skip(4)?;
        let loops = data.count(4)?;
        data.skip(loops * 4 + 12)?;
    }
    data.skip(count.checked_mul(16)?)?;
    if data.u8()? == 0 {
        return None;
    }
    (0..count).map(|_| Some(opaque(data.bytes(4)?.try_into().ok()?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{mesh, solid};

    #[test]
    fn joins_the_faces_and_counts_the_bare_ones() {
        let face = || Some(mesh(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], &[[0, 1, 2, 2]], true, true));
        let data = solid(&[face(), None, face()]);
        let stored = stored(Reader::new(&data, true), 0).expect("a solid");
        assert_eq!((stored.mesh.triangles.len(), stored.missing), (2, 1));
    }

    #[test]
    fn survives_every_cut() {
        let data = solid(&[Some(mesh(&[[0.0; 3]; 3], &[[0, 1, 2, 2]], false, true))]);
        for length in 0..data.len() {
            let _ = stored(Reader::new(&data[..length], true), 0);
        }
    }
}
