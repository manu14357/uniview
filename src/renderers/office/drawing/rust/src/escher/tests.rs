use std::rc::Rc;

use uniview_opc::testing::Random;
use uniview_text::{FixedWidths, Fonts};

use super::looks::Looker;
use super::*;
use crate::fill::{Fill, GradientShape, Spread};
use crate::geometry::{Rect, Segment};
use crate::line::{ArrowKind, Compound};
use crate::list::{describe, Encoded, LayerEffect, List};
use crate::media::{Media, PictureSource};
use crate::text::{CharStyle, TextAlign, TextBody};
use crate::Color;

fn record(head: u16, kind: u16, content: &[u8]) -> Vec<u8> {
    [&head.to_le_bytes()[..], &kind.to_le_bytes(), &(content.len() as u32).to_le_bytes(), content].concat()
}

fn numbers(numbers: &[i32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

/// Properties: plain numbers, then those with data.
fn properties(plain: &[(u16, i32)], long: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut content = Vec::new();
    for (id, value) in plain {
        content.extend([&id.to_le_bytes()[..], &value.to_le_bytes()].concat());
    }
    for (id, data) in long {
        content.extend([&(id | 0xC000).to_le_bytes()[..], &(data.len() as u32).to_le_bytes()].concat());
    }
    long.iter().for_each(|(_, data)| content.extend(data));
    record(((plain.len() + long.len()) as u16) << 4 | 3, 0xF00B, &content)
}

/// A shape on the page (`anchor` in pixels) or in a group (`child`).
fn shape(kind: u16, flags: i32, place: (u16, [i32; 4]), properties: Vec<u8>) -> Vec<u8> {
    let content = [record(kind << 4 | 2, 0xF00A, &numbers(&[7, flags])), properties, record(0, place.0, &numbers(&place.1))];
    record(0xF, 0xF004, &content.concat())
}

const ANCHOR: u16 = 0xF010;
const CHILD: u16 = 0xF00F;

fn page(shapes: &[Vec<u8>]) -> Vec<u8> {
    let first = record(0xF, 0xF004, &record(0, 0xF00A, &numbers(&[1, 5])));
    record(0xF, 0xF003, &[first, shapes.concat()].concat())
}

struct Paper(PictureStore, Media);

impl Palette for Paper {
    fn scheme(&self, index: u8) -> Color {
        Color::rgb(index, index, index)
    }
    fn picture(&self, number: u32) -> Option<Found> {
        self.0.picture(number, &[], &self.1)
    }
}

impl<'a> Host<'a> for Paper {
    fn anchor(&self, shape: &Shape<'a>) -> Option<Rect> {
        let data = shape.anchor?;
        let [x, y, width, height] = [0, 4, 8, 12].map(|at| data.i32(at) as f32);
        Some(Rect::new(x, y, width, height))
    }
    fn inherited(&self, _: &Shape<'a>) -> Props<'a> {
        Props::default()
    }
    fn text(&self, shape: &Shape<'a>) -> Option<TextBody> {
        let text = shape.text.map(|text| String::from_utf8_lossy(text.0).into_owned())?;
        Some(TextBody::plain(&text, Rc::new(CharStyle::default()), TextAlign::Left))
    }
    fn link(&self, _: &Shape<'a>) -> Option<Rc<str>> {
        None
    }
    fn is_shown(&self, _: &Shape<'a>) -> bool {
        true
    }
    fn page(&self) -> (Fill, Rect) {
        (Fill::Solid(Color::WHITE), Rect::new(0.0, 0.0, 500.0, 500.0))
    }
}

fn drawn_with(paper: &Paper, page: &[u8]) -> Vec<String> {
    describe(&encoded(paper, page))
}

fn encoded(paper: &Paper, page: &[u8]) -> Encoded {
    let drawing = Drawing::read(Data(page));
    let (mut list, mut fonts) = (List::new(), Fonts::new(Box::new(FixedWidths)));
    draw(&mut list, &mut fonts, &drawing.shapes, paper, PictureSource { media: &paper.1, package: None });
    list.finish()
}

fn drawn(shapes: &[Vec<u8>]) -> Vec<String> {
    drawn_with(&Paper(PictureStore::default(), Media::default()), &page(shapes))
}

fn lines<'l>(lines: &'l [String], start: &str) -> Vec<&'l str> {
    lines.iter().filter(|line| line.starts_with(start)).map(String::as_str).collect()
}

/// Call `test` with the looks that properties give.
fn looks<T>(plain: &[(u16, i32)], long: &[(u16, Vec<u8>)], test: impl FnOnce(Looker) -> T) -> T {
    let bytes = properties(plain, long);
    let mut props = Props::default();
    props.read(&Record::at(Data(&bytes), 0).unwrap());
    test(Looker { props: &props, palette: &Paper(PictureStore::default(), Media::default()) })
}

/// Red, as the properties write it.
const RED: i32 = 0xFF;
const NO_LINE: (u16, i32) = (0x1FF, 0x8_0000);

#[test]
fn colours_come_from_the_scheme_or_from_each_other() {
    let fill = |color: u32| looks(&[(0x181, color as i32), (0x1C0, 0x0080_8080)], &[], |looks| looks.fill());
    assert_eq!(fill(0x0000_00FF), Some(Fill::Solid(Color::rgb(255, 0, 0))));
    assert_eq!(fill(0x0800_0004), Some(Fill::Solid(Color::rgb(4, 4, 4))));
    // Half as bright as the line, and the opposite of it.
    assert_eq!(fill(0x1080_01F2), Some(Fill::Solid(Color::rgb(64, 64, 64))));
    assert_eq!(fill(0x1000_20F2), Some(Fill::Solid(Color::rgb(127, 127, 127))));
    // A fill in the colour of the fill has no end.
    assert!(fill(0x1000_00F0).is_some());
    let half = looks(&[(0x181, RED), (0x182, 0x8000)], &[], |looks| looks.fill());
    assert_eq!(half, Some(Fill::Solid(Color { r: 255, g: 0, b: 0, a: 128 })));
    assert_eq!(looks(&[(0x1BF, 0x10_0000)], &[], |looks| looks.fill()), Some(Fill::None));
    assert_eq!(looks(&[(0x180, 9)], &[], |looks| looks.fill()), None);
}

#[test]
fn gradients_turn_back_at_their_focus() {
    let stops = |focus: i32| {
        let fill = looks(&[(0x180, 7), (0x181, 1), (0x183, 2), (0x18C, focus)], &[], |looks| looks.fill());
        let Some(Fill::Gradient(gradient)) = fill else { panic!("{fill:?}") };
        assert_eq!(gradient.shape, GradientShape::Linear { angle: 90.0, scaled: false });
        gradient.stops.iter().map(|stop| (stop.offset, stop.color.r)).collect::<Vec<_>>()
    };
    assert_eq!(stops(100), [(0.0, 1), (1.0, 2)]);
    assert_eq!(stops(0), [(0.0, 2), (1.0, 1)]);
    assert_eq!(stops(50), [(0.0, 1), (0.5, 2), (1.0, 1)]);
    assert_eq!(stops(-50), [(0.0, 2), (0.5, 1), (1.0, 2)]);
}

#[test]
fn lists_of_colours_may_forget_their_head() {
    let colors = [&[2, 0, 2, 0, 8, 0][..], &numbers(&[3, 0, 9, 65536])].concat();
    let whole = properties(&[(0x180, 7), (0x18C, 100)], &[(0x197, colors.clone())]);
    let mut short = whole.clone();
    // The length without the six bytes of the head.
    let at = 8 + 2 * 6 + 2;
    short[at..at + 4].copy_from_slice(&16u32.to_le_bytes());
    for bytes in [whole, short] {
        let mut props = Props::default();
        props.read(&Record::at(Data(&bytes), 0).unwrap());
        assert_eq!(props.items(0x197).iter().map(|item| item.u32(0)).collect::<Vec<_>>(), [3, 9]);
    }
}

#[test]
fn lines_have_widths_dashes_and_arrows() {
    let set = [(0x1CB, 19050), (0x1CD, 1), (0x1CE, 6), (0x1D1, 2), (0x1D4, 2), (0x1D5, 9)];
    let line = looks(&set, &[], |looks| looks.line()).unwrap();
    assert_eq!((line.width, line.compound, line.dashes.len()), (2.0, Compound::Double, 2));
    let tail = line.tail.unwrap();
    assert_eq!((tail.kind, tail.width, tail.length, line.head), (ArrowKind::Stealth, 2, 2, None));
    assert!(looks(&[NO_LINE], &[], |looks| looks.line()).is_none());
}

#[test]
fn shadows_fall_only_when_they_are_on() {
    assert!(looks(&[(0x201, RED)], &[], |looks| looks.effects()).is_empty());
    let shadow = looks(&[(0x201, RED), (0x205, 9525 * 3), (0x23F, 0x2_0002)], &[], |looks| looks.effects());
    let [LayerEffect::Shadow { color, dx, .. }] = shadow.list[..] else { panic!("{shadow:?}") };
    assert_eq!((color, dx), (Color::rgb(255, 0, 0), 3.0));
}

#[test]
fn shapes_on_their_side_have_width_and_height_changed() {
    let fill = || properties(&[(0x04, 90 << 16), (0x181, RED), NO_LINE], &[]);
    let lines_ = drawn(&[shape(1, 0x200, (ANCHOR, [100, 100, 40, 20]), fill())]);
    // It covers 40 by 20 on the page, so it is 20 wide before it is turned.
    let place = lines(&lines_, "transform")[0].split(' ').skip(1).map(|n| n.parse::<f32>().unwrap()).collect::<Vec<_>>();
    assert!((place[4] - 140.0).abs() < 0.01 && (place[5] - 100.0).abs() < 0.01, "{lines_:?}");
}

#[test]
fn groups_place_their_shapes() {
    let inner = [
        record(0xF, 0xF004, &[
            record(1, 0xF009, &numbers(&[0, 0, 1000, 1000])),
            record(2, 0xF00A, &numbers(&[9, 0x201])),
            record(0, ANCHOR, &numbers(&[50, 60, 100, 200])),
        ].concat()),
        shape(1, 0x202, (CHILD, [500, 500, 1000, 1000]), properties(&[(0x181, RED), NO_LINE], &[])),
    ];
    let lines_ = drawn(&[record(0xF, 0xF003, &inner.concat())]);
    assert!(lines(&lines_, "transform")[0].ends_with("100 160"), "{lines_:?}");
}

#[test]
fn hidden_and_deleted_shapes_are_left_out() {
    let place = (ANCHOR, [0, 0, 9, 9]);
    let hidden = shape(1, 0x200, place, properties(&[(0x3BF, 0x2_0002)], &[]));
    let deleted = shape(1, 0x208, place, properties(&[], &[]));
    assert!(drawn(&[hidden, deleted]).is_empty());
}

#[test]
fn shapes_can_draw_themselves() {
    // A triangle in coordinates from 0 to 100, in small numbers.
    let points = [&[3, 0, 3, 0, 0xF0, 0xFF][..], &[0, 0, 0, 0, 100, 0, 0, 0, 100, 0, 100, 0]].concat();
    let steps = [&[4, 0, 4, 0, 2, 0][..], &[0x00, 0x40, 0x02, 0x00, 0x01, 0x60, 0x00, 0x80]].concat();
    let bytes = properties(&[(0x142, 100), (0x143, 100)], &[(0x145, points.clone()), (0x146, steps)]);
    let mut props = Props::default();
    props.read(&Record::at(Data(&bytes), 0).unwrap());
    let outline = geometry::outline(0, &props, 50.0, 20.0);
    assert_eq!(outline.parts.len(), 1);
    assert_eq!(outline.parts[0].path.bounds(), Rect::new(0.0, 0.0, 50.0, 20.0));
    assert!(matches!(outline.parts[0].path.segments[..], [Segment::Move(_), Segment::Line(_), Segment::Line(_), Segment::Close]));
}

#[test]
fn handles_mean_the_same_as_in_new_files() {
    let handle = |values: &'static [i32]| move |i: u16| values.get(usize::from(i)).copied();
    let found = |kind, width, height, values| presets::handles(kind, width, height, handle(values));
    let near = |list: &[(&str, f64)], wanted: &[f64]| {
        assert_eq!(list.len(), wanted.len(), "{list:?}");
        assert!(list.iter().zip(wanted).all(|((_, a), b)| (a - b).abs() < 60.0), "{list:?} {wanted:?}");
    };
    // What nobody moved is as new files have it.
    near(&found(2, 100.0, 100.0, &[]), &[16667.0]);
    near(&found(13, 100.0, 100.0, &[]), &[50000.0, 25000.0]);
    near(&found(58, 100.0, 100.0, &[]), &[38250.0]);
    near(&found(47, 100.0, 100.0, &[]), &[18750.0, -8333.0, 112_500.0, -38333.0]);
    near(&found(96, 100.0, 100.0, &[]), &[4653.0]);
    // An arrow twice as wide as it is high.
    near(&found(13, 200.0, 100.0, &[10800, 2700]), &[75000.0, 100_000.0]);
    for kind in 1..=202 {
        let list = found(kind, 30.0, 70.0, &[]);
        if let Some(name) = presets::name(kind) {
            assert!(crate::Outline::preset(name, 30.0, 70.0, &list).is_some(), "{name}");
        }
    }
}

#[test]
fn pictures_are_found_by_number() {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x03".to_vec();
    let blip = record(0x6E0 << 4, 0xF01E, &[&[0; 17][..], &png].concat());
    // Two colours in 8 by 8 dots; every other row is dark.
    let mut tile = numbers(&[40, 8, 8, 1 | 1 << 16, 0, 0, 0, 0, 0, 0, 0, 0x00FF_FFFF]);
    (0..8).for_each(|row| tile.extend([if row % 2 == 0 { 0 } else { 0xFF }, 0, 0, 0]));
    let tile = record(0x7A8 << 4, 0xF01F, &[&[0; 17][..], &tile].concat());
    let entry = |blip: &[u8]| record(0x62, 0xF007, &[&[0; 36][..], blip].concat());
    let store = record(0xF, 0xF001, &[entry(&blip), entry(&[]), entry(&tile)].concat());
    let paper = Paper(PictureStore::read(Data(&store)), Media::default());
    let found = paper.picture(1).unwrap();
    assert_eq!((found.info.width, found.info.height), (2, 3));
    assert_eq!(paper.picture(1).unwrap().number, found.number);
    assert!(paper.picture(0).is_none() && paper.picture(2).is_none() && paper.picture(9).is_none());
    assert_eq!(paper.picture(3).unwrap().rows, Some([0, 0xFF, 0, 0xFF, 0, 0xFF, 0, 0xFF]));
    let cropped = properties(&[(0x100, 0x4000), (0x104, 1)], &[]);
    let lines_ = drawn_with(&paper, &page(&[shape(75, 0x200, (ANCHOR, [10, 10, 40, 60]), cropped)]));
    // Neither a fill nor a line: it did not ask for them.
    assert_eq!(lines(&lines_, "image").len(), 1, "{lines_:?}");
    assert!(lines(&lines_, "fill").is_empty() && lines(&lines_, "stroke").is_empty(), "{lines_:?}");
    let tiled = Looker { props: &Props::default(), palette: &paper }.fill();
    assert!(!matches!(tiled, Some(Fill::Picture(ref picture)) if matches!(picture.spread, Spread::Tile { .. })));
}

#[test]
fn word_art_is_text_in_the_fill_of_its_shape() {
    let text: Vec<u8> = "Big\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let props = properties(&[(0x181, RED), NO_LINE], &[(0xC0, text)]);
    let paper = Paper(PictureStore::default(), Media::default());
    let list = encoded(&paper, &page(&[shape(136, 0x200, (ANCHOR, [0, 0, 300, 60]), props)]));
    let lines_ = describe(&list);
    assert_eq!(lines(&lines_, "text \"Big\"").len(), 1, "{lines_:?}");
    assert!(lines(&lines_, "fill").is_empty() && list.words.contains(&0xFF00_00FF), "{lines_:?}");
}

#[test]
fn damaged_drawings_do_no_harm() {
    let points = [&[4, 0, 4, 0, 8, 0][..], &numbers(&[0, 0, i32::MIN, 5, 9000, 21600, 7, 8])].concat();
    let steps = [&[6, 0, 6, 0, 2, 0][..], &[0, 0x40, 1, 0x20, 3, 0xA2, 4, 0xA5, 2, 0xA7, 1, 0x60]].concat();
    let guides = [&[2, 0, 2, 0, 8, 0][..], &[0, 0x20, 0x40, 1, 2, 0, 3, 0, 1, 0x60, 0, 4, 0x47, 1, 0, 0]].concat();
    let own = properties(&[(0x180, 7), (0x147, 99), (0x23F, 0x2_0002)], &[(0x145, points), (0x146, steps), (0x156, guides)]);
    let mut shapes: Vec<Vec<u8>> = (1..=202).map(|kind| shape(kind, 0x2C0, (ANCHOR, [5, 5, 90, 40]), properties(&[(0x147, 5)], &[]))).collect();
    shapes.push(shape(0, 0x200, (ANCHOR, [5, 5, 90, 40]), own));
    let mut deep = shapes.concat();
    for _ in 0..200 {
        deep = record(0xF, 0xF003, &deep);
    }
    drawn(&[deep]);
    let small = page(&shapes[195..]);
    let paper = Paper(PictureStore::read(Data(&small)), Media::default());
    let mut random = Random(0xE5C4);
    for _ in 0..3000 {
        drawn_with(&paper, &random.damaged(&small));
    }
}
