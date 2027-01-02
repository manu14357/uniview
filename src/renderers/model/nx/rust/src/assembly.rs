//! Which files an assembly is made of and where it puts them.

use uniview_model::Placement;

use crate::bytes::{f64_at, find_all, packed_float, packed_index, u16_at, u32_at};

const INCH: f64 = 25.4;
/// How far a rotation may be off: NX rounds some of its placements.
const TOLERANCE: f64 = 1e-4;

/// The files a part refers to, from `UG_PART/ExternalReferences`.
pub struct References {
    /// The name this file had when it was saved.
    pub own_name: String,
    /// The parts of an assembly in the order of use, and after them those of
    /// its assemblies.
    pub parts: Vec<String>,
}

impl References {
    pub fn read(stream: &[u8]) -> Option<Self> {
        /// The record with the files in the order of use.
        const FILES_BY_USE: u32 = 6;
        stream.starts_with(b"EXTREFSTREAM").then_some(())?;
        let table = u32_at(stream, 16)? as usize;
        let strings = strings(stream, table)?;
        let count = u32_at(stream, 21)? as usize;
        let records: Vec<_> = (0..count)
            .map_while(|i| Some((u32_at(stream, 25 + 8 * i)?, u32_at(stream, 29 + 8 * i)? as usize)))
            .take_while(|(_, start)| *start < table)
            .collect();
        let start = records.iter().find(|(kind, _)| *kind == FILES_BY_USE).map_or(table, |(_, start)| *start);
        let end = records.iter().map(|(_, at)| *at).filter(|at| *at > start).min().unwrap_or(table);

        let mut parts: Vec<String> = Vec::new();
        for (file, purpose) in entries(stream.get(start..end)?, &strings) {
            match purpose {
                // Those this file is made of; the file itself is the first string.
                "O" if file != 0 && !parts.contains(&strings[file]) => parts.push(strings[file].clone()),
                "O" | "R" => {}
                _ if parts.is_empty() => {}
                _ => break,
            }
        }
        Some(Self { own_name: strings.into_iter().next()?, parts })
    }

    /// The same from the object data of files up to NX 5, which have no stream
    /// for it. `2RMWheel.prt O` is a file that this one is made of.
    pub fn from_objects(data: &[u8]) -> Option<Self> {
        const MARK: &[u8] = b"2RM";
        let name = |at: usize| {
            let long = at.checked_sub(4).and_then(|at| u32_at(data, at)).map(|length| length as usize);
            let short = at.checked_sub(1).map(|at| usize::from(data[at]).saturating_sub(1));
            [long, short].into_iter().flatten().find_map(|length| {
                let text = data.get(at..at.checked_add(length)?)?.strip_suffix(b" O")?.strip_prefix(MARK)?;
                (!text.is_empty() && !text.iter().any(u8::is_ascii_control)).then(|| decode(text))
            })
        };
        let mut names: Vec<String> = Vec::new();
        for name in find_all(data, MARK).filter_map(name) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        // The first is the file itself.
        let own_name = (!names.is_empty()).then(|| names.remove(0))?;
        Some(Self { own_name, parts: names })
    }
}

/// Old versions wrote names in the code page of the computer.
fn decode(text: &[u8]) -> String {
    std::str::from_utf8(text).map_or_else(|_| text.iter().map(|b| char::from(*b)).collect(), str::to_owned)
}

fn strings(stream: &[u8], table: usize) -> Option<Vec<String>> {
    let count = u32_at(stream, table)?;
    let mut at = table + 4;
    (0..count)
        .map(|_| {
            let end = at + 2 + usize::from(u16_at(stream, at)?);
            let text = stream.get(at + 2..end)?;
            at = end;
            Some(decode(text))
        })
        .collect()
}

/// File and purpose of every entry. What follows an entry differs between
/// versions, and so they are found by their start: a 1 and then the numbers of
/// four strings: file, purpose, folder and how NX looks for it.
fn entries<'a>(record: &'a [u8], strings: &'a [String]) -> impl Iterator<Item = (usize, &'a str)> {
    let mut at = 0;
    std::iter::from_fn(move || loop {
        at += record.get(at..)?.iter().position(|b| *b == 1)? + 1;
        let text = |i: usize| u32_at(record, at + 4 * i).and_then(|v| Some((v as usize, strings.get(v as usize)?.as_str())));
        let [Some((file, name)), Some((_, purpose)), Some(_), Some(_)] = [0, 1, 2, 3].map(text) else { continue };
        let is_part = name.len() > 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".prt");
        if is_part && (1..=3).contains(&purpose.len()) {
            at += 16;
            return Some((file, purpose));
        }
    })
}

/// One use of a part in an assembly.
pub struct Use {
    /// The same for every use of a part, and rising with the order of parts.
    part: u32,
    pub placement: Placement,
}

/// The uses in the object data, `UG_PART/UG_PART`.
pub fn uses(data: &[u8]) -> Vec<Use> {
    // The numbers 68 and 3 in the two ways NX has written them.
    let packed = find_all(data, &[0x45, 1, 4, 1]).filter_map(|at| packed_use(&data[at + 4..]));
    let mut uses: Vec<Use> = packed.collect();
    if uses.is_empty() {
        uses = find_all(data, &[0x44, 0, 0, 0, 3, 0, 0, 0]).filter_map(|at| plain_use(&data[at + 8..])).collect();
    }
    if !uses.is_empty() {
        let unit = unit(data);
        uses.iter_mut().flat_map(|u| &mut u.placement).for_each(|row| row[3] *= unit);
    }
    uses
}

/// The uses in the object data of a file without `ExternalReferences`.
pub fn early_uses(data: &[u8]) -> Vec<Use> {
    // The numbers 3 and 68 in the two ways these versions have written them.
    let plain = find_all(data, &[0x44, 0]).filter_map(|at| {
        let is_start = at.checked_sub(4).is_some_and(|start| data[start..at] == [3, 0, 0, 0]);
        is_start.then(|| early_plain_use(&data[at + 2..])).flatten()
    });
    let mut found: Vec<Early> = plain.collect();
    if found.is_empty() {
        let packed = find_all(data, &[0x45]).filter(|at| data[..*at].ends_with(&[1, 4, 1]));
        found = packed.filter_map(|at| early_packed_use(&data[at + 1..])).collect();
    }
    let unit = if found.is_empty() { 1.0 } else { unit(data) };
    let mut parts = Vec::new();
    let uses = found.into_iter().map(|Early { mut placement, part }| {
        placement.iter_mut().for_each(|row| row[3] *= unit);
        let place = parts.iter().position(|other| *other == part).unwrap_or(parts.len());
        if place == parts.len() {
            parts.push(part);
        }
        Use { part: place as u32, placement }
    });
    uses.collect()
}

/// A use, and what is the same for every use of a part: its number, which is
/// not always there, and where and when the part was made.
struct Early<'a> {
    placement: Placement,
    part: (Option<u32>, &'a [u8]),
}

fn early_plain_use(data: &[u8]) -> Option<Early<'_>> {
    const TEXT: u8 = 3;
    let placement = plain_placement(data)?;
    // Before NX 5 there is nothing first, and the number of the next use in
    // place of that of the part.
    let part = (u32_at(data, 128)? != u32::MAX).then(|| u32_at(data, 132)).flatten();
    let mut at = 144;
    // The name of the use and then the origin of the part, both with a 0 at
    // the end.
    let mut text = || {
        (data.get(at) == Some(&TEXT)).then_some(())?;
        let start = at + 5;
        at = start.checked_add(u32_at(data, at + 1)? as usize)?;
        data.get(start..at)?.strip_suffix(&[0])
    };
    text()?;
    let origin = text()?;
    Some(Early { placement, part: (part, if part.is_none() { origin } else { &[] }) })
}

fn early_packed_use(mut data: &[u8]) -> Option<Early<'_>> {
    const NOTHING: u8 = 0xff;
    const TEXT: u8 = 3;
    let placement = packed_placement(&mut data)?;
    let mut number = || {
        if data.first() == Some(&NOTHING) {
            data = &data[1..];
            return Some(None);
        }
        packed_index(&mut data)
    };
    let [first, second, _, _] = [number()?, number()?, number()?, number()?];
    let part = first.and(second);
    let mut text = || {
        data = data.strip_prefix(&[TEXT])?;
        let length = packed_index(&mut data)?? as usize;
        let (text, rest) = data.split_at_checked(length)?;
        data = rest;
        text.strip_suffix(&[0])
    };
    text()?;
    let origin = text()?;
    Some(Early { placement, part: (part, if part.is_none() { origin } else { &[] }) })
}

/// The file of every use, as far as it is known.
pub fn files<'a>(uses: &[Use], references: &'a References) -> Vec<Option<&'a str>> {
    let mut parts: Vec<u32> = uses.iter().map(|u| u.part).collect();
    parts.sort_unstable();
    parts.dedup();
    let file = |part| references.parts.get(parts.binary_search(&part).ok()?);
    uses.iter().map(|u| file(u.part).map(String::as_str)).collect()
}

/// Up to NX 9: 16 numbers as they are, two of 32 bits, and the part.
fn plain_use(data: &[u8]) -> Option<Use> {
    Some(Use { placement: plain_placement(data)?, part: u32_at(data, 132)? })
}

fn plain_placement(data: &[u8]) -> Option<Placement> {
    let mut matrix = [0.0; 16];
    for (i, value) in matrix.iter_mut().enumerate() {
        *value = f64_at(data, 8 * i)?;
    }
    placement(&matrix)
}

fn packed_placement(data: &mut &[u8]) -> Option<Placement> {
    let mut matrix = [0.0; 16];
    for value in &mut matrix {
        *value = packed_float(data)?;
    }
    placement(&matrix)
}

fn packed_use(mut data: &[u8]) -> Option<Use> {
    let placement = packed_placement(&mut data)?;
    // A number that only counts the uses.
    let length = match data.first()? {
        0..=0x7f => 1,
        0x80..=0x8f => 2,
        _ => 3,
    };
    let part = match *data.get(length..)? {
        [0xf0, part, ..] => u32::from(part),
        [0xf1, high, low, ..] => u32::from_be_bytes([0, 0, high, low]),
        _ => return None,
    };
    Some(Use { part, placement })
}

/// Checks the matrix and leaves the turn and the shift. Its last number is the
/// ratio between the units of the two files; meshes are in millimetres anyway.
fn placement(matrix: &[f64; 16]) -> Option<Placement> {
    let row = |i: usize| [matrix[4 * i], matrix[4 * i + 1], matrix[4 * i + 2], matrix[4 * i + 3] / matrix[15]];
    let rows = [row(0), row(1), row(2)];
    let is_turn = (0..3).all(|i| {
        (0..3).all(|k| {
            let product: f64 = (0..3).map(|c| rows[i][c] * rows[k][c]).sum();
            (product - f64::from(u8::from(i == k))).abs() < TOLERANCE
        })
    });
    let is_placement = matrix[12..15] == [0.0; 3] && matrix[15] > 0.0 && rows.iter().all(|r| r[3].is_finite());
    (is_turn && is_placement).then_some(rows)
}

/// Millimetres per unit of length. No place for it is known, but every part
/// has the settings of its work grid: 250 with lines every 6 in millimetres,
/// and 10 with lines every 0.25 in inches. Converted parts have them converted.
fn unit(data: &[u8]) -> f64 {
    const IN_INCHES: [[f32; 2]; 2] = [[10.0, 0.25], [250.0 / 25.4, 6.0 / 25.4]];
    let has = |[size, line]: [f32; 2]| {
        let settings: Vec<u8> = [size, line, line].iter().flat_map(|v| v.to_le_bytes()).collect();
        // The first of these bytes are 0, which a file is full of.
        let start = settings.iter().take_while(|b| **b == 0).count();
        let found = find_all(data, &settings[start..]).next();
        found.is_some()
    };
    let is_inch = IN_INCHES.into_iter().any(has);
    if is_inch {
        INCH
    } else {
        1.0
    }
}
