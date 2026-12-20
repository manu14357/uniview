//! Opening a file and asking for parts of its pages.

mod common;

use common::{one_page, path, pdf, read, settings, stream};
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

/// How many pixels of a page are dark.
fn ink(document: &Document) -> usize {
    draw(document, 0, 0.0, 0.0, 200, 200).chunks(4).filter(|pixel| pixel[0] < 144).count()
}

#[test]
fn damaged_words_do_not_lose_the_page() {
    let content = stream("", "10 10 50 50 re f");
    for (kids, page) in [
        ("[3 0 R]", "/CropBox [0.000.00 200 100]"),
        ("[3 0R]", ""),
        ("[7R 3 0 R nul]", "/Fo R"),
        ("[3 0 R]", "/Rotate 0x /Trapped tru /Group 12abc"),
        ("[3 0 R]", "/ArtBox [0.0 0.0595.0 84.0]0 R"),
    ] {
        let document = open(pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            format!("<< /Type /Pages /Count 1 /Kids {kids} >>"),
            format!("<< /Type /Page /Parent 2 0 R {page} /MediaBox [0 0 100 100] /Contents 4 0R >>"),
            content.clone(),
        ]));
        assert_eq!(document.page_sizes().count(), 1, "{kids} {page}");
        assert_eq!(ink(&document), 10_000, "{kids} {page}");
    }
}

#[test]
fn a_form_without_a_box_is_drawn() {
    let form = stream("/Type /XObject /Subtype /Form", "10 10 50 50 re f");
    let document = open(one_page("/X0 Do", "/Resources << /XObject << /X0 6 0 R >> >>", &[&form]));
    assert_eq!(ink(&document), 10_000);
}

#[test]
fn a_font_of_an_unknown_kind_is_read_as_what_it_looks_like() {
    for subtype in ["/Subtype /Tye1", "/Subtype 5", ""] {
        let font = format!("<< /Type /Font /BaseFont /Times-Roman {subtype} >>");
        let page = "/Resources << /Font << /F1 6 0 R >> >>";
        let file = one_page("BT /F1 40 Tf 10 20 Td (Hello) Tj ET", page, &[&font]);
        let document = Document::open(file, "", settings()).unwrap();
        let run = &document.text(0, 1.0)[0];
        assert_eq!(run.text, "Hello\n", "{subtype}");
        // The width of the letters in Times, not in Helvetica.
        assert!((run.width - 88.9).abs() < 1.0, "{subtype} {}", run.width);
        assert!(ink(&document) > 500, "{subtype} {}", ink(&document));
    }
}

#[test]
fn thin_lines_of_a_pattern_are_visible() {
    let pattern = stream(
        "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 10 10] /XStep 10 /YStep 10 /Resources << >>",
        "0 w 5.25 0 m 5.25 10 l S",
    );
    let page = "/Resources << /Pattern << /P0 6 0 R >> >>";
    let document = open(one_page("/Pattern cs /P0 scn 0 0 200 100 re f", page, &[&pattern]));
    assert!(ink(&document) > 1500, "{}", ink(&document));
}

#[test]
fn an_image_drawn_again_looks_the_same() {
    let image = |dict: &str, pixels: &str| {
        stream(&format!("/Type /XObject /Subtype /Image /BitsPerComponent 8 /Filter /ASCIIHexDecode {dict}"), pixels)
    };
    let rgb = "/Width 4 /Height 2 /ColorSpace /DeviceRGB";
    let pixels = "ff0000 00ff00 0000ff ffffff 000000 ffff00 00ffff ff00ff>";
    let page = "/Resources << /XObject << /X0 6 0 R >> >>";
    // Larger than its pixels, and smaller.
    for place in ["90 0 0 90 5 5 cm", "1.5 0 0 0.6 20 20 cm"] {
        for (dict, mask) in [
            (rgb.to_string(), String::new()),
            // Masks of the same size, of another size, and one that hides nothing.
            (format!("{rgb} /SMask 7 0 R"), image("/Width 4 /Height 2 /ColorSpace /DeviceGray", "00 40 80 ff ff 80 40 00>")),
            (format!("{rgb} /SMask 7 0 R"), image("/Width 2 /Height 1 /ColorSpace /DeviceGray", "00 ff>")),
            (format!("{rgb} /SMask 7 0 R"), image("/Width 1 /Height 1 /ColorSpace /DeviceGray", "ff>")),
        ] {
            let file = one_page(&format!("{place} /X0 Do"), page, &[&image(&dict, pixels), &mask]);
            let document = open(file.clone());
            let first = draw(&document, 0, 0.0, 0.0, 200, 200);
            assert!(first.chunks(4).any(|pixel| pixel != [255; 4]), "{place} {dict}");
            assert_eq!(first, draw(&document, 0, 0.0, 0.0, 200, 200), "{place} {dict}");
            let part = draw(&document, 0, 10.0, 20.0, 50, 50);
            assert_eq!(part, draw(&open(file), 0, 10.0, 20.0, 50, 50), "{place} {dict}");
        }
    }
}

#[test]
fn a_stencil_shown_again_has_its_own_color_size_and_opacity() {
    let page = "/Resources << /ExtGState << /Half << /ca 0.5 >> >> /XObject << /X0 6 0 R /X1 7 0 R >> >>";
    let stencil = |more: &str| {
        stream(&format!("/Type /XObject /Subtype /Image /ImageMask true /Width 8 /Height 4 /BitsPerComponent 1 /Filter /ASCIIHexDecode {more}"), "f0 0f aa 55>")
    };
    let objects = [stencil(""), stencil("/Decode [1 0]")];
    let file = |content: &str| one_page(content, page, &[&objects[0], &objects[1]]);
    let inline = |bits: &str, more: &str| format!("BI /IM true /W 8 /H 4 /BPC 1 /F /AHx {more} ID {bits}> EI");
    // Each differs from another one in a single thing.
    let shown = [
        "1 0 0 rg 20 0 0 20 5 5 cm /X0 Do".to_string(),
        "0 0 1 rg 20 0 0 20 5 5 cm /X0 Do".into(),
        "1 0 0 rg 4 0 0 2.5 5 5 cm /X0 Do".into(),
        "1 0 0 rg /Half gs 20 0 0 20 5 5 cm /X0 Do".into(),
        "1 0 0 rg 20 0 0 20 5 5 cm /X1 Do".into(),
        format!("1 0 0 rg 20 0 0 20 5 5 cm {}", inline("f0 0f aa 55", "")),
        format!("1 0 0 rg 20 0 0 20 5 5 cm {}", inline("f0 0f aa 00", "")),
        format!("1 0 0 rg 20 0 0 20 5 5 cm {}", inline("f0 0f aa 55", "/D [1 0]")),
    ];
    let alone: Vec<_> = shown.iter().map(|one| draw(&open(file(one)), 0, 0.0, 0.0, 50, 200)).collect();
    for (i, one) in alone.iter().enumerate() {
        assert!(one.chunks(4).any(|pixel| pixel != [255; 4]), "{i}");
        // The same picture as an object and in the page: 0 and 5, 4 and 7.
        for (j, other) in alone.iter().enumerate().skip(i + 1) {
            assert_eq!(one == other, [(0, 5), (4, 7)].contains(&(i, j)), "{i} {j}");
        }
    }

    // All on one page, next to each other.
    let content: Vec<_> = shown.iter().enumerate().map(|(i, one)| format!("q 1 0 0 1 {} 0 cm {one} Q", i * 25)).collect();
    let document = open(file(&content.join("\n")));
    for _ in 0..2 {
        for (i, one) in alone.iter().enumerate() {
            assert!(*one == draw(&document, 0, i as f64 * 50.0, 0.0, 50, 200), "{i}");
        }
    }
}

#[test]
fn a_mask_that_hides_nothing_changes_nothing() {
    let image = |dict: &str, pixels: &str| {
        stream(&format!("/Type /XObject /Subtype /Image /Width 2 /Height 1 /BitsPerComponent 8 /Filter /ASCIIHexDecode {dict}"), pixels)
    };
    let drawn = |dict: &str| {
        let image_stream = image(&format!("/ColorSpace /DeviceRGB {dict}"), "ff0000 0000ff>");
        let mask = image("/ColorSpace /DeviceGray", "ff ff>");
        let page = "/Resources << /XObject << /X0 6 0 R >> >>";
        let file = one_page("80 0 0 80 10 10 cm /X0 Do", page, &[&image_stream, &mask]);
        draw(&open(file), 0, 0.0, 0.0, 200, 200)
    };
    assert_eq!(drawn(""), drawn("/SMask 7 0 R"));
}

#[test]
fn a_color_space_that_the_page_names_is_read_for_every_page() {
    let image = stream(
        "/Type /XObject /Subtype /Image /Width 1 /Height 1 /BitsPerComponent 8 /ColorSpace /Mine /Filter /ASCIIHexDecode",
        "00>",
    );
    let page = |color: &str| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 5 0 R /Resources << /XObject << /X0 6 0 R >> \
             /ColorSpace << /Mine [/Indexed /DeviceRGB 0 <{color}>] >> >> >>"
        )
    };
    let document = open(pdf(&[
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".into(),
        page("ff0000"),
        page("0000ff"),
        stream("", "100 0 0 100 0 0 cm /X0 Do"),
        image,
    ]));
    assert_eq!(draw(&document, 0, 50.0, 50.0, 1, 1), [255, 0, 0, 255]);
    assert_eq!(draw(&document, 1, 50.0, 50.0, 1, 1), [0, 0, 255, 255]);
}

/// What is left of a cut file can be pages without any content.
#[test]
fn files_of_which_nothing_is_left() {
    const LOST: &str = "this is no deflate data";
    let is_lost = |contents: &str, others: &str, data: &str| {
        let file = pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_string(),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 9 9] /Contents {contents} >>"),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 9 9] {others} >>"),
            stream("/Filter /FlateDecode", data),
            stream("", "0 0 9 9 re f"),
            stream("", ""),
            stream("", "\n                              \n"),
        ]);
        Document::open(file, "", InterpreterSettings::default()).unwrap().is_lost()
    };
    assert!(is_lost("5 0 R", "/Contents [5 0 R 5 0 R]", LOST));
    assert!(is_lost("5 0 R", "/Contents 99 0 R", LOST));
    // Something is left, or there never was anything.
    assert!(!is_lost("5 0 R", "/Contents 6 0 R", LOST));
    assert!(!is_lost("5 0 R", "/Contents [5 0 R 6 0 R]", LOST));
    assert!(!is_lost("5 0 R", "", LOST));
    assert!(!is_lost("5 0 R", "/Contents 7 0 R", LOST));
    assert!(!is_lost("5 0 R", "/Contents []", LOST));
    assert!(!is_lost("5 0 R", "/Contents 5 0 R /Annots []", LOST));
    assert!(!is_lost("5 0 R", "/Contents 5 0 R", ""));
    // The same for an empty page whose contents are compressed, or a line break.
    assert!(!is_lost("5 0 R", "/Contents 5 0 R", "x\u{1}\u{3}\0\0\0\0\u{1}"));
    assert!(!is_lost("8 0 R", "/Contents [8 0 R 7 0 R]", LOST));
}

#[test]
fn passwords() {
    for kind in ["rc4_40", "rc4_128", "aes128", "aes256", "length_too_long", "length_in_bytes"] {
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
