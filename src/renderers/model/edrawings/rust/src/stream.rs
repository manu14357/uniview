//! The HOOPS stream (HSF), split into records by `hsf-core`.

use std::borrow::Cow;
use std::sync::Arc;

use hsf_core::{
    parse_precharged_with_user_data, probe, Budget, HsfDocument, HsfError, ImageProfile, Limits, ParseOptions,
    ParseOutcome, UserDataContext, UserDataLayout, UserDataProfile, SYNTAX_OPCODES, SYNTAX_VERSIONS,
};

use crate::container::u32_at;
use crate::ReadError;

/// What the packed part of a stream may unpack to.
const LARGEST: u64 = 1 << 30;

pub struct Stream {
    pub parsed: ParseOutcome<HsfDocument>,
    /// The version the file states, for example "20.90".
    pub version: String,
    /// Where the writer had the root of the file in its own tree of segments.
    /// Paths that climb out of the file pass through it.
    pub mount: Option<String>,
}

impl Stream {
    pub fn read(data: Cow<'_, [u8]>) -> Result<Self, ReadError> {
        let damaged = || ReadError::new("This eDrawings file is damaged: its model is incomplete.");
        let header = probe(&data).header.ok_or_else(damaged)?;
        let data = with_known_version(data, header.byte_len as usize, (header.version.major, header.version.minor));
        let options = ParseOptions {
            image_profile: ImageProfile::U32RgbaJpegV1,
            max_records: 10_000_000,
            max_vertices: 50_000_000,
            max_face_values: 200_000_000,
            ..ParseOptions::default()
        };
        // The output is a sum over everything ever kept, not memory in use; the
        // numbers of records and points above are what bounds it.
        let mut budget = Budget::new(Limits { max_input_bytes: LARGEST, max_expanded_bytes: LARGEST, max_output_bytes: 1 << 36 });
        let parsed = parse_precharged_with_user_data(Arc::from(data), &options, &mut budget, Some(&OwnRecords))
            .map_err(|fault: HsfError| match fault.diagnostic.classification {
                hsf_core::Status::LimitExceeded => ReadError::new("This eDrawings file is too large to show."),
                _ => damaged(),
            })?;
        let mount = parsed.data.domains.iter().find_map(|domain| mount(domain.bytes()));
        Ok(Self { parsed, version: header.version.text, mount })
    }
}

/// The parser accepts the versions it was tested with. Versions in between keep
/// the same records, so another one is read as the last known before it.
fn with_known_version(data: Cow<'_, [u8]>, header: usize, version: (u16, u16)) -> Cow<'_, [u8]> {
    if SYNTAX_VERSIONS.contains(&version) {
        return data;
    }
    let known = SYNTAX_VERSIONS.iter().rev().find(|known| **known < version).unwrap_or(&SYNTAX_VERSIONS[0]);
    let mut renamed = format!(";; HSF V{}.{:02} \n", known.0, known.1).into_bytes();
    renamed.extend_from_slice(&data[header..]);
    Cow::Owned(renamed)
}

/// Finds the end of the two records eDrawings adds to the format: one with its
/// own version before the model, and one after it that can hold pictures.
struct OwnRecords;

impl UserDataProfile for OwnRecords {
    fn max_framing_bytes(&self) -> usize {
        1 << 20
    }

    fn frame(&self, context: UserDataContext<'_>, bytes: &[u8]) -> Result<Option<UserDataLayout>, HsfError> {
        let Some(stated) = u32_at(bytes, 1) else { return Ok(None) };
        // The stated length is one to eight bytes short of the real one.
        let ends = |length: &usize| {
            bytes.get(length + 5) == Some(&b']') && bytes.get(length + 6).is_some_and(|next| SYNTAX_OPCODES.contains(next))
        };
        let reaches_the_end = context.offset.checked_add(bytes.len() as u64) == Some(context.domain_byte_len);
        let length = (0..=8).filter_map(|extra| stated.checked_add(extra)).find(ends).or_else(|| {
            (context.offset > 0 && context.segment_depth == 0 && reaches_the_end && bytes.ends_with(b"]z"))
                .then(|| bytes.len().checked_sub(7))?
        });
        Ok(length.map(|length| UserDataLayout {
            profile: "edrawings".into(),
            declared_length: stated as u32,
            computed_payload_length: length as u32,
            fields: Vec::new(),
        }))
    }
}

/// The mount path in the record at the start of the model.
fn mount(bytes: &[u8]) -> Option<String> {
    if bytes.first() != Some(&b'[') || bytes.get(5) != Some(&0xbe) {
        return None;
    }
    let after_text = |at: usize| Some(at + 1 + usize::from(*bytes.get(at)?));
    let mut at = 6;
    for _ in 0..4 {
        at = after_text(at)?;
    }
    // A flag, a matrix, the revision, a flag and four numbers.
    at += 1 + 64 + 4 + 1 + 16;
    let path = std::str::from_utf8(bytes.get(at + 1..after_text(at)?)?).ok()?;
    path.starts_with('/').then(|| path.to_owned())
}
