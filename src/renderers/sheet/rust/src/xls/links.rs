//! Hyperlinks of `.xls` ([MS-OSHARED] 2.3.7).

use uniview_cfb::text::decode_windows_1252;
use uniview_opc::relationships::is_safe_link;

use crate::bytes::{utf16, Bytes};
use crate::grid::Range;
use crate::sheet::Link;

const ADDRESS: [u8; 4] = [0xE0, 0xC9, 0xEA, 0x79];
const FILE: [u8; 4] = [0x03, 0x03, 0x00, 0x00];

/// The range that `.xls` writes as two rows and two columns.
pub fn range(b: &mut Bytes) -> Option<Range> {
    let (r0, r1, c0, c1) = (b.u16()?, b.u16()?, b.u16()?, b.u16()?);
    Range { r0: r0.into(), c0: c0.into(), r1: r1.into(), c1: c1.into() }.checked()
}

/// A text with its number of characters in front and a zero at the end.
fn counted(b: &mut Bytes) -> Option<String> {
    let length = (b.u32()? as usize).checked_mul(2)?;
    b.take(length).map(utf16)
}

/// The record `HLink`. Links to files of the computer are not kept.
pub fn read(data: &[u8]) -> Option<Link> {
    let mut b = Bytes(data);
    let range = range(&mut b)?;
    b.take(16 + 4)?;
    let flags = b.u32()?;
    if flags & 0x14 != 0 {
        counted(&mut b)?; // the text that was shown, which the cell has anyway
    }
    if flags & 0x80 != 0 {
        counted(&mut b)?;
    }
    let mut address = None;
    if flags & 1 != 0 {
        if flags & 0x100 != 0 {
            address = Some(counted(&mut b)?);
        } else {
            let kind = b.take(16)?;
            if kind.starts_with(&ADDRESS) {
                let length = b.u32()? as usize;
                let text = utf16(b.take(length)?);
                // A signature of 24 bytes may follow the zero at the end.
                address = Some(text.split('\0').next().unwrap_or("").to_string());
            } else if kind.starts_with(&FILE) {
                b.u16()?;
                let length = b.u32()? as usize;
                address = Some(decode_windows_1252(b.take(length)?).trim_end_matches('\0').to_string());
                b.take(24)?;
                let length = b.u32()? as usize;
                b.take(length)?;
            }
        }
    }
    let place = if flags & 8 != 0 { counted(&mut b) } else { None };
    let is_local = address.is_none();
    let address = address.filter(|address| is_safe_link(address)).map(|address| match &place {
        Some(place) => format!("{address}#{place}"),
        None => address,
    });
    let place = place.filter(|_| is_local);
    (address.is_some() || place.is_some()).then(|| Link { range, address, place, tooltip: String::new() })
}

/// The record `HLinkTooltip`, which belongs to one of the links.
pub fn tooltip(data: &[u8], links: &mut [Link]) -> Option<()> {
    let mut b = Bytes(data);
    b.u16()?;
    let range = range(&mut b)?;
    let link = links.iter_mut().rev().find(|link| link.range == range)?;
    link.tooltip = utf16(b.0);
    Some(())
}
