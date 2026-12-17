//! The outer layer of a Creo file: named sections, some of them compressed.

use std::borrow::Cow;

/// Larger sections than this are not from a real file.
const LARGEST: usize = 1 << 30;

struct Entry<'a> {
    name: &'a [u8],
    start: usize,
    length: usize,
    /// Length once expanded.
    full: usize,
}

pub struct Container<'a> {
    data: &'a [u8],
    entries: Vec<Entry<'a>>,
    pub is_assembly: bool,
}

impl<'a> Container<'a> {
    pub fn open(data: &'a [u8]) -> Option<Self> {
        let first_line = data.strip_prefix(b"#UGC:")?.split(|b| *b == b'\n').next()?;
        let is_assembly = first_line.get(1..)?.trim_ascii_start().starts_with(b"ASSEMBLY");
        let mut file = Self { data, entries: Vec::new(), is_assembly };
        let mut table = find(data, b"#UGC_TOC")?;
        let mut base = None;
        // Each table may name a next one, further down.
        while let Some((next, _)) = file.read_table(table, &mut base).filter(|(next, _)| *next > table) {
            table = next;
        }
        (!file.entries.is_empty()).then_some(file)
    }

    /// Name and number of the program that saved the file.
    pub fn version(&self) -> String {
        let name = self.header(b"\n#Creo").map(|rest| ("Creo", rest)).or_else(|| Some(("Pro/ENGINEER", self.header(b"\n#Pro/ENGINEER")?)));
        let Some((name, rest)) = name else { return "Creo".into() };
        let words = rest.split_whitespace().skip_while(|word| *word == "TM").take_while(|word| !word.starts_with('('));
        std::iter::once(name).chain(words).take(4).collect::<Vec<_>>().join(" ")
    }

    /// The name the model was made with, without ending.
    pub fn model_name(&self) -> Option<String> {
        // Three digits tell its length.
        let (_, name) = self.header(b"\n#- CMNM ")?.split_at_checked(3)?;
        let name = name.trim_end_matches(|c: char| c == '\\' || c.is_whitespace());
        let name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// The rest of the line in the header that begins like this.
    fn header(&self, start: &[u8]) -> Option<&'a str> {
        let header = &self.data[..self.data.len().min(8192)];
        let rest = &header[find(header, start)? + start.len()..];
        std::str::from_utf8(rest.split(|b| *b == b'\n').next()?).ok()
    }

    /// Reads the table at `at` and returns where the next one is.
    fn read_table(&mut self, at: usize, base: &mut Option<usize>) -> Option<(usize, usize)> {
        let data = self.data;
        let line = data.get(at..)?.strip_prefix(b"#UGC_TOC ")?.split(|b| *b == b'\n').next()?;
        let mut words = line.split(|b| *b == b' ');
        let number = |word: Option<&[u8]>| std::str::from_utf8(word?).ok()?.trim_end_matches('#').parse::<usize>().ok();
        let (_, rows, width) = (words.next()?, number(words.next())?, number(words.next())?);
        let table = data.get(at + b"#UGC_TOC ".len() + line.len() + 1..)?;
        let mut next = None;
        for row in table.chunks_exact(width.max(8)).take(rows) {
            let text = row.strip_suffix(b"\n").unwrap_or(row).trim_ascii_end();
            let end = text.iter().rposition(|b| *b != b'#').map_or(0, |last| last + 1);
            let mut words = text[..end].split(|b| *b == b' ');
            let name = words.next().unwrap_or_default();
            let mut hex = || usize::from_str_radix(std::str::from_utf8(words.next()?).ok()?, 16).ok();
            let (Some(offset), Some(length), full) = (hex(), hex(), hex()) else { continue };
            if base.is_none() {
                // Places are counted from a point that the first section tells.
                let start = find(data.get(at..)?, &[b"\n#", name, b"\n"].concat())? + at + 1;
                *base = Some(start.checked_sub(offset)?);
            }
            let start = (*base)?.checked_add(offset)?;
            if name == b"NEXT_TOC_ENTRY" {
                next = (length > 0).then_some((start, length));
            } else if start.checked_add(length)? <= data.len() {
                self.entries.push(Entry { name, start, length, full: full.unwrap_or(length) });
            }
        }
        next
    }

    /// What a section holds, or `None` if there is none or it is scrambled.
    pub fn section(&self, name: &str) -> Option<Cow<'a, [u8]>> {
        self.body(self.entries.iter().find(|entry| entry.name == name.as_bytes())?)
    }

    fn body(&self, entry: &Entry) -> Option<Cow<'a, [u8]>> {
        let body = self.data.get(entry.start..entry.start + entry.length)?.strip_prefix(b"#")?;
        let body = body.strip_prefix(entry.name)?.strip_prefix(b"\n")?;
        match body {
            [0x1f, 0x9d, flags, codes @ ..] => expand(codes, *flags, entry.full).map(Cow::Owned),
            _ => Some(Cow::Borrowed(body)),
        }
    }
}

/// Expands data packed by the Unix program `compress`.
fn expand(codes: &[u8], flags: u8, full: usize) -> Option<Vec<u8>> {
    let (widest, restarts) = (u32::from(flags & 31), flags & 0x80 != 0);
    if !(9..=16).contains(&widest) || full > LARGEST {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(full.min(codes.len().saturating_mul(64)));
    // Every code stands for a stretch of what has been written so far.
    let first = 256 + usize::from(restarts);
    let mut stretches: Vec<(u32, u32)> = Vec::with_capacity(1 << widest);
    let (mut at, mut block, mut width) = (0usize, 0usize, 9u32);
    let mut last: Option<(u32, u32)> = None;
    // Codes come in groups of eight, and a group is filled before the width changes.
    let align = |at: usize, block: usize, width: u32| block + (at - block).next_multiple_of(width as usize * 8);
    while out.len() < full && at + width as usize <= codes.len() * 8 {
        let mut word = [0; 4];
        let from = &codes[at / 8..];
        let count = from.len().min(4);
        word[..count].copy_from_slice(&from[..count]);
        let code = (u32::from_le_bytes(word) >> (at % 8)) as usize & ((1 << width) - 1);
        at += width as usize;
        if restarts && code == 256 {
            at = align(at, block, width);
            (block, width, last) = (at, 9, None);
            stretches.clear();
            continue;
        }
        let start = out.len() as u32;
        let length = if code < 256 {
            out.push(code as u8);
            1
        } else if let Some((from, length)) = stretches.get(code - first).copied() {
            out.extend_from_within(from as usize..(from + length) as usize);
            length
        } else {
            let (from, length) = last.filter(|_| code - first == stretches.len())?;
            out.extend_from_within(from as usize..(from + length) as usize);
            out.push(out[start as usize]);
            length + 1
        };
        if let Some((from, length)) = last {
            if first + stretches.len() < 1 << widest {
                // The last stretch and the first byte of this one, which follows it.
                stretches.push((from, length + 1));
            }
        }
        last = Some((start, length));
        if first + stretches.len() >= 1 << width && width < widest {
            at = align(at, block, width);
            (block, width) = (at, width + 1);
        }
    }
    out.truncate(full);
    Some(out)
}

pub fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    let first = *what.first()?;
    let mut at = 0;
    loop {
        at += data.get(at..)?.iter().position(|b| *b == first)?;
        if data[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
}
