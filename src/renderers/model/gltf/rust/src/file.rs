//! The container: GLB chunks, the JSON document and what it asks for.

use crate::error::ReadError;
use crate::schema::{Document, Header};

pub struct Parts<'a> {
    pub json: &'a [u8],
    /// The binary chunk of a GLB file.
    pub binary: Option<&'a [u8]>,
    /// The files that the document names, in its order. The viewer adds them
    /// behind the chunks of the file itself, see `gather.ts`.
    pub others: Vec<&'a [u8]>,
}

const GLB_HEADER: usize = 12;
const CHUNK_HEADER: usize = 8;

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Takes a GLB file apart; anything else is the JSON of a `.gltf` file.
pub fn split(bytes: &[u8]) -> Result<Parts<'_>, ReadError> {
    if !bytes.starts_with(b"glTF") {
        let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        return Ok(Parts { json, binary: None, others: Vec::new() });
    }
    let incomplete = || ReadError("This GLB file is incomplete: it ends before its data does.".into());
    let version = word(bytes, 4).ok_or_else(incomplete)?;
    if version != 2 {
        return Err(wrong_version(&version.to_string()));
    }
    let (mut json, mut binary, mut others) = (None, None, Vec::new());
    let mut at = GLB_HEADER;
    while let (Some(length), Some(kind)) = (word(bytes, at), bytes.get(at + 4..at + CHUNK_HEADER)) {
        let start = at + CHUNK_HEADER;
        let end = start.checked_add(length as usize).ok_or_else(incomplete)?;
        let chunk = bytes.get(start..end);
        match kind {
            b"JSON" if json.is_none() => json = Some(chunk.ok_or_else(incomplete)?),
            b"BIN\0" if json.is_some() && binary.is_none() => binary = Some(chunk.ok_or_else(incomplete)?),
            b"FILE" => others.push(chunk.ok_or_else(incomplete)?),
            _ => {}
        }
        // Chunks are aligned; some writers leave the padding out of the length.
        at = end.next_multiple_of(4);
    }
    Ok(Parts { json: json.ok_or_else(incomplete)?, binary, others })
}

fn wrong_version(version: &str) -> ReadError {
    ReadError(format!("This is a glTF {version} file. Only glTF 2.0 can be shown."))
}

pub fn parse(json: &str) -> Result<Document<'_>, ReadError> {
    // Some writers pad the JSON chunk with zeros instead of spaces.
    let json = json.trim_end_matches('\0');
    let document: Document = serde_json::from_str(json).map_err(|error| {
        // Version 1.0 has maps where 2.0 has lists.
        match serde_json::from_str::<Header>(json).unwrap_or_default().asset {
            Some(asset) if asset.version.starts_with("1.") => wrong_version(&asset.version),
            _ if error.is_eof() => ReadError("This glTF file is incomplete: its description breaks off.".into()),
            _ => ReadError::damaged(error),
        }
    })?;
    let no_version = || ReadError("This is not a glTF file: it does not state its version.".into());
    let asset = document.asset.as_ref().ok_or_else(no_version)?;
    let needed = asset.min_version.as_deref().unwrap_or(&asset.version);
    if !needed.starts_with("2.") && needed != "2" {
        return Err(wrong_version(needed));
    }
    let unknown: Vec<_> = document.extensions_required.iter().map(|e| e.0.as_ref()).filter(|e| !supported(e)).collect();
    if !unknown.is_empty() {
        let (s, they) = if unknown.len() == 1 { ("", "it") } else { ("s", "them") };
        let list = list(&unknown);
        return Err(ReadError(format!("This glTF file needs the extension{s} {list}, and UniView cannot read {they}.")));
    }
    Ok(document)
}

/// Extensions that are read, or that only change what the viewer does not
/// draw: textures, surface finish, lights and movement.
fn supported(extension: &str) -> bool {
    const READ: [&str; 7] = [
        "EXT_mesh_gpu_instancing",
        "EXT_meshopt_compression",
        "KHR_meshopt_compression",
        "KHR_draco_mesh_compression",
        "KHR_mesh_quantization",
        "KHR_node_visibility",
        "KHR_xmp_json_ld",
    ];
    const LOOKS: [&str; 5] = ["materials_", "texture_", "lights_", "animation_", "node_"];
    READ.contains(&extension)
        || extension.split_once('_').is_some_and(|(_, name)| LOOKS.iter().any(|look| name.starts_with(look)))
}

/// Names in a sentence, the first few when there are many.
pub fn list(names: &[&str]) -> String {
    const SHOWN: usize = 4;
    let shown: Vec<_> = names.iter().take(SHOWN).map(|n| n.chars().take(80).collect::<String>()).collect();
    match names.len().saturating_sub(SHOWN) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}
