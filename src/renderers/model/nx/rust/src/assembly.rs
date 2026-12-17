//! Which files an assembly is made of and where it puts them.

use uniview_model::Placement;

use crate::bytes::{f64_at, find_all, packed_float, u16_at, u32_at};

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
}

fn strings(stream: &[u8], table: usize) -> Option<Vec<String>> {
    let count = u32_at(stream, table)?;
    let mut at = table + 4;
    (0..count)
        .map(|_| {
            let end = at + 2 + usize::from(u16_at(stream, at)?);
            let text = stream.get(at + 2..end)?;
            at = end;
            // Old versions wrote names in the code page of the computer.
            Some(std::str::from_utf8(text).map_or_else(|_| text.iter().map(|b| char::from(*b)).collect(), str::to_owned))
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
    let mut matrix = [0.0; 16];
    for (i, value) in matrix.iter_mut().enumerate() {
        *value = f64_at(data, 8 * i)?;
    }
    Some(Use { placement: placement(&matrix)?, part: u32_at(data, 132)? })
}

fn packed_use(mut data: &[u8]) -> Option<Use> {
    let mut matrix = [0.0; 16];
    for value in &mut matrix {
        *value = packed_float(&mut data)?;
    }
    let placement = placement(&matrix)?;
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
