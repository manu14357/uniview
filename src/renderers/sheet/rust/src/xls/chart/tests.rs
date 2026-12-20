//! Charts made of records, as Excel 97 writes them.

use uniview_opc::testing::Random;
use uniview_opc::Tree;

use super::super::tests::{stream, words};
use super::*;

type Records = Vec<(u16, Vec<u8>)>;

fn inside(id: u16, data: Vec<u8>, content: Vec<Records>) -> Records {
    [vec![(id, data), (BEGIN, vec![])], content.concat(), vec![(END, vec![])]].concat()
}

fn one(id: u16, data: &[u16]) -> Records {
    vec![(id, words(data))]
}

fn text(text: &str) -> Records {
    vec![(SERIES_TEXT, [&[0, 0, text.len() as u8, 0], text.as_bytes()].concat())]
}

/// A `Text` with the number of the part it belongs to; the letters are red.
fn title(part: u16, content: &str) -> Records {
    let mut data = vec![0; 32];
    data[4] = 0xFF;
    inside(TEXT, data, vec![text(content), one(LINK, &[part, 0, 0])])
}

/// A reference of a series to cells of the first sheet, in one column.
fn cells(what: u8, rows: (u16, u16), col: u16) -> Records {
    let formula = [&[0x3B][..], &words(&[0, rows.0, rows.1, col, col])].concat();
    vec![(0x1051, [&[what, 2, 0, 0, 0, 0][..], &words(&[formula.len() as u16]), &formula].concat())]
}

/// A chart of two series. `group` says which kind; `kept` are its values.
pub fn chart(group: Records, kept: Records) -> Records {
    let series = |name: &str, col: u16, format: Vec<Records>| {
        let format = inside(DATA_FORMAT, words(&[0xFFFF, 0, col - 1, 0]), format);
        inside(SERIES, words(&[1, 1, 3, 3, 1, 0]), vec![text(name), cells(1, (1, 3), col), cells(2, (1, 3), 0), format, one(0x1045, &[0])])
    };
    let blue = vec![(AREA_FORMAT, [words(&[0, 0xFF, 0, 0]), words(&[1, 0])].concat())];
    let range = [&10f64.to_le_bytes()[..], &20f64.to_le_bytes(), &[0; 24], &words(&[0x1C])].concat();
    let axis = |kind, content| inside(0x101D, [words(&[kind]), vec![0; 16]].concat(), content);
    let axes = vec![
        axis(0, vec![one(0x1020, &[1, 1, 1, 1])]),
        axis(1, vec![vec![(0x101F, range)], one(0x1021, &[1]), one(LINE_FORMAT, &[0, 0, 0, 0xFFFF, 9, 77])]),
        title(2, "Upwards"),
        inside(GROUP, vec![0; 20], vec![group, inside(LEGEND, [vec![0; 16], vec![0; 4]].concat(), vec![])]),
    ];
    let side = |points: u32| (points << 16).to_le_bytes();
    let size = [&[0; 8][..], &side(300), &side(150)].concat();
    let content = vec![series("First", 1, vec![blue]), series("A & B", 2, vec![]), title(1, "Both"), inside(AXES, vec![0; 18], axes)];
    [vec![(0x809, words(&[0x0600, 0x20]))], inside(CHART, size, content), kept, vec![(EOF, vec![])]].concat()
}

pub fn bars() -> Records {
    one(0x1017, &[0, 150, 0])
}

fn kept() -> Records {
    let number = |point, series, n: f64| (0x203, [words(&[point, series, 0]), n.to_le_bytes().to_vec()].concat());
    let word = |point, series, letter| (0x204, [words(&[point, series, 0, 1]), vec![0, letter]].concat());
    vec![(KEPT, words(&[1])), number(0, 0, 12.0), number(2, 0, 18.5), number(0, 1, 15.0), (KEPT, words(&[2])), word(0, 0, b'p'), word(2, 0, b'<')]
}

const CODES: Encoding = Encoding { biff8: true, code_page: 1252 };

fn written(records: Records) -> Option<String> {
    let cells = |formula: &[u8]| Some(Cells { text: format!("S!{}", formula.len()), count: 3 });
    chart_space(&stream(&records), 0, CODES, &Styles::basic(), &cells)
}

#[test]
fn values_kept_in_the_chart_are_used() {
    let chart = Tree::parse(written(chart(bars(), kept())).unwrap());
    let root = chart.root().unwrap();
    let series: Vec<_> = root.at("chart/plotArea/barChart").unwrap().all("ser").collect();
    let points = |i: usize, path: &str| -> Vec<(i64, String)> {
        series[i].at(path).map_or(vec![], |cache| cache.all("pt").map(|pt| (pt.int("idx").unwrap(), pt.at("v").unwrap().text().into())).collect())
    };
    assert_eq!(points(0, "val/numRef/numCache"), [(0, "12".into()), (2, "18.5".into())]);
    assert_eq!(points(0, "cat/strRef/strCache"), [(0, "p".into()), (2, "<".into())]);
    assert_eq!(points(1, "tx/strRef/strCache"), [(0, "A & B".into())]);
    // The first colour is the one of the file, the other the second of the palette for charts.
    let fill = |i: usize| series[i].at("spPr/solidFill/srgbClr").unwrap().attr("val");
    assert_eq!((fill(0), fill(1)), (Some("0000FF"), Some("993366")));
}

#[test]
fn what_is_not_kept_is_asked_for() {
    let chart = written(chart(bars(), vec![])).unwrap();
    assert_eq!(chart.matches("<val><numRef><f>S!11</f></numRef></val>").count(), 2, "{chart}");
    assert_eq!(crate::chart_cells::missing(&chart), ["S!11"]);
}

#[test]
fn titles_legend_and_axes() {
    let chart = Tree::parse(written(chart(bars(), kept())).unwrap());
    let root = chart.root().unwrap().child("chart").unwrap();
    let words = root.at("title/tx/rich/p/r").unwrap();
    assert_eq!(words.at("t").unwrap().text(), "Both");
    assert_eq!(words.at("rPr/solidFill/srgbClr").unwrap().attr("val"), Some("FF0000"));
    let value = |path: &str| root.at(path).and_then(|node| node.attr("val"));
    assert_eq!(value("legend/legendPos"), Some("b"));
    assert_eq!((value("plotArea/valAx/scaling/min"), value("plotArea/valAx/scaling/max")), (Some("10"), Some("20")));
    assert!(root.at("plotArea/valAx/majorGridlines").is_some());
    // Titles at the side are turned, and the place where an axis is crossed stands at the other one.
    assert_eq!(root.at("plotArea/valAx/title/tx/rich/bodyPr").unwrap().attr("rot"), Some("-5400000"));
    assert_eq!((value("plotArea/valAx/crossesAt"), value("plotArea/catAx/crosses")), (Some("1"), Some("autoZero")));
}

#[test]
fn every_kind_of_chart() {
    let name = |group: Records| {
        let chart = Tree::parse(written(chart(group, kept())).unwrap());
        let area = chart.root().unwrap().at("chart/plotArea").unwrap();
        let first = area.children().next().unwrap();
        (first.name().to_string(), first.child("grouping").and_then(|node| node.attr("val")).unwrap_or("").to_string(), area.child("valAx").is_some())
    };
    let is = |name: &str, grouping: &str, axes| (name.to_string(), grouping.to_string(), axes);
    assert_eq!(name(one(0x1017, &[0xFF9C, 50, 7])), is("barChart", "percentStacked", true));
    assert_eq!(name(one(0x1018, &[1])), is("lineChart", "stacked", true));
    assert_eq!(name(one(0x1019, &[90, 0, 0])), is("pieChart", "", false));
    assert_eq!(name(one(0x1019, &[0, 40, 0])), is("doughnutChart", "", false));
    assert_eq!(name(one(0x101A, &[0])), is("areaChart", "standard", true));
    assert_eq!(name(one(0x101B, &[100, 1, 0])), is("scatterChart", "", true));
    assert_eq!(name(one(0x101B, &[100, 1, 1])), is("bubbleChart", "", true));
    assert_eq!(name(one(0x103E, &[0])), is("radarChart", "", true));
    let lying = written(chart(one(0x1017, &[0xFF9C, 50, 3]), kept())).unwrap();
    assert!(lying.contains("<barDir val='bar'/>") && lying.contains("<overlap val='100'/>"), "{lying}");
}

#[test]
fn the_size_of_a_chart_sheet() {
    assert_eq!(size(&stream(&chart(bars(), vec![])), 0), Some((400.0, 200.0)));
    assert_eq!(size(&[], 0), None);
}

#[test]
fn damaged_charts_come_to_an_end() {
    let file = stream(&chart(bars(), kept()));
    let styles = Styles::basic();
    let look_at = |file: &[u8]| {
        size(file, 0);
        chart_space(file, 0, CODES, &styles, &|_| None)
    };
    (0..file.len()).for_each(|end| drop(look_at(&file[..end])));
    let mut random = Random(0xBAD);
    (0..5000).for_each(|_| drop(look_at(&random.damaged(&file))));
    let deep = stream(&[vec![(0x809, vec![])], (0..5000).flat_map(|_| [(CHART, vec![]), (BEGIN, vec![])]).collect()].concat());
    assert_eq!(look_at(&deep), None);
}
