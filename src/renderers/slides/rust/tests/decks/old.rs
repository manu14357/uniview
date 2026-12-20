//! Presentations of PowerPoint 97 to 2003.

use sha1::{Digest, Sha1};
use uniview_cfb::Writer;
use uniview_opc::testing::Random;
use uniview_slides::Deck;

use crate::broken::{look_at, refusal};
use crate::builder::{fonts, slide, texts};
use crate::old_builder::*;

const SAMPLE: &[u8] = include_bytes!("../../../../../../demo/public/samples/site-survey.ppt");
const WHITE: u32 = 0xFF_FFFF;
const RED: u32 = 0xFE00_00FF;
const SCHEME: [u32; 8] = [WHITE, 0, 0x80_8080, 0, 0x11_2233, 0x44_5566, 0xFF_0000, 0x77_8899];

fn open(bytes: Vec<u8>) -> Deck {
    Deck::open(bytes, None).unwrap()
}

fn boxed(id: u32, text: Vec<u8>) -> Shape {
    Shape { id, kind: 202, place: [96, 96, 480, 192], props: vec![(0x1BF, 0x10_0000), (0x1FF, 0x8_0000)], text, ..Shape::default() }
}

/// One slide with one text.
fn with_text(text: Vec<u8>) -> Ppt {
    Ppt { slides: vec![Page { shapes: vec![boxed(2000, text)], ..Page::default() }], ..Ppt::default() }
}

/// What can be read, piece by piece.
fn said(lines: &[String]) -> Vec<&str> {
    texts(lines).into_iter().filter_map(|text| text.split('"').nth(1)).collect()
}

fn line<'a>(lines: &'a [String], start: &str) -> &'a str {
    lines.iter().find(|line| line.starts_with(start)).unwrap_or_else(|| panic!("{start} is not in {lines:#?}"))
}

#[test]
fn the_sample_is_complete() {
    let deck = open(SAMPLE.to_vec());
    let info = deck.info();
    assert_eq!((info.slides, info.width, info.height), (3, 960.0, 720.0));
    assert!(said(&slide(&deck, 0)).concat().contains("Site survey"));
    for i in 0..3 {
        assert!(texts(&slide(&deck, i)).len() > 2, "slide {i}");
    }
    assert!(deck.notes(0).contains("hall"));
}

#[test]
fn text_has_its_place_size_and_lines() {
    let run = looks(12, 0, &words(&[0]), &letters(1, 24, RED));
    let deck = with_text(text(4, "Fan\u{b}and\rduct", &[run]));
    let lines = slide(&open(deck.bytes()), 0);
    assert_eq!(said(&lines), ["Fan", "and", "duct"]);
    // 24 points are 32 pixels; the margin of a box is a tenth of an inch.
    let first = line(&lines, "text \"Fan\" 32 ");
    assert!(first.contains(" 105.6"), "{first}");
}

#[test]
fn every_paragraph_can_have_looks_of_its_own() {
    // The first paragraph is centred, the second one has a bullet and a margin.
    let paragraphs = [words(&[4]), shorts(&[0]), words(&[0x800]), shorts(&[1]), words(&[4]), shorts(&[1])].concat();
    let bullet = [words(&[0x581]), shorts(&[1, 0x2D, 288, 144])].concat();
    let style = atom(0x0FA1, &[paragraphs, bullet, words(&[8, 0])].concat());
    let lines = slide(&open(with_text(text(4, "one\rtwo", &[style])).bytes()), 0);
    assert_eq!(said(&lines), ["one", "-", "two"]);
    let left = |start: &str| -> f32 { line(&lines, start).split(' ').nth(3).unwrap().parse().unwrap() };
    assert!(left("text \"one\"") > 200.0, "{lines:?}");
    assert!((left("text \"-\"") - (105.6 + 24.0)).abs() < 0.2, "{lines:?}");
    assert!((left("text \"two\"") - (105.6 + 48.0)).abs() < 0.2, "{lines:?}");
}

#[test]
fn numbers_count_on() {
    // What PowerPoint 2000 added: numbers in the style "a)" from 3.
    let newer = [words(&[0x300_0000]), shorts(&[1, 9, 3]), words(&[0, 0])].concat();
    let tag = list(0x138A, &[atom(0x0FBA, &wide("___PPT9")), atom(0x138B, &atom(0x0FAC, &newer))]);
    let bullets = atom(0x0FA1, &[words(&[8]), shorts(&[0]), words(&[1]), shorts(&[1]), words(&[8, 0])].concat());
    let mut shape = boxed(2000, text(4, "one\rtwo", &[bullets]));
    shape.client = list(0x1388, &[tag]);
    let deck = Ppt { slides: vec![Page { shapes: vec![shape], ..Page::default() }], ..Ppt::default() };
    assert_eq!(said(&slide(&open(deck.bytes()), 0)), ["c)", "one", "d)", "two"]);
}

#[test]
fn titles_look_like_the_master_says() {
    let style = [shorts(&[1]), words(&[0x800]), shorts(&[1]), letters(0, 40, 0x0300_0000)].concat();
    let master = Page {
        more: vec![record(0, 0, 0x0FA3, &style)],
        scheme: Some(SCHEME),
        shapes: vec![
            Shape { placeholder: 1, text: text(0, "Click to edit", &[]), props: vec![(0x87, 1), (0x1BF, 0x10_0000), (0x1FF, 0x8_0000)], ..boxed(1026, vec![]) },
            Shape { id: 1027, kind: 1, place: [0, 700, 960, 720], props: vec![(0x181, 0x0800_0004), (0x1FF, 0x8_0000)], ..Shape::default() },
        ],
        background: vec![(0x181, 0x0800_0005)],
        ..Page::default()
    };
    let title = Shape { props: vec![(0x301, 1026)], placeholder: 13, text: atom(0x0F9E, &words(&[0])), ..boxed(2000, vec![]) };
    let empty = Shape { props: vec![(0x301, 1026)], placeholder: 14, ..boxed(2001, vec![]) };
    let page = Page { takes: 7, outline: text(0, "Cabinets", &[]), shapes: vec![title, empty], ..Page::default() };
    let alone = Page { takes: 0, scheme: Some(SCHEME), ..page.clone() };
    let deck = open(Ppt { master, slides: vec![page, alone], ..Ppt::default() }.bytes());
    let lines = slide(&deck, 0);
    assert_eq!(said(&lines), ["Cabinets"]);
    assert!(line(&lines, "text \"Cabinets\"").contains(" 53.3"), "{lines:?}");
    line(&lines, "fill 332211ff"); // red is in the lowest byte
    line(&lines, "rect 0 0 960 720 665544ff");
    let alone = slide(&deck, 1);
    assert!(!alone.iter().any(|line| line.contains("332211") || line.contains("665544")), "{alone:?}");
}

#[test]
fn numbers_dates_and_footers_are_shown_where_they_are_wanted() {
    let field = |id: u32, placeholder: u8, kind: u16| Shape {
        placeholder,
        ..boxed(id, text(4, "*", &[atom(kind, &words(&[0, 1]))]))
    };
    let headers = |flags: i16| record(15, 3, 0x0FD9, &[atom(0x0FDA, &shorts(&[3, flags])), record(0, 2, 0x0FBA, &wide("Hall 2"))].concat());
    let master = Page { shapes: vec![field(1, 8, 0x0FD8), field(2, 9, 0x0FFA), field(3, 7, 0x0FF8)], ..Page::default() };
    let page = |layout: u32| Page { layout, takes: 1, ..Page::default() };
    let deck = |flags: i16| Ppt { master: master.clone(), slides: vec![page(0), page(1)], document: vec![headers(flags)], plain_titles: true, ..Ppt::default() };
    let shown = open(deck(0x2B).bytes());
    assert_eq!(said(&slide(&shown, 0)), Vec::<&str>::new());
    assert_eq!(said(&slide(&shown, 1)), ["2", "Hall 2", "January 4, 2026"]);
    assert_eq!(said(&slide(&open(deck(0x08).bytes()), 1)), ["2"]);
}

#[test]
fn links_go_to_the_web_and_to_slides_but_not_to_programs() {
    let target = |number: u32, parts: &[(u16, &str)]| {
        let strings: Vec<u8> = parts.iter().flat_map(|(instance, text)| record(0, *instance, 0x0FBA, &wide(text))).collect();
        list(0x0FD7, &[atom(0x0FD3, &words(&[number])), strings])
    };
    let targets = [target(1, &[(1, "https://example.com/a")]), target(2, &[(1, "file:///c:/run.exe")]), target(3, &[(3, "257,2,Second")])];
    let link = |number: u32| list(0x0FF2, &[atom(0x0FF3, &[words(&[0, number]), vec![4, 0, 0, 0, 8, 0, 0, 0]].concat())]);
    let shape = |number: u32| boxed(2000 + number, text(4, &format!("link {number}"), &[link(number), atom(0x0FDF, &words(&[0, 6]))]));
    let page = Page { shapes: (1..=4).map(shape).collect(), ..Page::default() };
    let deck = open(Ppt { slides: vec![page, Page::default()], document: vec![list(0x0409, &targets)], ..Ppt::default() }.bytes());
    let encoded = deck.slide(0, &mut fonts());
    assert!(encoded.text.contains("https://example.com/a") && encoded.text.contains("#1"), "{}", encoded.text);
    assert!(!encoded.text.contains("run.exe"));
}

#[test]
fn notes_are_read() {
    let page = Page { notes: "Ask about the\rsecond fan", ..Page::default() };
    let deck = open(Ppt { slides: vec![page], ..Ppt::default() }.bytes());
    assert_eq!(deck.notes(0), "Ask about the\nsecond fan");
    assert_eq!(deck.notes(7), "");
    assert!(said(&slide(&deck, 7)).is_empty());
}

#[test]
fn files_that_have_nothing_to_show_say_so() {
    assert!(refusal(Ppt::default().bytes()).starts_with("[empty]"));
    assert!(refusal(Writer::new().stream("PP40", b"old").finish()).starts_with("[unsupported]"));
    assert!(refusal(Writer::new().stream("PowerPoint Document", &[]).finish()).starts_with("[damaged]"));
    assert!(refusal(Writer::new().stream("PowerPoint Document", &[1; 900]).finish()).starts_with("[unsupported]"));
}

#[test]
fn lost_lists_are_found_again() {
    let deck = with_text(text(4, "here", &[]));
    let main = deck.objects().concat();
    // No list of places at all, and none of slides either.
    for main in [main, deck.objects()[1..].concat()] {
        let bytes = Writer::new().stream("PowerPoint Document", &main).finish();
        match Deck::open(bytes, None) {
            Ok(deck) => assert_eq!(said(&slide(&deck, 0)), ["here"]),
            Err(error) => assert!(error.starts_with("[damaged]"), "{error}"),
        }
    }
}

/// RC4, to protect with.
fn rc4(key: &[u8], data: &mut [u8]) {
    let mut s: Vec<usize> = (0..256).collect();
    let mut j = 0;
    for i in 0..256 {
        j = (j + s[i] + usize::from(key[i % key.len()])) % 256;
        s.swap(i, j);
    }
    let (mut i, mut j) = (0, 0);
    for byte in data {
        i = (i + 1) % 256;
        j = (j + s[i]) % 256;
        s.swap(i, j);
        *byte ^= s[(s[i] + s[j]) % 256] as u8;
    }
}

#[test]
fn protected_files_ask_for_the_password() {
    let salt = [3u8; 16];
    let base = Sha1::digest([&salt[..], &wide("secret")].concat());
    let key = |block: u32| Sha1::digest([&base[..], &block.to_le_bytes()].concat())[..16].to_vec();
    let mut sealed = [&[7u8; 16][..], &Sha1::digest([7u8; 16])].concat();
    rc4(&key(0), &mut sealed);
    let head = words(&[0x0002_0002, 4, 32, 4, 0, 0x6801, 0x8004, 128, 1, 0, 0, 16]);
    let info = [&head, &salt[..], &sealed[..16], &words(&[20]), &sealed[16..]].concat();
    let mut objects = with_text(text(4, "hidden", &[])).objects();
    for (i, object) in objects.iter_mut().enumerate() {
        rc4(&key(i as u32 + 1), object);
    }
    objects.push(record(15, 0, 0x2F14, &info));
    let bytes = file(&objects, objects.len() as u32);
    assert!(refusal(bytes.clone()).starts_with("[password]"));
    assert!(Deck::open(bytes.clone(), Some("wrong")).map(|_| ()).unwrap_err().starts_with("[password]"));
    let deck = Deck::open(bytes, Some("secret")).unwrap();
    assert_eq!(said(&slide(&deck, 0)), ["hidden"]);
}

#[test]
fn five_hundred_slides() {
    let page = Page { shapes: vec![boxed(2000, text(4, "page", &[]))], ..Page::default() };
    let deck = open(Ppt { slides: vec![page; 500], ..Ppt::default() }.bytes());
    assert_eq!(deck.info().slides, 500);
    assert_eq!(said(&slide(&deck, 499)), ["page"]);
}

#[test]
fn damaged_files_never_crash_or_hang() {
    let mut random = Random(0x5EED_0003);
    let opened = (0..600).filter(|i| look_at(random.damaged(SAMPLE), &i.to_string())).count();
    assert!(opened > 100, "{opened}");
    for length in (0..SAMPLE.len()).step_by(997) {
        look_at(SAMPLE[..length].to_vec(), &format!("cut at {length}"));
    }
}

#[test]
fn damaged_records_never_crash_or_hang() {
    // Inside the records, where most of the bytes are numbers that lead somewhere.
    let container = uniview_cfb::CompoundFile::open(SAMPLE.to_vec()).unwrap();
    let [main, user] = ["PowerPoint Document", "Current User"].map(|name| container.read(name).unwrap().into_owned());
    let mut random = Random(0x5EED_0004);
    for i in 0..600 {
        let main = random.damaged(&main);
        look_at(Writer::new().stream("PowerPoint Document", &main).stream("Current User", &user).finish(), &i.to_string());
    }
}
