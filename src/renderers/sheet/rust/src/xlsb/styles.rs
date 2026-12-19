//! `xl/styles.bin`: the same lists as in `.xlsx`, as records.

use crate::bytes::{utf16, Bytes};
use crate::color::{Color, Colors};
use crate::style::{Align, Border, Dxf, Fill, Font, Gradient, Horizontal, Line, Styles, Vertical, Xf};
use crate::table::{Part, TableStyle};
use crate::xls::styles::{numbered, underline_kind};

use super::records::{records, text};

/// A list in a file is cut after this many entries.
const MOST: usize = 1 << 17;

/// The parts of a table in the order in which files number them.
const PARTS: [Part; 9] = [
    Part::Whole, Part::Header, Part::Total, Part::FirstColumn, Part::LastColumn, Part::RowStripe1, Part::RowStripe2,
    Part::ColumnStripe1, Part::ColumnStripe2,
];

pub fn color(b: &mut Bytes, colors: &Colors) -> Option<Color> {
    let (kind, index, tint, rgb) = (b.u8()? >> 1, b.u8()?, b.u16()? as i16, b.u32()?);
    let value = if kind == 2 { rgb } else { u32::from(index) };
    Some(numbered(u32::from(kind), f64::from(tint) / 32767.0, value, colors))
}

pub fn read(data: &[u8], colors: Colors) -> Styles {
    let mut styles = Styles::default();
    styles.colors = colors;
    // The file's own version of the old palette comes last, but is needed first.
    let own = records(data).filter(|(id, _)| *id == 0x1DB).filter_map(|(_, mut b)| b.u32());
    for (slot, rgb) in styles.colors.palette.iter_mut().zip(own.skip(8)) {
        *slot = rgb.swap_bytes() >> 8;
    }
    let mut in_cells = false;
    let mut table: Option<(String, TableStyle)> = None;
    for (id, mut b) in records(data) {
        match id {
            0x269 => in_cells = true,
            0x26A => in_cells = false,
            0x1FE => {
                b.take(6);
                table = text(&mut b).map(|name| (name, TableStyle::default()));
            }
            0x200 => {
                if let Some((_, style)) = &mut table {
                    table_part(b, style, &styles.dxfs);
                }
            }
            0x1FF => styles.table_styles.extend(table.take()),
            0x2F if !in_cells => {}
            _ => {
                record(id, b, &mut styles);
            }
        }
    }
    styles.complete();
    styles
}

/// An entry of one of the lists. One that is damaged still takes its place.
fn record(id: u16, mut b: Bytes, styles: &mut Styles) -> Option<()> {
    match id {
        0x2C => {
            let number = b.u16()?;
            let code = text(&mut b)?;
            if styles.formats.len() < MOST {
                styles.define_format(number.into(), &code);
            }
        }
        0x2B if styles.fonts.len() < MOST => styles.fonts.push(font(b, &styles.colors).unwrap_or_default()),
        0x2D if styles.fills.len() < MOST => styles.fills.push(fill(b, &styles.colors).unwrap_or_default()),
        0x2E if styles.borders.len() < MOST => styles.borders.push(border(b, &styles.colors).unwrap_or_default()),
        0x2F if styles.xfs.len() < MOST => {
            let xf = xf(b, styles).unwrap_or_default();
            styles.xfs.push(xf);
        }
        0x1FB if styles.dxfs.len() < MOST => {
            let dxf = dxf(b, styles).unwrap_or_default();
            styles.dxfs.push(dxf);
        }
        0x1FC => {
            b.u32()?;
            styles.default_table_style = text(&mut b)?;
        }
        _ => {}
    }
    Some(())
}

fn font(mut b: Bytes, colors: &Colors) -> Option<Font> {
    let (height, flags, weight, script, underline) = (b.u16()?, b.u16()?, b.u16()?, b.u16()?, b.u8()?);
    b.take(3)?;
    let color = color(&mut b, colors)?;
    b.u8()?;
    let usual = Font::default();
    let name = text(&mut b).filter(|name| !name.is_empty());
    Some(Font {
        name: name.map_or(usual.name, Into::into),
        size: if height == 0 { usual.size } else { f32::from(height) / 20.0 },
        bold: weight >= 600,
        italic: flags & 2 != 0,
        strike: flags & 8 != 0,
        underline: underline_kind(underline),
        color,
        script: match script { 1 => 1, 2 => -1, _ => 0 },
    })
}

fn fill(mut b: Bytes, colors: &Colors) -> Option<Fill> {
    let kind = b.u32()?;
    let (front, back) = (color(&mut b, colors)?, color(&mut b, colors)?);
    if kind != 0x28 {
        return Some(Fill::pattern(u8::try_from(kind).ok()?, front, back));
    }
    let mut gradient = gradient(&mut b)?;
    let count = b.u32()?.min(256);
    for _ in 0..count {
        let color = color(&mut b, colors)?;
        gradient.stops.push((b.f64()?, color));
    }
    Some(finish(gradient))
}

/// A gradient without its stops.
fn gradient(b: &mut Bytes) -> Option<Gradient> {
    let path = b.u32()? == 1;
    let degree = b.f64()?;
    let inner = [b.f64()?, b.f64()?, b.f64()?, b.f64()?];
    Some(Gradient { path, degree, inner, stops: Vec::new() })
}

fn finish(mut gradient: Gradient) -> Fill {
    gradient.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    if gradient.stops.is_empty() { Fill::None } else { Fill::Gradient(gradient.into()) }
}

fn border(mut b: Bytes, colors: &Colors) -> Option<Border> {
    let flags = b.u8()?;
    let mut line = || {
        let kind = b.u16()?.min(13) as u8;
        Some(Line { kind, color: color(&mut b, colors)? })
    };
    let (top, bottom, left, right, diagonal) = (line()?, line()?, line()?, line()?, line()?);
    Some(Border { left, right, top, bottom, diagonal, down: flags & 1 != 0, up: flags & 2 != 0, ..Border::default() })
}

fn xf(mut b: Bytes, styles: &mut Styles) -> Option<Xf> {
    b.u16()?;
    let format = u32::from(b.u16()?);
    let (font, fill, border) = (b.u16()?.into(), b.u16()?.into(), b.u16()?.into());
    let (rotation, indent, bits) = (b.u8()?, b.u8()?, b.u16()?);
    let align = Align {
        h: Horizontal::from_number((bits & 7) as u8),
        v: Vertical::from_number((bits >> 3 & 7) as u8),
        wrap: bits & 0x40 != 0,
        shrink: bits & 0x100 != 0,
        indent,
        rotation: Align::rotation_from_file(rotation.into()),
        reading: (bits >> 10 & 3) as u8,
    };
    Some(Xf { font, fill, border, format: styles.format(format), align })
}

/// A partial format: a list of properties, each with its length.
fn dxf(mut b: Bytes, styles: &mut Styles) -> Option<Dxf> {
    b.take(4)?;
    let count = b.u16()?;
    let mut dxf = Dxf::default();
    let (mut pattern, mut front, mut back, mut gradual) = (None, None, None, None);
    for _ in 0..count {
        let Some(kind) = b.u16() else { break };
        let Some(data) = b.u16().and_then(|size| b.take(usize::from(size).checked_sub(4)?)) else { break };
        let mut b = Bytes(data);
        let colors = &styles.colors;
        match kind {
            0 => pattern = b.u8(),
            1 => front = color(&mut b, colors),
            2 => back = color(&mut b, colors),
            3 => gradual = gradient(&mut b),
            4 => {
                b.u16();
                if let (Some(gradient), Some(at), Some(color)) = (&mut gradual, b.f64(), color(&mut b, colors)) {
                    gradient.stops.push((at, color));
                }
            }
            5 => dxf.color = color(&mut b, colors),
            6..=12 => {
                let border = &mut dxf.border;
                let line = match kind {
                    6 => &mut border.top,
                    7 => &mut border.bottom,
                    8 => &mut border.left,
                    9 => &mut border.right,
                    10 => &mut border.diagonal,
                    11 => &mut border.vertical,
                    _ => &mut border.horizontal,
                };
                if let (Some(color), Some(kind)) = (color(&mut b, colors), b.u16()) {
                    *line = Line { kind: kind.min(13) as u8, color };
                }
            }
            0x19 => dxf.bold = b.u16().map(|weight| weight >= 600),
            0x1A => dxf.underline = b.u16().map(|n| underline_kind(n as u8)),
            0x1C => dxf.italic = b.u8().map(|n| n != 0),
            0x1D => dxf.strike = b.u8().map(|n| n != 0),
            0x26 => {
                let (number, length) = (b.u16(), b.u16());
                let code = length.and_then(|n| b.take(usize::from(n) * 2)).map(utf16);
                if let (Some(number), Some(code)) = (number, code) {
                    styles.define_format(number.into(), &code);
                    dxf.format = Some(styles.format(number.into()));
                }
            }
            0x29 => dxf.format = b.u16().map(|number| styles.format(number.into())),
            _ => {}
        }
    }
    let fill = match (gradual, pattern) {
        (Some(gradient), _) => Some(finish(gradient)),
        // A plain fill has its colour behind the pattern, other than in cells.
        (None, None | Some(1)) => back.or(front).map(Fill::Solid),
        (None, Some(kind)) => Some(Fill::pattern(kind, front.unwrap_or_default(), back.unwrap_or_default())),
    };
    dxf.fill = fill.filter(|fill| *fill != Fill::None);
    Some(dxf)
}

fn table_part(mut b: Bytes, style: &mut TableStyle, dxfs: &[Dxf]) -> Option<()> {
    let part = *PARTS.get(b.u32()? as usize)?;
    let size = b.u32()?.clamp(1, 1 << 20);
    style.set(part, dxfs.get(b.u32()? as usize)?.clone(), size);
    Some(())
}
