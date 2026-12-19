//! Text for selecting and copying, and links.

mod common;

use common::{one_page, pdf};
use pagerust::pagerust_interpret::InterpreterSettings;
use pagerust::links::{Link, Target};
use pagerust::text::TextRun;
use pagerust::Document;

fn open(data: Vec<u8>) -> Document {
    Document::open(data, "", InterpreterSettings::default()).unwrap()
}

fn runs(content: &str, page: &str) -> Vec<TextRun> {
    open(one_page(content, page, &[])).text(0, 1.0)
}

fn text(content: &str) -> String {
    runs(content, "").into_iter().map(|run| run.text).collect()
}

#[test]
fn lines_and_words() {
    assert_eq!(text("BT /F1 10 Tf 10 80 Td (First line) Tj 0 -12 Td (second) Tj ET"), "First line\nsecond\n");
    // A space that is only a gap, as TeX and many other programs write it.
    assert_eq!(text("BT /F1 10 Tf 10 80 Td [(Two) -300 (words)] TJ ET"), "Two words\n");
    // Kerning is no space.
    assert_eq!(text("BT /F1 10 Tf 10 80 Td [(T) 80 (o) -20 (day)] TJ ET"), "Today\n");
}

#[test]
fn letters_placed_one_by_one() {
    let content = "BT /F1 10 Tf 1 0 0 1 10 50 Tm (a) Tj 1 0 0 1 15.6 50 Tm (b) Tj 1 0 0 1 24 50 Tm (c) Tj ET";
    assert_eq!(text(content), "ab c\n");
}

#[test]
fn columns_of_a_table_stay_on_their_line() {
    let content = "BT /F1 10 Tf 1 0 0 1 10 50 Tm (Name) Tj 1 0 0 1 100 50 Tm (12.50) Tj ET";
    let found = runs(content, "");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].text, "Name ");
    assert_eq!(found[1].text, "12.50\n");
    assert!((found[1].origin.x - 100.0).abs() < 0.01);
}

#[test]
fn places() {
    let found = runs("BT /F1 10 Tf 20 40 Td (Hello) Tj ET", "");
    let run = &found[0];
    assert!((run.origin.x - 20.0).abs() < 0.01);
    assert!((run.origin.y - (100.0 - 40.0 - 8.5)).abs() < 0.01);
    assert!((run.height - 10.0).abs() < 0.01);
    assert!((run.width - 22.78).abs() < 0.1, "{}", run.width);
    assert!(run.angle.abs() < 0.01);
}

#[test]
fn turned_text() {
    let up = runs("BT /F1 10 Tf 0 1 -1 0 50 20 Tm (Up) Tj ET", "");
    assert_eq!(up[0].text, "Up\n");
    assert!((up[0].angle + 90.0).abs() < 0.01);

    let turned_page = runs("BT /F1 10 Tf 20 40 Td (Page) Tj ET", "/Rotate 90");
    assert!((turned_page[0].angle - 90.0).abs() < 0.01);
}

#[test]
fn text_drawn_twice_is_read_once() {
    let content = "BT /F1 10 Tf 10 50 Td (Bold) Tj ET BT /F1 10 Tf 10.3 50 Td (Bold) Tj ET";
    assert_eq!(text(content), "Bold\n");
}

#[test]
fn hidden_text_is_read() {
    // Scanned pages have their text in this way.
    assert_eq!(text("BT 3 Tr /F1 10 Tf 10 50 Td (Scanned) Tj ET"), "Scanned\n");
}

#[test]
fn text_outside_the_page_is_not_read() {
    assert_eq!(text("BT /F1 10 Tf 10 500 Td (Cut off) Tj 0 -450 Td (seen) Tj ET"), "seen\n");
}

#[test]
fn replacement_text() {
    let content = "BT /F1 10 Tf 10 50 Td (of) Tj /Span << /ActualText (fi) >> BDC (X) Tj EMC (ce) Tj ET";
    assert_eq!(text(content), "office\n");
}

#[test]
fn broken_numbers_do_no_harm() {
    assert_eq!(text("BT /F1 0 Tf 10 50 Td (a) Tj /F1 1e38 Tf (b) Tj 0 0 0 0 0 0 Tm (c) Tj ET"), "");
}

fn links(annotations: &str, more: &[&str]) -> Vec<Link> {
    open(one_page("", &format!("/Annots [{annotations}]"), more)).links(0, 1.0)
}

#[test]
fn addresses() {
    let found = links(
        "<< /Subtype /Link /Rect [10 10 60 30] /A << /S /URI /URI (https://example.com/a?b=c) >> >>
         << /Subtype /Link /Rect [60 60 10 40] /A << /S /URI /URI (www.example.com) >> >>
         << /Subtype /Link /Rect [0 0 0 0] /A << /S /URI /URI (https://example.com) >> >>
         << /Subtype /Link /Rect [0 0 9 9] /A << /S /JavaScript /JS (app.alert\\(1\\)) >> >>
         << /Subtype /Link /Rect [0 0 9 9] /A << /S /Launch /F (calc.exe) >> >>
         << /Subtype /Text /Rect [0 0 9 9] /A << /S /URI /URI (https://example.com) >> >> null 7",
        &[],
    );
    let targets: Vec<_> = found.iter().map(|link| link.target.clone()).collect();
    assert_eq!(
        targets,
        [
            Target::Address("https://example.com/a?b=c".into()),
            Target::Address("http://www.example.com".into())
        ]
    );
    assert_eq!((found[0].area.x0, found[0].area.y0, found[0].area.x1, found[0].area.y1), (10.0, 70.0, 60.0, 90.0));
    assert_eq!((found[1].area.y0, found[1].area.y1), (40.0, 60.0));
}

/// Three pages of 200 by 100, the last one turned; the first has the links.
fn three_pages(annotations: &str, catalog: &str, more: &[&str]) -> Document {
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>"),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 200 100] >>".into(),
        format!("<< /Type /Page /Parent 2 0 R /Annots [{annotations}] >>"),
        "<< /Type /Page /Parent 2 0 R >>".into(),
        "<< /Type /Page /Parent 2 0 R /Rotate 90 >>".into(),
    ];
    objects.extend(more.iter().map(ToString::to_string));
    open(pdf(&objects))
}

fn targets(annotations: &str, catalog: &str, more: &[&str]) -> Vec<(usize, Option<f64>)> {
    let document = three_pages(annotations, catalog, more);
    let links = document.links(0, 1.0);
    let target = |link: Link| match link.target {
        Target::Page { index, y } => (index, y),
        Target::Address(address) => panic!("{address}"),
    };
    links.into_iter().map(target).collect()
}

const LINK: &str = "/Subtype /Link /Rect [0 0 9 9]";

#[test]
fn places_in_the_document() {
    let annotations = format!(
        "<< {LINK} /Dest [4 0 R /XYZ 0 80 null] >>
         << {LINK} /Dest [4 0 R /FitH 60] >>
         << {LINK} /Dest [4 0 R /Fit] >>
         << {LINK} /A << /S /GoTo /D [1 /XYZ null null null] >> >>
         << {LINK} /Dest [5 0 R /XYZ 30 80 null] >>
         << {LINK} /Dest [99 0 R /Fit] >>
         << {LINK} /Dest [99 /Fit] >>
         << {LINK} /Dest [-1 /Fit] >>
         << {LINK} /A << /S /Named /N /LastPage >> >>"
    );
    assert_eq!(
        targets(&annotations, "", &[]),
        [(1, Some(20.0)), (1, Some(40.0)), (1, None), (1, None), (2, None), (2, None)]
    );
}

#[test]
fn named_places() {
    let annotations =
        format!("<< {LINK} /Dest /old >> << {LINK} /Dest (new) >> << {LINK} /A << /S /GoTo /D (far) >> >> << {LINK} /Dest (none) >>");
    let catalog = "/Dests << /old [4 0 R /Fit] >> /Names << /Dests 6 0 R >>";
    // The second node says that it is its own child.
    let tree = [
        "<< /Kids [7 0 R 8 0 R] >>",
        "<< /Limits [(far) (far)] /Names [(far) << /D [4 0 R /FitH 90] >>] /Kids [7 0 R] >>",
        "<< /Limits [(m) (o)] /Names [(new) [5 0 R /Fit]] /Kids [8 0 R 8 0 R] >>",
    ];
    assert_eq!(targets(&annotations, catalog, &tree), [(1, None), (2, None), (1, Some(10.0))]);
}
