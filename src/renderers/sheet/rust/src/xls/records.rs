//! The stream of an `.xls` file: records with a number, a length and data.
//! What is longer than a record goes on in `CONTINUE` records.

use std::borrow::Cow;

use uniview_cfb::{BinaryKey, Error, XorKey};

use crate::bytes::{u16_at, Bytes};

pub const CONTINUE: u16 = 0x3C;
pub const EOF: u16 = 0x0A;
pub const FILE_PASS: u16 = 0x2F;

/// The beginning of a part of the stream; old versions have numbers of their own.
pub fn is_beginning(id: u16) -> bool {
    matches!(id, 0x0009 | 0x0209 | 0x0409 | 0x0809)
}

#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    pub id: u16,
    pub data: &'a [u8],
    /// Where the record and the one after it are in the stream.
    pub at: usize,
    pub end: usize,
}

/// The record at a place of the stream. One that is cut off is given as far as it goes.
pub fn record(stream: &[u8], at: usize) -> Option<Record<'_>> {
    let mut b = Bytes(stream.get(at..)?);
    let (id, length) = (b.u16()?, usize::from(b.u16()?));
    let length = length.min(b.0.len());
    Some(Record { id, data: &b.0[..length], at, end: at + 4 + length })
}

/// All records from a place on.
pub fn records(stream: &[u8], mut at: usize) -> impl Iterator<Item = Record<'_>> {
    std::iter::from_fn(move || {
        let found = record(stream, at)?;
        at = found.end;
        Some(found)
    })
}

/// The data of a record and of those that continue it.
pub fn pieces<'a>(stream: &'a [u8], first: &Record<'a>) -> Vec<&'a [u8]> {
    let more = records(stream, first.end).take_while(|r| r.id == CONTINUE).map(|r| r.data);
    std::iter::once(first.data).chain(more).collect()
}

/// The same in one piece, for data that ignores where it was cut.
pub fn whole<'a>(stream: &'a [u8], first: &Record<'a>) -> Cow<'a, [u8]> {
    match record(stream, first.end) {
        Some(next) if next.id == CONTINUE => Cow::Owned(pieces(stream, first).concat()),
        _ => Cow::Borrowed(first.data),
    }
}

/// Decrypt the stream of a protected file in place. Files that Excel protects
/// with a password it knows itself open without one.
pub fn decrypt(stream: &mut [u8], biff8: bool, password: Option<&str>) -> Result<(), Error> {
    let Some(pass) = records(stream, 0).take_while(|r| r.id != EOF).find(|r| r.id == FILE_PASS) else { return Ok(()) };
    let (info, start) = (pass.data.to_vec(), pass.end);
    enum Key {
        Stream(BinaryKey),
        Xor(XorKey),
    }
    let key = match (biff8, u16_at(&info, 0)) {
        (true, 1) => Key::Stream(BinaryKey::open(info.get(2..).unwrap_or(&[]), password)?),
        (true, _) => Key::Xor(XorKey::open(u16_at(&info, 2), u16_at(&info, 4), password)?),
        (false, key) => Key::Xor(XorKey::open(key, u16_at(&info, 2), password)?),
    };
    let mut at = start;
    while let Some(Record { id, end, .. }) = record(stream, at) {
        // Programs must find the parts of the stream without the key.
        let plain = match id {
            id if is_beginning(id) => usize::MAX,
            0xE1 | 0x194 | 0x195 | 0x196 | 0x138 => usize::MAX,
            0x85 => 4,
            _ => 0,
        };
        let from = at + 4;
        let data = &mut stream[from..end];
        if plain < data.len() {
            match &key {
                Key::Stream(key) => key.decrypt(from + plain, 1024, &mut data[plain..]),
                Key::Xor(key) => {
                    // Its turns go by the length of the whole record.
                    let kept = data[..plain].to_vec();
                    key.decrypt(from, data);
                    data[..plain].copy_from_slice(&kept);
                }
            }
        }
        at = end;
    }
    Ok(())
}
