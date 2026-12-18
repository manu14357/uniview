//! Text of the stream, and the `name=value` lists eDrawings keeps in it.

/// Decodes a text record. The codes are those of HOOPS; records without one
/// hold ASCII, or the Windows code page of the writer.
pub fn text(bytes: &[u8], encoding: Option<u8>) -> String {
    let text = match encoding {
        Some(5 | 8) => {
            let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            widened(&units).unwrap_or_else(|| String::from_utf16_lossy(&units))
        }
        Some(6) => bytes
            .chunks_exact(4)
            .map(|b| char::from_u32(u32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
        Some(0) => bytes.iter().map(|b| char::from(*b)).collect(),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    };
    text.trim_end_matches('\0').trim().to_owned()
}

/// Some writers widen the bytes of a UTF-8 text to 16 bits, with their sign.
fn widened(units: &[u16]) -> Option<String> {
    let is_byte = |unit: &u16| (*unit as i8) as u16 == *unit;
    if !units.iter().all(is_byte) {
        return None;
    }
    String::from_utf8(units.iter().map(|unit| *unit as u8).collect()).ok()
}

/// The pairs of a list such as ``name=Lid-1,path=`C:\a, b` ``. Back quotes
/// enclose names and values that contain a comma.
pub fn pairs(list: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = list;
    std::iter::from_fn(move || {
        while !rest.is_empty() {
            let mut quoted = false;
            let end = rest.bytes().position(|b| {
                quoted ^= b == b'`';
                b == b',' && !quoted
            });
            let pair = &rest[..end.unwrap_or(rest.len())];
            rest = end.map_or("", |end| &rest[end + 1..]);
            if let Some((name, value)) = pair.split_once('=') {
                return Some((name.trim().trim_matches('`'), value.trim().trim_matches('`')));
            }
        }
        None
    })
}

/// `r=0.65 g=0.62 b=0.59`, as it stands in the colour of a textured surface.
pub fn diffuse(text: &str) -> Option<[u8; 3]> {
    let (_, color) = pairs(text).find(|(name, _)| *name == "diffuse color")?;
    let mut parts = color.split_whitespace();
    let mut next = |name: &str| {
        let share: f32 = parts.next()?.strip_prefix(name)?.parse().ok()?;
        Some((share.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    Some([next("r=")?, next("g=")?, next("b=")?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_protect_commas() {
        let list = "name=Lid-1,path=`C:\\a, b\\Lid`,empty=``,broken,`__step/id`=x=y";
        let found: Vec<_> = pairs(list).collect();
        assert_eq!(found, [("name", "Lid-1"), ("path", "C:\\a, b\\Lid"), ("empty", ""), ("__step/id", "x=y")]);
    }

    #[test]
    fn decodes_the_texts_of_every_writer() {
        assert_eq!(text(b"Lid\0", None), "Lid");
        assert_eq!(text(b"\xd84", None), "\u{d8}4");
        assert_eq!(text("\u{30d4}\u{30f3}".as_bytes(), Some(10)), "\u{30d4}\u{30f3}");
        assert_eq!(text(&[0xd4, 0x30, 0xf3, 0x30], Some(5)), "\u{30d4}\u{30f3}");
        assert_eq!(text(&[0x41, 0, 0x00, 0xd8], Some(5)), "A\u{fffd}");
        assert_eq!(text(&[0xe3, 0xff, 0x83, 0xff, 0x94, 0xff], Some(5)), "\u{30d4}");
    }

    #[test]
    fn reads_the_colour_next_to_a_texture() {
        assert_eq!(diffuse("diffuse color=`r=1.0 g=0.5 b=0`,diffuse texture=(wood)"), Some([255, 128, 0]));
        assert_eq!(diffuse("diffuse texture=(wood)"), None);
    }
}
