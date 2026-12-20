//! Writes the sample of the demo in the old format:
//! `cargo run -p uniview-slides --example sample_ppt -- demo/public/samples/site-survey.ppt`

#[allow(dead_code)]
#[path = "../tests/decks/old_builder.rs"]
mod old_builder;

use old_builder::*;

const INK: u32 = 0x0100_0000;
const TITLE: u32 = 0x0300_0000;
const ACCENT: u32 = 0x0800_0005;
/// Background, text, shadow, title, fill, accent, link, link that was followed.
const SCHEME: [u32; 8] = [0xFF_FFFF, 0x3B_291E, 0xB8_A394, 0x5B_3A1E, 0xFB_EADB, 0xD8_7B1C, 0xC2_5A0F, 0x8A_5A6B];
const NO_FILL: (u16, u32) = (0x1BF, 0x10_0000);
const NO_LINE: (u16, u32) = (0x1FF, 0x8_0000);

fn placeholder(id: u32, master: u32, kind: u8, place: [i16; 4], outline: u32) -> Shape {
    Shape { id, kind: 1, place, props: vec![(0x301, master)], placeholder: kind, text: atom(0x0F9E, &words(&[outline])), ..Shape::default() }
}

fn note(id: u32, place: [i16; 4], words_: &str) -> Shape {
    let run = looks(words_.chars().count(), 0, &words(&[0]), &letters(0, 14, INK));
    Shape { id, kind: 202, place, props: vec![NO_FILL, NO_LINE], text: text(4, words_, &[run]), ..Shape::default() }
}

/// A shape with a word in its middle.
fn part(id: u32, kind: u16, place: [i16; 4], fill: u32, word: &str) -> Shape {
    let center = [words(&[0x800]), shorts(&[1])].concat();
    let run = looks(word.chars().count(), 0, &center, &letters(1, 16, 0));
    let props = vec![(0x87, 1), (0x181, fill), (0x1C0, 0x0800_0003), (0x1CB, 12700)];
    Shape { id, kind, place, props, text: text(4, word, &[run]), ..Shape::default() }
}

fn master() -> Page {
    let level = |mask: u32, shorts_: &[i16], size: u16, color: u32| [words(&[mask]), shorts(shorts_), letters(0, size, color)].concat();
    let title = [shorts(&[1]), level(0x800, &[0], 36, TITLE)].concat();
    // The text hangs: a bullet stands in front of it.
    let first = [words(&[0x2581]), shorts(&[1, 0x2022, 30, 216, 0]), letters(0, 24, INK)].concat();
    let body = [shorts(&[2]), first, level(0x0581, &[1, 0x2013, 432, 216], 20, INK)].concat();
    let footer = Shape { placeholder: 9, text: text(4, "*", &[looks(1, 0, &words(&[0]), &letters(0, 12, 0x0200_0000)), atom(0x0FFA, &words(&[0]))]), ..note(1029, [48, 670, 500, 706], "") };
    let right = [words(&[0x800]), shorts(&[2])].concat();
    let number = Shape { placeholder: 8, text: text(4, "*", &[looks(1, 0, &right, &letters(0, 12, 0x0200_0000)), atom(0x0FD8, &words(&[0]))]), ..note(1030, [760, 670, 912, 706], "") };
    Page {
        more: vec![record(0, 0, 0x0FA3, &title), record(0, 1, 0x0FA3, &body)],
        shapes: vec![
            Shape { id: 1026, kind: 1, place: [0, 0, 960, 14], props: vec![(0x181, ACCENT), NO_LINE], ..Shape::default() },
            Shape { placeholder: 1, text: text(0, "Click to edit the title", &[]), id: 1027, props: vec![(0x87, 1), NO_FILL, NO_LINE], place: [48, 36, 912, 132], kind: 1, ..Shape::default() },
            Shape { placeholder: 2, text: text(1, "Click to edit the text", &[]), id: 1028, props: vec![NO_FILL, NO_LINE], place: [48, 156, 912, 640], kind: 1, ..Shape::default() },
            footer,
            number,
        ],
        background: vec![(0x181, 0x0800_0000)],
        scheme: Some(SCHEME),
        ..Page::default()
    }
}

fn main() {
    let first = Page {
        takes: 3,
        layout: 0,
        background: vec![(0x180, 7), (0x181, 0x0800_0004), (0x183, 0x0800_0000)],
        shapes: vec![
            placeholder(2050, 1027, 13, [48, 210, 912, 330], 0),
            placeholder(2051, 1028, 14, [48, 340, 912, 440], 1),
            part(2052, 2, [48, 470, 200, 520], ACCENT, "Final"),
        ],
        outline: [text(0, "Site survey, press hall 2", &[]), text(1, "Cabinets, cable routes and power before the upgrade", &[atom(0x0FA6, &[words(&[0x108]), shorts(&[0, 0])].concat()), looks(51, 0, &[words(&[1]), shorts(&[0])].concat(), &words(&[0]))])].concat(),
        notes: "Start with the plan of the hall.\rThe survey took two days.",
        ..Page::default()
    };
    let list_text = "Power\rTwo feeds, 400 V, with room for one more\rCable routes\rTray 3 is full: a new one above the crane\rProject page";
    let level = |letters: usize, level: i16| [words(&[letters as u32 + 1]), shorts(&[level]), words(&[0])].concat();
    let levels: Vec<u8> = list_text.split('\r').enumerate().flat_map(|(i, line)| level(line.chars().count(), i16::from(i == 1 || i == 3))).collect();
    let at = list_text.find("Project").unwrap() as u32;
    let link = list(0x0FF2, &[atom(0x0FF3, &[words(&[0, 1]), vec![4, 0, 0, 0, 8, 0, 0, 0]].concat())]);
    let body = [atom(0x0FA1, &[levels, words(&[list_text.len() as u32 + 1, 0])].concat()), link, atom(0x0FDF, &words(&[at, at + 12]))];
    let second = Page {
        takes: 7,
        layout: 1,
        shapes: vec![placeholder(2060, 1027, 13, [48, 36, 912, 132], 0), placeholder(2061, 1028, 14, [48, 156, 912, 560], 1)],
        outline: [text(0, "What we found", &[]), text(1, list_text, &body)].concat(),
        ..Page::default()
    };
    let arrow = |id, left: i16| Shape { id, kind: 13, place: [left, 290, left + 70, 330], props: vec![(0x181, 0x0800_0002), NO_LINE], ..Shape::default() };
    let third = Page {
        takes: 7,
        layout: 6,
        shapes: vec![
            placeholder(2070, 1027, 13, [48, 36, 912, 132], 0),
            part(2071, 22, [70, 230, 230, 390], 0x58_A63C, "Feed"),
            arrow(2072, 250),
            part(2073, 1, [340, 230, 580, 390], ACCENT, "Cabinet A4"),
            arrow(2074, 600),
            part(2075, 3, [690, 230, 850, 390], 0x2F_6FE0, "Press"),
            note(2076, [70, 430, 850, 480], "The cabinet is replaced over one weekend; the press keeps its drives."),
        ],
        outline: text(0, "Power, from feed to press", &[]),
        ..Page::default()
    };
    let target = list(0x0FD7, &[atom(0x0FD3, &words(&[1])), record(0, 1, 0x0FBA, &wide("https://github.com/manu14357/uniview"))]);
    let headers = record(15, 3, 0x0FD9, &[atom(0x0FDA, &shorts(&[0, 0x28])), record(0, 2, 0x0FBA, &wide("UniView sample"))].concat());
    let deck = Ppt { master: master(), slides: vec![first, second, third], document: vec![headers, list(0x0409, &[target])], plain_titles: true, ..Ppt::default() };
    let path = std::env::args().nth(1).expect("where to write it");
    std::fs::write(path, deck.bytes()).expect("the file can be written");
}
