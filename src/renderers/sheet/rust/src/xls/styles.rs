//! Fonts, colours and cell formats of `.xls`.

use crate::bytes::{u16_at, u32_at, Bytes};
use crate::color::{tinted, Color, Colors};
use crate::style::{Align, Border, Dxf, Fill, Font, Horizontal, Line, Styles, Vertical, Xf, STACKED};

use super::text::Encoding;

/// A colour by its number, of which `bits` has seven or more.
fn icv(bits: u32, colors: &Colors) -> Color {
    colors.indexed(bits & 0x7F)
}

pub fn font(data: &[u8], encoding: Encoding, colors: &Colors) -> Option<Font> {
    let mut b = Bytes(data);
    let (height, flags, color, weight, script) = (b.u16()?, b.u16()?, b.u16()?, b.u16()?, b.u16()?);
    let underline = b.u8()?;
    b.take(3)?;
    Some(Font {
        name: encoding.text(&mut b, false)?.trim_end_matches('\0').into(),
        size: if height == 0 { 10.0 } else { f32::from(height) / 20.0 },
        bold: weight >= 600,
        italic: flags & 2 != 0,
        strike: flags & 8 != 0,
        underline: underline_kind(underline),
        color: if color == 0x7FFF { Color::Auto } else { colors.indexed(u32::from(color)) },
        script: match script { 1 => 1, 2 => -1, _ => 0 },
    })
}

pub fn underline_kind(n: u8) -> u8 {
    match n { 1 | 2 => n, 0x21 => 3, 0x22 => 4, _ => 0 }
}

fn align(bits: u8) -> Align {
    Align { h: Horizontal::from_number(bits & 7), v: Vertical::from_number(bits >> 4 & 7), wrap: bits & 8 != 0, ..Align::default() }
}

/// Add the cell format in a record `XF`.
pub fn xf(data: &[u8], biff8: bool, styles: &mut Styles) {
    let (font, format) = (u32::from(u16_at(data, 0)), u32::from(u16_at(data, 2)));
    let format = styles.format(format);
    let at = |i: usize| data.get(i).copied().unwrap_or(0);
    let mut align = align(at(6));
    let line = |kind: u32, color: u32| Line { kind: (kind & 0xF).min(13) as u8, color: icv(color, &styles.colors) };
    let (border, fill);
    if biff8 {
        align.rotation = Align::rotation_from_file(i64::from(at(7)));
        align.indent = at(8) & 0xF;
        align.shrink = at(8) & 0x10 != 0;
        align.reading = at(8) >> 6;
        let (a, b, c) = (u32_at(data, 10), u32_at(data, 14), u32::from(u16_at(data, 18)));
        border = Border {
            left: line(a, a >> 16),
            right: line(a >> 4, a >> 23),
            top: line(a >> 8, b),
            bottom: line(a >> 12, b >> 7),
            diagonal: line(b >> 21, b >> 14),
            down: a >> 30 & 1 != 0,
            up: a >> 31 != 0,
            ..Border::default()
        };
        fill = Fill::pattern((b >> 26) as u8, icv(c, &styles.colors), icv(c >> 7, &styles.colors));
    } else {
        align.rotation = match at(7) & 3 { 1 => STACKED, 2 => 90, 3 => -90, _ => 0 };
        let (a, b) = (u32_at(data, 8), u32_at(data, 12));
        border = Border {
            left: line(b >> 3 & 7, b >> 16),
            right: line(b >> 6 & 7, b >> 23),
            top: line(b & 7, b >> 9),
            bottom: line(a >> 22 & 7, a >> 25),
            ..Border::default()
        };
        fill = Fill::pattern((a >> 16 & 0x3F) as u8, icv(a, &styles.colors), icv(a >> 7, &styles.colors));
    }
    // Most formats share their fill and border with one of the last.
    let fill = place(&mut styles.fills, fill);
    let border = place(&mut styles.borders, border);
    styles.xfs.push(Xf { font, fill, border, format, align });
}

fn place<T: PartialEq>(list: &mut Vec<T>, item: T) -> u32 {
    let from = list.len().saturating_sub(32);
    let at = list[from..].iter().position(|other| *other == item).map(|at| at + from);
    at.unwrap_or_else(|| {
        list.push(item);
        list.len() - 1
    }) as u32
}

/// A colour with a tint, as Excel 2007 adds it for newer programs.
pub fn full_color(b: &mut Bytes, colors: &Colors) -> Option<Color> {
    let (kind, tint, value) = (b.u16()?, b.u16()? as i16, b.u32()?);
    b.take(8)?;
    Some(numbered(u32::from(kind), f64::from(tint) / 32767.0, value, colors))
}

/// The same with a tint of eight bytes, as in conditional formats and tabs.
pub fn cf_color(b: &mut Bytes, colors: &Colors) -> Option<Color> {
    let (kind, value, tint) = (b.u32()?, b.u32()?, b.f64()?);
    Some(numbered(kind, tint, value, colors))
}

/// A colour by its kind: 1 of the palette, 2 red, green and blue, 3 of the theme.
pub fn numbered(kind: u32, tint: f64, value: u32, colors: &Colors) -> Color {
    let tinted = |color: Color| color.rgb().map_or(color, |rgb| Color::Rgb(tinted(rgb, tint)));
    match kind {
        1 => tinted(colors.indexed(value)),
        2 => tinted(Color::Rgb(value.swap_bytes() >> 8)),
        3 => colors.themed(value, tint),
        _ => Color::Auto,
    }
}

/// What Excel 2007 knows about a cell format beyond the 56 colours (`XFExt`).
pub fn extend(data: &[u8], styles: &mut Styles) -> Option<()> {
    let mut b = Bytes(data.get(14..)?);
    let number = usize::from(b.u16()?);
    b.take(2)?;
    let count = b.u16()?;
    let mut xf = *styles.xfs.get(number)?;
    let mut fill = styles.fills.get(xf.fill as usize)?.clone();
    let mut border = *styles.borders.get(xf.border as usize)?;
    let mut font = None;
    for _ in 0..count {
        let kind = b.u16()?;
        let mut data = Bytes(b.take(usize::from(b.clone().u16()?).checked_sub(2)?)?);
        data.take(2)?;
        match kind {
            4 | 5 | 7..=11 | 13 => {
                let Some(color) = full_color(&mut data, &styles.colors) else { continue };
                match (kind, &mut fill) {
                    (4, Fill::Solid(fg) | Fill::Pattern { fg, .. }) => *fg = color,
                    (5, Fill::Pattern { bg, .. }) => *bg = color,
                    (7, _) => border.top.color = color,
                    (8, _) => border.bottom.color = color,
                    (9, _) => border.left.color = color,
                    (10, _) => border.right.color = color,
                    (11, _) => border.diagonal.color = color,
                    (13, _) => font = Some(color),
                    _ => {}
                }
            }
            6 => fill = gradient(&mut data, &styles.colors).unwrap_or(fill),
            15 => xf.align.indent = u8::try_from(data.u16().unwrap_or(0)).unwrap_or(u8::MAX),
            _ => {}
        }
    }
    xf.fill = place(&mut styles.fills, fill);
    xf.border = place(&mut styles.borders, border);
    if let Some(color) = font {
        let font = Font { color, ..styles.font(xf.font).clone() };
        xf.font = place(&mut styles.fonts, font);
    }
    styles.xfs[number] = xf;
    Some(())
}

fn gradient(b: &mut Bytes, colors: &Colors) -> Option<Fill> {
    let path = b.u32()? == 1;
    let degree = b.f64()?;
    let inner = [b.f64()?, b.f64()?, b.f64()?, b.f64()?];
    let count = b.u32()?.min(256);
    let mut stops = Vec::new();
    for _ in 0..count {
        let (kind, value, at, tint) = (b.u16()?, b.u32()?, b.f64()?, b.f64()?);
        stops.push((at, numbered(u32::from(kind), tint, value, colors)));
    }
    let gradient = crate::style::Gradient { path, degree, inner, stops };
    (!gradient.stops.is_empty()).then(|| Fill::Gradient(gradient.into()))
}

/// What a conditional format changes (`DXFN`); the data goes on after it.
pub fn dxf(b: &mut Bytes, encoding: Encoding, styles: &mut Styles) -> Option<Dxf> {
    let (flags, more) = (b.u32()?, b.u16()?);
    let has = |bit: u32| flags >> bit & 1 != 0;
    let mut dxf = Dxf::default();
    if has(25) {
        dxf.format = Some(if more & 1 != 0 {
            let size = usize::from(b.u16()?);
            let code = encoding.text(&mut Bytes(b.take(size.checked_sub(2)?)?), true)?;
            styles.formats.push(crate::numfmt::Format::new(&code));
            styles.formats.len() as u32 - 1
        } else {
            b.u8()?;
            let id = u32::from(b.u8()?);
            styles.format(id)
        });
    }
    let colors = &styles.colors;
    if has(26) {
        let font = b.take(118)?;
        let (look, kept) = (u32_at(font, 68), u32_at(font, 88));
        let set = |at: usize| u32_at(font, at) == 0;
        if kept & 2 == 0 {
            dxf.italic = Some(look & 2 != 0);
        }
        if kept & 0x80 == 0 {
            dxf.strike = Some(look & 0x80 != 0);
        }
        if set(100) {
            dxf.bold = Some(u16_at(font, 72) >= 600);
        }
        if set(96) {
            dxf.underline = Some(underline_kind(font[76]));
        }
        let color = u32_at(font, 80);
        if color < 64 {
            dxf.color = Some(colors.indexed(color));
        }
    }
    if has(27) {
        b.take(8)?;
    }
    if has(28) {
        let (a, c) = (b.u32()?, b.u32()?);
        let line = |unset: u32, kind: u32, color: u32| match has(unset) {
            true => Line::default(),
            false => Line { kind: (kind & 0xF).min(13) as u8, color: icv(color, colors) },
        };
        dxf.border.left = line(10, a, a >> 16);
        dxf.border.right = line(11, a >> 4, a >> 23);
        dxf.border.top = line(12, a >> 8, c);
        dxf.border.bottom = line(13, a >> 12, c >> 7);
    }
    if has(29) {
        let (kind, both) = (b.u16()? >> 10, u32::from(b.u16()?));
        let (front, back) = (icv(both, colors), icv(both >> 7, colors));
        // A plain fill has its colour behind the pattern, other than in cells.
        dxf.fill = Some(match if has(16) { 1 } else { kind as u8 } {
            0 => Fill::None,
            1 => Fill::Solid(if has(18) { front } else { back }),
            kind => Fill::pattern(kind, front, back),
        });
    }
    if has(30) {
        b.take(2)?;
    }
    Some(dxf)
}
