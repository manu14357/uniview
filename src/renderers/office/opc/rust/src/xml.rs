//! A fast pull reader for the XML of Office files.
//!
//! It knows the namespaces of Office ([`Ns`]), in their transitional and
//! strict forms, so that callers never compare prefixes or addresses. It picks
//! the branch of `mc:AlternateContent` this program understands and shows its
//! content as if the wrapper were not there.
//!
//! Entities of a document's own are never expanded, elements nested deeper than
//! [`MAX_DEPTH`] are left out, and a file that breaks off ends every element
//! that is open. So callers may recurse along the elements and need not expect
//! errors.

use std::borrow::Cow;

mod names;

pub use names::Ns;

/// Elements nested deeper than this are skipped.
pub const MAX_DEPTH: usize = 256;

/// The namespaces whose `mc:Choice` is taken unless [`Reader::understand`]
/// says otherwise: Word shapes instead of their VML pictures, and the small
/// additions of 2010 and later that change nothing for who ignores them. VML,
/// ink, 3D models and the newer charts are not in it, because Office stores a
/// picture of those as the fallback.
pub const UNDERSTOOD: &[Ns] = &[
    Ns::WordShape,
    Ns::WordGroup,
    Ns::WordCanvas,
    Ns::WordDrawing2010,
    Ns::Word2010,
    Ns::Word2012,
    Ns::Drawing2010,
    Ns::Presentation2010,
    Ns::Presentation2012,
    Ns::Sheet2009,
    Ns::Chart2007,
    Ns::Chart2012,
];

#[derive(Clone, Debug)]
pub enum Event<'a> {
    /// An element begins. `<a/>` gives a `Start` and an `End` like `<a></a>`.
    Start(Start<'a>),
    End {
        ns: Ns,
        name: &'a str,
    },
    /// Text between tags, white space included. Text around a comment or a
    /// CDATA section comes in several events.
    Text(Cow<'a, str>),
}

/// The start of an element.
#[derive(Clone, Copy, Debug)]
pub struct Start<'a> {
    pub ns: Ns,
    /// Name without prefix.
    pub name: &'a str,
    prefix: &'a str,
    /// Prefix of the relationships namespace here.
    rel_prefix: &'a str,
    attributes: &'a str,
}

impl<'a> Start<'a> {
    pub fn is(&self, ns: Ns, name: &str) -> bool {
        self.ns == ns && self.name == name
    }

    /// An attribute without a prefix or with the prefix of its element, as in
    /// `<w:jc w:val="left"/>`. Attributes of another namespace are found with
    /// [`Start::rel`] and [`Start::attr_any`].
    pub fn attr(&self, name: &str) -> Option<Cow<'a, str>> {
        self.attrs().find(|a| a.name == name && a.is_of(self)).map(|a| a.value())
    }

    /// An attribute of the relationships namespace: `rel("embed")` for
    /// `r:embed`.
    pub fn rel(&self, name: &str) -> Option<Cow<'a, str>> {
        self.attrs().find(|a| a.name == name && a.is_rel(self)).map(|a| a.value())
    }

    /// An attribute whatever its prefix, such as `w14:paraId`.
    pub fn attr_any(&self, name: &str) -> Option<Cow<'a, str>> {
        self.attrs().find(|a| a.name == name).map(|a| a.value())
    }

    /// A whole number. Fractions, which some programs write, are rounded.
    pub fn int(&self, name: &str) -> Option<i64> {
        parse_int(&self.attr(name)?)
    }

    pub fn num(&self, name: &str) -> Option<f64> {
        parse_num(&self.attr(name)?)
    }

    /// An `ST_OnOff` value.
    pub fn flag(&self, name: &str) -> Option<bool> {
        parse_flag(&self.attr(name)?)
    }

    /// All attributes, namespace declarations left out.
    pub fn attrs(&self) -> Attrs<'a> {
        Attrs { rest: self.attributes }
    }
}

pub fn parse_int(text: &str) -> Option<i64> {
    let text = text.trim();
    text.parse().ok().or_else(|| parse_num(text).map(|n| n.round() as i64))
}

/// A finite number.
pub fn parse_num(text: &str) -> Option<f64> {
    text.trim().parse().ok().filter(|n: &f64| n.is_finite())
}

/// `1`, `true`, `on` and `0`, `false`, `off`.
pub fn parse_flag(text: &str) -> Option<bool> {
    match text.trim() {
        "1" | "true" | "on" | "t" | "True" | "TRUE" => Some(true),
        "0" | "false" | "off" | "f" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Attr<'a> {
    pub prefix: &'a str,
    pub name: &'a str,
    /// The value as written, with its entities.
    pub raw: &'a str,
}

impl<'a> Attr<'a> {
    pub fn value(&self) -> Cow<'a, str> {
        unescape(self.raw, true)
    }

    /// Whether it has no prefix or that of its element, `tag`.
    pub fn is_of(&self, tag: &Start) -> bool {
        self.prefix.is_empty() || self.prefix == tag.prefix
    }

    /// Whether it is in the relationships namespace; `tag` is its element.
    pub fn is_rel(&self, tag: &Start) -> bool {
        !self.prefix.is_empty() && self.prefix == tag.rel_prefix
    }
}

/// See [`Start::attrs`].
#[derive(Clone, Debug)]
pub struct Attrs<'a> {
    rest: &'a str,
}

impl<'a> Attrs<'a> {
    /// The next attribute, namespace declarations included.
    fn raw_next(&mut self) -> Option<Attr<'a>> {
        loop {
            let bytes = self.rest.as_bytes();
            let start = bytes.iter().position(|b| !b.is_ascii_whitespace())?;
            let mut colon = None;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'=' && !bytes[end].is_ascii_whitespace() {
                if bytes[end] == b':' && colon.is_none() {
                    colon = Some(end);
                }
                end += 1;
            }
            let mut at = after_space(bytes, end);
            if bytes.get(at) != Some(&b'=') {
                self.rest = &self.rest[at..]; // a name without a value
                continue;
            }
            at = after_space(bytes, at + 1);
            let (prefix, name) = match colon {
                Some(colon) => (&self.rest[start..colon], &self.rest[colon + 1..end]),
                None => ("", &self.rest[start..end]),
            };
            let (raw, next) = match bytes.get(at) {
                Some(quote @ (b'"' | b'\'')) => {
                    let value = at + 1;
                    let close = bytes[value..].iter().position(|b| b == quote).map_or(bytes.len(), |i| value + i);
                    (&self.rest[value..close], (close + 1).min(bytes.len()))
                }
                _ => {
                    let close = bytes[at..].iter().position(u8::is_ascii_whitespace).map_or(bytes.len(), |i| at + i);
                    (&self.rest[at..close], close)
                }
            };
            self.rest = &self.rest[next..];
            return Some(Attr { prefix, name, raw });
        }
    }
}

fn after_space(bytes: &[u8], at: usize) -> usize {
    bytes[at..].iter().position(|b| !b.is_ascii_whitespace()).map_or(bytes.len(), |i| at + i)
}

impl<'a> Iterator for Attrs<'a> {
    type Item = Attr<'a>;

    fn next(&mut self) -> Option<Attr<'a>> {
        loop {
            let attr = self.raw_next()?;
            if attr.prefix != "xmlns" && !(attr.prefix.is_empty() && attr.name == "xmlns") {
                return Some(attr);
            }
        }
    }
}

/// Replace the built-in and numeric entities, and write every end of line as
/// `\n` (in an attribute as a space). Other entities stay as they are.
pub fn unescape(raw: &str, attribute: bool) -> Cow<'_, str> {
    if !raw.bytes().any(|b| b == b'&' || b == b'\r' || (attribute && (b == b'\n' || b == b'\t'))) {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find(['&', '\r', '\n', '\t']) {
        out.push_str(&rest[..at]);
        let found = rest.as_bytes()[at];
        rest = &rest[at + 1..];
        if found == b'&' {
            match entity(rest) {
                Some((c, length)) => {
                    out.push(c);
                    rest = &rest[length..];
                }
                None => out.push('&'),
            }
            continue;
        }
        if found == b'\r' {
            rest = rest.strip_prefix('\n').unwrap_or(rest);
        }
        out.push(match found {
            _ if attribute => ' ',
            b'\t' => '\t',
            _ => '\n',
        });
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The character of the entity whose `&` was just read, and its length.
fn entity(rest: &str) -> Option<(char, usize)> {
    let end = rest.bytes().take(12).position(|b| b == b';')?;
    let name = &rest[..end];
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code).filter(|c| *c != '\0')?
        }
    };
    Some((c, end + 1))
}

struct Open<'a> {
    /// Name as written, to match the closing tag.
    qualified: &'a str,
    name: &'a str,
    ns: Ns,
    /// How many bindings there were before this element.
    bindings: usize,
    /// A part of `mc:AlternateContent` that callers do not see.
    hidden: bool,
    /// In `mc:AlternateContent`: a branch was already taken.
    chosen: bool,
}

/// Reads one XML document from start to end.
pub struct Reader<'a> {
    text: &'a str,
    at: usize,
    open: Vec<Open<'a>>,
    visible: usize,
    bindings: Vec<(&'a str, Ns)>,
    rel_prefix: &'a str,
    /// The last start tag was `<a/>`.
    close_next: bool,
    understood: &'a [Ns],
    cut_off: bool,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text: text.strip_prefix('\u{feff}').unwrap_or(text),
            at: 0,
            open: Vec::with_capacity(16),
            visible: 0,
            bindings: Vec::with_capacity(32),
            rel_prefix: "r",
            close_next: false,
            understood: UNDERSTOOD,
            cut_off: false,
        }
    }

    /// Take the `mc:Choice` branches of these namespaces instead of those in
    /// [`UNDERSTOOD`].
    pub fn understand(mut self, namespaces: &'a [Ns]) -> Self {
        self.understood = namespaces;
        self
    }

    /// How many elements are open. Right after a [`Start`] this counts the
    /// element that started.
    pub fn depth(&self) -> usize {
        self.visible
    }

    /// Whether the document ended in the middle. Known when it was read to its
    /// end.
    pub fn is_cut_off(&self) -> bool {
        self.cut_off
    }

    /// Bytes read so far.
    pub fn position(&self) -> usize {
        self.at
    }

    /// Go to the root element.
    pub fn root(&mut self) -> Option<Start<'a>> {
        self.child(0)
    }

    /// The next child of the element that was open at `depth`, or `None` when
    /// that element ends. What the caller did not read of the child before is
    /// skipped, so a loop only deals with the children it wants:
    ///
    /// ```
    /// # use uniview_opc::xml::Reader;
    /// let mut xml = Reader::new("<list><item>1</item><other><item>x</item></other><item>2</item></list>");
    /// xml.root();
    /// let (list, mut items) = (xml.depth(), Vec::new());
    /// while let Some(tag) = xml.child(list) {
    ///     if tag.name == "item" {
    ///         items.push(xml.text());
    ///     }
    /// }
    /// assert_eq!(items, ["1", "2"]);
    /// ```
    pub fn child(&mut self, depth: usize) -> Option<Start<'a>> {
        loop {
            while self.visible > depth {
                self.skip();
            }
            if self.visible < depth {
                return None;
            }
            match self.next_event()? {
                Event::Start(start) => return Some(start),
                Event::End { .. } => return None,
                Event::Text(_) => {}
            }
        }
    }

    /// Skip the rest of the innermost open element, its end included.
    pub fn skip(&mut self) {
        loop {
            if !std::mem::take(&mut self.close_next) && !self.open.is_empty() {
                self.skip_raw();
            }
            // A hidden wrapper ends together with the element around it.
            let hidden = self.open.last().is_some_and(|open| open.hidden);
            self.pop();
            if !hidden {
                return;
            }
        }
    }

    /// All text in the innermost open element up to its end, which is read too.
    pub fn text(&mut self) -> Cow<'a, str> {
        let depth = self.visible;
        let mut all = Cow::Borrowed("");
        while let Some(event) = self.next_event() {
            match event {
                Event::Text(text) if all.is_empty() => all = text,
                Event::Text(text) => all.to_mut().push_str(&text),
                Event::End { .. } if self.visible < depth => break,
                _ => {}
            }
        }
        all
    }

    /// The next tag or text, or `None` at the end of the document.
    pub fn next_event(&mut self) -> Option<Event<'a>> {
        loop {
            if std::mem::take(&mut self.close_next) {
                if let Some(end) = self.pop() {
                    return Some(end);
                }
                continue;
            }
            let rest = &self.text[self.at..];
            let Some(tag) = memchr::memchr(b'<', rest.as_bytes()) else {
                self.at = self.text.len();
                if self.open.is_empty() {
                    return None;
                }
                self.cut_off = true;
                if !rest.is_empty() {
                    return Some(Event::Text(unescape(rest, false)));
                }
                if let Some(end) = self.pop() {
                    return Some(end);
                }
                continue;
            };
            if tag > 0 {
                self.at += tag;
                if self.open.is_empty() {
                    continue;
                }
                return Some(Event::Text(unescape(&rest[..tag], false)));
            }
            match rest.as_bytes().get(1) {
                Some(b'/') => {
                    let end = memchr::memchr(b'>', rest.as_bytes()).unwrap_or(rest.len());
                    let name = rest[2..end].trim();
                    let found = self.open.iter().rposition(|open| open.qualified == name);
                    // Elements inside that were never closed end first: then
                    // this tag is read again for each.
                    if found.is_none_or(|at| at + 1 == self.open.len()) {
                        self.at += (end + 1).min(rest.len());
                    }
                    if found.is_some() {
                        if let Some(end) = self.pop() {
                            return Some(end);
                        }
                    }
                }
                Some(b'!') => {
                    if let Some(data) = rest.strip_prefix("<![CDATA[") {
                        let end = memchr::memmem::find(data.as_bytes(), b"]]>").unwrap_or(data.len());
                        self.at += (9 + end + 3).min(rest.len());
                        if end > 0 && !self.open.is_empty() {
                            return Some(Event::Text(Cow::Borrowed(&data[..end])));
                        }
                    } else {
                        self.at += declaration_length(rest);
                    }
                }
                Some(b'?') => self.at += memchr::memmem::find(rest.as_bytes(), b"?>").map_or(rest.len(), |i| i + 2),
                _ => {
                    let Some(length) = tag_length(rest.as_bytes()) else {
                        self.at = self.text.len(); // broke off inside a tag
                        self.cut_off = true;
                        continue;
                    };
                    self.at += length;
                    if let Some(start) = self.start(&rest[1..length - 1]) {
                        return Some(Event::Start(start));
                    }
                }
            }
        }
    }

    /// Open the element of this tag (without its brackets). `None` if callers
    /// do not see it.
    fn start(&mut self, tag: &'a str) -> Option<Start<'a>> {
        let (tag, empty) = match tag.strip_suffix('/') {
            Some(tag) => (tag, true),
            None => (tag, false),
        };
        let end = tag.bytes().position(|b| b.is_ascii_whitespace()).unwrap_or(tag.len());
        let (qualified, attributes) = tag.split_at(end);
        if qualified.is_empty() {
            return None; // a stray `<`
        }
        let (prefix, name) = qualified.split_once(':').unwrap_or(("", qualified));
        let bindings = self.bindings.len();
        if attributes.contains("xmlns") {
            self.bind(attributes);
        }
        let ns = self.resolve(prefix);
        let hidden = ns == Ns::Compatibility && matches!(name, "AlternateContent" | "Choice" | "Fallback");
        let start = Start { ns, name, prefix, rel_prefix: self.rel_prefix, attributes };
        let taken = match name {
            "Choice" if hidden => self.take_branch(start.attr("Requires").as_deref()),
            "Fallback" if hidden => self.take_branch(None),
            _ => self.open.len() < MAX_DEPTH,
        };
        self.close_next = empty;
        self.visible += usize::from(!hidden);
        self.open.push(Open { qualified, name, ns, bindings, hidden, chosen: false });
        if !taken {
            if !std::mem::take(&mut self.close_next) {
                self.skip_raw();
            }
            self.pop();
            return None;
        }
        (!hidden).then_some(start)
    }

    /// Whether to read this branch of the `mc:AlternateContent` that is open;
    /// `None` is the fallback.
    fn take_branch(&mut self, requires: Option<&str>) -> bool {
        let known = requires.is_none_or(|prefixes| {
            prefixes.split_ascii_whitespace().all(|prefix| self.understood.contains(&self.resolve(prefix)))
        });
        match self.open.last_mut() {
            Some(open) if open.hidden && open.name == "AlternateContent" => {
                known && !std::mem::replace(&mut open.chosen, true)
            }
            _ => known,
        }
    }

    fn bind(&mut self, attributes: &'a str) {
        let mut attributes = Attrs { rest: attributes };
        while let Some(attr) = attributes.raw_next() {
            let prefix = match (attr.prefix, attr.name) {
                ("xmlns", prefix) => prefix,
                ("", "xmlns") => "",
                _ => continue,
            };
            let ns = Ns::of(&attr.value());
            if ns == Ns::Relationships {
                self.rel_prefix = prefix;
            }
            self.bindings.push((prefix, ns));
        }
    }

    fn resolve(&self, prefix: &str) -> Ns {
        let bound = self.bindings.iter().rev().find(|(bound, _)| *bound == prefix);
        // Parts cut from a larger document lack the declarations.
        bound.map_or_else(|| Ns::usual(prefix), |(_, ns)| *ns)
    }

    /// Close the innermost element. The event, unless callers do not see it.
    fn pop(&mut self) -> Option<Event<'a>> {
        let open = self.open.pop()?;
        self.bindings.truncate(open.bindings);
        if open.hidden {
            return None;
        }
        self.visible -= 1;
        Some(Event::End { ns: open.ns, name: open.name })
    }

    /// Move behind the end tag of the innermost element, whose start tag was
    /// read, without looking at what is inside.
    fn skip_raw(&mut self) {
        let mut level = 1usize;
        while level > 0 {
            let rest = &self.text[self.at..];
            let Some(tag) = memchr::memchr(b'<', rest.as_bytes()) else {
                self.at = self.text.len();
                self.cut_off = true;
                return;
            };
            let rest = &rest[tag..];
            let bytes = rest.as_bytes();
            let length = match bytes.get(1) {
                Some(b'/') => {
                    level -= 1;
                    memchr::memchr(b'>', bytes).map(|i| i + 1)
                }
                Some(b'!') if rest.starts_with("<![CDATA[") => memchr::memmem::find(bytes, b"]]>").map(|i| i + 3),
                Some(b'!') => Some(declaration_length(rest)),
                Some(b'?') => memchr::memmem::find(bytes, b"?>").map(|i| i + 2),
                _ => {
                    let length = tag_length(bytes);
                    let opens = length.is_some_and(|n| n > 2 && bytes[n - 2] != b'/');
                    level += usize::from(opens);
                    length
                }
            };
            self.at += tag + length.unwrap_or(rest.len());
        }
    }
}

/// Length of a tag with its brackets; `>` may stand in a quoted value.
fn tag_length(bytes: &[u8]) -> Option<usize> {
    let mut from = 0;
    loop {
        let at = from + memchr::memchr3(b'>', b'"', b'\'', bytes.get(from..)?)?;
        if bytes[at] == b'>' {
            return Some(at + 1);
        }
        from = at + 2 + memchr::memchr(bytes[at], bytes.get(at + 1..)?)?;
    }
}

/// Length of a comment or a document type with everything in it.
fn declaration_length(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    if rest.starts_with("<!--") {
        return memchr::memmem::find(&bytes[4..], b"-->").map_or(bytes.len(), |i| i + 7);
    }
    let mut brackets = 0usize;
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'[' => brackets += 1,
            b']' => brackets = brackets.saturating_sub(1),
            b'>' if brackets == 0 => return i + 1,
            _ => {}
        }
    }
    bytes.len()
}

/// The text of an XML part: UTF-8, UTF-16 with or without a byte order mark,
/// or one of the Western 8-bit encodings if the file names one.
pub fn decode(bytes: Cow<'_, [u8]>) -> Cow<'_, str> {
    let utf16 = |bytes: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = bytes.chunks_exact(2).map(|pair| unit([pair[0], pair[1]]));
        char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect::<String>()
    };
    match *bytes {
        [0xFF, 0xFE, ..] => return Cow::Owned(utf16(&bytes[2..], u16::from_le_bytes)),
        [0xFE, 0xFF, ..] => return Cow::Owned(utf16(&bytes[2..], u16::from_be_bytes)),
        [b'<', 0, ..] => return Cow::Owned(utf16(&bytes, u16::from_le_bytes)),
        [0, b'<', ..] => return Cow::Owned(utf16(&bytes, u16::from_be_bytes)),
        // The same mark of UTF-8. What counts places in the text must not meet it.
        [0xEF, 0xBB, 0xBF, ..] => {
            return decode(match bytes {
                Cow::Borrowed(bytes) => Cow::Borrowed(&bytes[3..]),
                Cow::Owned(bytes) => Cow::Owned(bytes[3..].to_vec()),
            })
        }
        _ => {}
    }
    let bytes = match bytes {
        Cow::Borrowed(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => return Cow::Borrowed(text),
            Err(_) => Cow::Borrowed(bytes),
        },
        Cow::Owned(bytes) => match String::from_utf8(bytes) {
            Ok(text) => return Cow::Owned(text),
            Err(error) => Cow::Owned(error.into_bytes()),
        },
    };
    let head = bytes[..bytes.len().min(200)].to_ascii_lowercase();
    let names = |name: &[u8]| memchr::memmem::find(&head, name).is_some();
    if names(b"8859-1") || names(b"windows-1252") {
        return Cow::Owned(bytes.iter().map(|b| western(*b)).collect());
    }
    Cow::Owned(String::from_utf8_lossy(&bytes).into_owned())
}

/// A character of Windows-1252, which Latin-1 is a part of.
pub fn western(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

#[cfg(test)]
mod tests;
