//! Windows metafiles (WMF) of 16-bit programs.

use uniview_cfb::text::{code_page_of_charset, decode_code_page};

use super::gdi::{color, hatch, Arc, Face, Gdi, Object, Pen};
use super::emf::share;
use super::{dib, Data, Metafile, MOST_RECORDS};
use crate::geometry::{point, Matrix, Path, Point, Rect};
use crate::media::Media;

/// Text in the letters of an old Windows.
pub fn decode(bytes: &[u8], charset: u8) -> String {
    if charset == 2 {
        return bytes.iter().map(|byte| char::from(*byte)).collect(); // symbols
    }
    decode_code_page(bytes, code_page_of_charset(charset).unwrap_or(1252))
}

/// The commands of a file one after the other: their number and content.
fn commands(data: Data<'_>, start: usize) -> impl Iterator<Item = (u16, Data<'_>)> {
    let mut at = start;
    std::iter::from_fn(move || {
        let length = (data.u32(at) as usize).saturating_mul(2);
        let kind = data.u16(at + 4);
        if length < 6 || kind == 0 || at >= data.len() {
            return None;
        }
        let content = Data(data.part(at + 6, length - 6));
        at = at.saturating_add(length);
        Some((kind, content))
    })
    .take(MOST_RECORDS)
}

pub fn read(data: Data, media: &Media) -> Option<Metafile> {
    let placed = data.u32(0) == 0x9AC6_CDD7;
    let header = if placed { 22 } else { 0 };
    if !matches!(data.u16(header), 1 | 2) || data.u16(header + 2) != 9 {
        return None;
    }
    let start = header + 18;
    // Coordinates come with the lower one first.
    let pair = |content: Data| point(f32::from(content.i16(2)), f32::from(content.i16(0)));
    let first = |kind| commands(data, start).find(|(found, _)| *found == kind).map(|(_, content)| pair(content));
    let (mut window, mut width, mut height) = (Rect::default(), 0.0, 0.0);
    if placed {
        let [left, top, right, bottom] = [6, 8, 10, 12].map(|at| f32::from(data.i16(at)));
        window = Rect::new(left, top, right - left, bottom - top);
        let inch = f32::from(data.u16(14).max(1));
        (width, height) = ((window.width / inch * 96.0).abs(), (window.height / inch * 96.0).abs());
    }
    if window.width == 0.0 || window.height == 0.0 {
        let (from, size) = (first(0x020B).unwrap_or_default(), first(0x020C)?);
        window = Rect::new(from.x, from.y, size.x, size.y);
        // Nothing says how large it is meant to be.
        (width, height) = (size.x.abs(), size.y.abs());
        let shrink = (1000.0 / width.max(height).max(1.0)).min(1.0);
        (width, height) = (width * shrink, height * shrink);
    }
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let per_mm = 96.0 / 25.4;
    let mut gdi = Gdi::new(media, Matrix::IDENTITY, point(per_mm, per_mm));
    // Whatever the mode says, the window is the whole picture.
    gdi.set_map_mode(8);
    gdi.set_viewport_size(point(width, height));
    gdi.set_window_start(point(window.x, window.y));
    gdi.set_window_size(point(window.width, window.height));
    for (kind, content) in commands(data, start) {
        command(&mut gdi, kind, content);
    }
    Some(Metafile { list: gdi.finish(), width, height })
}

fn points(data: Data, at: usize, count: usize) -> Vec<Point> {
    let count = count.min(data.len().saturating_sub(at) / 4);
    (0..count).map(|i| point(f32::from(data.i16(at + i * 4)), f32::from(data.i16(at + i * 4 + 2)))).collect()
}

fn command(gdi: &mut Gdi, kind: u16, data: Data) {
    let number = u32::from(data.u16(0));
    let n = |i: usize| f32::from(data.i16(i * 2));
    let pair = |i: usize| point(n(i + 1), n(i));
    // Bottom, right, top, left.
    let rect = |i: usize| Rect::new(n(i + 3), n(i + 2), n(i + 1) - n(i + 3), n(i) - n(i + 2));
    // Height, width, y, x.
    let place = |i: usize| Rect::new(n(i + 3), n(i + 2), n(i + 1), n(i));
    match kind {
        0x0201 => gdi.set_back_color(color(data.u32(0))),
        0x0102 => gdi.set_back_mode(number),
        0x0104 => gdi.set_mix(number),
        0x0106 => gdi.set_fill_mode(number),
        0x0209 => gdi.set_text_color(color(data.u32(0))),
        0x020B => gdi.set_window_start(pair(0)),
        0x020C if n(0) != 0.0 && n(1) != 0.0 => gdi.set_window_size(pair(0)),
        0x020F => gdi.move_window(pair(0)),
        0x0410 if n(0) != 0.0 && n(2) != 0.0 => gdi.scale_window(n(3) / n(2), n(1) / n(0)),
        0x0213 => gdi.go_on(&[pair(0)], false),
        0x0214 => gdi.move_to(pair(0)),
        0x0416 => gdi.clip_rect(rect(0)),
        0x0817 => gdi.arc(rect(4), pair(2), pair(0), Arc::Open),
        0x081A => gdi.arc(rect(4), pair(2), pair(0), Arc::Pie),
        0x0830 => gdi.arc(rect(4), pair(2), pair(0), Arc::Chord),
        0x0418 => gdi.shape(&Path::ellipse(rect(0)), true),
        0x041B => gdi.shape(&Path::rect(rect(0)), true),
        0x061C => gdi.shape(&Path::round_rect(rect(2), n(0).abs().min(n(1).abs()) / 2.0), true),
        0x061D => gdi.pattern(place(2), data.u32(0)),
        0x001E => gdi.save(),
        0x0127 => gdi.restore(i32::from(data.i16(0))),
        0x041F => {
            let at = pair(2);
            gdi.fill_with(&Path::rect(Rect::new(at.x, at.y, 1.0, 1.0)), &color(data.u32(0)).into());
        }
        0x0521 => {
            let length = number as usize;
            let after = 2 + length.next_multiple_of(2);
            let at = point(f32::from(data.i16(after + 2)), f32::from(data.i16(after)));
            gdi.text(at, &decode(data.part(2, length), gdi.charset()), &[]);
        }
        0x0A32 => ext_text(gdi, data),
        0x0324 => gdi.lines(&points(data, 2, number as usize), false, true),
        0x0325 => gdi.lines(&points(data, 2, number as usize), false, false),
        0x0538 => {
            let parts = (number as usize).min(data.len() / 2);
            let all = points(data, 2 + parts * 2, usize::MAX);
            let (mut path, mut rest) = (Path::default(), all.as_slice());
            for i in 0..parts {
                let (part, after) = rest.split_at(usize::from(data.u16(2 + i * 2)).min(rest.len()));
                rest = after;
                if part.len() > 1 {
                    path.polygon(part, true);
                }
            }
            gdi.shape(&path, true);
        }
        0x012C => gdi.clip_everything(),
        0x012D => gdi.select(number),
        0x012E => gdi.set_align(number),
        0x01F0 => gdi.delete_object(number),
        0x02FA => {
            let pen = Pen { style: number, width: f32::from(data.i16(2)), color: color(data.u32(6)) };
            gdi.add_object(Object::Pen(pen));
        }
        0x02FB => gdi.add_object(Object::Font(font(data))),
        0x02FC => {
            let shade = color(data.u32(2));
            gdi.add_object(Object::Brush(match number {
                1 => None,
                2 => Some(hatch(u32::from(data.u16(6)), shade)),
                _ => Some(shade.into()),
            }));
        }
        0x0142 => {
            let bitmap = data.part(4, data.len());
            let paint = dib::packed(bitmap, false).map(|file| gdi.tile(file, dib::size(bitmap)));
            gdi.add_object(Object::Brush(paint));
        }
        0x00F7 | 0x06FF | 0x01F9 => gdi.add_object(Object::Other),
        // Bitmaps: how to mix them, the part, and the place.
        0x0940 if data.len() > 24 => bitmap(gdi, data, 16, Rect::new(n(3), n(2), n(5), n(4)), place(4), data.u32(0)),
        0x0940 => gdi.pattern(place(5), data.u32(0)),
        0x0B41 => bitmap(gdi, data, 20, place(2), place(6), data.u32(0)),
        0x0F43 => bitmap(gdi, data, 22, place(3), place(7), data.u32(0)),
        0x0D33 => bitmap(gdi, data, 18, Rect::new(n(4), n(3), n(6), n(5)), place(5), 0),
        _ => {}
    }
}

fn bitmap(gdi: &mut Gdi, data: Data, at: usize, part: Rect, to: Rect, mix: u32) {
    let dib = data.part(at, data.len());
    let (width, height) = dib::size(dib);
    match dib::packed(dib, false) {
        Some(file) => gdi.picture(file, share(part, width, height), to, mix, 1.0),
        None => gdi.pattern(to, mix),
    }
}

fn ext_text(gdi: &mut Gdi, data: Data) {
    let at = point(f32::from(data.i16(2)), f32::from(data.i16(0)));
    let (length, options) = (usize::from(data.u16(4)), data.u16(6));
    let mut start = 8;
    if options & 6 != 0 {
        let [left, top, right, bottom] = [8, 10, 12, 14].map(|at| f32::from(data.i16(at)));
        if options & 2 != 0 {
            gdi.text_box(Rect::around(point(left, top), point(right, bottom)));
        }
        start = 16;
    }
    let bytes = data.part(start, length);
    let text = decode(bytes, gdi.charset());
    let steps = start + length.next_multiple_of(2);
    let has_steps = length > 0 && steps + length * 2 <= data.len();
    // One step for each byte, and letters may have two.
    let wide = text.encode_utf16().count() != length;
    let steps: Vec<f32> = if !has_steps || wide { Vec::new() } else { (0..length).map(|i| f32::from(data.i16(steps + i * 2))).collect() };
    gdi.text(at, &text, &steps);
}

fn font(data: Data) -> Face {
    let charset = data.u8(13);
    let name = data.part(18, 32);
    let name = &name[..name.iter().position(|byte| *byte == 0).unwrap_or(name.len())];
    Face {
        family: decode(name, if charset == 2 { 0 } else { charset }),
        height: f32::from(data.i16(0)),
        weight: data.u16(8).min(900),
        italic: data.u8(10) != 0,
        underline: data.u8(11) != 0,
        strike: data.u8(12) != 0,
        turn: f32::from(data.i16(4)) / 10.0,
        charset,
    }
}
