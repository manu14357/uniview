//! Sketches, for parts that hold nothing else. SolidWorks keeps what it shows of
//! them as a list of drawing commands in the space of the model.

use crate::bytes::{find, u32_at, Reader};
use crate::commands::{self, Command, Point};
use crate::curves;

/// What every list and each group of commands in it starts with.
const GROUP: u32 = 9;
const FIRST_SIZES: [u32; 3] = [0x20, 0x38, 0x3c];
const METRE: f64 = 1000.0;
/// Parts of a curve turn by this at most, in radians.
const STEP: f64 = 0.1;
/// Dimensions are not read. After them there is a line style within this.
const LARGEST_GAP: usize = 4096;
const STYLE: u32 = 12;
/// A dimension is between these two. Without its number, its lines would look
/// like those of the sketch.
const DIMENSION: u32 = 29;
const AFTER_DIMENSION: u32 = 30;

/// The lines of all sketches that are on display, in millimetres.
pub fn lines(data: &[u8], version: u32) -> Vec<Vec<Point>> {
    let mut lines = Vec::new();
    let Some((count, at)) = start(data) else { return lines };
    let mut reader = Reader::new(data, at);
    let mut is_dimension = false;
    for _ in 0..count {
        let before = reader.at;
        match u32_at(data, before + 4) {
            Some(DIMENSION) => is_dimension = true,
            Some(AFTER_DIMENSION | GROUP) => is_dimension = false,
            _ => {}
        }
        let command = match commands::command(&mut reader, version) {
            Some(command) => command,
            None => match next_style(data, before + 8, version) {
                Some(at) => {
                    reader.at = at;
                    continue;
                }
                None => break,
            },
        };
        let points = match command {
            Command::Line(from, to) => vec![from, to],
            Command::Lines(points) => points,
            Command::Arc(arc) => curves::arc_by(&arc, STEP).0,
            Command::Ellipse(ellipse) => curves::ellipse_by(&ellipse, STEP),
            _ => continue,
        };
        if is_dimension {
            continue;
        }
        // A kilometre in metres: what is larger was read wrong.
        if points.len() > 1 && points.iter().flatten().all(|v| v.abs() < 1000.0) {
            lines.push(points.into_iter().map(|point| point.map(|v| v * METRE)).collect());
        }
    }
    lines
}

/// The number of commands, and where the first one is.
fn start(data: &[u8]) -> Option<(usize, usize)> {
    let mut from = 6;
    loop {
        let kind = find(data, &GROUP.to_le_bytes(), from, data.len())?;
        from = kind + 1;
        if u32_at(data, kind - 4).is_some_and(|size| FIRST_SIZES.contains(&size)) {
            let short = usize::from(u16::from_le_bytes([data[kind - 6], data[kind - 5]]));
            let long = kind.checked_sub(10).filter(|at| data[*at..].starts_with(&[0xff, 0xff])).and_then(|at| u32_at(data, at + 2));
            return Some((long.map_or(short, |count| count as usize), kind - 4));
        }
    }
}

fn next_style(data: &[u8], from: usize, version: u32) -> Option<usize> {
    let end = from.saturating_add(LARGEST_GAP).min(data.len());
    (from..end).find(|at| u32_at(data, at + 4) == Some(STYLE) && commands::command(&mut Reader::new(data, *at), version).is_some())
}
