//! Files that are damaged, hostile or something else.

use std::time::{Duration, Instant};

use uniview_opc::testing::{Random, Zip};
use uniview_opc::Package;
use uniview_slides::Deck;

use crate::builder::*;

const SAMPLE: &[u8] = include_bytes!("../../../../../../demo/public/samples/project-review.pptx");

pub fn refusal(bytes: Vec<u8>) -> String {
    Deck::open(bytes, None).map(|_| ()).unwrap_err()
}

fn words(words: &str) -> String {
    shape("", &xfrm(0, 0, 300, 50), &text(words))
}

#[test]
fn the_sample_is_complete() {
    let deck = Deck::open(SAMPLE.to_vec(), None).unwrap();
    let info = deck.info();
    assert_eq!((info.slides, info.width.round(), info.height), (5, 1280.0, 720.0));
    assert_eq!((info.title.as_str(), info.author.as_str()), ("Controls upgrade", "UniView"));
    assert!(deck.notes(0).starts_with("Welcome"));
    let all: String = (0..5).map(|i| deck.slide(i, &mut fonts()).text).collect();
    for word in ["Controls", "eight", "Hand", "Ventilation", "42%", "450", "48,200", "Target"] {
        assert!(all.contains(word), "{word}");
    }
}

#[test]
fn files_that_are_no_presentation_say_so() {
    let half = SAMPLE[..SAMPLE.len() / 2].to_vec();
    for bytes in [vec![], b"PK\x03\x04".to_vec(), b"hello, this is a text".to_vec(), vec![0; 5000], half] {
        let message = refusal(bytes);
        assert!(message.starts_with('['), "{message}");
    }
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let word = Zip::default()
        .stored("[Content_Types].xml", types.as_bytes())
        .stored("_rels/.rels", relations(&[("officeDocument", "word/document.xml")]).as_bytes())
        .stored("word/document.xml", b"<w:document xmlns:w=\"w\"/>")
        .finish();
    assert!(refusal(word).starts_with("[unsupported]"));
    assert!(refusal(Builder::new().bytes()).starts_with("[empty]"));
}

#[test]
fn missing_parts_lose_only_themselves() {
    let gone = [
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/theme/theme1.xml",
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        "ppt/slides/_rels/slide1.xml.rels",
        "[Content_Types].xml",
        "_rels/.rels",
    ];
    for part in gone {
        let deck = Deck::open(Builder::new().slide(&words("here"), &[]).without(part).bytes(), None);
        let deck = deck.unwrap_or_else(|error| panic!("{part}: {error}"));
        assert_eq!(texts(&slide(&deck, 0)).len(), 1, "{part}");
    }
    // A slide that is listed but not there is skipped.
    let deck = Builder::new().slide("", &[]).slide(&words("here"), &[]).without("ppt/slides/slide1.xml").open();
    assert_eq!((deck.info().slides, texts(&slide(&deck, 0)).len()), (1, 1));
}

#[test]
fn a_lost_list_of_slides_is_found_again_in_order() {
    let builder = (1..=11).fold(Builder::new(), |deck, i| deck.slide(&words(&format!("n{i}")), &[]));
    let deck = builder.with("ppt/presentation.xml", &part("presentation", "")).open();
    assert_eq!(deck.info().slides, 11);
    assert!(texts(&slide(&deck, 1))[0].starts_with("\"n2\""));
}

#[test]
fn strict_files_have_other_names_for_the_same() {
    let strict = |text: String| {
        text.replace("schemas.openxmlformats.org/drawingml/2006/main", "purl.oclc.org/ooxml/drawingml/main")
            .replace("schemas.openxmlformats.org/presentationml/2006/main", "purl.oclc.org/ooxml/presentationml/main")
            .replace("schemas.openxmlformats.org/officeDocument/2006/relationships", "purl.oclc.org/ooxml/officeDocument/relationships")
    };
    let files = [
        ("_rels/.rels", relations(&[("officeDocument", "ppt/presentation.xml")])),
        ("ppt/presentation.xml", part("presentation", r#"<p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst>"#)),
        ("ppt/_rels/presentation.xml.rels", relations(&[("slide", "slides/slide1.xml")])),
        ("ppt/slides/slide1.xml", part("sld", &tree(&words("strict")))),
    ];
    let zip = files.into_iter().fold(Zip::default(), |zip, (name, text)| zip.deflated(name, strict(text).as_bytes()));
    let deck = Deck::open(zip.finish(), None).unwrap();
    assert_eq!(texts(&slide(&deck, 0)).len(), 1);
}

#[test]
fn circles_and_depth_come_to_an_end() {
    // A layout that is its own master.
    Builder::new()
        .with("ppt/slideLayouts/_rels/slideLayout1.xml.rels", &relations(&[("slideMaster", "slideLayout1.xml")]))
        .slide(&shape(r#"<p:ph idx="1"/>"#, "", &text("a")), &[])
        .drawn();
    let deep = "<p:grpSp>".repeat(5000) + &words("deep") + &"</p:grpSp>".repeat(5000);
    Builder::new().slide(&deep, &[]).drawn();
}

#[test]
fn entities_are_not_blown_up() {
    let bomb = r#"<!DOCTYPE a [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;">]>"#;
    let slide = bomb.to_string() + &part("sld", &tree(&words("&c;&c;&c;")));
    let drawn = Builder::new().whole_slide(&slide, &[]).open().slide(0, &mut fonts());
    assert!(drawn.text.len() < 100);
}

#[test]
fn wild_numbers_do_no_harm() {
    for n in ["9223372036854775807", "-9223372036854775808", "1e308", "NaN", "0", "-1", "", "99999999999999999999999"] {
        let place = format!(r#"<a:xfrm rot="{n}"><a:off x="{n}" y="{n}"/><a:ext cx="{n}" cy="{n}"/></a:xfrm>"#);
        let line = format!(r#"<a:ln w="{n}"><a:solidFill><a:srgbClr val="FF0000"><a:lumMod val="{n}"/></a:srgbClr></a:solidFill></a:ln>"#);
        let spacing = format!(r#"<a:pPr marL="{n}" indent="{n}" lvl="{n}"><a:lnSpc><a:spcPct val="{n}"/></a:lnSpc></a:pPr>"#);
        let body = format!(r#"<a:p>{spacing}<a:r><a:rPr sz="{n}" spc="{n}" baseline="{n}"/><a:t>some words</a:t></a:r></a:p>"#);
        let wild = shape("", &format!(r#"{place}<a:prstGeom prst="star24"/>{line}"#), &body);
        let both = wild + &shape("", &(xfrm(0, 0, 100, 100) + &line), &body);
        Builder::new().slide(&format!("{both}<p:grpSp><p:grpSpPr>{place}</p:grpSpPr>{both}</p:grpSp>"), &[]).drawn();
    }
}

/// Open and draw everything, within the time a person would wait.
pub fn look_at(bytes: Vec<u8>, what: &str) -> bool {
    let start = Instant::now();
    let deck = Deck::open(bytes, None);
    if let Ok(deck) = &deck {
        let mut fonts = fonts();
        for i in 0..deck.info().slides.min(8) {
            deck.slide(i, &mut fonts);
            deck.notes(i);
        }
        (0..20).for_each(|i| drop(deck.picture(i)));
    }
    assert!(start.elapsed() < Duration::from_secs(5), "{what}");
    deck.is_ok()
}

#[test]
fn damaged_files_never_crash_or_hang() {
    let mut random = Random(0x5EED_0001);
    let opened = (0..400).filter(|i| look_at(random.damaged(SAMPLE), &i.to_string())).count();
    assert!(opened > 50, "{opened}");
}

#[test]
fn damaged_parts_never_crash_or_hang() {
    // Damage inside the parts, which in a packed part would only break the packing.
    let package = Package::open(SAMPLE.to_vec()).unwrap();
    let names: Vec<String> = package.names().map(str::to_string).collect();
    let parts: Vec<(String, Vec<u8>)> = names.iter().filter_map(|name| Some((name.clone(), package.read(name).ok()?.to_vec()))).collect();
    assert!(parts.len() > 20);
    let mut random = Random(0x5EED_0002);
    for _ in 0..300 {
        let hit = random.below(parts.len());
        let mut zip = Zip::default();
        for (i, (name, data)) in parts.iter().enumerate() {
            zip = if i == hit { zip.stored(name, &random.damaged(data)) } else { zip.stored(name, data) };
        }
        look_at(zip.finish(), &parts[hit].0);
    }
}
