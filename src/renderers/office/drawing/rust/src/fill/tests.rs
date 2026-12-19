use super::*;
use crate::list::describe;
use crate::theme::{ColorMap, Theme};
use uniview_opc::testing::Zip;
use uniview_opc::Tree;

const RELS: &str = "<Relationships><Relationship Id='in' Type='x/image' Target='a.gif'/>\
    <Relationship Id='out' Type='x/image' Target='http://example.com/a.gif' TargetMode='External'/>\
    <Relationship Id='gone' Type='x/image' Target='b.gif'/></Relationships>";

fn fill(text: &str) -> Fill {
    let package = Package::open(Zip::default().stored("a.gif", b"GIF89a\x60\0\x30\0").finish()).unwrap();
    let rels = Relationships::parse(RELS, "");
    let (media, theme, map) = (Media::default(), Theme::default(), ColorMap::default());
    let links = PartLinks { package: &package, rels: &rels, media: &media };
    let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let tree = Tree::parse(format!("<x xmlns:r='{r}'>{text}</x>"));
    Fill::inside(tree.root().unwrap(), &Colors { theme: &theme, map: &map, placeholder: None }, &links).unwrap()
}

const BOX: Rect = Rect::new(0.0, 0.0, 200.0, 100.0);

#[test]
fn reads_plain_fills() {
    assert_eq!(fill("<a:solidFill><a:srgbClr val='FF0000'/></a:solidFill>"), Fill::Solid(Color::hex(0xFF0000)));
    assert_eq!(fill("<a:solidFill/>"), Fill::None);
    assert_eq!(fill("<a:noFill/>"), Fill::None);
    assert_eq!(fill("<a:gradFill/>"), Fill::None);
    assert_eq!(fill("<a:grpFill/>"), Fill::Group);
    let Fill::Pattern { rows, front, back } = fill("<a:pattFill prst='ltHorz'/>") else { panic!() };
    assert_eq!((rows, front, back), ([255, 0, 0, 0, 255, 0, 0, 0], Color::BLACK, Color::WHITE));
}

const STOPS: &str = "<a:gsLst><a:gs pos='100000'><a:srgbClr val='0000FF'/></a:gs>\
    <a:gs pos='0'><a:srgbClr val='FF0000'/></a:gs></a:gsLst>";

#[test]
fn gradients_reach_from_corner_to_corner() {
    let ends = |lin: &str| match fill(&format!("<a:gradFill>{STOPS}{lin}</a:gradFill>")).paint(BOX) {
        Some(Paint::Linear { from, to, stops }) => {
            assert_eq!(stops[0].color, Color::hex(0xFF0000));
            [from.x, from.y, to.x, to.y].map(f32::round)
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(ends(""), [0.0, 50.0, 200.0, 50.0]);
    assert_eq!(ends("<a:lin ang='5400000'/>"), [100.0, 0.0, 100.0, 100.0]);
    assert_eq!(ends("<a:lin ang='2700000'/>"), [25.0, -25.0, 175.0, 125.0]);
    // Scaled, the step in the middle runs through the two other corners.
    let [x1, y1, x2, y2] = ends("<a:lin ang='2700000' scaled='1'/>");
    assert!(((x2 - x1) * 200.0 - (y2 - y1) * 100.0).abs() < 300.0, "{x1} {y1} {x2} {y2}");
}

#[test]
fn gradients_from_the_middle() {
    let path = |kind: &str| {
        let to = "<a:fillToRect l='50000' t='50%' r='50000' b='50000'/>";
        fill(&format!("<a:gradFill>{STOPS}<a:path path='{kind}'>{to}</a:path></a:gradFill>"))
    };
    let Some(Paint::Radial { from, to, .. }) = path("circle").paint(BOX) else { panic!() };
    assert_eq!((from, to.0), ((point(100.0, 50.0), 0.0), point(100.0, 50.0)));
    assert!((to.1 - 111.8).abs() < 0.1);
    let mut list = List::new();
    path("rect").draw(&mut list, &Path::rect(BOX), BOX, Rule::NonZero);
    let lines = describe(&list.finish());
    assert_eq!(lines.iter().filter(|line| *line == "fill linear").count(), 4);
}

#[test]
fn pictures_are_cut_stretched_and_tiled() {
    let Fill::Picture(cut) = fill(
        "<a:blipFill><a:blip r:embed='in'><a:alphaModFix amt='50%'/><a:grayscl/>\
         <a:lum bright='20000' contrast='-40000'/></a:blip><a:srcRect l='25000' r='25000'/>\
         <a:stretch><a:fillRect/></a:stretch></a:blipFill>",
    ) else {
        panic!()
    };
    assert_eq!((cut.opacity, cut.part), (0.5, Rect::new(0.25, 0.0, 0.5, 1.0)));
    assert_eq!(cut.effects, [PictureEffect::Gray, PictureEffect::Brightness(0.2, -0.4)]);
    assert_eq!(cut.whole(BOX), Rect::new(-100.0, 0.0, 400.0, 100.0));
    let tiled = "<a:blipFill><a:blip r:embed='in'/><a:tile sx='50000' tx='9525' algn='br'/></a:blipFill>";
    let Fill::Picture(tiled) = fill(tiled) else { panic!() };
    assert_eq!(tiled.whole(BOX), Rect::new(153.0, 52.0, 48.0, 48.0));
    assert!(matches!(tiled.paint(BOX), Paint::Picture { tile: true, .. }));
}

#[test]
fn pictures_outside_the_file_are_not_shown() {
    for id in ["out", "gone", "unknown"] {
        assert_eq!(fill(&format!("<a:blipFill><a:blip r:embed='{id}' r:link='out'/></a:blipFill>")), Fill::None);
    }
    assert_eq!(fill("<a:blipFill/>"), Fill::None);
}
