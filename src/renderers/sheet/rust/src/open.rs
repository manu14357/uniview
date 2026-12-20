//! Finds out what kind of spreadsheet a file is. Its content decides; the
//! ending of its name only helps with text files.

use uniview_cfb::{decrypt_office, is_compound_file, CompoundFile, Error, Kind};

use crate::book::{refused, Book, Source};
use crate::parts::Parts;
use crate::{html, ods, text, xls, xlsx, xml2003};

type Workbook = (Book, Box<dyn Source>);

/// Read the list of sheets and what they have in common. `kind` is the format
/// the viewer expects, such as `xlsx` or `tsv`.
pub fn open(data: Vec<u8>, kind: &str) -> Result<Workbook, String> {
    if data.is_empty() {
        return Err(refused::EMPTY.into());
    }
    if data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06") {
        let parts = Parts::open(data).ok_or(refused::DAMAGED)?;
        return if ods::is_document(&parts) { ods::open(parts) } else { xlsx::open(parts) };
    }
    if is_compound_file(&data) {
        return compound(data);
    }
    if xls::old::is_stream(&data) {
        return xls::old::open(data);
    }
    if !is_text(&data) {
        return Err(refused::NOT_A_SHEET.into());
    }
    if xml2003::is_workbook(&data) {
        return xml2003::open(data);
    }
    if ods::is_flat(&data) {
        return ods::open_flat(data);
    }
    // A text with separators may begin with a bracket as well.
    if !matches!(kind, "csv" | "tsv") && html::is_page(&data) {
        return Ok(html::open(data));
    }
    Ok(text::open(data, (kind == "tsv").then_some(b'\t')))
}

/// The container of old workbooks and of protected new ones.
fn compound(data: Vec<u8>) -> Result<Workbook, String> {
    let file = CompoundFile::open(data).map_err(|_| refused::DAMAGED)?;
    match Kind::of(&file) {
        // Excel protects some workbooks with a password that it knows itself.
        Kind::Protected => match decrypt_office(&file, None) {
            Ok(inside) => xlsx::open(Parts::open(inside).ok_or(refused::DAMAGED)?),
            Err(Error::Password(_)) => Err(refused::PASSWORD.into()),
            Err(error) => Err(error.to_string()),
        },
        Kind::RightsManaged => Err(refused::RIGHTS.into()),
        Kind::Excel => xls::open(&file, "Workbook"),
        Kind::ExcelOld => xls::open(&file, "Book"),
        _ => Err(refused::NOT_A_SHEET.into()),
    }
}

/// No text has many control characters; UTF-16 has zeros, but a mark or a pattern as well.
fn is_text(data: &[u8]) -> bool {
    if data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    let sample = &data[..data.len().min(4096)];
    let zeros = |from: usize| sample.iter().skip(from).step_by(2).filter(|&&b| b == 0).count();
    let (even, odd) = (zeros(0), zeros(1));
    let wide = (even == 0) != (odd == 0) && even.max(odd) * 10 > sample.len() / 2 * 7;
    let strange = sample.iter().filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C | 0x1A | 0x1B)).count();
    wide || strange * 100 <= sample.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(data: &[u8], kind: &str) -> String {
        open(data.to_vec(), kind).map(|_| ()).unwrap_err()
    }

    #[test]
    fn what_is_refused_and_why() {
        assert!(error(b"", "xlsx").starts_with("[empty]"));
        assert!(error(b"PK\x03\x04 and nothing more", "xlsx").starts_with("[damaged]"));
        let noise: Vec<u8> = (0..2000u32).map(|i| (i * 7919 % 251) as u8).collect();
        assert!(error(&noise, "csv").starts_with("[unsupported]"));
    }

    #[test]
    fn text_by_any_name() {
        for kind in ["csv", "xls", "xlsx"] {
            assert!(open(b"a,b\n1,2\n".to_vec(), kind).is_ok());
        }
        let wide: Vec<u8> = "a;b\r\n1;2\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(open(wide, "csv").is_ok());
    }
}
