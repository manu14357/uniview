//! The list of bodies in `PartsLiteData`: which are the part itself, which
//! only help to make it, and which are switched off.

use crate::bytes::{find, u32_at, utf16};

pub struct Body {
    pub number: u32,
    pub name: Option<String>,
    pub kind: Kind,
    pub is_visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The part, or one of its bodies.
    Design,
    /// A surface or solid that is there to make others.
    Construction,
    /// The part once more, simplified or laid flat.
    Variant,
}

/// The entries of the features, as far as they are the last state of a body.
/// Nothing but a mark tells where an entry starts.
pub fn read(list: &[u8]) -> Vec<Body> {
    const MARK: &[u8] = b"QQQQ\x08\0\0\0";
    let mut bodies: Vec<Body> = Vec::new();
    let mut at = 0;
    while let Some(start) = find(list, MARK, at) {
        at = start + 1;
        if let Some(body) = body(&list[start..]).filter(|new| bodies.iter().all(|body| body.number != new.number)) {
            bodies.push(body);
        }
    }
    bodies
}

fn body(entry: &[u8]) -> Option<Body> {
    const HAS_BODY: u32 = 0x10_0000;
    const IS_VISIBLE: u32 = 0x800;
    const FEATURE: usize = 32;
    const MOST_LETTERS: usize = 255;
    let flags = u32_at(entry, 8).filter(|flags| flags & HAS_BODY != 0)?;
    let kind = match u32_at(entry, 16)? {
        1 | 15 => Kind::Design,
        2 => Kind::Construction,
        6 | 7 => Kind::Variant,
        _ => return None,
    };
    let feature = 2 * u32_at(entry, 28)? as usize;
    let at = FEATURE.checked_add(feature)?.checked_add(76)?;
    let name = u32_at(entry, at).map(|letters| letters as usize).filter(|letters| (1..=MOST_LETTERS).contains(letters));
    let name = name.and_then(|letters| entry.get(at + 4..)?.get(..2 * letters)).map(utf16).filter(|name| !name.is_empty());
    Some(Body { number: u32_at(entry, 20)?, name, kind, is_visible: flags & IS_VISIBLE != 0 })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn entry(flags: u32, kind: u32, number: u32, name: &str) -> Vec<u8> {
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let mut bytes = b"QQQQ".to_vec();
        for word in [8, flags, 0, kind, number, 1, 5] {
            bytes.extend(u32::to_le_bytes(word));
        }
        bytes.extend(wide("Cut1\0"));
        bytes.extend([0; 76]);
        bytes.extend((name.encode_utf16().count() as u32).to_le_bytes());
        bytes.extend(wide(name));
        bytes
    }

    #[test]
    fn reads_the_bodies_among_the_features() {
        let mut list = vec![1, 2, 3];
        list.extend(entry(0x10_183b, 1, 1, "Körper"));
        list.extend(entry(0x10_183b, 3, 5, "Base"));
        list.extend(entry(0x00_183b, 1, 6, "Suppressed"));
        list.extend(entry(0x10_103b, 2, 103, "Helper"));
        list.extend(entry(0x10_103b, 1, 1, "Again"));
        let found: Vec<_> = read(&list).into_iter().map(|b| (b.number, b.name.unwrap(), b.kind, b.is_visible)).collect();
        assert_eq!(found, [(1, "Körper".into(), Kind::Design, true), (103, "Helper".into(), Kind::Construction, false)]);
        for end in 0..list.len() {
            assert!(read(&list[..end]).len() <= 2);
        }
    }
}
