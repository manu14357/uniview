//! The text form (`.usda`). Values are skipped at first and only read when
//! somebody asks for them.

use std::borrow::Cow;

use crate::error::ReadError;
use crate::layer::{Field, Layer, ListOp, Numbers, Prim, Property, Raw, Real, Reference, Span, Tree};

/// Prims inside prims, more than any real file has.
const DEEPEST: usize = 256;

struct Parser<'a> {
    data: &'a [u8],
    at: usize,
    tree: Tree,
}

/// Stops the parser; the message names the line.
struct Stop;

type Parsed<T> = Result<T, Stop>;

pub fn read(data: &[u8]) -> Result<Layer<'_>, ReadError> {
    let mut parser = Parser { data, at: 0, tree: Tree::default() };
    if u32::try_from(data.len()).is_err() {
        return Err(ReadError("This USD file is too large.".into()));
    }
    if parser.layer().is_err() {
        let end = parser.at.min(data.len());
        let line = data[..end].iter().filter(|b| **b == b'\n').count() + 1;
        return Err(if data[end..].iter().all(u8::is_ascii_whitespace) {
            ReadError("This USD file is incomplete: it ends before its data does.".into())
        } else {
            ReadError::damaged(format_args!("line {line} cannot be read"))
        });
    }
    Ok(Layer::new(Cow::Borrowed(data), parser.tree, None))
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'.' | b'-' | b'+' | b'|' | b'!') || byte >= 0x80
}

impl<'a> Parser<'a> {
    fn peek(&self) -> u8 {
        self.data.get(self.at).copied().unwrap_or(0)
    }

    /// Skips spaces and comments, and with `lines` also line ends.
    fn space(&mut self, lines: bool) {
        self.at = skip_space(self.data, self.at, lines);
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.space(true);
        let found = self.peek() == byte;
        self.at += usize::from(found);
        found
    }

    fn need(&mut self, byte: u8) -> Parsed<()> {
        if self.eat(byte) { Ok(()) } else { Err(Stop) }
    }

    fn word(&mut self) -> &'a [u8] {
        self.space(true);
        let start = self.at;
        while is_word(self.peek()) {
            self.at += 1;
        }
        &self.data[start..self.at]
    }

    fn name(&mut self) -> Parsed<Span> {
        self.space(true);
        let start = self.at;
        self.at = skip_item(self.data, start).ok_or(Stop)?;
        let text = strip(&self.data[start..self.at]).ok_or(Stop)?;
        let start = text.as_ptr() as usize - self.data.as_ptr() as usize;
        Ok(Span::new(start, start + text.len()))
    }

    /// One value: a number, a string, or everything between two brackets.
    fn value(&mut self) -> Parsed<Raw> {
        self.space(true);
        let start = self.at;
        self.at = skip_item(self.data, start).ok_or(Stop)?;
        Ok(Raw::span(start, self.at))
    }

    fn state(&mut self, field: Field, value: Raw) {
        self.tree.fields.push((field, value));
    }

    /// What stands in round brackets behind a prim, property or at the top.
    fn metadata(&mut self) -> Parsed<()> {
        if !self.eat(b'(') {
            return Ok(());
        }
        loop {
            while self.eat(b';') || self.eat(b',') {}
            if self.eat(b')') {
                return Ok(());
            }
            if matches!(self.peek(), b'"' | b'\'') {
                self.value()?; // a comment in quotes
                continue;
            }
            let start = self.at;
            let mut name = self.word();
            if matches!(name, b"add" | b"append" | b"prepend" | b"delete" | b"reorder") {
                name = self.word();
            }
            if name.is_empty() {
                return Err(Stop);
            }
            if !self.eat(b'=') {
                continue; // such as `permission` without a value
            }
            self.space(true);
            if self.peek() == b')' {
                continue; // such as `symmetryFunction =`, which has none
            }
            let mut value = self.value()?;
            // A reference has a file, a path and notes one after another.
            loop {
                self.space(false);
                if !matches!(self.peek(), b'<' | b'(') {
                    break;
                }
                self.value()?;
                value = Raw::span((value.0 >> 32) as usize, self.at);
            }
            if let Some(field) = Field::named(name) {
                let list = matches!(field, Field::References | Field::Payload | Field::Inherits | Field::Specializes | Field::InactiveIds);
                self.state(field, if list { Raw::span(start, self.at) } else { value });
            }
        }
    }

    fn layer(&mut self) -> Parsed<()> {
        self.tree.prims.push(Prim::default());
        while !matches!(self.peek(), b'\n' | b'\r' | 0) {
            self.at += 1; // the line with the version
        }
        self.metadata()?;
        self.tree.prims[0].fields = 0..self.tree.fields.len() as u32;
        let mut children = Vec::new();
        loop {
            self.space(true);
            if self.at >= self.data.len() {
                break;
            }
            let start = self.at;
            match self.word() {
                b"def" | b"over" | b"class" => children.push(self.prim(0, start, 0)?),
                b"reorder" => self.reorder()?,
                b"__END__" => break, // whatever follows is not read
                _ => {
                    self.at = start;
                    return Err(Stop);
                }
            }
        }
        self.adopt(0, children);
        Ok(())
    }

    fn adopt(&mut self, prim: u32, children: Vec<u32>) {
        let start = self.tree.children.len() as u32;
        self.tree.children.extend(children);
        self.tree.prims[prim as usize].children = start..self.tree.children.len() as u32;
    }

    fn reorder(&mut self) -> Parsed<()> {
        self.word();
        self.need(b'=')?;
        self.value().map(drop)
    }

    /// A prim from behind its first word, which started at `start`.
    fn prim(&mut self, parent: u32, start: usize, depth: usize) -> Parsed<u32> {
        let prim = self.tree.prims.len() as u32;
        self.tree.prims.push(Prim { parent, ..Prim::default() });
        let first = self.tree.fields.len() as u32;
        self.state(Field::Specifier, Raw::span(start, self.at));
        self.space(true);
        let start = self.at;
        if !self.word().is_empty() {
            self.state(Field::TypeName, Raw::span(start, self.at));
        }
        self.space(true);
        self.tree.prims[prim as usize].name = self.name()?;
        self.metadata()?;
        self.tree.prims[prim as usize].fields = first..self.tree.fields.len() as u32;
        self.body(prim, depth)?;
        Ok(prim)
    }

    fn body(&mut self, prim: u32, depth: usize) -> Parsed<()> {
        if depth > DEEPEST {
            return Err(Stop);
        }
        self.need(b'{')?;
        let mut children = Vec::new();
        let mut properties = Vec::new();
        loop {
            while self.eat(b';') {}
            if self.eat(b'}') {
                break;
            }
            let start = self.at;
            match self.word() {
                b"def" | b"over" | b"class" => children.push(self.prim(prim, start, depth + 1)?),
                b"variantSet" => self.variants(prim, depth, &mut children)?,
                b"reorder" if self.is_order() => self.reorder()?,
                _ => {
                    self.at = start;
                    properties.push(self.property()?);
                }
            }
        }
        self.adopt(prim, children);
        let start = self.tree.properties.len() as u32;
        self.tree.properties.extend(properties);
        self.tree.prims[prim as usize].properties = start..self.tree.properties.len() as u32;
        Ok(())
    }

    /// Whether `reorder` is about the order of prims or properties, and not
    /// part of a property.
    fn is_order(&mut self) -> bool {
        let start = self.at;
        let word = self.word();
        self.at = start;
        matches!(word, b"nameChildren" | b"properties" | b"rootPrims")
    }

    fn variants(&mut self, prim: u32, depth: usize, children: &mut Vec<u32>) -> Parsed<()> {
        let set = self.name()?;
        self.need(b'=')?;
        self.need(b'{')?;
        while !self.eat(b'}') {
            let name = self.name()?;
            let variant = self.tree.prims.len() as u32;
            let first = self.tree.fields.len() as u32;
            self.metadata()?;
            let fields = first..self.tree.fields.len() as u32;
            self.tree.prims.push(Prim { name, set: Some(set), parent: prim, fields, ..Prim::default() });
            children.push(variant);
            self.body(variant, depth + 1)?;
        }
        Ok(())
    }

    /// An attribute or relationship, or one thing said about it.
    fn property(&mut self) -> Parsed<Property> {
        let first = self.tree.fields.len() as u32;
        self.space(true);
        let start = self.at;
        let mut name = self.word();
        let mut relationship = false;
        while matches!(name, b"custom" | b"uniform" | b"varying" | b"config" | b"add" | b"append" | b"prepend" | b"delete" | b"reorder") {
            name = self.word();
        }
        if name == b"rel" {
            relationship = true;
        } else if name.is_empty() {
            return Err(Stop);
        } else if self.peek() == b'[' {
            self.need(b'[')?;
            self.need(b']')?;
        }
        self.space(true);
        let begin = self.at;
        let mut name = self.word();
        if name.is_empty() {
            return Err(Stop);
        }
        let mut field = if relationship { Field::Targets } else { Field::Default };
        for (end, other) in [(&b".timeSamples"[..], Some(Field::TimeSamples)), (b".connect", Some(Field::Connections)), (b".spline", None)] {
            if let (false, Some(short)) = (relationship, name.strip_suffix(end)) {
                name = short;
                match other {
                    Some(other) => field = other,
                    None => {
                        // Curves over time are not read.
                        self.need(b'=')?;
                        self.value()?;
                        return Ok(Property { name: Span::new(begin, begin + name.len()), fields: first..first });
                    }
                }
            }
        }
        if self.peek() == b'[' && name.ends_with(b".mapper") {
            // Old files say here how a connection changes values.
            self.value()?;
            self.need(b'=')?;
            self.value()?;
            self.notes()?;
            self.metadata()?;
            return Ok(Property { name: Span::new(begin, self.at), fields: first..first });
        }
        let name = Span::new(begin, begin + name.len());
        self.space(false);
        if self.eat(b'=') {
            let value = self.value()?;
            self.notes()?;
            let list = matches!(field, Field::Targets | Field::Connections);
            self.state(field, if list { Raw::span(start, self.at) } else { value });
        }
        self.metadata()?;
        Ok(Property { name, fields: first..self.tree.fields.len() as u32 })
    }

    /// Values in curly brackets that old files have behind a path.
    fn notes(&mut self) -> Parsed<()> {
        self.space(false);
        if self.peek() == b'{' { self.value().map(drop) } else { Ok(()) }
    }
}

fn skip_space(data: &[u8], mut at: usize, lines: bool) -> usize {
    while let Some(byte) = data.get(at) {
        match byte {
            b' ' | b'\t' => at += 1,
            b'\n' | b'\r' if lines => at += 1,
            b'#' => at += data[at..].iter().position(|b| matches!(b, b'\n' | b'\r')).unwrap_or(data.len() - at),
            b'/' if data.get(at + 1) == Some(&b'*') => {
                at += 2 + data[at + 2..].windows(2).position(|w| w == b"*/").map_or(data.len() - at - 2, |p| p + 2);
            }
            b'/' if data.get(at + 1) == Some(&b'/') => {
                at += data[at..].iter().position(|b| matches!(b, b'\n' | b'\r')).unwrap_or(data.len() - at);
            }
            _ => break,
        }
    }
    at
}

/// The end of the string that starts at `at`, in any kind of quotes.
fn skip_quoted(data: &[u8], at: usize) -> Option<usize> {
    let quote = data[at];
    let triple = data.get(at..at + 3) == Some(&[quote; 3]);
    let mut at = at + if triple { 3 } else { 1 };
    loop {
        let byte = *data.get(at)?;
        if byte == b'\\' && quote != b'@' {
            at += 2;
        } else if byte == b'\\' && triple && data.get(at + 1..at + 4) == Some(b"@@@") {
            at += 4;
        } else if byte != quote {
            at += 1;
        } else if !triple {
            return Some(at + 1);
        } else if data.get(at..at + 3) == Some(&[quote; 3]) {
            // A quote more belongs to the text.
            return Some(at + 3 + data[at + 3..].iter().take_while(|b| **b == quote).count().min(2));
        } else {
            at += 1;
        }
    }
}

/// The bytes that brackets, strings, file names and comments start or end with.
const MARKS: [bool; 256] = {
    let mut marks = [false; 256];
    let list = b"()[]{}\"'@#";
    let mut i = 0;
    while i < list.len() {
        marks[list[i] as usize] = true;
        i += 1;
    }
    marks
};

/// The end of an array of numbers that starts at `at`: the first bracket that
/// closes one. `None` if there is something else in it.
fn skip_numbers(data: &[u8], at: usize) -> Option<usize> {
    const PLAIN: [bool; 256] = {
        let mut plain = [false; 256];
        let list = b"0123456789.,-+()eE \n\r\tinfa";
        let mut i = 0;
        while i < list.len() {
            plain[list[i] as usize] = true;
            i += 1;
        }
        plain
    };
    let end = at + 1 + data[at + 1..].iter().position(|b| !PLAIN[usize::from(*b)])?;
    (data[end] == b']').then_some(end + 1)
}

/// The end of the value that starts at `at`.
fn skip_item(data: &[u8], at: usize) -> Option<usize> {
    if data.get(at) == Some(&b'[') {
        if let Some(end) = skip_numbers(data, at) {
            return Some(end);
        }
    }
    match *data.get(at)? {
        b'"' | b'\'' | b'@' => skip_quoted(data, at),
        b'<' => Some(at + 1 + data[at..].iter().position(|b| *b == b'>')?),
        b'(' | b'[' | b'{' => {
            let mut depth = 0usize;
            let mut at = at;
            loop {
                // Most of a large file are numbers in between.
                at += data[at..].iter().position(|b| MARKS[usize::from(*b)])?;
                match data[at] {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(at + 1);
                        }
                    }
                    b'#' => {
                        at = skip_space(data, at, false);
                        continue;
                    }
                    _ => {
                        at = skip_quoted(data, at)?;
                        continue;
                    }
                }
                at += 1;
            }
        }
        byte if is_word(byte) => {
            let end = at + data[at..].iter().position(|b| !is_word(*b)).unwrap_or(data.len() - at);
            // A change to an array of a weaker layer.
            let next = skip_space(data, end, true);
            if &data[at..end] == b"edit" && data.get(next) == Some(&b'[') { skip_item(data, next) } else { Some(end) }
        }
        _ => None,
    }
}

/// A value without its quotes.
fn strip(text: &[u8]) -> Option<&[u8]> {
    let quote = match text.first()? {
        b'<' => return text.get(1..text.len() - 1),
        quote @ (b'"' | b'\'' | b'@') => *quote,
        _ => return Some(text),
    };
    let width = if text.len() >= 6 && text.starts_with(&[quote; 3]) { 3 } else { 1 };
    text.get(width..text.len().checked_sub(width)?)
}

fn cut(names: &[u8], raw: Raw) -> &[u8] {
    let start = (raw.0 >> 32) as usize;
    names.get(start..start + (raw.0 as u32) as usize).unwrap_or_default()
}

fn unquoted(text: &[u8]) -> Option<Cow<'_, str>> {
    let inside = strip(text)?;
    let text_in = String::from_utf8_lossy(inside);
    if !matches!(text[0], b'"' | b'\'') || !inside.contains(&b'\\') {
        return Some(text_in);
    }
    let mut out = String::with_capacity(inside.len());
    let mut rest = text_in.chars();
    while let Some(c) = rest.next() {
        out.push(if c == '\\' {
            match rest.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            }
        } else {
            c
        });
    }
    Some(Cow::Owned(out))
}

pub fn word(names: &[u8], raw: Raw) -> Option<Cow<'_, str>> {
    unquoted(cut(names, raw))
}

/// The entries of a list, which may also be a single one without brackets.
struct Items<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Items<'a> {
    fn new(text: &'a [u8]) -> Self {
        match text.first() {
            Some(b'[' | b'{') => Self { data: &text[..text.len() - 1], at: 1 },
            _ => Self { data: text, at: 0 },
        }
    }
}

impl<'a> Iterator for Items<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        loop {
            self.at = skip_space(self.data, self.at, true);
            match self.data.get(self.at)? {
                b',' | b';' | b'=' | b':' => self.at += 1,
                _ => break,
            }
        }
        let start = self.at;
        self.at = skip_item(self.data, start)?;
        Some(&self.data[start..self.at])
    }
}

pub fn words(names: &[u8], raw: Raw) -> Option<Vec<Cow<'_, str>>> {
    // Layers may have an offset in time behind their name.
    Items::new(cut(names, raw)).filter(|item| item[0] != b'(').map(unquoted).collect()
}

pub fn truth(names: &[u8], raw: Raw) -> Option<bool> {
    match cut(names, raw) {
        b"true" | b"True" | b"1" | b"yes" => Some(true),
        b"false" | b"False" | b"0" | b"no" => Some(false),
        _ => None,
    }
}

pub fn is_blocked(names: &[u8], raw: Raw) -> bool {
    matches!(cut(names, raw), b"None" | b"AnimationBlock")
}

/// Whether the value changes an array and is none itself.
pub fn is_edit(names: &[u8], raw: Raw) -> bool {
    cut(names, raw).starts_with(b"edit")
}

/// A number and what follows it.
fn number(text: &[u8]) -> Option<(f64, &[u8])> {
    const POWERS: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    let mut at = 0;
    let negative = text.first() == Some(&b'-');
    if matches!(text.first(), Some(b'-' | b'+')) {
        at += 1;
    }
    let (mut digits, mut exponent, mut count, mut point) = (0u64, 0i32, 0, false);
    while let Some(byte) = text.get(at) {
        match byte {
            b'0'..=b'9' => {
                digits = digits.wrapping_mul(10).wrapping_add(u64::from(byte - b'0'));
                count += usize::from(digits != 0);
                exponent -= i32::from(point);
            }
            b'.' if !point => point = true,
            _ => break,
        }
        at += 1;
    }
    let plain = at > usize::from(matches!(text.first(), Some(b'-' | b'+')));
    if plain && matches!(text.get(at), Some(b'e' | b'E')) {
        let mut end = at + 1;
        let down = text.get(end) == Some(&b'-');
        end += usize::from(matches!(text.get(end), Some(b'-' | b'+')));
        let mut value = 0i32;
        while let Some(digit) = text.get(end).filter(|b| b.is_ascii_digit()) {
            value = value.saturating_mul(10).saturating_add(i32::from(digit - b'0'));
            end += 1;
        }
        exponent = exponent.saturating_add(if down { -value } else { value });
        at = end;
    }
    // Up to here a product or quotient of two exact numbers is exact.
    if plain && count <= 19 && digits < 1 << 53 && exponent.unsigned_abs() < 23 {
        let power = POWERS[exponent.unsigned_abs() as usize];
        let value = if exponent < 0 { digits as f64 / power } else { digits as f64 * power };
        return Some((if negative { -value } else { value }, &text[at..]));
    }
    let end = text.iter().position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))).unwrap_or(text.len());
    Some((std::str::from_utf8(&text[..end]).ok()?.parse().ok()?, &text[end..]))
}

/// Calls `put` with every number in a value, whatever the brackets.
fn each_number(mut text: &[u8], mut put: impl FnMut(f64) -> Option<()>) -> Option<()> {
    while let Some(byte) = text.first() {
        match byte {
            b' ' | b',' | b'(' | b')' | b'[' | b']' | b'\n' | b'\r' | b'\t' => text = &text[1..],
            b'#' => text = &text[skip_space(text, 0, false)..],
            _ => {
                let (value, rest) = number(text)?;
                put(value)?;
                text = rest;
            }
        }
    }
    Some(())
}

pub fn numbers(names: &[u8], raw: Raw) -> Option<Numbers> {
    let mut numbers = Numbers::default();
    let text = cut(names, raw);
    if let Some(truth) = truth(names, raw) {
        numbers.values[0] = f64::from(u8::from(truth));
        numbers.count = 1;
        return Some(numbers);
    }
    if text.first() == Some(&b'[') {
        return None;
    }
    each_number(text, |value| {
        *numbers.values.get_mut(numbers.count)? = value;
        numbers.count += 1;
        Some(())
    })?;
    (numbers.count > 0).then_some(numbers)
}

pub fn reals<T: Real, const N: usize>(names: &[u8], raw: Raw) -> Option<Vec<[T; N]>> {
    let text = cut(names, raw);
    let mut all = Vec::with_capacity(text.len() / (8 * N));
    let mut one = [T::default(); N];
    let mut k = 0;
    each_number(text, |value| {
        one[k] = T::from_f64(value);
        k += 1;
        if k == N {
            all.push(one);
            k = 0;
        }
        Some(())
    })?;
    (k == 0).then_some(all)
}

pub fn integers(names: &[u8], raw: Raw) -> Option<Vec<i32>> {
    let text = cut(names, raw);
    let mut all = Vec::with_capacity(text.len() / 4);
    each_number(text, |value| {
        all.push(value as i32);
        Some(())
    })?;
    Some(all)
}

/// The last sample before a time, or else the first of all, and the one after
/// it with its share at that time.
pub fn sample(names: &[u8], samples: Raw, time: f64) -> Option<(Raw, Option<(Raw, f64)>)> {
    let text = cut(names, samples);
    let start = (samples.0 >> 32) as usize;
    let mut items = Items::new(text);
    let mut best: Option<(f64, Raw)> = None;
    let mut next: Option<(f64, Raw)> = None;
    while let Some(key) = items.next() {
        let at = number(key)?.0;
        let value = items.next()?;
        let value = Raw::span(start + items.at - value.len(), start + items.at);
        if best.is_none_or(|(b, _)| if at <= time { b > time || at >= b } else { b > time && at < b }) {
            best = Some((at, value));
        }
        if at > time && next.is_none_or(|(n, _)| at < n) {
            next = Some((at, value));
        }
    }
    let (at, value) = best?;
    let next = next.filter(|_| at < time).map(|(after, next)| (next, (time - at) / (after - at)));
    Some((value, next))
}

/// A list of references, payloads or paths, with the words before it that say
/// how it changes the list of weaker layers.
pub fn references(names: &[u8], raw: Raw) -> ListOp<Reference> {
    let (change, value) = change(cut(names, raw));
    let mut list = Vec::new();
    let mut items = Items::new(value).peekable();
    while let Some(item) = items.next() {
        let mut reference = Reference::default();
        match item[0] {
            b'@' => {
                reference.file = unquoted(item).unwrap_or_default().into_owned();
                if let Some(path) = items.next_if(|next| next[0] == b'<') {
                    reference.prim = unquoted(path).unwrap_or_default().into_owned();
                }
            }
            b'<' => reference.prim = unquoted(item).unwrap_or_default().into_owned(),
            _ => continue, // an offset in time, or `None`
        }
        list.push(reference);
    }
    listed(change, list)
}

/// The first word of a statement about a list, and the list.
fn change(text: &[u8]) -> (&[u8], &[u8]) {
    let equals = text.iter().position(|b| *b == b'=').unwrap_or(0);
    let first = text[..equals].split(u8::is_ascii_whitespace).next().unwrap_or_default();
    (first, text[(equals + 1).min(text.len())..].trim_ascii_start())
}

fn listed<T: PartialEq>(change: &[u8], list: Vec<T>) -> ListOp<T> {
    match change {
        b"prepend" => ListOp { first: list, ..ListOp::default() },
        b"append" | b"add" => ListOp { last: list, ..ListOp::default() },
        b"delete" => ListOp { deleted: list, ..ListOp::default() },
        b"reorder" => ListOp::default(),
        _ => ListOp { explicit: true, first: list, ..ListOp::default() },
    }
}

pub fn numbered(names: &[u8], raw: Raw) -> ListOp<i32> {
    let (change, value) = change(cut(names, raw));
    listed(change, Items::new(value).filter_map(|item| Some(number(item)?.0 as i32)).collect())
}

pub fn selections(names: &[u8], raw: Raw) -> Vec<(String, String)> {
    let mut items = Items::new(cut(names, raw));
    let mut all = Vec::new();
    while let (Some(_kind), Some(set), Some(chosen)) = (items.next(), items.next(), items.next()) {
        all.push((unquoted(set).unwrap_or_default().into_owned(), unquoted(chosen).unwrap_or_default().into_owned()));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers() {
        for text in ["0", "-1.5", "+2", "1e3", ".25", "-3.125e-7", "123456789012345678901234", "0.1", "1.7976931348623157e308", "4.", "1E+2"] {
            let (value, rest) = number(format!("{text}, 7").as_bytes()).map(|(v, r)| (v, r.len())).unwrap();
            assert_eq!((value, rest), (text.parse().unwrap(), 3), "{text}");
        }
        assert!(number(b"nan").unwrap().0.is_nan() && number(b"-inf)").unwrap().0 == f64::NEG_INFINITY);
        assert!(number(b"x").is_none() && number(b"-").is_none());
    }

    #[test]
    fn skips_values() {
        for value in ["(1, (2, 3))", "[\"a]\", 'b', @c].usd@]", "\"\"\"a \"b\" ]\"\"\"", "</A/B.c>", "{ 0: [1], 2: None, }", "word", "@@@a@b@@@"] {
            assert_eq!(skip_item(format!("{value} x").as_bytes(), 0), Some(value.len()), "{value}");
        }
        assert!(skip_item(b"[1, 2", 0).is_none() && skip_item(b"\"abc", 0).is_none());
    }

    #[test]
    fn finds_the_sample_for_a_time() {
        let text = "{ 1: 10, 5: 50, 9: None }";
        let at = |time| cut(text.as_bytes(), sample(text.as_bytes(), Raw::span(0, text.len()), time).unwrap().0).to_vec();
        assert_eq!([at(f64::NEG_INFINITY), at(1.0), at(6.0), at(99.0)], [&b"10"[..], b"10", b"50", b"None"]);
        let next = |time| sample(text.as_bytes(), Raw::span(0, text.len()), time).unwrap().1.map(|(_, share)| share);
        assert_eq!([next(f64::NEG_INFINITY), next(1.0), next(2.0), next(99.0)], [None, None, Some(0.25), None]);
    }
}
