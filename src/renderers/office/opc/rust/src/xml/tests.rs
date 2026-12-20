use super::*;

/// The events in a short form: `<name`, `>name`, text.
fn events(text: &str) -> Vec<String> {
    let mut reader = Reader::new(text);
    let mut all = Vec::new();
    while let Some(event) = reader.next_event() {
        all.push(match event {
            Event::Start(start) => format!("<{}", start.name),
            Event::End { name, .. } => format!(">{name}"),
            Event::Text(text) => text.into_owned(),
        });
        assert!(all.len() < 10_000);
    }
    assert_eq!(reader.depth(), 0);
    all
}

const MAIN: &str = "xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' \
    xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006' \
    xmlns:wps='http://schemas.microsoft.com/office/word/2010/wordprocessingShape' \
    xmlns:new='http://example.com/new' \
    xmlns:rel='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";

#[test]
fn reads_tags_text_and_everything_between() {
    let text = "\u{feff}<?xml version='1.0'?><!DOCTYPE d [<!ENTITY x 'y>'>]>\n<d><!-- a > b --><e k='1 > 2'/>x &amp; <![CDATA[<y>&amp;]]>&x;</d>\n";
    assert_eq!(events(text), ["<d", "<e", ">e", "x & ", "<y>&amp;", "&x;", ">d"]);
}

#[test]
fn unescapes_characters() {
    assert_eq!(unescape("a&lt;&#65;&#x42;&quot;&apos;&#128512;", false), "a<AB\"'😀");
    let odd = "&;&#;&#xZZ;&#0;&nbsp;&#99999999;& b";
    assert_eq!(unescape(odd, false), odd);
    assert_eq!(unescape("a\r\nb\rc\td", false), "a\nb\nc\td");
    assert_eq!(unescape("a\r\nb\tc", true), "a b c");
    assert_eq!(unescape("é&ü", false), "é&ü");
}

#[test]
fn both_forms_of_a_namespace_are_the_same() {
    for address in ["http://schemas.openxmlformats.org/drawingml/2006/main", "http://purl.oclc.org/ooxml/drawingml/main"] {
        let text = format!("<q:off xmlns:q='{address}' x='5' q:y='7'/>");
        let mut reader = Reader::new(&text);
        let tag = reader.root().unwrap();
        assert!(tag.is(Ns::Drawing, "off"));
        assert_eq!((tag.int("x"), tag.int("y")), (Some(5), Some(7)));
    }
    assert_eq!(Ns::of("http://schemas.openxmlformats.org/presentationml/2006/main"), Ns::Presentation);
    assert_eq!(Ns::of("http://purl.oclc.org/ooxml/officeDocument/relationships"), Ns::Relationships);
}

#[test]
fn finds_attributes_by_their_namespace() {
    let text =
        format!("<a:x {MAIN} id='1' rel:id=\"rId7\" a:val='on' other:val='2' n = ' 2.6 ' broken last='&amp;'/>");
    let mut reader = Reader::new(&text);
    let tag = reader.root().unwrap();
    assert_eq!(tag.attr("id").as_deref(), Some("1"));
    assert_eq!(tag.rel("id").as_deref(), Some("rId7"));
    assert_eq!(tag.flag("val"), Some(true));
    assert_eq!((tag.num("n"), tag.int("n")), (Some(2.6), Some(3)));
    assert_eq!(tag.attr("last").as_deref(), Some("&"));
    assert_eq!(tag.attr_any("val").as_deref(), Some("on"));
    assert_eq!(tag.attr("xmlns"), None);
    assert_eq!(tag.attrs().count(), 6);
}

#[test]
fn a_default_namespace_ends_with_its_element() {
    let sheet = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let text = format!("<sheet xmlns='{sheet}'><x xmlns='u:other'><y/></x><z/></sheet>");
    let mut reader = Reader::new(&text);
    let mut found = Vec::new();
    while let Some(event) = reader.next_event() {
        if let Event::Start(start) = event {
            found.push(start.ns);
        }
    }
    assert_eq!(found, [Ns::Sheet, Ns::Other, Ns::Other, Ns::Sheet]);
}

#[test]
fn takes_the_first_branch_it_understands() {
    let choice = |inner: &str| {
        events(&format!("<a:r {MAIN}><mc:AlternateContent>{inner}</mc:AlternateContent><a:z/></a:r>"))
    };
    let wanted = |name: &str| {
        ["<r", &format!("<{name}"), &format!(">{name}"), "<z", ">z", ">r"].map(String::from).to_vec()
    };
    let one = |requires: &str, name: &str| format!("<mc:Choice Requires='{requires}'><a:{name}/></mc:Choice>");
    let old = "<mc:Fallback><a:old/></mc:Fallback>";
    assert_eq!(choice(&(one("wps", "shape") + old)), wanted("shape"));
    assert_eq!(choice(&(one("new", "shape") + old)), wanted("old"));
    assert_eq!(choice(&(one("wps new", "shape") + old)), wanted("old"));
    assert_eq!(choice(&(one("new", "x") + &one("wps", "y") + &one("wps", "w") + old)), wanted("y"));
    assert_eq!(choice("<mc:Choice Requires='new'/><mc:Fallback/>"), ["<r", "<z", ">z", ">r"]);
}

#[test]
fn children_are_found_through_hidden_wrappers() {
    let text = format!(
        "<a:r {MAIN}><a:one><a:deep/>text</a:one><mc:AlternateContent><mc:Choice Requires='wps'>\
         <a:two><a:deep/></a:two></mc:Choice><mc:Fallback><a:no/></mc:Fallback></mc:AlternateContent><a:three/></a:r>"
    );
    for enter in [false, true] {
        let mut reader = Reader::new(&text);
        reader.root();
        let (depth, mut names) = (reader.depth(), Vec::new());
        while let Some(tag) = reader.child(depth) {
            names.push(tag.name);
            if enter {
                let depth = reader.depth();
                while reader.child(depth).is_some() {}
            }
        }
        assert_eq!(names, ["one", "two", "three"]);
        assert!(reader.next_event().is_none());
    }
}

#[test]
fn skipping_inside_a_branch_ends_the_element_around_it() {
    let text = format!(
        "<a:r {MAIN}><a:one><mc:AlternateContent><mc:Choice Requires='wps'><a:x/><a:y/></mc:Choice>\
         </mc:AlternateContent><a:more/></a:one><a:two/></a:r>"
    );
    let mut reader = Reader::new(&text);
    reader.root();
    reader.child(1);
    reader.child(2); // x, inside the branch
    assert_eq!(reader.child(1).unwrap().name, "two");
}

#[test]
fn collects_the_text_of_an_element() {
    let mut reader = Reader::new("<r><t>a<b>b</b><!-- x -->c&lt;</t><u/><v>d</v></r>");
    reader.root();
    let depth = reader.depth();
    let mut texts = Vec::new();
    while reader.child(depth).is_some() {
        texts.push(reader.text().into_owned());
    }
    assert_eq!(texts, ["abc<", "", "d"]);
}

#[test]
fn closes_what_a_broken_document_left_open() {
    assert_eq!(events("<a><b>text"), ["<a", "<b", "text", ">b", ">a"]);
    assert_eq!(events("<a><b x='1"), ["<a", ">a"]);
    assert_eq!(events("<a><b><c></a><d/>"), ["<a", "<b", "<c", ">c", ">b", ">a", "<d", ">d"]);
    assert_eq!(events("<a></b></a>"), ["<a", ">a"]);
    assert_eq!(events("< a><a/>"), ["<a", ">a"]);
    assert_eq!(events("text only"), [""; 0]);
    let mut reader = Reader::new("<a><b>");
    reader.root();
    reader.skip();
    assert!(reader.is_cut_off() && reader.next_event().is_none());
}

#[test]
fn leaves_out_what_is_nested_too_deep() {
    let text = "<a>".repeat(100_000);
    assert_eq!(events(&text).len(), 2 * MAX_DEPTH);
    let text = format!("{}<b/>{}<c/>", "<a>".repeat(1000), "</a>".repeat(1000));
    assert_eq!(events(&text).last().unwrap(), ">c");
}

#[test]
fn entity_bombs_stay_text() {
    let text = "<!DOCTYPE l [<!ENTITY a 'ha'><!ENTITY b '&a;&a;&a;&a;'>]><l>&b;&b;</l>";
    assert_eq!(events(text), ["<l", "&b;&b;", ">l"]);
}

#[test]
fn decodes_other_encodings() {
    let text = "<a>é😀</a>";
    let le: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let be: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let marked = [&[0xFF, 0xFE][..], &le].concat();
    for bytes in [text.as_bytes().to_vec(), le, be, marked] {
        assert_eq!(decode(Cow::Owned(bytes)), text);
    }
    let latin = [&b"<?xml encoding='ISO-8859-1'?>"[..], &[0xE9, 0x80]].concat();
    assert_eq!(decode(Cow::Borrowed(&latin)), "<?xml encoding='ISO-8859-1'?>é€");
    assert_eq!(decode(Cow::Borrowed(b"a\xFF")), "a\u{fffd}");
    let marked = "\u{feff}<a>é</a>".as_bytes();
    assert_eq!(decode(Cow::Borrowed(marked)), "<a>é</a>");
    assert_eq!(decode(Cow::Owned(marked.to_vec())), "<a>é</a>");
    assert_eq!(decode(Cow::Borrowed(b"\xEF\xBB\xBF")), "");
}

#[test]
fn survives_damage() {
    let text = format!(
        "<?xml version='1.0'?><a:r {MAIN}><mc:AlternateContent><mc:Choice Requires='wps'><a:x k='v'>t&amp;t</a:x>\
         </mc:Choice><mc:Fallback><a:y/></mc:Fallback></mc:AlternateContent><![CDATA[x]]><!-- c --></a:r>"
    );
    let mut random = crate::testing::Random(7);
    for _ in 0..20_000 {
        let damaged = random.damaged(text.as_bytes());
        let damaged = decode(Cow::Owned(damaged));
        events(&damaged);
        let mut reader = Reader::new(&damaged);
        if reader.root().is_some() {
            let depth = reader.depth();
            while let Some(tag) = reader.child(depth) {
                tag.attrs().for_each(|a| drop(a.value()));
            }
        }
    }
}
