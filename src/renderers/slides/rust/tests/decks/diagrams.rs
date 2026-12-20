//! SmartArt whose looks were not stored, as PowerPoint 2007 writes it.

use crate::builder::*;

fn point(id: &str, kind: &str, words: &str) -> String {
    let body = if words.is_empty() { String::new() } else { text(words) };
    format!(r#"<d:pt modelId="{id}" type="{kind}"><d:spPr/><d:t><a:bodyPr/>{body}</d:t></d:pt>"#)
}

fn line(from: &str, to: &str, order: u8) -> String {
    format!(r#"<d:cxn modelId="{from}{to}" srcId="{from}" destId="{to}" srcOrd="{order}" destOrd="0"/>"#)
}

fn diagram(points: &str, lines: &str) -> Vec<String> {
    let data = format!(
        r#"<d:dataModel xmlns:d="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><d:ptLst>{points}</d:ptLst><d:cxnLst>{lines}</d:cxnLst></d:dataModel>"#
    );
    let frame = r#"<p:graphicFrame><p:nvGraphicFramePr/><p:xfrm><a:off x="0" y="0"/><a:ext cx="5715000" cy="3810000"/></p:xfrm><a:graphic><a:graphicData uri="x"><d:relIds xmlns:d="http://schemas.openxmlformats.org/drawingml/2006/diagram" r:dm="rId2"/></a:graphicData></a:graphic></p:graphicFrame>"#;
    Builder::new().with("ppt/diagrams/data.xml", &data).slide(frame, &[("diagramData", "../diagrams/data.xml")]).drawn()
}

/// The words, the left edge, the baseline and the size of every text.
fn places(lines: &[String]) -> Vec<(String, f32, f32, f32)> {
    let read = |line: &&str| {
        let (words, rest) = line[1..].split_once("\" ")?;
        let [size, x, y, ..] = rest.split(' ').filter_map(|n| n.parse().ok()).collect::<Vec<f32>>()[..] else { return None };
        Some((words.to_string(), x, y, size))
    };
    texts(lines).iter().filter_map(read).filter(|(words, ..)| words != "•").collect()
}

#[test]
fn headings_stand_next_to_what_belongs_to_them() {
    let points = point("r", "doc", "") + &point("a", "node", "Head") + &point("b", "node", "Second") + &point("c", "node", "Detail") + &point("t", "parTrans", "Hidden");
    // Their order is the one of the lines, not the one of the points.
    let drawn = diagram(&points, &(line("r", "b", 1) + &line("r", "a", 0) + &line("a", "c", 0)));
    let places = places(&drawn);
    let of = |words: &str| places.iter().find(|place| place.0 == words).unwrap_or_else(|| panic!("{words}: {drawn:?}")).clone();
    let (head, second, detail) = (of("Head"), of("Second"), of("Detail"));
    assert_eq!(places.len(), 3, "{drawn:?}");
    assert!(head.2 < second.2 && detail.1 > head.1 && detail.2 < second.2, "{places:?}");
}

#[test]
fn many_texts_are_made_smaller_until_they_fit() {
    let names: Vec<String> = (0..30).map(|i| format!("p{i}")).collect();
    let points: String = names.iter().map(|name| point(name, "node", &format!("Words of {name}"))).collect();
    let lines: String = names.iter().enumerate().map(|(i, name)| line("r", name, i as u8)).collect();
    let places = places(&diagram(&(point("r", "doc", "") + &points), &lines));
    assert!(places.len() >= 30);
    let mut rows: Vec<f32> = places.iter().map(|place| place.2).collect();
    rows.dedup();
    assert!(rows.windows(2).all(|two| two[1] - two[0] >= places[0].3 * 0.9), "{places:?}");
    assert!(rows.iter().all(|y| (0.0..400.0).contains(y)), "{rows:?}");
}

#[test]
fn circles_and_lost_lines_keep_the_texts() {
    let points = point("r", "doc", "") + &point("a", "node", "One") + &point("b", "node", "Two");
    let circle = line("r", "a", 0) + &line("a", "b", 0) + &line("b", "a", 0) + &line("b", "r", 0) + &line("a", "gone", 1);
    for lines in [circle.as_str(), "", r#"<d:cxn/>"#] {
        let drawn = diagram(&points, lines);
        let words: Vec<String> = places(&drawn).into_iter().map(|place| place.0).collect();
        assert_eq!(words, ["One", "Two"], "{lines}");
    }
    assert!(places(&diagram("", "")).is_empty());
}
