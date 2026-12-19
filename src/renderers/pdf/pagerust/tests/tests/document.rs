//! Opening a file and asking for parts of its pages.

mod common;

use common::{one_page, path, pdf, read};
use pagerust::pagerust_interpret::InterpreterSettings;
use pagerust::pagerust_syntax::{DecryptionError, LoadPdfError};
use pagerust::{Area, Document, RenderSettings};

fn open(data: Vec<u8>) -> Document {
    Document::open(data, "", InterpreterSettings::default()).unwrap()
}

fn draw(document: &Document, page: usize, left: f64, top: f64, width: u16, height: u16) -> Vec<u8> {
    let area = Area { scale: 2.0, left, top, width, height };
    document.draw(page, &area, &RenderSettings::default()).data_as_u8_slice().to_vec()
}

#[test]
fn a_part_is_what_the_whole_page_shows_there() {
    let content = "1 0 0 rg 20 20 60 30 re f 0 0 1 RG 3 w 0 0 m 200 100 l S BT /F1 20 Tf 30 60 Td (Part) Tj ET";
    let document = open(one_page(content, "", &[]));
    let whole = draw(&document, 0, 0.0, 0.0, 400, 200);
    let part = draw(&document, 0, 50.0, 30.0, 120, 90);
    let mut different = 0;
    for (y, row) in part.chunks(120 * 4).enumerate() {
        let start = ((y + 30) * 400 + 50) * 4;
        let same = &whole[start..start + 120 * 4];
        different += row.iter().zip(same).filter(|(a, b)| a.abs_diff(**b) > 8).count();
    }
    assert_eq!(different, 0);
    assert!(part.chunks(4).any(|pixel| pixel == [255, 0, 0, 255]));
}

#[test]
fn the_longest_picture() {
    let document = open(one_page("0 0 200 100 re f", "", &[]));
    assert_eq!(draw(&document, 0, 0.0, 0.0, u16::MAX, 1).len() % 4, 0);
    assert_eq!(draw(&document, 0, 0.0, 0.0, 0, u16::MAX).len() % 4, 0);
}

#[test]
fn a_page_that_does_not_exist_is_white() {
    let document = open(one_page("0 0 200 100 re f", "", &[]));
    assert!(draw(&document, 9, 0.0, 0.0, 10, 10).iter().all(|value| *value == 255));
    assert!(document.text(9, 1.0).is_empty());
    assert!(document.links(9, 1.0).is_empty());
}

#[test]
fn a_part_outside_the_page_is_drawn_without_harm() {
    let document = open(one_page("0 0 200 100 re f", "", &[]));
    for (left, top) in [(-1e9, 0.0), (1e30, 1e30), (f64::NAN, 0.0), (0.0, f64::INFINITY)] {
        assert_eq!(draw(&document, 0, left, top, 8, 8).len(), 8 * 8 * 4);
    }
}

#[test]
fn passwords() {
    for kind in ["rc4_40", "rc4_128", "aes128", "aes256"] {
        let data = read(&format!("pdfs/custom/password_{kind}.pdf"));
        for password in ["sécret", "bøss"] {
            let document = Document::open(data.clone(), password, InterpreterSettings::default()).unwrap();
            assert_eq!(document.title().as_deref(), Some("Secret plan"), "{kind} {password}");
            assert_eq!(document.text(0, 1.0)[0].text, "Protected page\n", "{kind} {password}");
        }
        for password in ["", "secret", "Sécret", "你好", &"x".repeat(1000)] {
            let refused = Document::open(data.clone(), password, InterpreterSettings::default());
            assert!(
                matches!(refused, Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected))),
                "{kind} {password}"
            );
        }
    }
}

/// Files that are protected against changes only open without a password, whatever is typed.
#[test]
fn files_without_a_password() {
    let mut opened = 0;
    for entry in std::fs::read_dir(path("pdfs/custom")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if name.starts_with("encrypted_") {
            let data = read(&format!("pdfs/custom/{name}"));
            for password in ["", "needless"] {
                let file = Document::open(data.clone(), password, InterpreterSettings::default());
                assert!(!matches!(file, Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected))), "{name}");
                opened += usize::from(file.is_ok());
            }
        }
    }
    assert!(opened >= 20, "{opened}");
}

#[test]
fn title_and_author_in_any_encoding() {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [] /Count 0 >>".to_string(),
        "<< /Title <FEFF4F60597D> /Author (Andr\\351) >>".to_string(),
    ];
    let file = String::from_utf8(pdf(&objects)).unwrap().replace("/Root 1 0 R", "/Root 1 0 R /Info 3 0 R");
    let document = open(file.into_bytes());
    assert_eq!(document.title().as_deref(), Some("你好"));
    assert_eq!(document.author().as_deref(), Some("André"));
    assert_eq!(document.page_sizes().count(), 0);

    objects.truncate(2);
    assert_eq!(open(pdf(&objects)).title(), None);
}

/// The damaged file must open with one page that says "Found".
fn assert_found(data: Vec<u8>, what: &str) {
    let document = Document::open(data, "", InterpreterSettings::default());
    let document = document.unwrap_or_else(|error| panic!("{what}: {error:?}"));
    assert_eq!(document.page_sizes().collect::<Vec<_>>(), [(200.0, 100.0)], "{what}");
    assert_eq!(document.text(0, 1.0)[0].text, "Found\n", "{what}");
}

#[test]
fn pages_of_damaged_files_are_found() {
    let whole = String::from_utf8(one_page("BT /F1 20 Tf 30 60 Td (Found) Tj ET", "", &[])).unwrap();
    assert_found(whole.clone().into_bytes(), "whole");

    let replace = |from: &str, to: &str| whole.replacen(from, to, 1).into_bytes();
    assert_found(replace("/Kids [3 0 R]", "/Kids [9 0 R]"), "kids");
    assert_found(replace("/Kids [3 0 R]", "/Kads [3 0 R]"), "no kids");
    assert_found(replace("/Type /Catalog /Pages 2 0 R", "/Type /Catalog /Pages 8 0 R"), "no tree");
    assert_found(replace("1 0 obj", "1 0 xxx"), "no catalog");
    assert_found(replace("trailer", "tr"), "no trailer");
    assert_found(replace("startxref", "start"), "no table");
    assert_found(replace("%PDF-1.7", ""), "no header");
    assert_found([b"mail header\r\n\r\n".as_slice(), whole.as_bytes()].concat(), "moved");
    let cut = whole.find("xref").unwrap();
    assert_found(whole.as_bytes()[..cut].to_vec(), "cut");
}

#[test]
fn pages_found_among_the_objects_know_what_they_inherit() {
    let objects = [
        "<< /Type /Catalog /Pages 9 0 R >>".to_string(),
        "<< /Type /Pages /Parent 3 0 R /MediaBox [0 0 300 400] /Kids [4 0 R] >>".into(),
        "<< /Type /Pages /Parent 2 0 R /MediaBox [0 0 1 1] /Rotate 90 /Kids [2 0 R] >>".into(),
        "<< /Type /Page /Parent 2 0 R >>".into(),
        // A note also has contents, but is no page.
        "<< /Type /Annot /Subtype /Text /Contents (note) >>".into(),
    ];
    let sizes: Vec<_> = open(pdf(&objects)).page_sizes().collect();
    assert_eq!(sizes, [(400.0, 300.0)]);
}

#[test]
fn files_that_are_no_pdf() {
    for data in [&b""[..], b"%PDF-1.7", b"PK\x03\x04", b"<< >>", b"trailer << /Root 1 0 R >>", &[0; 5000]] {
        let file = Document::open(data.to_vec(), "", InterpreterSettings::default());
        assert!(matches!(file, Err(LoadPdfError::Invalid)), "{data:?}");
    }
}
