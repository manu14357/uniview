//! Charts keep a copy of the values they show. Many programs leave it out and
//! count on the reader to look into the cells: here the copy is written into
//! the text of such a chart before it is drawn.

use std::collections::HashMap;
use std::fmt::Write;
use std::ops::Range as Span;

use uniview_opc::xml::unescape;

/// What a range of cells holds, row by row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values {
    /// Number format of the first cell.
    pub format: String,
    /// `None` for an empty cell.
    pub cells: Vec<Option<String>>,
    pub has_text: bool,
}

/// The values of references such as `Sheet1!$A$1:$A$9`.
pub type Answers = HashMap<String, Values>;

/// A reference without values.
struct Gap<'a> {
    formula: &'a str,
    /// Such as `c:`.
    prefix: &'a str,
    /// What the values take the place of.
    place: Span<usize>,
}

/// Prefix and name of the tag at the start of `text`, behind `<` or `</`.
fn tag(text: &str) -> (&str, &str) {
    let end = text.find(|c: char| c == '>' || c == '/' || c.is_whitespace()).unwrap_or(text.len());
    match text[..end].find(':') {
        Some(colon) => (&text[..=colon], &text[colon + 1..end]),
        None => ("", &text[..end]),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn gaps(xml: &str) -> Vec<Gap<'_>> {
    let mut gaps = Vec::new();
    for (at, _) in xml.match_indices("</") {
        let (prefix, name) = tag(&xml[at + 2..]);
        let (Some(start), Some(close)) = (xml[..at].rfind('>'), xml[at..].find('>')) else { continue };
        if name != "f" {
            continue;
        }
        let from = at + close + 1;
        let next = xml[from..].trim_start();
        let here = xml.len() - next.len();
        let place = if let Some(end) = next.strip_prefix("</") {
            if !tag(end).1.ends_with("Ref") {
                continue;
            }
            from..from
        } else {
            let (_, cache) = tag(next.strip_prefix('<').unwrap_or(""));
            if !cache.ends_with("Cache") {
                continue;
            }
            // A copy that is there but empty is worth nothing.
            let Some(opening) = next.find('>').map(|end| end + 1) else { continue };
            let closing = format!("{cache}>");
            let end = if next[..opening].ends_with("/>") { Some(0) } else { next[opening..].find(&closing).map(|at| at + closing.len()) };
            let Some(end) = end.map(|end| opening + end) else { continue };
            if next[..end].contains(&format!("<{prefix}pt ")) {
                continue;
            }
            here..here + end
        };
        gaps.push(Gap { formula: xml[start + 1..at].trim(), prefix, place });
    }
    gaps
}

/// The references whose values are not in the chart.
pub fn missing(xml: &str) -> Vec<String> {
    let mut missing: Vec<String> = gaps(xml).iter().map(|gap| unescape(gap.formula, false).into_owned()).collect();
    missing.sort();
    missing.dedup();
    missing
}

/// The same chart with the values in it.
pub fn filled(xml: &str, answers: &Answers) -> String {
    let (mut out, mut at) = (String::with_capacity(xml.len() * 2), 0);
    for Gap { formula, prefix: p, place } in gaps(xml) {
        let Some(values) = answers.get(&*unescape(formula, false)) else { continue };
        out += &xml[at..place.start];
        at = place.end;
        let cache = if values.has_text { "strCache" } else { "numCache" };
        let _ = write!(out, "<{p}{cache}>");
        if !values.has_text {
            let _ = write!(out, "<{p}formatCode>{}</{p}formatCode>", escape(&values.format));
        }
        let _ = write!(out, "<{p}ptCount val=\"{}\"/>", values.cells.len());
        for (i, value) in values.cells.iter().enumerate() {
            if let Some(value) = value {
                let _ = write!(out, "<{p}pt idx=\"{i}\"><{p}v>{}</{p}v></{p}pt>", escape(value));
            }
        }
        let _ = write!(out, "</{p}{cache}>");
    }
    out + &xml[at..]
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHART: &str = "<c:ser><c:tx><c:strRef><c:f>'A &amp; B'!$B$1</c:f></c:strRef></c:tx>\
        <c:cat><c:numRef><c:f>S!A2:A3</c:f> <c:strCache><c:ptCount val='2'/></c:strCache></c:numRef></c:cat>\
        <c:val><c:numRef><c:f>S!B2:B3</c:f><c:numCache><c:pt idx='0'><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val>\
        <c:val><c:numRef><c:f>S!C2:C3</c:f><c:numCache/></c:numRef></c:val></c:ser>";

    #[test]
    fn only_what_is_not_there_is_asked_for() {
        assert_eq!(missing(CHART), ["'A & B'!$B$1", "S!A2:A3", "S!C2:C3"]);
    }

    #[test]
    fn values_are_put_where_they_belong() {
        let texts = |cells: &[&str]| Values { cells: cells.iter().map(|c| Some(c.to_string())).collect(), has_text: true, ..Values::default() };
        let numbers = Values { format: "0\"<\"".into(), cells: vec![Some("5".into()), None], has_text: false };
        let answers = Answers::from([("'A & B'!$B$1".into(), texts(&["x<y"])), ("S!A2:A3".into(), texts(&["p", "q"])), ("S!C2:C3".into(), numbers)]);
        let chart = filled(CHART, &answers);
        assert_eq!(missing(&chart), [""; 0]);
        assert!(chart.contains("<c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>x&lt;y</c:v></c:pt></c:strCache></c:strRef>"));
        assert!(chart.contains("<c:pt idx=\"1\"><c:v>q</c:v></c:pt></c:strCache></c:numRef></c:cat>"), "{chart}");
        assert!(chart.contains("&lt;\"</c:formatCode><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>5</c:v></c:pt></c:numCache></c:numRef>"), "{chart}");
    }

    #[test]
    fn any_text_comes_to_an_end() {
        for end in (0..CHART.len()).filter(|end| CHART.is_char_boundary(*end)) {
            missing(&CHART[..end]);
            filled(&CHART[..end], &Answers::new());
        }
        missing("</f><xCache></f></Cache></f><Ref></f></Ref>");
    }
}
