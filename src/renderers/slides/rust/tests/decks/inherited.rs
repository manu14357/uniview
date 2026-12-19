//! What slides get from their layouts and masters.

use crate::builder::*;

const STYLES: &str = r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="3000"/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:buChar char="*"/><a:defRPr sz="1500"/></a:lvl1pPr><a:lvl2pPr marL="190500"><a:defRPr sz="1200"/></a:lvl2pPr></p:bodyStyle></p:txStyles>"#;
const TITLE: &str = r#"<p:ph type="title"/>"#;

/// The size of a text and where it starts, from the lines of a slide.
fn place(lines: &[String], text: &str) -> (f32, f32) {
    let line = texts(lines).into_iter().find(|line| line.starts_with(&format!("{text:?}")));
    let line = line.unwrap_or_else(|| panic!("{text} is not in {lines:?}"));
    let mut numbers = line.rsplit(' ').map(|n| n.parse::<f32>().unwrap());
    let all: Vec<f32> = numbers.by_ref().take(4).collect();
    (all[3], all[2])
}

#[test]
fn places_and_sizes_come_from_the_layout_and_the_master() {
    let master = shape(TITLE, &xfrm(10, 20, 600, 100), &text("Prompt")) + &shape(r#"<p:ph type="body" idx="1"/>"#, &xfrm(10, 200, 600, 300), "");
    let layout = shape(TITLE, "", "") + &shape(r#"<p:ph idx="7"/>"#, &xfrm(50, 250, 500, 200), "");
    let slide = shape(TITLE, "", &text("Title")) + &shape(r#"<p:ph idx="7"/>"#, "", &text("Body"));
    let lines = Builder::new().master(&master, STYLES).layout(&layout).slide(&slide, &[]).drawn();
    assert_eq!(place(&lines, "Title"), (40.0, 10.0)); // 30 points, at the left of the master's place
    assert_eq!(place(&lines, "*"), (20.0, 50.0)); // the bullet, at the left of the layout's place
    assert_eq!(place(&lines, "Body").0, 20.0);
    assert!(!lines.iter().any(|line| line.contains("Prompt")));
}

#[test]
fn a_centered_title_takes_the_place_of_a_title() {
    let master = shape(TITLE, &xfrm(10, 20, 600, 100), "");
    let slide = shape(r#"<p:ph type="ctrTitle"/>"#, "", &text("Title"));
    assert_eq!(place(&Builder::new().master(&master, STYLES).slide(&slide, &[]).drawn(), "Title"), (40.0, 10.0));
}

#[test]
fn levels_have_their_own_size_and_indent() {
    let body = r#"<a:p><a:pPr lvl="1"/><a:r><a:t>Deep</a:t></a:r></a:p>"#;
    let master = shape(r#"<p:ph type="body" idx="1"/>"#, &xfrm(10, 200, 600, 300), "");
    let lines = Builder::new().master(&master, STYLES).slide(&shape(r#"<p:ph idx="1"/>"#, "", body), &[]).drawn();
    assert_eq!(place(&lines, "Deep"), (16.0, 30.0));
}

#[test]
fn shapes_of_the_master_are_drawn_unless_the_slide_hides_them() {
    let filled = |color: &str| {
        let looks = format!(r#"{}<a:prstGeom prst="rect"/><a:solidFill><a:schemeClr val="{color}"/></a:solidFill>"#, xfrm(1, 2, 30, 40));
        shape("", &looks, "")
    };
    let deck = |attributes: &str| {
        let slide = part(&format!("sld {attributes}"), &tree(&filled("accent2")));
        Builder::new().master(&filled("accent1"), "").whole_slide(&slide, &[]).drawn().join("|")
    };
    let both = deck("");
    let (red, green) = (both.find("ff0000ff"), both.find("00ff00ff"));
    assert!(red.is_some() && red < green, "{both}");
    let own = deck(r#"showMasterSp="0""#);
    assert!(!own.contains("ff0000ff") && own.contains("00ff00ff"), "{own}");
}

#[test]
fn backgrounds_come_from_the_nearest_part_that_has_one() {
    let fill = |color: &str| {
        format!(r#"<p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></p:bgPr></p:bg><p:spTree/></p:cSld>"#)
    };
    let deck = || Builder::new().with("ppt/slideMasters/slideMaster1.xml", &part("sldMaster", &fill("AA0000")));
    let seen = |lines: Vec<String>| lines.into_iter().rfind(|line| line.starts_with("rect ")).unwrap_or_default();
    assert_eq!(seen(deck().slide("", &[]).drawn()), "rect 0 0 960 720 aa0000ff");
    assert_eq!(seen(deck().whole_slide(&part("sld", &fill("00AA00")), &[]).drawn()), "rect 0 0 960 720 00aa00ff");
}

#[test]
fn empty_placeholders_are_not_drawn() {
    let master = shape(TITLE, &xfrm(0, 0, 90, 90), &text("Prompt"));
    let slide = shape(TITLE, &xfrm(0, 0, 100, 100), "<a:p><a:endParaRPr/></a:p>");
    let lines = Builder::new().master(&master, "").slide(&slide, &[]).drawn();
    assert!(texts(&lines).is_empty(), "{lines:?}");
}

#[test]
fn slide_numbers_are_counted_and_dates_stay() {
    let field = |kind: &str, text: &str| {
        let body = format!(r#"<a:p><a:fld id="{{1}}" type="{kind}"><a:t>{text}</a:t></a:fld></a:p>"#);
        shape("", &xfrm(0, 0, 300, 50), &body)
    };
    let deck = Builder::new().slide(&field("slidenum", "‹#›"), &[]).slide(&(field("slidenum", "9") + &field("datetime1", "May")), &[]).open();
    assert!(slide(&deck, 0).join("|").contains("\"1\""));
    let second = slide(&deck, 1).join("|");
    assert!(second.contains("\"2\"") && second.contains("May"), "{second}");
}
