//! Writes small presentations for the tests.

use uniview_drawing::list::describe;
use uniview_opc::testing::Zip;
use uniview_slides::Deck;
use uniview_text::{FixedWidths, Fonts};

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A presentation with one layout and one master; every part can be replaced.
pub struct Builder {
    files: Vec<(String, String)>,
    slides: usize,
}

pub fn part(root: &str, inside: &str) -> String {
    let name = root.split(' ').next().unwrap();
    format!(r#"<?xml version="1.0"?><p:{root} xmlns:p="{P}" xmlns:a="{A}" xmlns:r="{R}">{inside}</p:{name}>"#)
}

/// `rels` are pairs of type and target, with the numbers rId1, rId2 …
pub fn relations(rels: &[(&str, &str)]) -> String {
    let rel = |(i, (kind, target)): (usize, &(&str, &str))| {
        let mode = if *kind == "hyperlink" { r#" TargetMode="External""# } else { "" };
        format!(r#"<Relationship Id="rId{}" Type="{R}/{kind}" Target="{target}"{mode}/>"#, i + 1)
    };
    let all: String = rels.iter().enumerate().map(rel).collect();
    format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{all}</Relationships>"#)
}

pub fn tree(shapes: &str) -> String {
    format!("<p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/>{shapes}</p:spTree></p:cSld>")
}

/// Places are in pixels.
pub fn xfrm(x: i32, y: i32, width: i32, height: i32) -> String {
    let [x, y, width, height] = [x, y, width, height].map(|n| n * 9525);
    format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{width}" cy="{height}"/></a:xfrm>"#)
}

/// A shape without room between its border and its text.
pub fn shape(ph: &str, properties: &str, body: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"\"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{properties}</p:spPr>\
         <p:txBody><a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/>{body}</p:txBody></p:sp>"
    )
}

pub fn text(text: &str) -> String {
    format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>")
}

const COLORS: [(&str, &str); 12] = [
    ("dk1", "000000"),
    ("lt1", "FFFFFF"),
    ("dk2", "111111"),
    ("lt2", "EEEEEE"),
    ("accent1", "FF0000"),
    ("accent2", "00FF00"),
    ("accent3", "0000FF"),
    ("accent4", "FFFF00"),
    ("accent5", "00FFFF"),
    ("accent6", "FF00FF"),
    ("hlink", "0000EE"),
    ("folHlink", "551A8B"),
];

impl Builder {
    pub fn new() -> Self {
        let scheme: String = COLORS.iter().map(|(c, v)| format!(r#"<a:{c}><a:srgbClr val="{v}"/></a:{c}>"#)).collect();
        let theme = format!(
            r#"<a:theme xmlns:a="{A}"><a:themeElements><a:clrScheme name="t">{scheme}</a:clrScheme><a:fontScheme name="t"><a:majorFont><a:latin typeface="Head"/></a:majorFont><a:minorFont><a:latin typeface="Body"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#
        );
        let accents: String = (1..=6).map(|i| format!(r#"accent{i}="accent{i}" "#)).collect();
        let map = format!(r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" {accents} hlink="hlink" folHlink="folHlink"/>"#);
        let types = concat!(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/>"#,
            r#"<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/></Types>"#
        );
        Self { files: Vec::new(), slides: 0 }
            .with("[Content_Types].xml", types)
            .with("_rels/.rels", &relations(&[("officeDocument", "ppt/presentation.xml")]))
            .with("ppt/theme/theme1.xml", &theme)
            .with("ppt/slideMasters/slideMaster1.xml", &part("sldMaster", &(tree("") + &map)))
            .with("ppt/slideMasters/_rels/slideMaster1.xml.rels", &relations(&[("theme", "../theme/theme1.xml")]))
            .with("ppt/slideLayouts/slideLayout1.xml", &part("sldLayout", &tree("")))
            .with("ppt/slideLayouts/_rels/slideLayout1.xml.rels", &relations(&[("slideMaster", "../slideMasters/slideMaster1.xml")]))
    }

    /// Add a part, or replace the one of this name.
    pub fn with(mut self, name: &str, content: &str) -> Self {
        self = self.without(name);
        self.files.push((name.into(), content.into()));
        self
    }

    pub fn without(mut self, name: &str) -> Self {
        self.files.retain(|(known, _)| known != name);
        self
    }

    pub fn master(self, shapes: &str, styles: &str) -> Self {
        let name = "ppt/slideMasters/slideMaster1.xml";
        let old = self.file(name).replace("</p:spTree>", &format!("{shapes}</p:spTree>"));
        self.with(name, &old.replace("</p:sldMaster>", &format!("{styles}</p:sldMaster>")))
    }

    pub fn layout(self, shapes: &str) -> Self {
        self.with("ppt/slideLayouts/slideLayout1.xml", &part("sldLayout", &tree(shapes)))
    }

    /// A slide with these shapes; `rels` get the numbers from rId2 on.
    pub fn slide(self, shapes: &str, rels: &[(&str, &str)]) -> Self {
        self.whole_slide(&part("sld", &tree(shapes)), rels)
    }

    pub fn whole_slide(mut self, content: &str, rels: &[(&str, &str)]) -> Self {
        self.slides += 1;
        let number = self.slides;
        let mut all = vec![("slideLayout", "../slideLayouts/slideLayout1.xml")];
        all.extend(rels);
        self.with(&format!("ppt/slides/slide{number}.xml"), content)
            .with(&format!("ppt/slides/_rels/slide{number}.xml.rels"), &relations(&all))
    }

    fn file(&self, name: &str) -> String {
        self.files.iter().find(|(known, _)| known == name).map(|(_, text)| text.clone()).unwrap_or_default()
    }

    pub fn bytes(self) -> Vec<u8> {
        self.sized(r#"cx="9144000" cy="6858000""#)
    }

    pub fn sized(mut self, size: &str) -> Vec<u8> {
        if self.file("ppt/presentation.xml").is_empty() {
            let ids: String = (1..=self.slides).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{i}"/>"#, 255 + i)).collect();
            let content = part("presentation", &format!("<p:sldIdLst>{ids}</p:sldIdLst><p:sldSz {size}/>"));
            let targets: Vec<String> = (1..=self.slides).map(|i| format!("slides/slide{i}.xml")).collect();
            let rels: Vec<(&str, &str)> = targets.iter().map(|target| ("slide", target.as_str())).collect();
            self = self.with("ppt/presentation.xml", &content).with("ppt/_rels/presentation.xml.rels", &relations(&rels));
        }
        self.files.iter().fold(Zip::default(), |zip, (name, text)| zip.deflated(name, text.as_bytes())).finish()
    }

    pub fn open(self) -> Deck {
        Deck::open(self.bytes(), None).unwrap()
    }

    /// What is drawn on the first slide.
    pub fn drawn(self) -> Vec<String> {
        slide(&self.open(), 0)
    }
}

/// Letters of fixed widths, the same on every computer.
pub fn fonts() -> Fonts {
    uniview_slides::fonts(Box::new(FixedWidths))
}

pub fn slide(deck: &Deck, index: usize) -> Vec<String> {
    describe(&deck.slide(index, &mut fonts()))
}

/// The texts among the lines of [`slide`], with what follows them.
pub fn texts(lines: &[String]) -> Vec<&str> {
    lines.iter().filter_map(|line| line.strip_prefix("text ")).collect()
}
