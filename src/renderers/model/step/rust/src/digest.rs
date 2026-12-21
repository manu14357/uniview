//! A piece of a STEP file in a compact form. The text of a large file does not
//! fit into the memory of the engine: at most 2 GB in one block, and 4 GB in
//! all. So the file comes in pieces that begin and end anywhere, each of which
//! can be made compact in another worker, at the same time as the others.
//!
//! Points and directions, which are most of a file, become three numbers each.
//! Of other entities the text stays, without spaces and without its type.

use crate::file::{number, schema_name, skip_space, skip_text, whole, word};
use crate::kind::{Kind, Names, KINDS};

/// Bytes at the end of a digest: the lengths of its sections and more.
const FOOT: usize = 36;
/// Set beside the kind of an entity that is three numbers.
const PACKED: u8 = 0x80;

/// All that [`schema_name`] gives.
const SCHEMAS: [&str; 4] = ["", "AP203", "AP214", "AP242"];

fn put(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn get(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

/// The first place after a `;` where an entity begins, as far as can be told
/// without what is before. It could still be in a text or in a comment.
fn first_entity(bytes: &[u8]) -> Option<usize> {
    let mut from = 0;
    loop {
        from += bytes[from..].iter().position(|b| *b == b';')? + 1;
        let start = from + bytes[from..].iter().position(|b| *b > b' ')?;
        if bytes[start] == b'#' {
            let (_, end) = whole(bytes, start + 1);
            let equals = end + bytes[end..].iter().position(|b| *b > b' ')?;
            if end > start + 1 && bytes[equals] == b'=' {
                return Some(start);
            }
        }
    }
}

/// The three numbers of a point or a direction, `('',(1.,2.,3.));`, and the
/// place after it. `None` for anything unusual.
fn triple(bytes: &[u8], at: usize) -> Option<([f64; 3], usize)> {
    let next = |at: usize| Some(at + bytes.get(at..)?.iter().position(|b| *b > b' ')?);
    let past = |at: usize, wanted: u8| next(at).filter(|at| bytes[*at] == wanted).map(|at| at + 1);
    let mut at = past(at, b'(')?;
    let text = next(at)?;
    at = match bytes[text] {
        b'\'' => skip_text(bytes, text),
        b'$' => text + 1,
        _ => return None,
    };
    at = past(past(at, b',')?, b'(')?;
    let mut numbers = [0.0; 3];
    for i in 0..3 {
        at = next(at)?;
        if !matches!(bytes[at], b'0'..=b'9' | b'-' | b'+' | b'.') {
            return None;
        }
        let (value, end) = number(bytes, at);
        numbers[i] = value?;
        at = next(end)?;
        match bytes[at] {
            b',' if i < 2 => at += 1,
            b')' => return Some((numbers, past(past(at + 1, b')')?, b';')?)),
            _ => return None,
        }
    }
    None
}

/// Copies a statement up to its `;` without spaces and comments. The place
/// after it, or `None` if it does not end here.
fn tighten(bytes: &[u8], mut at: usize, out: &mut Vec<u8>) -> Option<usize> {
    loop {
        let rest = &bytes[at..];
        let plain = rest.iter().position(|b| *b <= b' ' || matches!(b, b'\'' | b';' | b'/'))?;
        out.extend_from_slice(&rest[..plain]);
        at += plain;
        match bytes[at] {
            b';' => {
                out.push(b';');
                return Some(at + 1);
            }
            b'\'' => {
                let end = at + 2 + bytes[at + 1..].iter().position(|b| *b == b'\'')?;
                out.extend_from_slice(&bytes[at..end]);
                at = end;
            }
            b'/' if bytes.get(at + 1)? == &b'*' => at += 4 + bytes[at + 2..].windows(2).position(|w| w == b"*/")?,
            b'/' => {
                out.push(b'/');
                at += 1;
            }
            _ => at += 1,
        }
    }
}

/// The compact form of a piece. With `is_start`, a statement begins with its
/// first byte, or spaces before one.
pub fn digest(bytes: &[u8], names: &Names, is_start: bool) -> Vec<u8> {
    let start = if is_start { Some(0) } else { first_entity(bytes) };
    let before = start.unwrap_or(bytes.len());
    let mut text = Vec::with_capacity(bytes.len() / 2);
    let mut points = Vec::with_capacity(bytes.len() / 4);
    let mut heads = Vec::with_capacity(bytes.len() / 16);
    let (mut count, mut highest, mut last, mut schema) = (0u32, 0u64, 0u64, 0);
    let mut unused = Vec::new();
    // Up to here all statements are complete.
    let mut done = before;
    while start.is_some() {
        let at = skip_space(bytes, done);
        let Some(first) = bytes.get(at) else { break };
        let (id, end) = whole(bytes, at + usize::from(*first == b'#'));
        let equals = skip_space(bytes, end);
        if *first != b'#' || bytes.get(equals).is_some_and(|b| *b != b'=') {
            unused.clear();
            let Some(end) = tighten(bytes, at, &mut unused) else { break };
            if word(bytes, at).eq_ignore_ascii_case(b"FILE_SCHEMA") {
                let name = schema_name(&unused);
                schema = SCHEMAS.iter().position(|s| *s == name).unwrap_or(0) as u8;
            }
            done = end;
            continue;
        }
        let from = skip_space(bytes, (equals + 1).min(bytes.len()));
        let name = word(bytes, from);
        let kind = if name.is_empty() { Kind::Complex } else { names.find(name) };
        let from = from + name.len();
        let numbers = matches!(name, b"CARTESIAN_POINT" | b"DIRECTION" | b"CRTPNT" | b"DRCTN").then(|| triple(bytes, from)).flatten();
        let length = text.len();
        let end = match numbers {
            Some((_, end)) => end,
            None => match tighten(bytes, from, &mut text) {
                Some(end) => end,
                None => {
                    text.truncate(length);
                    break;
                }
            },
        };
        heads.push(kind as u8 | if numbers.is_some() { PACKED } else { 0 });
        // Mostly one more than the last, so that this takes one byte.
        let step = id.wrapping_sub(last) as i64;
        put(&mut heads, (step << 1 ^ step >> 63) as u64);
        match numbers {
            Some((numbers, _)) => numbers.iter().for_each(|n| points.extend_from_slice(&n.to_le_bytes())),
            None => put(&mut heads, (text.len() - length) as u64),
        }
        (count, highest, last, done) = (count + 1, highest.max(id), id, end);
    }
    let sections = [&points, &heads, &bytes[..before], &bytes[done..]];
    let lengths = [text.len(), points.len(), heads.len(), before, bytes.len() - done];
    let mut out = text;
    out.reserve_exact(lengths[1..].iter().sum::<usize>() + FOOT);
    sections.iter().for_each(|section| out.extend_from_slice(section));
    lengths.iter().for_each(|length| out.extend_from_slice(&(*length as u32).to_le_bytes()));
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&highest.to_le_bytes());
    out.extend_from_slice(&[schema, u8::from(start.is_some()), 0, 0]);
    out
}

/// A digest that is read again. Its sections follow one another in `bytes`.
pub struct Digest {
    pub bytes: Vec<u8>,
    /// Lengths of the texts and of the numbers of the packed entities.
    text: usize,
    points: usize,
    heads: usize,
    /// What comes before the first entity that begins here, as far as can be told.
    before: usize,
    /// What begins here and ends in a later piece.
    after: usize,
    pub count: usize,
    /// The highest name of an entity.
    pub highest: u64,
    pub schema: &'static str,
    /// Some statement begins here.
    is_bounded: bool,
}

impl Digest {
    pub fn read(bytes: Vec<u8>) -> Option<Self> {
        let foot = &bytes[bytes.len().checked_sub(FOOT)?..];
        let number = |i: usize| u32::from_le_bytes([foot[4 * i], foot[4 * i + 1], foot[4 * i + 2], foot[4 * i + 3]]) as usize;
        let [text, points, heads, before, after, count] = [0, 1, 2, 3, 4, 5].map(number);
        let highest = number(6) as u64 | (number(7) as u64) << 32;
        let schema = *SCHEMAS.get(usize::from(foot[32]))?;
        let is_bounded = foot[33] != 0;
        let sum = [text, points, heads, before, after, FOOT].iter().map(|n| *n as u64).sum::<u64>();
        (sum == bytes.len() as u64 && count <= heads / 2).then_some(Self { bytes, text, points, heads, before, after, count, highest, schema, is_bounded })
    }

    /// Calls `each` with the name, place and kind of every entity, and whether
    /// it is three numbers. `None` if this is no digest.
    pub fn entities(&self, mut each: impl FnMut(u64, u32, Kind, bool)) -> Option<()> {
        let start = self.text + self.points;
        let heads = &self.bytes[start..start + self.heads];
        let (mut at, mut id) = (0, 0u64);
        let (mut text, mut point) = (0, self.text);
        for _ in 0..self.count {
            let kind = *heads.get(at)?;
            at += 1;
            let step = get(heads, &mut at)?;
            id = id.wrapping_add(step >> 1 ^ (step & 1).wrapping_neg());
            let is_packed = kind & PACKED != 0;
            let place = if is_packed { &mut point } else { &mut text };
            each(id, *place as u32, *KINDS.get(usize::from(kind & !PACKED))?, is_packed);
            *place += if is_packed { 24 } else { get(heads, &mut at)? as usize };
        }
        (text == self.text && point == start).then_some(())
    }

    /// Gives back the memory of all but the entities.
    pub fn shrink(&mut self) {
        self.shrink_to(self.text + self.points);
    }

    fn shrink_to(&mut self, length: usize) {
        self.bytes.truncate(length);
        self.bytes.shrink_to_fit();
    }
}

/// Makes the pieces of a file compact one after the other. That is slower than
/// each for itself, but cannot mistake a text for an entity.
pub struct Chain {
    names: Names,
    /// What the pieces so far left open.
    open: Vec<u8>,
    done: Vec<Digest>,
}

impl Chain {
    pub fn new() -> Self {
        Self { names: Names::new(), open: Vec::new(), done: Vec::new() }
    }

    pub fn add(&mut self, piece: &[u8]) -> Option<()> {
        self.open.extend_from_slice(piece);
        let mut digest = Digest::read(digest(&self.open, &self.names, true))?;
        let end = digest.bytes.len() - FOOT;
        self.open = digest.bytes[end - digest.after..end].to_vec();
        digest.shrink_to(digest.text + digest.points + digest.heads);
        self.done.push(digest);
        Some(())
    }

    pub fn finish(mut self) -> Option<Vec<Digest>> {
        self.add(b";")?;
        Some(self.done)
    }
}

/// The pieces of a file in their order. Entities that begin in one piece and
/// end in another come between them. `None` if a piece did not begin where it
/// seemed to, which is where a text or a comment looks like an entity.
pub fn join(pieces: Vec<Vec<u8>>) -> Option<Vec<Digest>> {
    let names = &Names::new();
    let mut joined = Vec::with_capacity(pieces.len() * 2);
    let mut open: Vec<u8> = Vec::new();
    let is_whole = |digest: &Digest| digest.bytes[digest.bytes.len() - FOOT - digest.after..][..digest.after].iter().all(|b| *b <= b' ');
    for piece in pieces {
        let piece = Digest::read(piece)?;
        let start = piece.text + piece.points + piece.heads;
        let (before, after) = piece.bytes[start..start + piece.before + piece.after].split_at(piece.before);
        open.extend_from_slice(before);
        if !piece.is_bounded {
            continue;
        }
        if !open.is_empty() {
            let between = Digest::read(digest(&open, names, true))?;
            if !is_whole(&between) {
                return None;
            }
            joined.push(between);
        }
        open = after.to_vec();
        joined.push(piece);
    }
    // The end of the file ends the last entity too.
    open.push(b';');
    joined.push(Digest::read(digest(&open, names, true))?);
    Some(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::File;

    const TEXT: &str = "ISO-10303-21;\r\nHEADER; /* ; #1=A(); */ FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));ENDSEC;DATA;\r\n\
        #10 = CIRCLE ( 'a;b''#1 c', #20 , 2.5 ) ;#20=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n\
        #7=OTHER($,(1.,(2,3.)),/* no; */LENGTH_MEASURE(4.5),.T.,(#10,#20,#99),'x');\n#30=CARTESIAN_POINT('p',(1.,-2.5E1,3.));\n\
        #31 = DIRECTION ( '', ( 0., 1. ) ) ;#32=CARTESIAN_POINT('',(1.,$,3.));#33=CARTESIAN_POINT('',());#5=PLANE('',#30);\nENDSEC;\n\
        DATA;\n#40=A/B('',4);#4000000000000=CARTESIAN_POINT('',(4.,5.,6.));#41=LINE('\n',#30,#31)";

    /// The file in pieces of `size`, each after the other.
    fn in_pieces(text: &str, size: usize) -> Option<File<'static>> {
        let names = Names::new();
        let pieces = text.as_bytes().chunks(size).enumerate().map(|(i, piece)| digest(piece, &names, i == 0)).collect();
        File::from_digests(join(pieces)?)
    }

    /// The same, one after the other.
    fn in_a_chain(text: &str, size: usize) -> File<'static> {
        let mut chain = Chain::new();
        text.as_bytes().chunks(size).for_each(|piece| chain.add(piece).unwrap());
        File::from_digests(chain.finish().unwrap()).unwrap()
    }

    /// Everything a file says.
    fn all(file: &File) -> Vec<String> {
        file.all()
            .map(|(entity, kind)| {
                let mut args = file.args(entity);
                let mut said = format!("{kind:?} {:?} {:?}", file.triple(entity), file.first_kind(entity));
                if file.triple(entity).is_none() {
                    let mut numbers = Vec::new();
                    let mut more = args;
                    more.numbers(&mut numbers);
                    more.skip_many(1).numbers(&mut numbers);
                    said += &format!("{:?} {:?} {numbers:?} {}", args.text(), args.list(), args.is_done());
                    file.parts(entity).for_each(|(kind, mut args)| said += &format!("{kind:?} {:?}", args.word()));
                }
                said
            })
            .collect()
    }

    #[test]
    fn pieces_of_every_size() {
        let whole = File::new(TEXT.as_bytes()).unwrap();
        assert_eq!((whole.count(), whole.schema), (11, "AP214"));
        let mut again = 0;
        for size in 1..TEXT.len() + 5 {
            // Where a comment looks like the start of an entity, the file has to be read again.
            assert_eq!(all(&in_a_chain(TEXT, size)), all(&whole), "{size}");
            let Some(file) = in_pieces(TEXT, size) else {
                again += 1;
                continue;
            };
            assert_eq!(file.schema, "AP214", "{size}");
            assert_eq!(all(&file), all(&whole), "{size}");
        }
        assert!(again < 20, "{again}");
        assert!(in_pieces(&TEXT.replace("#1=A(); */", "*/"), 40).is_some());
    }

    #[test]
    fn a_text_that_looks_like_an_entity() {
        let text = "ISO-10303-21;DATA;#1=PRODUCT('                    ;#2=PRODUCT(','b');#3=PRODUCT('c','d');";
        let at = text.find("     ").unwrap() + 3;
        assert!(in_pieces(text, at).is_none());
        assert_eq!(in_pieces(text, text.len()).unwrap().count(), 2);
    }

    #[test]
    fn broken_digests() {
        let names = Names::new();
        let good = digest(TEXT.as_bytes(), &names, true);
        for at in 0..good.len() {
            for change in [1, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[at] ^= change;
                if let Some(file) = join(vec![bad]).and_then(File::from_digests) {
                    all(&file);
                }
            }
            assert!(join(vec![good[..at].to_vec()]).is_none());
        }
    }
}
