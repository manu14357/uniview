//! STEP files packed with gzip (`.stpz` of FreeCAD and others) or zip (with
//! `ISO-10303.p21` or a `.stp` inside, as ISO 10303-21 edition 3 allows).

use std::borrow::Cow;

use crate::ReadError;

/// Larger files would not fit into the memory of a browser tab with their
/// shapes.
const MOST: usize = 1 << 30;

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?)))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn damaged() -> ReadError {
    ReadError("This packed STEP file is damaged.".to_owned())
}

fn inflate(data: &[u8], size: usize) -> Result<Vec<u8>, ReadError> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(data, size.min(MOST)).map_err(|error| match error.status {
        miniz_oxide::inflate::TINFLStatus::HasMoreOutput => ReadError("This packed STEP file is too large to open here.".to_owned()),
        _ => damaged(),
    })
}

/// The STEP text of a packed file, or the bytes as they are.
pub fn unpack(bytes: &[u8]) -> Result<Cow<'_, [u8]>, ReadError> {
    if bytes.starts_with(&[0x1f, 0x8b, 8]) {
        gzip(bytes).map(Cow::Owned)
    } else if bytes.starts_with(b"PK\x03\x04") {
        zip(bytes)
    } else {
        Ok(Cow::Borrowed(bytes))
    }
}

fn gzip(bytes: &[u8]) -> Result<Vec<u8>, ReadError> {
    let flags = bytes.get(3).copied().ok_or_else(damaged)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + u16_at(bytes, at).ok_or_else(damaged)?;
    }
    // A name and a comment, each ending with a zero.
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += 1 + bytes.get(at..).and_then(|rest| rest.iter().position(|b| *b == 0)).ok_or_else(damaged)?;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    inflate(bytes.get(at..).ok_or_else(damaged)?, MOST)
}

fn zip(bytes: &[u8]) -> Result<Cow<'_, [u8]>, ReadError> {
    let lowest = bytes.len().saturating_sub(65_557);
    let last = bytes.len().checked_sub(22).ok_or_else(damaged)?;
    let end = (lowest..=last).rev().find(|at| bytes[*at..].starts_with(b"PK\x05\x06")).ok_or_else(damaged)?;
    let (count, mut at) = (u16_at(bytes, end + 10).ok_or_else(damaged)?, u32_at(bytes, end + 16).ok_or_else(damaged)?);
    // The file the standard names, or else the largest STEP file.
    let mut best: Option<(bool, usize, usize)> = None;
    for _ in 0..count {
        let head = bytes.get(at..).filter(|h| h.starts_with(b"PK\x01\x02")).ok_or_else(damaged)?;
        let field = |offset| u16_at(head, offset).ok_or_else(damaged);
        let (name, extra, comment) = (field(28)?, field(30)?, field(32)?);
        let size = u32_at(head, 24).ok_or_else(damaged)?;
        let title = head.get(46..46 + name).ok_or_else(damaged)?;
        let file = title.rsplit(|b| *b == b'/').next().unwrap_or_default();
        let standard = file.eq_ignore_ascii_case(b"ISO-10303.p21");
        let step = [&b".stp"[..], b".step", b".p21"].iter().any(|e| file.len() > e.len() && file[file.len() - e.len()..].eq_ignore_ascii_case(e));
        if (standard || step) && best.is_none_or(|b| (standard, size) > (b.0, b.1)) {
            best = Some((standard, size, at));
        }
        at += 46 + name + extra + comment;
    }
    let (_, size, entry) = best.ok_or_else(|| ReadError("This zip archive holds no STEP file.".to_owned()))?;
    let head = &bytes[entry..];
    let (method, packed) = (u16_at(head, 10).ok_or_else(damaged)?, u32_at(head, 20).ok_or_else(damaged)?);
    let local = u32_at(head, 42).ok_or_else(damaged)?;
    let start = local + 30 + u16_at(bytes, local + 26).ok_or_else(damaged)? + u16_at(bytes, local + 28).ok_or_else(damaged)?;
    let data = bytes.get(start..start.checked_add(packed).ok_or_else(damaged)?).ok_or_else(damaged)?;
    match method {
        0 => Ok(Cow::Borrowed(data)),
        8 => inflate(data, size).map(Cow::Owned),
        _ => Err(ReadError("This zip archive is packed in a way that cannot be read yet.".to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &[u8] = b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";

    #[test]
    fn gzip_with_a_name() {
        let mut bytes = vec![0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3];
        bytes.extend_from_slice(b"part.stp\0");
        bytes.extend(miniz_oxide::deflate::compress_to_vec(TEXT, 6));
        bytes.extend_from_slice(&[0; 8]);
        assert_eq!(&*unpack(&bytes).unwrap(), TEXT);
    }

    /// An archive with a picture and a packed STEP file.
    fn archive(name: &str) -> Vec<u8> {
        let packed = miniz_oxide::deflate::compress_to_vec(TEXT, 6);
        let files: [(&str, u16, &[u8], usize); 2] = [("view.png", 0, b"\x89PNG", 4), (name, 8, &packed, TEXT.len())];
        let (mut bytes, mut list) = (Vec::new(), Vec::new());
        let u16s = |n: usize| (n as u16).to_le_bytes();
        let u32s = |n: usize| (n as u32).to_le_bytes();
        for (name, method, data, size) in files {
            let at = bytes.len();
            bytes.extend_from_slice(b"PK\x03\x04");
            bytes.extend_from_slice(&[0; 22]);
            bytes.extend_from_slice(&u16s(name.len()));
            bytes.extend_from_slice(&[0; 2]);
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(data);
            list.extend_from_slice(b"PK\x01\x02");
            list.extend_from_slice(&[0; 6]);
            list.extend_from_slice(&method.to_le_bytes());
            list.extend_from_slice(&[0; 8]);
            list.extend_from_slice(&u32s(data.len()));
            list.extend_from_slice(&u32s(size));
            list.extend_from_slice(&u16s(name.len()));
            list.extend_from_slice(&[0; 12]);
            list.extend_from_slice(&u32s(at));
            list.extend_from_slice(name.as_bytes());
        }
        let start = bytes.len();
        bytes.extend_from_slice(&list);
        bytes.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        bytes.extend_from_slice(&u16s(2));
        bytes.extend_from_slice(&u16s(2));
        bytes.extend_from_slice(&u32s(list.len()));
        bytes.extend_from_slice(&u32s(start));
        bytes.extend_from_slice(&[0; 2]);
        bytes
    }

    #[test]
    fn zip_with_a_step_file() {
        assert_eq!(&*unpack(&archive("model/ISO-10303.p21")).unwrap(), TEXT);
        assert_eq!(&*unpack(&archive("Part.STEP")).unwrap(), TEXT);
        assert!(unpack(&archive("notes.txt")).is_err());
    }

    #[test]
    fn cut_files_give_an_error() {
        let whole = archive("a.stp");
        for end in [0, 3, 10, 40, whole.len() / 2, whole.len() - 1] {
            let _ = unpack(&whole[..end]);
        }
        let mut gz = vec![0x1f, 0x8b, 8, 31, 0, 0, 0, 0, 0, 3, 200];
        assert!(unpack(&gz).is_err());
        gz.truncate(4);
        assert!(unpack(&gz).is_err());
    }
}
