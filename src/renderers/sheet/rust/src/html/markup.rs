//! Reads HTML as it is found in files: names in any case, attributes without
//! quotes, elements that are never closed.

use std::borrow::Cow;

use memchr::memchr;

#[derive(Clone, Debug, PartialEq)]
pub enum Token<'a> {
    Text(&'a str),
    /// The name in small letters, and the attributes as they are written.
    Open(Cow<'a, str>, &'a str),
    Close(Cow<'a, str>),
}

fn small(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|b| b.is_ascii_uppercase()) { name.to_ascii_lowercase().into() } else { name.into() }
}

/// The next token from `at` on, which is moved behind it. Comments are passed over.
pub fn next<'a>(text: &'a str, at: &mut usize) -> Option<Token<'a>> {
    loop {
        let rest = text.get(*at..).filter(|rest| !rest.is_empty())?;
        let bytes = rest.as_bytes();
        if !is_tag(bytes) {
            let length = memchr::memchr_iter(b'<', bytes).find(|at| is_tag(&bytes[*at..]));
            let length = length.unwrap_or(bytes.len());
            *at += length;
            return Some(Token::Text(&rest[..length]));
        }
        if bytes.starts_with(b"<!--") {
            *at += memchr::memmem::find(bytes, b"-->").map_or(bytes.len(), |end| end + 3);
            continue;
        }
        let length = tag_length(bytes);
        *at += length;
        let inside = rest[1..length].strip_suffix('>').unwrap_or(&rest[1..length]);
        if inside.starts_with(['!', '?']) {
            continue;
        }
        let (closing, inside) = inside.strip_prefix('/').map_or((false, inside), |inside| (true, inside));
        let end = inside.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(inside.len());
        let name = small(&inside[..end]);
        return Some(if closing { Token::Close(name) } else { Token::Open(name, &inside[end..]) });
    }
}

/// Whether a tag, a comment or a declaration begins here; `a < b` is text.
fn is_tag(bytes: &[u8]) -> bool {
    bytes.first() == Some(&b'<') && bytes.get(1).is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'))
}

/// Up to the closing bracket, which quotes in attributes may hide. A quote
/// that is never closed hides nothing.
fn tag_length(bytes: &[u8]) -> usize {
    let (mut at, mut quote) = (1, None);
    while let Some(&b) = bytes.get(at) {
        match (b, quote) {
            (b'>', None) => return at + 1,
            (b'"' | b'\'', None) if bytes[..at].trim_ascii_end().ends_with(b"=") => quote = Some(b),
            (b, Some(open)) if b == open => quote = None,
            _ => {}
        }
        at += 1;
    }
    memchr(b'>', bytes).map_or(bytes.len(), |end| end + 1)
}

/// The attributes of a tag: names in small letters with their values.
pub fn attributes(mut rest: &str) -> impl Iterator<Item = (Cow<'_, str>, Cow<'_, str>)> {
    std::iter::from_fn(move || {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        // An attribute that begins with `=` is damaged, but must be passed.
        let mut ends = rest.char_indices().skip(1).filter(|(_, c)| c.is_ascii_whitespace() || matches!(c, '=' | '/'));
        let end = ends.next().map_or(rest.len(), |(end, _)| end);
        let name = small(&rest[..end]);
        rest = rest[end..].trim_ascii_start();
        let Some(value) = rest.strip_prefix('=') else { return Some((name, Cow::Borrowed(""))) };
        let value = value.trim_ascii_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
        let (value, after) = match quote {
            Some(quote) => value[1..].split_once(quote).unwrap_or((&value[1..], "")),
            None => value.split_at(value.find(|c: char| c.is_ascii_whitespace()).unwrap_or(value.len())),
        };
        rest = after;
        Some((name, decoded(value)))
    })
}

/// Names of the characters from 160 to 255, in their order.
const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute \
    micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave \
    Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml \
    Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth \
    ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";

const OTHERS: [(&str, char); 24] = [
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("euro", '€'), ("ndash", '–'), ("mdash", '—'),
    ("lsquo", '‘'), ("rsquo", '’'), ("sbquo", '‚'), ("ldquo", '“'), ("rdquo", '”'), ("bdquo", '„'), ("bull", '•'),
    ("hellip", '…'), ("trade", '™'), ("ensp", '\u{2002}'), ("emsp", '\u{2003}'), ("thinsp", '\u{2009}'), ("rarr", '→'),
    ("larr", '←'), ("le", '≤'), ("ge", '≥'),
];

/// The text with its entities replaced; unknown ones stay as they are.
pub fn decoded(text: &str) -> Cow<'_, str> {
    if memchr(b'&', text.as_bytes()).is_none() {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        match entity(rest) {
            Some((c, length)) => {
                out.push(c);
                rest = &rest[length..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out.into()
}

/// The character of the entity whose `&` was just read, and its length.
fn entity(rest: &str) -> Option<(char, usize)> {
    let end = rest.bytes().take(12).position(|b| b == b';')?;
    let name = &rest[..end];
    let found = if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        match code {
            0 => return None,
            // Numbers of Windows-1252, which browsers accept as well.
            0x80..=0x9F => uniview_opc::xml::western(code as u8),
            code => char::from_u32(code)?,
        }
    } else if let Some((_, c)) = OTHERS.iter().find(|(known, _)| *known == name) {
        *c
    } else {
        let at = LATIN.split_ascii_whitespace().position(|known| known == name)?;
        char::from_u32(160 + at as u32)?
    };
    Some((found, end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<Token<'_>> {
        let mut at = 0;
        std::iter::from_fn(|| next(text, &mut at)).collect()
    }

    #[test]
    fn tags_text_and_comments() {
        let tokens = all("<!DOCTYPE html><TABLE border=1><!-- <td> -->1 < 2<td class='a>b'>x</TD></table");
        let open = |name: &'static str, rest| Token::Open(name.into(), rest);
        assert_eq!(
            tokens,
            [open("table", " border=1"), Token::Text("1 < 2"), open("td", " class='a>b'"), Token::Text("x"), Token::Close("td".into()), Token::Close("table".into())]
        );
        assert_eq!(all("<td title=\"never closed>x</td>").len(), 3);
    }

    #[test]
    fn attributes_with_and_without_quotes() {
        let list: Vec<_> = attributes(" CLASS=xl65 x:num align = 'right' title=\"a &amp; b\" / =x é=ü").collect();
        let list: Vec<_> = list.iter().map(|(name, value)| (&**name, &**value)).collect();
        assert_eq!(list, [("class", "xl65"), ("x:num", ""), ("align", "right"), ("title", "a & b"), ("=x", ""), ("é", "ü")]);
    }

    #[test]
    fn entities() {
        assert_eq!(decoded("a&nbsp;b &eacute;&yuml;&#8364;&#x41;&euro;&#150; &x; & &#0;"), "a\u{a0}b éÿ€A€– &x; & &#0;");
    }

    #[test]
    fn any_text_comes_to_an_end() {
        let text = "<a b='<!-- é -->é<td é=\"é>&é;</";
        for (cut, _) in text.char_indices() {
            for token in all(&text[..cut]) {
                if let Token::Open(_, rest) = token {
                    attributes(rest).count();
                }
            }
        }
    }
}
