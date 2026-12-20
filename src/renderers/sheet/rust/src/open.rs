//! Finds out what kind of spreadsheet a file is. Its content decides; the
//! ending of its name only helps with text files.

use uniview_cfb::{decrypt_office, is_compound_file, CompoundFile, Error, Kind};

use crate::book::{refused, Book, Source};
use crate::parts::Parts;
use crate::{html, ods, text, xls, xlsx, xml2003};

type Workbook = (Book, Box<dyn Source>);

/// Read the list of sheets and what they have in common. `kind` is the format
/// the viewer expects, such as `xlsx` or `tsv`. Refuses a protected file with
/// the code `password` unless the right one is given.
pub fn open(data: Vec<u8>, kind: &str, password: Option<&str>) -> Result<Workbook, String> {
    if data.is_empty() {
        return Err(refused::EMPTY.into());
    }
    if data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06") {
        let parts = Parts::open(data).ok_or(refused::DAMAGED)?;
        return if ods::is_document(&parts) { ods::open(parts) } else { xlsx::open(parts) };
    }
    if is_compound_file(&data) {
        return compound(data, password);
    }
    if xls::old::is_stream(&data) {
        return xls::old::open(data, password);
    }
    if let Some(program) = other_program(&data) {
        return Err(format!("[unsupported] This is {program}. Open it in Excel or LibreOffice and save it as .xlsx."));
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
fn compound(data: Vec<u8>, password: Option<&str>) -> Result<Workbook, String> {
    let file = CompoundFile::open(data).map_err(|_| refused::DAMAGED)?;
    match Kind::of(&file) {
        // Excel protects some workbooks with a password that it knows itself.
        Kind::Protected => match decrypt_office(&file, password) {
            Ok(inside) => xlsx::open(Parts::open(inside).ok_or(refused::DAMAGED)?),
            Err(Error::Password(_)) => Err(refused::password(password).into()),
            Err(error) => Err(error.to_string()),
        },
        Kind::RightsManaged => Err(refused::RIGHTS.into()),
        Kind::Excel => xls::open(&file, "Workbook", password),
        Kind::ExcelOld => xls::open(&file, "Book", password),
        _ => Err(refused::NOT_A_SHEET.into()),
    }
}

/// Files that Excel opens by any name, although they are not its own.
fn other_program(data: &[u8]) -> Option<&'static str> {
    let byte = |at: usize| data.get(at).copied().unwrap_or(0);
    let starts = |start: &[u8]| data.get(..start.len()).is_some_and(|found| found.eq_ignore_ascii_case(start));
    if data.starts_with(&[0, 0, 2, 0]) || data.starts_with(&[0, 0, 0x1A, 0]) {
        return Some("a file of Lotus 1-2-3 or Quattro Pro");
    }
    if starts(b"{\\rtf") {
        return Some("a text document (RTF), not a spreadsheet");
    }
    if starts(b"TABLE\r\n0,1") || starts(b"TABLE\n0,1") {
        return Some("a file in the old exchange format DIF");
    }
    // Lists separated by semicolons often begin with a column named ID.
    let head = &data[..data.len().min(4096)];
    if starts(b"ID;P") && [&b"\nC;"[..], b"\nF;", b"\nP;", b"\nB;"].iter().any(|line| memchr::memmem::find(head, line).is_some()) {
        return Some("a file in the old exchange format SYLK");
    }
    let header = usize::from(u16::from_le_bytes([byte(8), byte(9)]));
    let is_table = matches!(byte(0), 0x02 | 0x03 | 0x30 | 0x31 | 0x43 | 0x63 | 0x83 | 0x8B | 0xCB | 0xF5 | 0xFB);
    let has_date = (1..=12).contains(&byte(2)) && (1..=31).contains(&byte(3));
    if is_table && has_date && header > 32 && (byte(header - 1) == 0x0D || byte(header.saturating_sub(264)) == 0x0D) {
        return Some("a database table (dBase or FoxPro)");
    }
    None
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
        open(data.to_vec(), kind, None).map(|_| ()).unwrap_err()
    }

    #[test]
    fn what_is_refused_and_why() {
        assert!(error(b"", "xlsx").starts_with("[empty]"));
        assert!(error(b"PK\x03\x04 and nothing more", "xlsx").starts_with("[damaged]"));
        let noise: Vec<u8> = (0..2000u32).map(|i| (i * 7919 % 251) as u8).collect();
        assert!(error(&noise, "csv").starts_with("[unsupported]"));
    }

    #[test]
    fn files_of_other_programs_are_named() {
        let mut table = vec![3, 99, 12, 31, 1, 0, 0, 0, 65, 0, 4, 0];
        table.resize(64, 0);
        table.extend(b"\r abc");
        let files: [(&[u8], &str); 6] = [
            (&[0, 0, 2, 0, 6, 4, 6, 0], "Lotus"),
            (&[0, 0, 0x1A, 0, 0, 16, 4, 0], "Lotus"),
            (b"{\\rtf1\\ansi hello}", "RTF"),
            (b"TABLE\r\n0,1\r\n\"EXCEL\"\r\n", "DIF"),
            (b"ID;PWXL;N;E\r\nP;PGeneral\r\nC;Y1;X1;K1\r\nE\r\n", "SYLK"),
            (&table, "dBase"),
        ];
        for (data, name) in files {
            let message = error(data, "xls");
            assert!(message.starts_with("[unsupported]") && message.contains(name), "{message}");
        }
        assert!(open(b"ID;Price\n1;2\n".to_vec(), "csv", None).is_ok());
        assert!(open(b"TABLE,0,1\n".to_vec(), "csv", None).is_ok());
    }

    #[test]
    fn text_by_any_name() {
        for kind in ["csv", "xls", "xlsx"] {
            assert!(open(b"a,b\n1,2\n".to_vec(), kind, None).is_ok());
        }
        let wide: Vec<u8> = "a;b\r\n1;2\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(open(wide, "csv", None).is_ok());
    }
}
