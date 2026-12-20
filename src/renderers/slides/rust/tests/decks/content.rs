//! What is on slides: text, groups, links, tables, pictures.

use uniview_slides::Deck;

use crate::builder::*;

#[test]
fn turned_and_mirrored_groups_move_what_is_in_them() {
    let looks = r#"<a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="123456"/></a:solidFill>"#;
    let child = shape("", &(xfrm(0, 0, 10, 10) + looks), "");
    let group = |attributes: &str| {
        let place = format!(
            r#"<a:xfrm {attributes}><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="1905000"/><a:chOff x="0" y="0"/><a:chExt cx="952500" cy="952500"/></a:xfrm>"#
        );
        let group = format!("<p:grpSp><p:nvGrpSpPr/><p:grpSpPr>{place}</p:grpSpPr>{child}</p:grpSp>");
        corner(&Builder::new().slide(&group, &[]).drawn())
    };
    assert_eq!(group(""), (100.0, 100.0));
    assert_eq!(group(r#"flipH="1""#), (280.0, 100.0));
    assert_eq!(group(r#"flipV="1""#), (100.0, 280.0));
    assert_eq!(group(r#"rot="10800000""#), (280.0, 280.0));
}

/// The upper left corner on the slide of the only shape, which is 20 pixels wide and high.
fn corner(lines: &[String]) -> (f32, f32) {
    let transforms: Vec<&str> = lines.iter().filter_map(|line| line.strip_prefix("transform ")).collect();
    assert_eq!(transforms.len(), 1, "{lines:?}");
    let [a, b, c, d, e, f] = transforms[0].split(' ').map(|n| n.parse::<f32>().unwrap()).collect::<Vec<_>>()[..] else { panic!() };
    ((a * 20.0 + c * 20.0).min(0.0) + e, (b * 20.0 + d * 20.0).min(0.0) + f)
}

/// Where the links of a slide go that has only this text. Slides 2 and 3 exist.
fn links(body: &str, rels: &[(&str, &str)]) -> Vec<String> {
    let deck = Builder::new().slide(&shape("", &xfrm(0, 0, 300, 50), body), rels).slide("", &[]).slide("", &[]).open();
    let lines = slide(&deck, 0).into_iter().filter(|line| line.starts_with("link "));
    lines.map(|line| line.rsplit(' ').next().unwrap_or("").to_string()).collect()
}

fn link(action: &str) -> String {
    format!(r#"<a:p><a:r><a:rPr><a:hlinkClick r:id="rId2"{action}/></a:rPr><a:t>go</a:t></a:r></a:p>"#)
}

#[test]
fn links_go_to_the_web_and_to_slides_but_not_to_programs() {
    for good in ["https://example.com/a?b=1", "http://example.com/", "mailto:a@example.com"] {
        assert_eq!(links(&link(""), &[("hyperlink", good)]), [good]);
    }
    for bad in ["javascript:alert(1)", " JavaScript:alert(1)", "file:///C:/a.exe", "\\\\server\\share", "data:text/html,x", "vbscript:x", "calc.exe"] {
        assert!(links(&link(""), &[("hyperlink", bad)]).is_empty(), "{bad}");
    }
    assert_eq!(links(&link(r#" action="ppaction://hlinksldjump""#), &[("slide", "slide3.xml")]).len(), 1);
    assert!(links(&link(r#" action="ppaction://program""#), &[("hyperlink", "calc.exe")]).is_empty());
    assert!(links(&link(r#" action="ppaction://hlinksldjump""#), &[("slide", "slide9.xml")]).is_empty());
}

#[test]
fn right_to_left_cjk_and_emoji_keep_their_letters() {
    for sample in ["שלום עולם", "مرحبا بالعالم", "日本語のスライド、改行。", "👨‍👩‍👧‍👦 e\u{301} 🇩🇪", "a\u{200b}b", "ไทย"] {
        let body = format!(r#"<a:p><a:pPr rtl="1"/><a:r><a:t>{sample}</a:t></a:r></a:p>"#);
        let drawn = Builder::new().slide(&shape("", &xfrm(0, 0, 400, 300), &body), &[]).open().slide(0, &mut fonts());
        for letter in sample.chars().filter(|c| c.is_alphabetic()) {
            assert!(drawn.text.contains(letter), "{sample}: {letter}");
        }
    }
}

#[test]
fn the_newest_content_that_is_understood_is_drawn_once() {
    let words = |word: &str| shape("", &xfrm(0, 0, 300, 50), &text(word));
    let both = format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:z="urn:unknown" Requires="z">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
        words("new"),
        words("old"),
    );
    let lines = Builder::new().slide(&both, &[]).drawn();
    assert!(matches!(texts(&lines)[..], [one] if one.starts_with("\"old\"")), "{lines:?}");
}

#[test]
fn unknown_elements_do_not_hide_their_neighbours() {
    let known = shape("", &xfrm(0, 0, 300, 50), &text("here"));
    let shapes = format!(r#"<p:future><p:sp/></p:future>{known}<p:contentPart r:id="rId9"/><p:sp/><p:pic/><p:cxnSp/><p:graphicFrame/>"#);
    assert_eq!(texts(&Builder::new().slide(&shapes, &[]).drawn()).len(), 1);
}

fn table(rows: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr/><p:xfrm><a:off x="0" y="0"/><a:ext cx="1905000" cy="952500"/></p:xfrm><a:graphic><a:graphicData uri="x"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="952500"/><a:gridCol w="952500"/></a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

#[test]
fn tables_join_cells_and_survive_wrong_counts() {
    let cell = |attributes: &str, name: &str| format!("<a:tc {attributes}><a:txBody><a:bodyPr/>{}</a:txBody><a:tcPr/></a:tc>", text(name));
    let row = |cells: &str| format!(r#"<a:tr h="476250">{cells}</a:tr>"#);
    let first = cell(r#"gridSpan="2" rowSpan="2""#, "big") + &cell(r#"hMerge="1""#, "x");
    let second = cell(r#"vMerge="1""#, "y") + &cell(r#"vMerge="1" hMerge="1""#, "z");
    let lines = Builder::new().slide(&table(&(row(&first) + &row(&second))), &[]).drawn();
    assert!(matches!(texts(&lines)[..], [one] if one.starts_with("\"big\"")), "{lines:?}");
    // More cells than columns, spans that leave the table, no cells, no rows.
    let wild = row(&cell(r#"gridSpan="4000000000" rowSpan="-5""#, "a")) + &row(&cell("", "b").repeat(9)) + "<a:tr/>";
    Builder::new().slide(&table(&wild), &[]).drawn();
    Builder::new().slide(&table(""), &[]).drawn();
}

#[test]
fn pictures_are_numbered_and_missing_ones_are_left_out() {
    let picture = |id: &str| {
        let place = xfrm(5, 6, 70, 80);
        format!(r#"<p:pic><p:nvPicPr/><p:blipFill><a:blip r:embed="{id}"/><a:stretch/></p:blipFill><p:spPr>{place}</p:spPr></p:pic>"#)
    };
    let shapes = ["rId2", "rId3", "rId4", "rId99"].map(picture).concat();
    let rels = [("image", "../media/a.svg"), ("image", "../media/none.png"), ("image", "https://example.com/a.png")];
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#;
    let deck = Builder::new().with("ppt/media/a.svg", svg).slide(&shapes, &rels).open();
    let lines = slide(&deck, 0);
    let images: Vec<_> = lines.iter().filter_map(|line| line.strip_prefix("image ")?.split_once(' ')).collect();
    assert_eq!(images.len(), 1, "{lines:?}");
    assert_eq!(images[0].1, "0 0 70 80");
    assert!(lines.contains(&"transform 1 0 0 1 5 6".to_string()), "{lines:?}");
    assert!(deck.picture(images[0].0.parse().unwrap()).is_some());
    assert!(deck.picture(12_345).is_none());
}

#[test]
fn notes_are_read_without_the_number_of_their_page() {
    let body = text("Say hello.") + &text("Then go on.");
    let notes = shape(r#"<p:ph type="body" idx="1"/>"#, "", &body) + &shape(r#"<p:ph type="sldNum"/>"#, "", &text("7"));
    let deck = Builder::new()
        .with("ppt/notesSlides/n.xml", &part("notes", &tree(&notes)))
        .slide("", &[("notesSlide", "../notesSlides/n.xml")])
        .slide("", &[])
        .open();
    assert_eq!(deck.notes(0), "Say hello.\nThen go on.");
    assert_eq!((deck.notes(1), deck.notes(99)), (String::new(), String::new()));
}

#[test]
fn unusual_page_sizes() {
    let size = |size: &str| {
        let info = Deck::open(Builder::new().slide("", &[]).sized(size), None).unwrap().info();
        (info.width, info.height)
    };
    assert_eq!(size(r#"cx="6858000" cy="12192000""#), (720.0, 1280.0));
    for wrong in [r#"cx="0" cy="-5""#, r#"cx="99999999999999" cy="x""#, ""] {
        assert_eq!(size(wrong), (960.0, 720.0), "{wrong}");
    }
}

#[test]
fn five_hundred_slides() {
    let deck = (0..500).fold(Builder::new(), |deck, i| deck.slide(&shape("", &xfrm(0, 0, 300, 50), &text(&format!("slide{i}"))), &[])).open();
    assert_eq!(deck.info().slides, 500);
    assert!(texts(&slide(&deck, 499))[0].starts_with("\"slide499\""));
    assert!(slide(&deck, 500).is_empty());
}

#[test]
fn autofit_makes_text_smaller() {
    let size = |fit: &str| {
        let shape = shape("", &xfrm(0, 0, 300, 100), &text("words")).replace("bIns=\"0\"/>", &format!("bIns=\"0\">{fit}</a:bodyPr>"));
        let lines = Builder::new().slide(&shape, &[]).drawn();
        texts(&lines)[0].split(' ').nth(1).unwrap().parse::<f32>().unwrap()
    };
    assert_eq!(size(r#"<a:normAutofit fontScale="50000" lnSpcReduction="10000"/>"#), size("<a:noAutofit/>") / 2.0);
}

#[test]
fn every_text_direction_draws_in_any_shape() {
    for preset in ["rect", "cloudCallout", "gear9", "actionButtonHome", "curvedConnector5", "noSuchShape", ""] {
        for vert in ["horz", "vert", "vert270", "eaVert", "wordArtVert", "mongolianVert", "nonsense"] {
            let looks = format!(r#"{}<a:prstGeom prst="{preset}"/>"#, xfrm(3, 4, 200, 100));
            let shape = shape("", &looks, &text("Q")).replace("<a:bodyPr ", &format!(r#"<a:bodyPr vert="{vert}" numCol="2" "#));
            let drawn = Builder::new().slide(&shape, &[]).open().slide(0, &mut fonts());
            assert!(drawn.text.contains('Q'), "{preset} {vert}");
        }
    }
}

#[test]
fn lines_are_as_high_in_every_font() {
    for font in ["Arial", "Times New Roman", "Calibri", "Lucida Sans Unicode", "Palatino Linotype"] {
        let line = |words: &str| format!(r#"<a:p><a:r><a:rPr sz="1800"><a:latin typeface="{font}"/></a:rPr><a:t>{words}</a:t></a:r></a:p>"#);
        let lines = Builder::new().slide(&shape("", &xfrm(0, 0, 300, 100), &(line("one") + &line("two"))), &[]).drawn();
        let baselines: Vec<f32> = texts(&lines).iter().map(|text| text.split(' ').nth(3).unwrap().parse().unwrap()).collect();
        // 18 points are 24 pixels.
        assert!((baselines[1] - baselines[0] - 29.08).abs() < 0.05, "{font}: {baselines:?}");
    }
}
