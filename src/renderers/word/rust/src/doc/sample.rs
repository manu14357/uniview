//! The `.doc` file of the demo. To write it again:
//! `cargo test -p uniview-word --lib write_the_sample -- --ignored`

use super::file::Table;
use super::maker::*;
use crate::tests::{fonts, furniture, pages, survives};
use crate::WordFile;

const PLACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../demo/public/samples/garden-plan.doc");

fn font(name: &str) -> Vec<u8> {
    let units: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    [&[39 + units.len() as u8][..], &[0; 39], &units].concat()
}

fn sample() -> Vec<u8> {
    let mut maker = Maker::default();
    let names = ["Times New Roman", "Arial"];
    maker.table(Table::Fonts, [words(&[2, 0]), names.map(font).concat()].concat());
    let (size, after) = (|half: i16| sprm(0x4A43, &words(&[half])), |twips: i16| sprm(0xA414, &words(&[twips])));
    let green = sprm(0x6870, &[40, 110, 60, 0]);
    let heading = [sprm(0x4A4F, &words(&[1])), sprm(0x0835, &[1]), green];
    // Text, title and headings.
    maker.style(1, 0xFFF, &after(160), &size(22));
    maker.style(1, 0, &after(200), &[heading.concat(), size(44)].concat());
    maker.style(1, 0, &[sprm(0xA413, &words(&[240])), after(100), sprm(0x2406, &[1])].concat(), &[heading.concat(), size(28)].concat());

    let bold = sprm(0x0835, &[1]);
    maker.run("Community garden plan", &[]).mark('\r', 1, &[]);
    maker.run("The garden behind the old school opens in ", &[]).run("April", &bold);
    maker.run(". This document was written the way Word 97 to 2003 wrote its files", &[]);
    maker.run("\u{2}", &[sprm(0x0855, &[1]), sprm(0x2A48, &[1])].concat());
    let note = maker.at() - 1;
    maker.run(".", &[]).mark('\r', 0, &[]);
    maker.run("Beds and who looks after them", &[]).mark('\r', 2, &[]);
    let shade = long(0xD609, &words(&[0x2C0A, 0x2C0A, 0x2C0A]));
    let edges = cells(&[-108, 2800, 6000, 9000], &[0, 0, 0]);
    let in_cell = [sprm(0x2416, &[1]), after(40)].concat();
    let rows = [["Bed", "Plants", "Looked after by"], ["North", "Beans, peas", "Class 4"], ["South", "Tomatoes, basil", "Neighbours"], ["Pond", "Reeds, water lilies", "Class 6"]];
    for (i, row) in rows.iter().enumerate() {
        for text in row {
            maker.run(text, if i == 0 { &bold } else { &[] }).mark('\u{7}', 0, &in_cell);
        }
        maker.row(&if i == 0 { [edges.clone(), shade.clone(), sprm(0x3404, &[1])].concat() } else { edges.clone() });
    }
    maker.run("What is still missing", &[]).mark('\r', 2, &[]);
    let indent = [sprm(0x845E, &words(&[360])), sprm(0x8460, &words(&[-360])), after(60)].concat();
    for text in ["A water butt beside the shed", "Two benches in the shade", "Labels for the herbs"] {
        maker.run(&format!("\u{2022}\t{text}"), &[]).mark('\r', 0, &indent);
    }
    maker.run("On the next page is the calendar.", &[]).mark('\u{c}', 0, &[]);
    let margins = [(0xB021, 1440), (0xB022, 1440), (0x9023, 1440), (0x9024, 1440)];
    let page: Vec<u8> = margins.iter().flat_map(|(code, length)| sprm(*code, &words(&[*length]))).collect();
    maker.section(&page);
    maker.run("Calendar", &[]).mark('\r', 2, &[]);
    maker.run("March: turn the compost. April: sow beans and peas. June: the first harvest.", &[]).mark('\r', 0, &[]);
    maker.section(&page).end(Story::Body);

    let body = maker.at();
    maker.run("\u{2}", &[sprm(0x0855, &[1]), sprm(0x2A48, &[1])].concat());
    maker.run(" It is a sample of UniView and not a real plan.", &[]).mark('\r', 0, &[]).p("").end(Story::Footnotes);
    let notes = maker.at() - body;
    let start = maker.at();
    maker.run("Garden plan \u{b7} page \u{13} PAGE \u{14}1\u{15}", &size(18)).mark('\r', 0, &sprm(0x2461, &[1])).p("").p("");
    maker.end(Story::Headers);
    let footer = maker.at() - start - 1;
    let mut stories = vec![0; 10];
    stories.extend(vec![footer; 10]);
    maker.table(Table::Headers, plc(&stories, &[]));
    maker.table(Table::FootnoteRefs, plc(&[note, body], &[words(&[1])]));
    maker.table(Table::FootnoteTexts, plc(&[0, notes - 1, notes], &[]));
    maker.finish()
}

#[test]
#[ignore = "writes a file"]
fn write_the_sample() {
    std::fs::write(PLACE, sample()).unwrap();
}

#[test]
fn the_sample_of_the_demo() {
    let bytes = std::fs::read(PLACE).unwrap();
    let mut file = WordFile::open(bytes.clone(), None).unwrap();
    while file.next_page(&mut fonts()) {}
    let pages = pages(&file);
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0][0], "Community garden plan");
    assert!(pages[0].iter().any(|line| line == "Tomatoes, basil"));
    assert_eq!(furniture(&file, 1), ["Garden plan \u{b7} page 2"]);
    assert!(survives(bytes));
}
