//! How shapes, objects and charts look.

use crate::builder::*;

const THEME: &str = "ppt/theme/theme1.xml";

/// A theme whose second fill is `fill`, and whose first effects are `effects`.
fn theme(fill: &str, effects: &str) -> String {
    let plain = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    format!(
        r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="t"><a:accent1><a:srgbClr val="FF8000"/></a:accent1></a:clrScheme><a:fmtScheme name="t"><a:fillStyleLst>{plain}{fill}{plain}</a:fillStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst>{effects}</a:effectLst></a:effectStyle></a:effectStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
    )
}

fn styled(own: &str, fill: u8, effect: u8) -> String {
    let style = format!(
        r#"<p:style><a:fillRef idx="{fill}"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="{effect}"><a:schemeClr val="accent1"/></a:effectRef></p:style>"#
    );
    shape("", &(xfrm(0, 0, 100, 50) + r#"<a:prstGeom prst="rect"/>"# + own), "").replace("<p:txBody>", &(style + "<p:txBody>"))
}

#[test]
fn a_gradient_without_colours_leaves_the_fill_to_the_style() {
    let lines = Builder::new()
        .with(THEME, &theme("", ""))
        .slide(&styled(r#"<a:gradFill><a:lin ang="5400000"/></a:gradFill>"#, 1, 0), &[])
        .drawn();
    assert!(lines.iter().any(|line| line.ends_with("ff8000ff")), "{lines:?}");
}

#[test]
fn a_fill_on_top_of_another_is_mixed_with_it() {
    let over = |blend: &str| {
        let overlay = format!(r#"<a:fillOverlay blend="{blend}"><a:solidFill><a:srgbClr val="8080FF"/></a:solidFill></a:fillOverlay>"#);
        let lines = Builder::new().with(THEME, &theme("", &overlay)).slide(&styled("", 1, 1), &[]).drawn();
        lines.iter().find_map(|line| line.strip_prefix("fill ").map(String::from)).unwrap_or_default()
    };
    assert_eq!(over("mult"), "804000ff");
    assert_eq!(over("screen"), "ffc0ffff");
    assert_eq!(over("over"), "8080ffff");
}

/// The frame of an embedded object of 200 × 100 pixels.
fn object(inside: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr/><p:xfrm><a:off x="952500" y="0"/><a:ext cx="1905000" cy="952500"/></p:xfrm><a:graphic><a:graphicData uri="x">{inside}</a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#;

#[test]
fn objects_of_powerpoint_2007_show_the_picture_of_the_old_drawing() {
    let vml = |id: &str| {
        format!(
            r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shape id="{id}" type="#_x0000_t75"><v:imagedata o:relid="rId1" o:title="" croptop="16384f"/></v:shape></xml>"##
        )
    };
    let images = |id: &str| {
        let lines = Builder::new()
            .with("ppt/media/a.svg", SVG)
            .with("ppt/drawings/v.vml", &vml(id))
            .with("ppt/drawings/_rels/v.vml.rels", &relations(&[("image", "../media/a.svg")]))
            .slide(&object(r#"<p:oleObj spid="_x0000_s1026" name="Chart"/>"#), &[("vmlDrawing", "../drawings/v.vml")])
            .drawn();
        assert!(lines.contains(&"transform 1 0 0 1 100 0".to_string()) || id != "_x0000_s1026", "{lines:?}");
        lines.into_iter().filter(|line| line.starts_with("image ")).collect::<Vec<_>>()
    };
    assert!(matches!(&images("_x0000_s1026")[..], [one] if one.ends_with(" 0 0 200 100")));
    assert!(images("_x0000_s9").is_empty());
}

#[test]
fn objects_in_a_group_move_with_it() {
    let pic = format!(
        r#"<p:oleObj name="Chart"><p:embed/><p:pic><p:nvPicPr/><p:blipFill><a:blip r:embed="rId2"/><a:stretch/></p:blipFill><p:spPr>{}</p:spPr></p:pic></p:oleObj>"#,
        xfrm(100, 0, 200, 100)
    );
    let place = r#"<a:xfrm><a:off x="0" y="4762500"/><a:ext cx="4762500" cy="4762500"/><a:chOff x="0" y="0"/><a:chExt cx="9525000" cy="9525000"/></a:xfrm>"#;
    let group = format!("<p:grpSp><p:nvGrpSpPr/><p:grpSpPr>{place}</p:grpSpPr>{}</p:grpSp>", object(&pic));
    let lines = Builder::new().with("ppt/media/a.svg", SVG).slide(&group, &[("image", "../media/a.svg")]).drawn();
    // Half as large, and 500 pixels further down.
    assert!(lines.contains(&"transform 1 0 0 1 50 500".to_string()), "{lines:?}");
    assert!(lines.iter().any(|line| line.starts_with("image ") && line.ends_with(" 0 0 100 50")), "{lines:?}");
}

#[test]
fn the_shadow_of_text_that_runs_over_its_shape_does_not_cut_it() {
    let shadow = r#"<a:effectLst><a:outerShdw blurRad="38100" dist="38100" dir="2700000"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#;
    let layer = |attributes: &str| {
        let looks = format!("{}<a:noFill/>{shadow}", xfrm(100, 100, 300, 20));
        let body = text("one") + &text("two") + &text("three") + &text("four");
        let shape = shape("", &looks, &body).replace("<a:bodyPr ", &format!("<a:bodyPr {attributes} "));
        let lines = Builder::new().slide(&shape, &[]).drawn();
        let layer = lines.iter().find_map(|line| line.strip_prefix("layer ")).unwrap_or_else(|| panic!("{lines:?}"));
        let [x, y, width, height, _] = layer.split(' ').map(|n| n.parse::<f32>().unwrap()).collect::<Vec<_>>()[..] else { panic!() };
        (x, y, x + width, y + height)
    };
    // Four lines of 24 pixels or more in a shape of 20.
    let (left, top, right, bottom) = layer("");
    assert!(left <= 100.0 && top <= 100.0 && right >= 400.0 && bottom >= 196.0);
    assert!(layer(r#"anchor="b""#).1 <= 24.0);
    // The lines run down, and the next ones stand to the left.
    let (left, _, right, _) = layer(r#"vert="vert""#);
    assert!(left <= 100.0 && right >= 400.0);
}

/// The texts of a chart of `kind` with the sizes of their letters.
fn chart(kind: &str, axes: &str, values: &[i32], all: &str) -> Vec<(String, f32)> {
    chart_with_title("", kind, axes, values, all)
}

/// The same; `look` is what the paragraph of the title says.
fn chart_with_title(look: &str, kind: &str, axes: &str, values: &[i32], all: &str) -> Vec<(String, f32)> {
    let points: String = values.iter().enumerate().map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#)).collect();
    let series = format!(r#"<c:ser><c:idx val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="{}"/>{points}</c:numCache></c:numRef></c:val></c:ser>"#, values.len());
    let ids = r#"<c:axId val="1"/><c:axId val="2"/>"#;
    let title = format!("<c:title><c:tx><c:rich><a:bodyPr/><a:p>{look}<a:r><a:t>Title</a:t></a:r></a:p></c:rich></c:tx></c:title>");
    let content = format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{title}<c:plotArea><c:{kind}>{series}{ids}</c:{kind}>{axes}</c:plotArea></c:chart>{all}</c:chartSpace>"#
    );
    let frame = object(r#"<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId2"/>"#)
        .replace(r#"cx="1905000" cy="952500""#, r#"cx="5715000" cy="3810000""#);
    let lines = Builder::new().with("ppt/charts/c.xml", &content).slide(&frame, &[("chart", "../charts/c.xml")]).drawn();
    let read = |line: &&str| {
        let (text, rest) = line[1..].split_once("\" ").unwrap();
        (text.to_string(), rest.split(' ').next().unwrap().parse().unwrap())
    };
    texts(&lines).iter().map(read).collect()
}

const AXES: &str = r#"<c:catAx><c:axId val="1"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:crossAx val="1"/></c:valAx>"#;

#[test]
fn the_title_of_a_chart_is_a_little_larger_than_text_of_a_given_size() {
    let title = |all: &str| {
        let texts = chart("barChart", AXES, &[1, 2], all);
        texts.iter().find(|(text, _)| text == "Title").unwrap().1
    };
    let own = r#"<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1800"/></a:pPr></a:p></c:txPr>"#;
    // 18 points are 24 pixels; without a size of its own, text has 10 points.
    assert!((title(own) - 24.0 * 1.2).abs() < 0.1, "{}", title(own));
    assert!((title("") - 24.0).abs() < 0.1, "{}", title(""));
}

#[test]
fn the_title_of_a_chart_looks_as_its_paragraph_says() {
    let texts = chart_with_title(r#"<a:pPr><a:defRPr sz="1200"/></a:pPr>"#, "barChart", AXES, &[1, 2], "");
    let (_, size) = texts.iter().find(|(text, _)| text == "Title").unwrap();
    assert!((size - 16.0).abs() < 0.1, "{size}");
}

#[test]
fn a_high_axis_has_a_step_for_every_one() {
    let texts = chart("barChart", AXES, &[3, 8], "");
    let numbers: Vec<&str> = texts.iter().map(|(text, _)| text.as_str()).filter(|text| text.len() == 1).collect();
    for number in ["0", "3", "5", "7", "9"] {
        assert!(numbers.contains(&number), "{numbers:?}");
    }
}
