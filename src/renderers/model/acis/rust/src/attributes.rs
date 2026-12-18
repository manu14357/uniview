//! Names and colours, which hang on shapes as a chain of attributes.

use crate::stream::{Cursor, Stream, Token};

/// A chain in a sound file is much shorter.
const LONGEST: usize = 400;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attributes {
    pub name: Option<String>,
    pub color: Option<[u8; 4]>,
}

/// Reads what the attribute `first` and those after it say.
pub fn read(stream: &Stream, first: Option<usize>) -> Attributes {
    let mut result = Attributes::default();
    let mut next = first;
    for _ in 0..LONGEST {
        let Some(record) = next else { break };
        let class = stream.class(record);
        let Some(mut c) = stream.fields(record) else { break };
        let Some(following) = links(&mut c) else { break };
        match class {
            b"rgb_color" => result.color = result.color.or_else(|| rgb(c)),
            b"truecolor" => result.color = result.color.or_else(|| truecolor(c)),
            b"color" => result.color = result.color.or_else(|| indexed(c)),
            b"entatt_color" => result.color = result.color.or_else(|| decimal_color(c)),
            b"string_attrib" | b"name_attrib" => {
                if result.name.is_none() {
                    result.name = name(c, class == b"string_attrib");
                }
            }
            _ => {}
        }
        next = following;
    }
    result
}

/// The last text of the attribute with this name, after `first` or there.
pub fn text<'a>(stream: &'a Stream, first: Option<usize>, name: &[u8]) -> Option<&'a [u8]> {
    let mut next = first;
    for _ in 0..LONGEST {
        let mut c = stream.fields(next?)?;
        next = links(&mut c)?;
        let (mut named, mut last) = (false, None);
        loop {
            match c.next() {
                Some(Token::Text(text)) if named => last = Some(text),
                Some(Token::Text(text)) => named = text == name,
                None | Some(Token::End) => break,
                _ => {}
            }
        }
        if last.is_some() {
            return last;
        }
    }
    None
}

/// Goes past the links to other records and returns the next attribute.
fn links(c: &mut Cursor) -> Option<Option<usize>> {
    c.reference()?;
    while c.take(|token| matches!(token, Token::Int(_)).then_some(())).is_some() {}
    let next = c.reference()?;
    (c.reference()?, c.reference()?);
    Some(next)
}

/// Three shares of the full light, after marks for copying and the like.
fn rgb(mut c: Cursor) -> Option<[u8; 4]> {
    let mut numbers = Vec::new();
    while let Some(token) = c.next() {
        match token {
            Token::Real(value) => numbers.push(value),
            Token::Int(value) if c.stream.is_text() => numbers.push(value as f64),
            Token::End => break,
            _ => {}
        }
    }
    // Newer versions of ASM add a 1.
    if c.stream.asm && c.stream.version >= 22_000 && numbers.len() > 3 && numbers.last() == Some(&1.0) {
        numbers.pop();
    }
    let rgb = *numbers.last_chunk::<3>()?;
    let [r, g, b] = rgb.map(|part| (part * 255.0).round() as u8);
    rgb.iter().all(|part| (0.0..=1.0).contains(part)).then_some([r, g, b, 255])
}

/// The last whole number of a record.
fn last_int(mut c: Cursor) -> Option<i64> {
    let mut last = None;
    while let Some(value) = c.int() {
        last = Some(value);
    }
    last
}

/// AutoCAD's colour, whose highest byte tells its kind.
fn truecolor(c: Cursor) -> Option<[u8; 4]> {
    let [b, g, r, kind] = (last_int(c)? as u32).to_le_bytes();
    match kind {
        0xc2 => Some([r, g, b, 255]),
        0xc3 => palette(b),
        _ => None,
    }
}

/// The number of a colour in AutoCAD's palette.
fn indexed(c: Cursor) -> Option<[u8; 4]> {
    palette(u8::try_from(last_int(c)?).ok()?)
}

/// AutoCAD's 255 colours: nine plain ones, 24 hues in ten shades, six greys.
fn palette(number: u8) -> Option<[u8; 4]> {
    let [r, g, b] = match number {
        0 => return None,
        1 => [255, 0, 0],
        2 => [255, 255, 0],
        3 => [0, 255, 0],
        4 => [0, 255, 255],
        5 => [0, 0, 255],
        6 => [255, 0, 255],
        7 => [255; 3],
        8 => [128; 3],
        9 => [192; 3],
        250..=255 => [51 + ((f64::from(number) - 250.0) * 40.8) as u8; 3],
        _ => {
            let hue = f64::from(number / 10 - 1) * 15.0 / 60.0;
            let light = [1.0, 0.65, 0.5, 0.3, 0.15][usize::from(number % 10 / 2)];
            let pale = if number % 2 == 1 { 0.5 } else { 0.0 };
            [0.0, 4.0, 2.0].map(|from: f64| {
                let part = ((hue + from).rem_euclid(6.0) - 3.0).abs() - 1.0;
                ((part.clamp(0.0, 1.0) * (1.0 - pale) + pale) * light * 255.0) as u8
            })
        }
    };
    Some([r, g, b, 255])
}

/// A colour as a decimal number in a text.
fn decimal_color(mut c: Cursor) -> Option<[u8; 4]> {
    loop {
        match c.next()? {
            Token::Text(text) => {
                let value: u32 = std::str::from_utf8(text).ok()?.trim().parse().ok().filter(|value| *value <= 0xff_ffff)?;
                let [b, g, r, _] = value.to_le_bytes();
                return Some([r, g, b, 255]);
            }
            Token::End => return None,
            _ => {}
        }
    }
}

/// Text in UTF-8, or else in the usual western code page.
fn decode(text: &[u8]) -> String {
    std::str::from_utf8(text).map_or_else(|_| text.iter().map(|byte| char::from(*byte)).collect(), str::to_owned)
}

/// The name of a part, which is the value of an attribute with the right name,
/// or the name of an attribute without a value.
fn name(mut c: Cursor, has_value: bool) -> Option<String> {
    let mut texts = Vec::new();
    while texts.len() < 2 {
        match c.next()? {
            Token::Text(text) => texts.push(text),
            Token::End => break,
            _ => {}
        }
    }
    let first = *texts.first()?;
    let name = if has_value {
        texts.get(1).copied().filter(|_| matches!(first, b"name" | b"Name" | b"NAME" | b"ATTRIB_XACIS_NAME"))?
    } else if c.stream.is_from_cst() {
        // The path of a part comes after an m, other things after other letters.
        first.strip_prefix(b"m")?
    } else {
        return None;
    };
    let name = decode(name);
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::palette;

    #[test]
    fn knows_the_palette() {
        assert_eq!([palette(1), palette(10), palette(0)], [Some([255, 0, 0, 255]), Some([255, 0, 0, 255]), None]);
        assert_eq!([palette(140), palette(255)], [Some([0, 191, 255, 255]), Some([255, 255, 255, 255])]);
    }
}
