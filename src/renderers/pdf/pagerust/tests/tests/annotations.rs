//! Form fields and markings, with and without a drawing in the file.

mod common;

use common::{pdf, settings, stream};
use pagerust::{Area, Document, RenderSettings};

/// A page of 200 by 100 points with one annotation. `form` adds entries to the form of the file.
fn open(annotation: &str, form: &str, more: &[&str]) -> Document {
    let mut objects = vec![
        format!(
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [4 0 R] /DA (/Helv 0 Tf 0 g) \
             /DR << /Font << /Helv 5 0 R >> >> {form} >> >>"
        ),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Annots [4 0 R] >>".to_string(),
        format!("<< /Type /Annot {annotation} >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    ];
    objects.extend(more.iter().map(ToString::to_string));
    Document::open(pdf(&objects), "", settings()).unwrap()
}

struct Picture(Vec<u8>);

impl Picture {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let start = (y * 200 + x) * 4;
        [self.0[start], self.0[start + 1], self.0[start + 2]]
    }

    /// Whether anything is drawn in a part of the page.
    fn has_ink(&self, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> bool {
        y.into_iter()
            .any(|y| x.clone().any(|x| self.at(x, y).iter().any(|value| *value < 200)))
    }

    fn is_blank(&self) -> bool {
        !self.has_ink(0..200, 0..100)
    }
}

fn draw(document: &Document) -> Picture {
    let area = Area {
        scale: 1.0,
        left: 0.0,
        top: 0.0,
        width: 200,
        height: 100,
    };
    let pixmap = document.draw(0, &area, &RenderSettings::default());
    Picture(pixmap.data_as_u8_slice().to_vec())
}

fn field_text(annotation: &str, form: &str, more: &[&str]) -> String {
    let runs = open(annotation, form, more).text(0, 1.0);
    runs.into_iter().map(|run| run.text).collect()
}

const FIELD: &str = "/Subtype /Widget /FT /Tx /Rect [10 40 190 60]";

#[test]
fn a_filled_in_field() {
    let field = format!("{FIELD} /V (Ms. M\\374ller)");
    assert_eq!(field_text(&field, "", &[]), "Ms. Müller\n");
    let picture = draw(&open(&field, "", &[]));
    assert!(picture.has_ink(12..60, 40..60));
    assert!(!picture.has_ink(100..200, 0..100));
}

#[test]
fn nothing_to_show() {
    for field in [
        FIELD.to_string(),
        format!("{FIELD} /V ()"),
        format!("{FIELD} /V (secret) /Ff 8192"),
        format!("{FIELD} /V (hidden) /F 2"),
        format!("{FIELD} /V (only for printing) /F 32"),
        "/Subtype /Widget /FT /Sig /Rect [10 40 190 60] /V << >>".to_string(),
        "/Subtype /Widget /FT /Tx /Rect [10 40 10 40] /V (no room)".to_string(),
        "/Subtype /Widget /Rect [10 40 190 60] /V (no type)".to_string(),
        "/Subtype /Popup /Rect [10 40 190 60] /Contents (note)".to_string(),
        "/Subtype /Highlight /C [] /Rect [10 40 190 60]".to_string(),
    ] {
        assert!(draw(&open(&field, "", &[])).is_blank(), "{field}");
    }
}

#[test]
fn alignment_and_size() {
    let right = open(&format!("{FIELD} /V (12.50) /Q 2 /DA (/Helv 10 Tf 1 0 0 rg)"), "", &[]);
    let run = &right.text(0, 1.0)[0];
    assert!((run.origin.x + run.width - 188.0).abs() < 0.1);
    assert!((run.height - 10.0).abs() < 0.01);

    let centred = open(&format!("{FIELD} /V (12.50) /Q 1"), "", &[]);
    let run = &centred.text(0, 1.0)[0];
    assert!((run.origin.x + run.width / 2.0 - 100.0).abs() < 0.1);

    // The size that fits: a long text is made small enough.
    let long = open(&format!("{FIELD} /V ({})", "long ".repeat(30)), "", &[]);
    assert!(long.text(0, 1.0)[0].width <= 177.0);
}

#[test]
fn several_lines() {
    let field = "/Subtype /Widget /FT /Tx /Ff 4096 /Rect [10 10 110 90] /DA (/Helv 10 Tf) \
                 /V (A first line that is too long for the field\\rsecond)";
    let text = field_text(field, "", &[]);
    let lines: Vec<_> = text.lines().collect();
    assert!(lines.len() >= 3, "{lines:?}");
    assert_eq!(lines.last(), Some(&"second"));
    assert_eq!(
        text.split_whitespace().collect::<Vec<_>>().join(" "),
        "A first line that is too long for the field second"
    );
}

#[test]
fn one_cell_for_each_character() {
    let field = "/Subtype /Widget /FT /Tx /Ff 16777216 /MaxLen 5 /Rect [0 40 200 60] /V (A1B)";
    let runs = open(field, "", &[]).text(0, 1.0);
    let middles: Vec<_> = runs.iter().map(|run| run.origin.x + run.width / 2.0).collect();
    assert_eq!(middles.len(), 3);
    for (middle, expected) in middles.iter().zip([20.0, 60.0, 100.0]) {
        assert!((middle - expected).abs() < 1.0, "{middles:?}");
    }
}

#[test]
fn values_of_the_parent_and_of_choices() {
    let parent = ["<< /FT /Tx /V (From above) /DA (/Helv 9 Tf 0 g) >>"];
    let field = "/Subtype /Widget /Parent 6 0 R /Rect [10 40 190 60]";
    assert_eq!(field_text(field, "", &parent), "From above\n");

    let own_parent = ["<< /Parent 6 0 R >>"];
    assert_eq!(field_text(field, "", &own_parent), "");

    let combo = "/Subtype /Widget /FT /Ch /Ff 131072 /Rect [10 40 190 60] /V (DE) \
                 /Opt [[(FR) (France)] [(DE) (Germany)]]";
    assert_eq!(field_text(combo, "", &[]), "Germany\n");
}

#[test]
fn check_boxes_without_a_drawing() {
    let on = "/Subtype /Widget /FT /Btn /Rect [10 40 30 60] /AS /Yes";
    assert!(draw(&open(on, "", &[])).has_ink(10..30, 40..60));
    let off = "/Subtype /Widget /FT /Btn /Rect [10 40 30 60] /AS /Off";
    assert!(draw(&open(off, "", &[])).is_blank());
}

#[test]
fn a_drawing_in_the_file_is_kept() {
    let drawn = stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 180 20] /Resources << /Font << /Helv 5 0 R >> >>",
        "BT /Helv 10 Tf 2 6 Td (as drawn) Tj ET",
    );
    let field = format!("{FIELD} /V (value) /AP << /N 6 0 R >>");
    assert_eq!(field_text(&field, "/NeedAppearances true", &[&drawn]), "as drawn\n");

    // A box without the value, which a program left for the viewer to draw.
    let empty = stream("/Type /XObject /Subtype /Form /BBox [0 0 180 20]", "0.5 g 0 0 5 5 re f");
    assert_eq!(field_text(&field, "/NeedAppearances true", &[&empty]), "value\n");
    assert_eq!(field_text(&field, "", &[&empty]), "");
}

#[test]
fn turned_field() {
    let field = "/Subtype /Widget /FT /Tx /Rect [90 10 110 90] /V (Up) /MK << /R 90 /BC [0 0 1] >>";
    let document = open(field, "", &[]);
    let runs = document.text(0, 1.0);
    assert_eq!(runs[0].text, "Up\n");
    assert!((runs[0].angle + 90.0).abs() < 0.01);
    let picture = draw(&document);
    assert_eq!(picture.at(90, 50), [0, 0, 255]);
    assert_eq!(picture.at(109, 50), [0, 0, 255]);
}

#[test]
fn markings_without_a_drawing() {
    let black = [0, 0, 0];
    let marking = |annotation: &str| draw(&open(annotation, "", &[]));

    let square = marking("/Subtype /Square /Rect [10 10 60 60] /C [1 0 0] /IC [0 1 0] /BS << /W 4 >>");
    assert_eq!(square.at(12, 50), [255, 0, 0]);
    assert_eq!(square.at(30, 60), [0, 255, 0]);

    let circle = marking("/Subtype /Circle /Rect [10 10 60 60] /C [] /IC [0 0 1]");
    assert_eq!(circle.at(35, 65), [0, 0, 255]);
    assert_eq!(circle.at(12, 42), [255, 255, 255]);

    let line = marking("/Subtype /Line /Rect [0 0 200 100] /L [10 50 190 50] /Border [0 0 4]");
    assert_eq!(line.at(100, 50), black);

    let polygon = marking("/Subtype /Polygon /Rect [0 0 200 100] /Vertices [10 10 90 10 90 90] /IC [0]");
    assert_eq!(polygon.at(80, 70), black);

    let ink = marking("/Subtype /Ink /Rect [0 0 200 100] /BS << /W 6 >> /InkList [[10 20 90 20] [120 20 180 20]]");
    assert_eq!(ink.at(50, 80), black);
    assert_eq!(ink.at(105, 80), [255, 255, 255]);
    assert_eq!(ink.at(150, 80), black);

    let quad = "/Rect [10 40 110 60] /QuadPoints [10 60 110 60 10 40 110 40]";
    let highlight = marking(&format!("/Subtype /Highlight {quad} /C [1 1 0]"));
    assert_eq!(highlight.at(50, 50), [255, 255, 0]);
    for (kind, y) in [("Underline", 55..60), ("StrikeOut", 48..55), ("Squiggly", 52..61)] {
        let picture = marking(&format!("/Subtype /{kind} {quad} /C [1 0 0]"));
        assert!(picture.has_ink(20..100, y.clone()), "{kind}");
        assert!(!picture.has_ink(20..100, 40..46), "{kind}");
    }

    let text_box = marking("/Subtype /FreeText /Rect [10 10 150 90] /Contents (A note) /DA (/Helv 14 Tf 0 g)");
    assert!(text_box.has_ink(10..60, 10..30));
}

#[test]
fn a_highlight_does_not_hide_what_it_marks() {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Annots [<< \
         /Subtype /Highlight /Rect [0 0 200 100] /C [1 1 0] >>] >>"
            .to_string(),
        stream("", "0 g 50 0 50 100 re f"),
    ];
    let document = Document::open(pdf(&objects), "", settings()).unwrap();
    let picture = draw(&document);
    assert_eq!(picture.at(75, 50), [0, 0, 0]);
    assert_eq!(picture.at(20, 50), [255, 255, 0]);
}

#[test]
fn strange_numbers_do_no_harm() {
    for annotation in [
        "/Subtype /Line /Rect [0 0 1 1] /L [1e38 1e38 -1e38 0 1]",
        "/Subtype /Ink /Rect [0 0 1 1] /InkList [1 [] [1] [(a) /b null 3]]",
        "/Subtype /Squiggly /Rect [0 0 1e9 1e9]",
        "/Subtype /Squiggly /Rect [0 0 100 0]",
        "/Subtype /Circle /Rect [10 10 12 12] /BS << /W 900 >>",
        "/Subtype /Highlight /Rect [0 0 9 9] /QuadPoints [1 2 3]",
        "/Subtype /Widget /FT /Tx /Ff 16777216 /MaxLen 4294967295 /Rect [0 0 90 20] /V (x)",
        "/Subtype /Widget /FT /Tx /Ff 4096 /Rect [0 0 1 1] /V (a b c d e f g) /DA (/Helv -5 Tf)",
        "/Subtype /Widget /FT /Tx /Rect [0 0 90 20] /V (x) /DA (Tf Tf Tf /Tf nan Tf)",
        "/Subtype /Widget /FT /Ch /Rect [0 0 90 20] /V [1 (a) [2]] /Opt [[] [1] 5]",
    ] {
        let _ = draw(&open(annotation, "", &[]));
    }
}
