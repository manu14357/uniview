//! Whole `.doc` files, written by [`Maker`].

use super::file::Table;
use super::maker::*;
use crate::file::WordFile;
use crate::model::{Block, Content, Graphic, Link};
use crate::props::{Align, Rgb};
use crate::tests::{fonts, furniture, lines, pages, survives};
use uniview_opc::testing::Random;

fn open(maker: &mut Maker) -> WordFile {
    let mut file = WordFile::open(maker.finish(), None).unwrap();
    let mut fonts = fonts();
    while file.next_page(&mut fonts) {}
    file
}

fn paragraph(file: &mut WordFile, index: usize) -> std::rc::Rc<crate::model::Paragraph> {
    match file.layouter.document.block(index) {
        Some(Block::Paragraph(paragraph)) => paragraph,
        other => panic!("{other:?}"),
    }
}

fn record(head: u16, kind: u16, content: &[u8]) -> Vec<u8> {
    crate::old::record(head, kind, content)
}

/// A picture of 2 by 1 dots.
const GIF: &[u8] = b"GIF89a\x02\x00\x01\x00\x80\x00\x00\xff\x00\x00\x00\x00\xff,\x00\x00\x00\x00\x02\x00\x01\x00\x00\x02\x02D\n\x00;";

#[test]
fn text_and_its_looks() {
    let mut maker = Maker::default();
    // Style 1 is bold.
    maker.style(1, 0xFFF, &[], &[]).style(1, 0, &sprm(0x2403, &[1]), &sprm(0x0835, &[1]));
    maker.run("plain ", &[]).run("not bold ", &sprm(0x0835, &[0x81]));
    maker.run("red", &[sprm(0x6870, &[200, 0, 0, 0]), sprm(0x4A43, &words(&[40]))].concat());
    maker.mark('\r', 1, &[]);
    maker.run("No\u{1e}break so\u{1f}ft \u{5d0} 中 👩 e\u{301}", &[]).mark('\r', 0, &sprm(0x2461, &[3]));
    let mut file = open(&mut maker);
    assert_eq!(pages(&file), [["plain not bold red", "No\u{2011}break so\u{ad}ft \u{5d0} 中 👩 e\u{301}"]]);
    let first = paragraph(&mut file, 0);
    let document = &file.layouter.document;
    let style = document.styles.resolve(first.style.as_ref().unwrap(), &document.lists);
    assert_eq!((style.props.para.align, style.props.run.bold), (Some(Align::Center), Some(true)));
    assert_eq!(first.content[1].props.bold, Some(false));
    let red = &first.content[2].props;
    assert_eq!((red.color, red.size), (Some(Some(Rgb(200, 0, 0))), Some(20.0)));
    assert_eq!(paragraph(&mut file, 1).props.align, Some(Align::Justify));
}

#[test]
fn letters_of_one_byte_and_changes_of_a_piece() {
    let mut maker = Maker::default();
    (maker.narrow, maker.piece) = (true, 0x55 << 1 | 1 << 8);
    maker.p("caf\u{e9}");
    let mut file = open(&mut maker);
    assert_eq!(pages(&file), [["caf\u{e9}"]]);
    assert_eq!(paragraph(&mut file, 0).content[0].props.bold, Some(true));
}

#[test]
fn deleted_text_is_gone_and_joins_paragraphs() {
    let mut maker = Maker::default();
    let gone = sprm(0x0800, &[1]);
    maker.run("One", &[]).run(" two", &gone).run(" three", &sprm(0x0801, &[1])).mark('\r', 0, &[]);
    assert_eq!(pages(&open(&mut maker)), [["One three"]]);
}

#[test]
fn a_table_with_another_one_inside() {
    let mut maker = Maker::default();
    maker.cell("A").run("B", &[]).mark('\r', 0, &sprm(0x2416, &[1]));
    let inner = |more: &[u8]| [sprm(0x2416, &[1]), sprm(0x6649, &numbers(&[2])), more.to_vec()].concat();
    maker.run("in", &[]).mark('\r', 0, &inner(&sprm(0x244B, &[1])));
    maker.mark('\r', 0, &inner(&[sprm(0x244C, &[1]), cells(&[0, 800], &[0])].concat()));
    maker.cell("").row(&cells(&[-108, 1000, 3000], &[0, 0])).p("After");
    let mut file = open(&mut maker);
    let Some(Block::Table(table)) = file.layouter.document.block(0) else { panic!() };
    assert_eq!(table.grid, [55.4, 100.0]);
    assert!(matches!(table.rows[0].cells[1].blocks[..], [Block::Paragraph(_), Block::Table(_), Block::Paragraph(_)]));
    assert_eq!(pages(&file), [["A", "B", "in", "", "After"]]);
    // The first text stands on the margin of the page.
    assert_eq!(lines(&file, 0)[0].x, 20.0);
}

#[test]
fn sections_headers_and_notes() {
    let mut maker = Maker::default();
    maker.run("One", &[]).run("\u{2}", &sprm(0x0855, &[1])).mark('\u{c}', 0, &[]);
    let note = maker.at() - 2;
    maker.section(&small_page());
    maker.p("Two");
    maker.section(&small_page()).end(Story::Body);
    let body = maker.at();
    maker.run("\u{2}", &sprm(0x0855, &[1])).p(" Note").p("").end(Story::Footnotes);
    let notes = maker.at() - body;
    let start = maker.at();
    maker.p("Head").p("");
    let header = maker.at() - start;
    maker.run("\u{13} PAGE \u{14}9\u{15}", &[]).mark('\r', 0, &[]).p("");
    let footer = maker.at() - start;
    maker.p("").end(Story::Headers);
    // Six separators, then even and odd headers, even and odd footers, and first ones.
    let mut stories = vec![0; 8];
    stories.extend([header, header, footer, footer, footer]);
    stories.extend([footer; 7]);
    maker.table(Table::Headers, plc(&stories, &[]));
    maker.table(Table::FootnoteRefs, plc(&[note, body], &[words(&[1])]));
    maker.table(Table::FootnoteTexts, plc(&[0, notes - 1, notes], &[]));
    let file = open(&mut maker);
    let found = pages(&file);
    assert_eq!(found.len(), 2);
    assert!(found[0][0].starts_with("One") && found[0].last().unwrap().ends_with("Note"), "{found:?}");
    // The second section goes on with the header of the first one.
    assert_eq!([furniture(&file, 0), furniture(&file, 1)], [["Head", "1"], ["Head", "2"]]);
}

#[test]
fn items_of_lists_have_numbers() {
    let mut maker = Maker::default();
    let level = |text: &str, format: u8, places: &[u8]| {
        let mut head = [&1i32.to_le_bytes()[..], &[format, 0], places].concat();
        head.resize(28, 0);
        let text: Vec<i16> = text.encode_utf16().map(|unit| unit as i16).collect();
        [head, words(&[text.len() as i16]), words(&text)].concat()
    };
    let mut definition = numbers(&[7, 0]);
    definition.resize(28, 0);
    let levels: Vec<Vec<u8>> =
        [level("\0)", 4, &[1]), level("\0.\u{1}", 0, &[1, 3])].into_iter().chain((2..9).map(|_| level("", 0, &[]))).collect();
    let table = [words(&[1]), definition].concat();
    let length = table.len();
    maker.table(Table::ListDefinitions, [table, levels.concat()].concat());
    maker.table(Table::Lists, [numbers(&[1, 7, 0, 0, 0]), vec![0xFF; 4]].concat());
    let item = |level: u8| [sprm(0x260A, &[level]), sprm(0x460B, &words(&[1]))].concat();
    for (text, level) in [("first", 0), ("inner", 1), ("inner", 1), ("second", 0)] {
        maker.run(text, &[]).mark('\r', 0, &item(level));
    }
    maker.p("none");
    let mut bytes = maker.finish();
    // The levels stand behind the table, which its length does not count.
    let file = uniview_cfb::CompoundFile::open(bytes.clone()).unwrap();
    let (mut main, tables) = (file.read("WordDocument").unwrap().into_owned(), file.read("1Table").unwrap().into_owned());
    let at = 158 + 8 * Table::ListDefinitions as usize;
    main[at..at + 4].copy_from_slice(&(length as u32).to_le_bytes());
    bytes = uniview_cfb::Writer::new().stream("WordDocument", &main).stream("1Table", &tables).finish();
    let mut file = WordFile::open(bytes, None).unwrap();
    let label = |file: &mut WordFile, i| paragraph(file, i).label.as_ref().map(|label| label.text.clone()).unwrap_or_default();
    assert_eq!([0, 1, 2, 3, 4].map(|i| label(&mut file, i)), ["a)", "a.1", "a.2", "b)", ""]);
}

#[test]
fn links_and_places_in_the_document() {
    let mut maker = Maker::default();
    maker.run("See \u{13} HYPERLINK \"http://a.b/\" \u{14}there\u{15} and \u{13} PAGEREF place \\h \u{14}2\u{15}.", &[]);
    maker.mark('\r', 0, &[]).p("Here");
    let place = maker.at() - 5;
    maker.table(Table::BookmarkNames, [vec![0xFF, 0xFF], words(&[1, 0, 5]), words(&"place".bytes().map(i16::from).collect::<Vec<_>>())].concat());
    maker.table(Table::BookmarkStarts, plc(&[place, place + 5], &[numbers(&[0])]));
    let mut file = open(&mut maker);
    assert_eq!(pages(&file), [["See there and 2.", "Here"]]);
    assert_eq!(file.layouter.document.links.all, [Link::Address("http://a.b/".into()), Link::Bookmark("place".into())]);
    assert!(matches!(&paragraph(&mut file, 1).content[0].content, Content::Bookmark(name) if &**name == "place"));
}

fn shape(kind: u16, id: i32, properties: &[(u16, i32)]) -> Vec<u8> {
    let list: Vec<u8> = properties.iter().flat_map(|(id, value)| [&id.to_le_bytes()[..], &value.to_le_bytes()].concat()).collect();
    let content = [record(kind << 4 | 2, 0xF00A, &numbers(&[id, 0xA00])), record((properties.len() as u16) << 4 | 3, 0xF00B, &list)];
    record(0xF, 0xF004, &content.concat())
}

#[test]
fn a_picture_in_the_line() {
    let mut maker = Maker::default();
    let blip = record(0x6E0 << 4, 0xF01E, &[&[0; 17], GIF].concat());
    let entry = record(0x62, 0xF007, &[&[0; 36][..], &blip].concat());
    let records = [shape(75, 1025, &[(0x104 | 0x4000, 1), (0x100, 0x8000)]), entry].concat();
    let mut head = [&(68 + records.len() as u32).to_le_bytes()[..], &words(&[68, 0x64])].concat();
    head.resize(28, 0);
    // 100 by 60 points at half the size; the upper half is cut off.
    head.extend(words(&[2000, 1200, 500, 500]));
    head.resize(68, 0);
    maker.data = [vec![9; 10], head, records].concat();
    let place = [sprm(0x0855, &[1]), sprm(0x6A03, &numbers(&[10]))].concat();
    maker.run("\u{1}", &place).mark('\r', 0, &[]);
    let mut file = open(&mut maker);
    let Content::Drawing(drawing) = &paragraph(&mut file, 0).content[0].content else { panic!() };
    assert_eq!((drawing.width, drawing.height), (50.0, 15.0));
    file.draw(0, &mut fonts());
    assert_eq!(file.picture(0).unwrap().mime, "image/gif");
}

#[test]
fn a_box_of_text_beside_the_text() {
    let mut maker = Maker::default();
    maker.run("a\u{8}b", &sprm(0x0855, &[1])).mark('\r', 0, &[]).end(Story::Body);
    maker.p("In the box").p("").end(Story::TextBoxes);
    let group = record(0xF, 0xF000, &[]);
    let first = record(0xF, 0xF004, &record(2, 0xF00A, &numbers(&[1024, 5])));
    let shapes = record(0xF, 0xF003, &[first, shape(202, 1025, &[(0x80, 1 << 16), (0x81, 0), (0x82, 0)])].concat());
    maker.table(Table::Drawings, [group, vec![0], record(0xF, 0xF002, &shapes)].concat());
    // From the edge of the page, text below and above it.
    let place = [numbers(&[1025, 1000, 2000, 3000, 3000]), words(&[1 << 1 | 1 << 3 | 1 << 5, 0, 0])].concat();
    maker.table(Table::Shapes, plc(&[1, 4], &[place]));
    let mut entry = numbers(&[0, 0, 0]);
    entry.resize(22, 0);
    entry[14..18].copy_from_slice(&1025i32.to_le_bytes());
    maker.table(Table::TextBoxes, plc(&[0, 12, 13], &[entry.clone(), entry]));
    let mut file = WordFile::open(maker.finish(), None).unwrap();
    let mut fonts = fonts();
    while file.next_page(&mut fonts) {}
    assert_eq!(pages(&file), [["ab"]]);
    let Content::Anchor(anchor) = &paragraph(&mut file, 0).content[1].content else { panic!() };
    assert_eq!((anchor.drawing.width, anchor.drawing.height), (100.0, 50.0));
    let Graphic::Old(old) = &anchor.drawing.graphic else { panic!() };
    assert_eq!(old.texts.len(), 1);
    let drawn = file.draw(0, &mut fonts);
    assert!(drawn.text.contains("In the box"), "{}", drawn.text);
}

#[test]
fn a_password_is_asked_for() {
    let mut maker = Maker::default();
    maker.password = Some("secret");
    let bytes = maker.p("Nobody knows").finish();
    for wrong in [None, Some("wrong")] {
        let Err(message) = WordFile::open(bytes.clone(), wrong).map(|_| ()) else { panic!("opened") };
        assert!(message.starts_with("[password]"), "{message}");
    }
    let mut file = WordFile::open(bytes, Some("secret")).unwrap();
    while file.next_page(&mut fonts()) {}
    assert_eq!(pages(&file), [["Nobody knows"]]);
}

#[test]
fn of_word_95_the_text_is_shown() {
    let text = b"Caf\xe9\rA\x07B\x07\x07See \x13PAGE\x142\x15!\r";
    let mut main = vec![0u8; 400];
    main[..4].copy_from_slice(&[0xDC, 0xA5, 0x65, 0]);
    main[6] = 9;
    main[24..28].copy_from_slice(&400u32.to_le_bytes());
    main[52..56].copy_from_slice(&(text.len() as u32).to_le_bytes());
    main.extend(text);
    let mut file = WordFile::open(uniview_cfb::Writer::new().stream("WordDocument", &main).finish(), None).unwrap();
    while file.next_page(&mut fonts()) {}
    assert_eq!(pages(&file), [["Caf\u{e9}", "A\tB", "See 1!"]]);
}

/// A bit of everything.
fn varied() -> Vec<u8> {
    let mut maker = Maker::default();
    maker.style(1, 0xFFF, &sprm(0xA414, &words(&[120])), &[]).style(1, 0, &sprm(0x2403, &[1]), &sprm(0x0835, &[1]));
    maker.p("One").run("\u{13} HYPERLINK \"http://a.b/\" \u{14}there\u{15}\u{8}", &sprm(0x0855, &[1])).mark('\r', 1, &[]);
    for i in 0..12i16 {
        maker.cell("A").cell("B").row(&[cells(&[-108, 1000, 3000], &[0x60, 0]), sprm(0x9407, &words(&[300 - 50 * i]))].concat());
    }
    maker.mark('\u{c}', 0, &[]);
    maker.section(&small_page());
    maker.p("Two").section(&[small_page(), sprm(0x500B, &words(&[1]))].concat());
    maker.finish()
}

#[test]
fn damaged_files_do_not_stop_the_engine() {
    let whole = varied();
    assert!(survives(whole.clone()));
    for end in (0..whole.len()).step_by(whole.len() / 60 + 1) {
        survives(whole[..end].to_vec());
    }
    // Inside the streams, so that the container stays whole.
    let file = uniview_cfb::CompoundFile::open(whole).unwrap();
    let (main, tables) = (file.read("WordDocument").unwrap().into_owned(), file.read("1Table").unwrap().into_owned());
    let mut random = Random(11);
    let mut opened = 0;
    for _ in 0..300 {
        let (mut main, mut tables) = (main.clone(), tables.clone());
        for _ in 0..=random.below(6) {
            let stream = if random.below(2) == 0 { &mut main } else { &mut tables };
            let at = random.below(stream.len());
            stream[at] = random.number() as u8;
        }
        let bytes = uniview_cfb::Writer::new().stream("WordDocument", &main).stream("1Table", &tables).finish();
        opened += usize::from(survives(bytes));
    }
    assert!(opened > 150, "only {opened} of 300 opened");
}

/// Files that other programs wrote do not always mark signs as special.
#[test]
fn a_sign_without_its_mark() {
    let mut maker = Maker::default();
    maker.run("100", &[]).run("(", &sprm(0x6A09, &[0, 0, 0xB0, 0xF0])).run("C (", &[]).mark('\r', 0, &[]);
    let mut file = open(&mut maker);
    // The file names no font for it, so the sign itself is kept.
    let first = paragraph(&mut file, 0);
    assert!(matches!(&first.content[1].content, Content::Text(text) if &**text == "\u{F0B0}"), "{first:?}");
}

/// Word writes the names of fields in its own language, and their number beside them.
#[test]
fn fields_with_names_of_other_languages() {
    let mut maker = Maker::default();
    maker.run("\u{13} SEITE \u{14}9\u{15} ", &[]);
    maker.run("\u{13} LIENHYPERTEXTE \"http://a.b/\" \u{14}there\u{15}", &[]).mark('\r', 0, &[]);
    let kind = |number: u8| vec![vec![0x13, number], vec![0x14, 0], vec![0x15, 0]].concat();
    maker.table(Table::Fields, plc(&[0, 8, 10, 12, 43, 49, 51], &[kind(33), kind(88)]));
    let file = open(&mut maker);
    assert_eq!(pages(&file), [["1 there"]]);
    assert_eq!(file.layouter.document.links.all, [Link::Address("http://a.b/".into())]);
}

#[test]
fn fields_that_store_no_result() {
    let mut maker = Maker::default();
    maker.run("\u{13} MACROBUTTON NoMacro [Click here]\u{15} \u{13} SYMBOL 176 \\f Symbol\u{15}", &[]).mark('\r', 0, &[]);
    assert_eq!(pages(&open(&mut maker)), [["[Click here] °"]]);
}

/// Every value of a change may be anything.
#[test]
fn changes_with_any_value() {
    let mut random = Random(23);
    let mut opened = 0;
    for _ in 0..60 {
        let mut maker = Maker::default();
        for _ in 0..12 {
            // Kinds of changes: of paragraphs, text, pictures, pages and tables.
            let mut change = || {
                let kind = [1u16, 2, 3, 4, 5][random.below(5)];
                let code = random.below(0x80) as u16 | (random.below(2) as u16) << 9 | kind << 10 | (random.below(8) as u16) << 13;
                let value: Vec<u8> = (0..[1, 1, 2, 4, 2, 2, 0, 3][usize::from(code >> 13)])
                    .map(|_| if random.below(2) == 0 { 0xFF } else { random.number() as u8 })
                    .collect();
                if code >> 13 == 6 { long(code, &[0xFF, 0x7F, 0xFF, 0xFF, 3, 0x80, 0xFF, 0x7F]) } else { sprm(code, &value) }
            };
            let (run, para, row) = ([change(), change()].concat(), [change(), change()].concat(), [change(), change()].concat());
            maker.run("\u{1}(\u{8}text", &run).mark('\r', 0, &para);
            maker.cell("A").row(&[cells(&[-32768, 32767, -5], &[0xFFFF, 0xFFFF]), row].concat());
        }
        opened += usize::from(survives(maker.finish()));
    }
    assert!(opened > 50, "only {opened} of 60 opened");
}
