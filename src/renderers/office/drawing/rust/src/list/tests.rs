use super::*;
use crate::geometry::point;

fn font(families: &str) -> Font {
    Font { families: families.into(), weight: 400, italic: false }
}

fn run<'a>(text: &'a str, font: &'a Font) -> TextRun<'a> {
    TextRun { text, font, size: 12.0, x: 1.0, baseline: 10.0, width: 30.0, rtl: false, place: Place::Natural }
}

#[test]
fn writes_commands_with_their_tables() {
    let (first, second) = (font("Calibri, sans-serif"), font("serif"));
    let mut list = List::new();
    list.fill_rect(Rect::new(0.0, 0.0, 100.0, 50.0), Color::WHITE);
    list.text(&run("a😀", &first), &Color::BLACK.into());
    list.text(&run("é", &second), &Color::BLACK.into());
    list.text(&run("z", &first), &Color::BLACK.into());
    list.image(&Image::new(7, Rect::new(0.0, 0.0, 20.0, 10.0)));
    let list = list.finish();
    assert_eq!(list.words[..8], [VERSION, 8, list.words[2], list.words[2], 2, list.words[5], 1, 0]);
    assert_eq!(list.text, "a😀ézCalibri, sans-serifserif");
    let font_table = list.words[3] as usize;
    assert_eq!(list.words[font_table..font_table + 4], [5, 19, 400, 0]);
    let pictures = list.words[5] as usize;
    assert_eq!(list.words[pictures..], [7, 20f32.to_bits(), 10f32.to_bits(), 0]);
    assert_eq!(
        describe(&list),
        [
            "rect 0 0 100 50 ffffffff",
            "text \"a😀\" 12 1 10 30",
            "text \"é\" 12 1 10 30",
            "text \"z\" 12 1 10 30",
            "image 7 0 0 20 10"
        ]
    );
}

#[test]
fn closes_what_was_left_open() {
    let mut list = List::new();
    list.restore(); // nothing to restore
    list.save();
    list.layer(Rect::default(), 1.0, &[]);
    assert_eq!(describe(&list.finish()), ["save", "layer 0 0 0 0 1", "end layer", "restore"]);
}

#[test]
fn remembers_how_large_pictures_are_painted() {
    let mut list = List::new();
    let small = Image::new(1, Rect::new(0.0, 0.0, 10.0, 10.0));
    list.image(&small);
    list.scope(|list| {
        list.transform(Matrix::scale(3.0, 2.0));
        list.image(&small);
        // Half of the picture is shown, so all of it would be twice as wide.
        list.image(&Image { part: Rect::new(0.5, 0.0, 0.5, 1.0), ..small.clone() });
    });
    assert_eq!(list.matrix(), Matrix::IDENTITY);
    let size = PictureSize { width: 60.0, height: 20.0, cut: true };
    assert_eq!(list.pictures, [(1, size)]);
}

#[test]
fn appends_a_list_with_its_own_tables() {
    let (first, second) = (font("A"), font("B"));
    let mut shared = List::new();
    shared.text(&run("two", &second), &Color::BLACK.into());
    shared.link(Rect::new(0.0, 0.0, 1.0, 1.0), "https://example.com");
    shared.image(&Image::new(3, Rect::new(0.0, 0.0, 5.0, 5.0)));
    shared.save();
    let mut list = List::new();
    list.text(&run("é1", &first), &Color::BLACK.into());
    list.append(&shared);
    list.append(&shared);
    assert_eq!(list.pictures().collect::<Vec<_>>(), [3]);
    let list = list.finish();
    let shared = [
        "save",
        "text \"two\" 12 1 10 30",
        "link 0 0 1 1 https://example.com",
        "image 3 0 0 5 5",
        "save",
        "restore",
        "restore",
    ];
    let described = describe(&list);
    assert_eq!(described[0], "text \"é1\" 12 1 10 30");
    assert_eq!(described[1..8], shared);
    assert_eq!(described[8..], shared);
    assert_eq!(list.words[4], 2);
}

#[test]
fn leaves_out_what_cannot_be_seen() {
    let mut list = List::new();
    let square = Path::rect(Rect::new(0.0, 0.0, 5.0, 5.0));
    list.fill(&square, &Color::CLEAR.into(), Rule::NonZero);
    list.fill(&Path::default(), &Color::BLACK.into(), Rule::NonZero);
    list.stroke(&square, &Stroke::new(Color::BLACK, 0.0));
    list.fill_and_stroke(&square, Some(&Color::CLEAR.into()), None);
    list.fill_rect(Rect::new(0.0, 0.0, 5.0, 0.0), Color::BLACK);
    list.line(point(0.0, 0.0), point(1.0, 0.0), 1.0, Color::CLEAR, &[]);
    list.text(&run("", &font("A")), &Color::BLACK.into());
    list.transform(Matrix::IDENTITY);
    list.link(Rect::new(0.0, 0.0, 1.0, 1.0), "javascript:alert(1)");
    list.link(Rect::new(0.0, 0.0, 1.0, 1.0), "#x");
    assert!(list.is_empty());
    list.link(Rect::new(0.0, 0.0, 1.0, 1.0), "#12");
    list.fill_and_stroke(&square, None, Some(&Stroke::new(Color::BLACK, 2.0)));
    assert_eq!(describe(&list.finish()), ["link 0 0 1 1 #12", "path 13", "stroke 2"]);
}

#[test]
fn numbers_that_are_none_become_zero() {
    let mut list = List::new();
    list.line(point(f32::NAN, 0.0), point(f32::INFINITY, 0.0), 1.0, Color::BLACK, &[]);
    assert_eq!(describe(&list.finish()), ["line 0 0 0 0 1 000000ff"]);
}
