//! S/MIME messages whose text is wrapped in the signature (`smime.p7m`).

/// What a CMS ("PKCS 7") container holds.
pub enum Cms {
    /// A signed message: what was signed.
    Signed(Vec<u8>),
    Encrypted,
    Other,
}

/// Nesting of the values; a message needs six.
const MAX_DEPTH: usize = 16;

/// The last byte of the object ids 1.2.840.113549.1.7.x.
const PKCS7: [u8; 8] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07];
/// 1.2.840.113549.1.9.16.1.23, encryption with a check of the content.
const ENVELOPED_WITH_CHECK: [u8; 11] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x10, 0x01, 0x17];

/// Look into a container. Signatures are not checked: that needs a list of
/// trusted certificates, which a viewer does not have.
pub fn open(data: &[u8]) -> Cms {
    let Some(container) = Value::read(data) else { return Cms::Other };
    let mut inside = container.values();
    let (Some(kind), Some(content)) = (inside.next(), inside.next()) else { return Cms::Other };
    match kind.content.strip_prefix(&PKCS7) {
        Some([2]) => signed(content).map_or(Cms::Other, Cms::Signed),
        Some([3 | 6]) => Cms::Encrypted,
        _ if kind.content == ENVELOPED_WITH_CHECK => Cms::Encrypted,
        _ => Cms::Other,
    }
}

/// SignedData { version, digest algorithms, { content type, [0] content }, ... }
fn signed(content: Value) -> Option<Vec<u8>> {
    let encapsulated = content.values().next()?.values().nth(2)?;
    let mut out = Vec::new();
    encapsulated.values().nth(1)?.values().next()?.collect(&mut out, 0);
    Some(out).filter(|out| !out.is_empty())
}

#[derive(Clone, Copy)]
struct Value<'a> {
    tag: u8,
    content: &'a [u8],
    /// Where the next value starts.
    length: usize,
}

impl<'a> Value<'a> {
    fn read(data: &'a [u8]) -> Option<Value<'a>> {
        Self::read_at(data, 0)
    }

    fn read_at(data: &'a [u8], depth: usize) -> Option<Value<'a>> {
        let (&tag, &first) = (data.first()?, data.get(1)?);
        if first == 0x80 {
            // No length: the values inside go on until one of type 0.
            if depth > MAX_DEPTH {
                return None;
            }
            let mut at = 2;
            while data.get(at..at + 2).is_some_and(|end| end != [0, 0]) {
                match Self::read_at(&data[at..], depth + 1) {
                    Some(value) => at += value.length,
                    None => break,
                }
            }
            let at = at.min(data.len());
            return Some(Value { tag, content: &data[2..at], length: (at + 2).min(data.len()) });
        }
        let (start, length) = if first < 0x80 {
            (2, first as usize)
        } else {
            let bytes = data.get(2..2 + (first & 0x7f) as usize).filter(|bytes| bytes.len() <= 4)?;
            (2 + bytes.len(), bytes.iter().fold(0usize, |length, &b| length << 8 | b as usize))
        };
        let end = start.saturating_add(length).min(data.len());
        Some(Value { tag, content: data.get(start..end)?, length: end })
    }

    fn values(self) -> impl Iterator<Item = Value<'a>> {
        let mut rest = self.content;
        std::iter::from_fn(move || {
            let value = Value::read(rest)?;
            rest = &rest[value.length..];
            Some(value)
        })
    }

    /// The bytes of a string, which may come in pieces.
    fn collect(self, out: &mut Vec<u8>, depth: usize) {
        if self.tag & 0x20 == 0 {
            out.extend_from_slice(self.content);
        } else if depth < MAX_DEPTH {
            self.values().for_each(|piece| piece.collect(out, depth + 1));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn value(tag: u8, content: &[&[u8]]) -> Vec<u8> {
        let content = content.concat();
        let mut out = vec![tag];
        if content.len() < 0x80 {
            out.push(content.len() as u8);
        } else {
            out.extend([0x82, (content.len() >> 8) as u8, content.len() as u8]);
        }
        out.extend(content);
        out
    }

    pub fn container(kind: u8, message: &[u8]) -> Vec<u8> {
        let id = |last: u8| value(6, &[&PKCS7, &[last]]);
        let content = value(0xa0, &[&value(4, &[message])]);
        let data = value(0x30, &[&value(2, &[&[1]]), &value(0x31, &[]), &value(0x30, &[&id(1), &content])]);
        value(0x30, &[&id(kind), &value(0xa0, &[&data])])
    }

    #[test]
    fn finds_the_signed_text() {
        let message = vec![b'x'; 300];
        assert!(matches!(open(&container(2, &message)), Cms::Signed(found) if found == message));
        assert!(matches!(open(&container(3, b"secret")), Cms::Encrypted));
        assert!(matches!(open(b"not a container"), Cms::Other));
    }

    #[test]
    fn reads_content_in_pieces_without_lengths() {
        let id = |last: u8| value(6, &[&PKCS7, &[last]]);
        let open_ended = |tag: u8, content: &[&[u8]]| [&[tag, 0x80], &content.concat()[..], &[0, 0]].concat();
        let pieces = open_ended(0x24, &[&value(4, &[b"Hello "]), &value(4, &[b"world"])]);
        let data = open_ended(
            0x30,
            &[&value(2, &[&[1]]), &value(0x31, &[]), &open_ended(0x30, &[&id(1), &open_ended(0xa0, &[&pieces])])],
        );
        let all = open_ended(0x30, &[&id(2), &open_ended(0xa0, &[&data])]);
        assert!(matches!(open(&all), Cms::Signed(found) if found == b"Hello world"));
        for length in 0..all.len() {
            open(&all[..length]);
        }
        open(&[0x30, 0x80].repeat(1000));
    }
}
