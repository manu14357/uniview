//! Whole `.rtf` files.

use crate::file::WordFile;
use crate::model::*;
use crate::props::{Align, CellAlign, LineRule, LineStyle, Position, Rgb};
use crate::tests::{fonts, furniture, lines, pages, survives};
use std::rc::Rc;
use uniview_opc::testing::Random;

/// Fonts for Latin, Cyrillic and Japanese letters, and one of signs.
const HEAD: &str = r"{\rtf1\ansi\ansicpg1252\deff0\paperw6000\paperh6000\margl400\margr400\margt400\margb400
{\fonttbl{\f0\froman\fcharset0 Times New Roman{\*\falt Tms};}{\f1\fcharset204 Arial Cyr;}{\f2\fcharset128 MS Mincho;}{\f3\fcharset2 Symbol;}}
{\colortbl;\red200\green0\blue0;\red0\green0\blue255;}{\stylesheet{\s0 Normal;}{\s1\b heading 1;}}";

/// A picture of 2 by 1 dots.
const PNG: &str = "89504e470d0a1a0a0000000d4948445200000002000000010802000000";

fn open_bytes(bytes: &[u8]) -> WordFile {
    let mut file = WordFile::open(bytes.to_vec(), None).unwrap();
    let mut fonts = fonts();
    while file.next_page(&mut fonts) {}
    file
}

fn open(body: &str) -> WordFile {
    open_bytes(format!("{HEAD}{body}}}").as_bytes())
}

fn paragraph(file: &mut WordFile, index: usize) -> Rc<Paragraph> {
    match file.layouter.document.block(index) {
        Some(Block::Paragraph(paragraph)) => paragraph,
        other => panic!("{other:?}"),
    }
}

fn table(file: &mut WordFile, index: usize) -> Rc<Table> {
    match file.layouter.document.block(index) {
        Some(Block::Table(table)) => table,
        other => panic!("{other:?}"),
    }
}

#[test]
fn text_and_its_looks() {
    let mut file = open(
        r"\pard\plain\qc\li200\fi-100\sb120\sl480\slmult1 One {\b two}{\i\cf1\fs40 three}\ulwave\ulc2 four\par
\pard\qj\sl-300 five\b0\line six\tab seven\par",
    );
    assert_eq!(pages(&file), [["One twothreefour", "five", "six\tseven"]]);
    let first = paragraph(&mut file, 0);
    let props = &first.props;
    assert_eq!((props.align, props.indent_start, props.first_line), (Some(Align::Center), Some(10.0), Some(-5.0)));
    assert_eq!((props.space_before, props.line), (Some(6.0), Some(LineRule::Multiple(2.0))));
    let [one, two, three, four] = &first.content[..] else { panic!("{:?}", first.content) };
    assert_eq!((one.props.bold, one.props.size, two.props.bold), (None, Some(12.0), Some(true)));
    let look = &three.props;
    assert_eq!((look.italic, look.color, look.size), (Some(true), Some(Some(Rgb(200, 0, 0))), Some(20.0)));
    let underline = four.props.underline.unwrap().unwrap();
    assert_eq!((underline.style, underline.color), (LineStyle::Wave, Some(Rgb(0, 0, 255))));
    let second = paragraph(&mut file, 1);
    assert_eq!((second.props.align, second.props.line), (Some(Align::Justify), Some(LineRule::Exactly(15.0))));
    assert_eq!(second.props.indent_start, None);
}

#[test]
fn letters_of_many_kinds() {
    let file = open(
        r"caf\'e9 {\f1 \'cf\'f0\'e8} {\f2 \'93\'fa\'96\'7b} {\loch\f0\dbch\f2\'93\'fa\loch a}\par
\u8364? \u-10179?\u-8704? \uc2\u233\'c3\'a9{\uc0\u233}\uc1\emdash\~\_\{x\}\\ {\lquote q\rquote}\par
{\upr{old}{\*\ud{n\u233?w}}}{\uc1\u20013\par}",
    );
    assert_eq!(
        pages(&file),
        [["café При 日本 日a", "€ 😀 éé—\u{a0}\u{2011}{x}\\ ‘q’", "néw中"]]
    );
}

#[test]
fn signs_of_symbol_fonts() {
    let mut file = open(r"{\f3 \'b7 \u-3913?}{\f0\u-3913?}\par");
    let first = paragraph(&mut file, 0);
    let symbols = first.content.iter().filter(|inline| {
        matches!(&inline.content, Content::Symbol(font, '\u{F0B7}') if &**font == "Symbol")
    });
    assert_eq!(symbols.count(), 2);
}

#[test]
fn what_is_not_shown() {
    let file = open(
        r"{\info{\title My \'e9tude}{\author A. Uthor}{\subject no}{\nofpages7}}{\*\generator no;}a{\deleted no}{\*\unknown no {\b no}}
{\*\annotation no}{\xe no}{\*\mmathPr\mwrapIndent1440}b\unknown c{\mmath{\*\moMath{\mf{\mfPr no}{\mnum{\mr x}}}}}\par}no",
    );
    assert_eq!(pages(&file), [["abcx"]]);
    assert_eq!((&*file.title, &*file.author, file.saved_pages()), ("My étude", "A. Uthor", Some(7)));
}

#[test]
fn a_table_with_merged_cells_and_lines() {
    let mut file = open(
        r"\trowd\trgaph100\trleft-100\trhdr\trrh400\clvmgf\clbrdrt\brdrdb\brdrw20\brdrcf1\clvertalc\cellx1000\clcbpat2\cellx2000\cellx3000
\pard\intbl A\par a\cell B\cell C\cell\row
\trowd\trgaph100\trleft-100\clvmrg\cellx1000\clmgf\cellx2000\clmrg\cellx3000\intbl\cell D\cell\cell\row\pard After\par",
    );
    let table = table(&mut file, 0);
    assert_eq!(table.grid, [55.0, 50.0, 50.0]);
    let [first, second] = &table.rows[..] else { panic!() };
    assert_eq!((first.props.header, first.cells.len()), (Some(true), 3));
    let cell = &first.cells[0];
    assert_eq!((cell.merge, cell.props.align, cell.blocks.len()), (Merge::Start, Some(CellAlign::Center), 2));
    let border = cell.props.border_top.unwrap().unwrap();
    assert_eq!((border.style, border.width, border.color), (LineStyle::Double, 1.0, Some(Rgb(200, 0, 0))));
    assert_eq!(first.cells[1].props.shade, Some(Some(Rgb(0, 0, 255))));
    assert_eq!((second.cells[0].merge, second.cells.len(), second.cells[1].span), (Merge::Continue, 2, 2));
    // A cell over two rows is complete when the second one is.
    assert_eq!(pages(&file), [["B", "C", "D", "A", "a", "After"]]);
    // The first text stands on the margin of the page.
    assert_eq!(lines(&file, 0)[3].x, 20.0);
}

#[test]
fn a_table_inside_a_cell() {
    let mut file = open(
        r"\trowd\cellx4000\pard\intbl\itap2 in\nestcell{\nonesttables\par}side\nestcell{\nonesttables\par}
{\*\nesttableprops\trowd\clbrdrl\brdrs\cellx1000\cellx2000\nestrow}{\nonesttables\par}\pard\intbl\itap1 out\cell{\trowd\cellx4000\row}\pard After\par",
    );
    let outer = table(&mut file, 0);
    let [Block::Table(inner), Block::Paragraph(_)] = &outer.rows[0].cells[0].blocks[..] else { panic!("{outer:?}") };
    assert_eq!((inner.rows.len(), inner.rows[0].cells.len()), (1, 2));
    assert!(inner.rows[0].cells[0].props.border_left.unwrap().is_some());
    assert_eq!((outer.rows.len(), outer.grid.len()), (1, 1));
    assert_eq!(pages(&file), [["in", "side", "out", "After"]]);
}

#[test]
fn lists_count() {
    let mut file = open(
        r"{\*\listtable{\list\listtemplateid1{\listlevel\levelnfc0\levelstartat3{\leveltext\'02\'00.;}{\levelnumbers\'01;}\b\fi-200\li400}
{\listlevel\levelnfc4\levelstartat1{\leveltext\'04\'00.\'01);}{\levelnumbers\'01\'03;}\li800}{\listname ;}\listid9}
{\list{\listlevel\levelnfc23\levelstartat1\levelfollow1{\leveltext\'01\'b7;}{\levelnumbers;}\f3}\listid10}}
{\*\listoverridetable{\listoverride\listid9\listoverridecount0\ls1}{\listoverride\listid10\listoverridecount0\ls2}
{\listoverride\listid9\listoverridecount1{\lfolevel\listoverridestartat\levelstartat8}\ls3}}
{\listtext 3.\tab}\pard\ls1 A\par\pard\ls1\ilvl1 B\par\pard\ls1 C\par\pard\ls2 D\par\pard\ls3 E\par\pard F\par",
    );
    let labels: Vec<Option<String>> =
        (0..6).map(|at| paragraph(&mut file, at).label.as_ref().map(|label| label.text.clone())).collect();
    let expected = [Some("3."), Some("3.a)"), Some("4."), Some("\u{F0B7}"), Some("8."), None];
    assert_eq!(labels, expected.map(|label| label.map(String::from)));
    let label = paragraph(&mut file, 0).label.clone().unwrap();
    assert_eq!(label.props.bold, Some(true));
    assert_eq!(paragraph(&mut file, 3).label.as_ref().unwrap().suffix, Suffix::Space);
    // The text for programs that do not know lists does not come twice.
    assert_eq!(text_of(&paragraph(&mut file, 0)), "A");
}

fn text_of(paragraph: &Paragraph) -> String {
    let text = |inline: &Inline| match &inline.content {
        Content::Text(text) => text.to_string(),
        Content::Tab => "\t".into(),
        _ => String::new(),
    };
    paragraph.content.iter().map(text).collect()
}

#[test]
fn bullets_of_older_files_are_text() {
    let mut file = open(r"{\pntext\f3\'B7\tab}{\*\pn\pnlvlblt\pnf3{\pntxtb\'B7}}\fi-200\li200 Item\par");
    let first = paragraph(&mut file, 0);
    assert!(matches!(first.content[0].content, Content::Symbol(_, '\u{F0B7}')));
    assert_eq!(text_of(&first), "\tItem");
}

#[test]
fn sections_headers_and_notes() {
    let mut file = open(
        r"\facingp\sectd{\header Head {\field{\*\fldinst PAGE}{\fldrslt 9}}\par}{\headerl Even\par}{\footer\pard F\chpgn}
One{\super\chftn{\footnote\pard\plain{\super\chftn} Note}} and {\cs1 *{\footnote * Own}}\sect\sectd\cols2\colsx200\sbkpage Two\column three
\sect\sectd\pgwsxn8000\pghsxn4000\margtsxn400\margbsxn400{\header Other\par}{\headerf First\par}\titlepg Four{\footnote\ftnalt End}\page five\par",
    );
    let found = pages(&file);
    assert_eq!(found.len(), 4, "{found:?}");
    assert_eq!(found[0], ["One1 and *", "1 Note", "* Own"]);
    assert_eq!(found[1], ["Two", "three"]);
    assert_eq!([0, 1, 2].map(|page| furniture(&file, page).join("|")), ["Head 1|F1", "Even|F2", "First"]);
    // A header for all pages is also one for even pages.
    assert_eq!(furniture(&file, 3), ["Other", "F4"]);
    assert!(found[3].last().unwrap().ends_with("End"), "{found:?}");
    let sizes = [0, 1, 2, 3].map(|at| file.pages(at).next().unwrap().width);
    assert_eq!(sizes.map(f32::round), [400.0, 400.0, 533.0, 533.0]);
    assert!(paragraph(&mut file, 1).ends_section);
}

#[test]
fn fields_links_and_forms() {
    let mut file = open(
        r#"{\*\bkmkstart here}x{\*\bkmkend here}{\field{\*\fldinst{HYPERLINK "http://a.b/"}}{\fldrslt{\ul there}}}
{\field{\*\fldinst HYPERLINK \\l "here"}{\fldrslt back}}{\field\fldedit{\*\fldinst{FORMCHECKBOX}{\*\formfield{\fftype1\ffres1\ffdefres0}}}{\fldrslt}}
{\field{\*\fldinst{FORMDROPDOWN}{\*\formfield{\fftype2\ffres25\ffdefres1{\*\ffl one}{\*\ffl two}}}}{\fldrslt}}{\field{\*\fldinst HYPERLINK "file:///c:/x"}{\fldrslt no}}\par"#,
    );
    let first = paragraph(&mut file, 0);
    assert!(matches!(&first.content[0].content, Content::Bookmark(name) if &**name == "here"));
    assert_eq!(text_of(&first), "xthereback☒twono");
    let links: Vec<u32> = first.content.iter().skip(1).map(|inline| inline.link).collect();
    assert_eq!(links, [0, 1, 2, 0, 0, 0]);
    let all = &file.layouter.document.links.all;
    assert_eq!(all[..], [Link::Address("http://a.b/".into()), Link::Bookmark("here".into())]);
}

#[test]
fn pictures_in_the_line() {
    let (first, second) = PNG.split_at(31);
    let mut file = open(&format!(
        r"{{\*\shppict{{\pict{{\*\picprop{{\sp{{\sn fLine}}{{\sv 0}}}}}}\picscalex50\picscaley100\piccropt200\picwgoal2000\pichgoal1000\pngblip
{first}
{second}}}}}{{\nonshppict{{\pict\wmetafile8 0100}}}}{{\pict\jpegblip {PNG}}}{{\pict\pngblip}}\par"
    ));
    let first = paragraph(&mut file, 0);
    let sizes: Vec<(f32, f32)> = first
        .content
        .iter()
        .map(|inline| match &inline.content {
            Content::Drawing(drawing) => (drawing.width, drawing.height),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(sizes, [(50.0, 40.0), (1.5, 0.75)]);
    file.draw(0, &mut fonts());
    assert_eq!(file.picture(0).unwrap().mime, "image/png");
    assert_eq!(file.picture(1).unwrap().width, 2);
}

#[test]
fn a_line_across_the_page() {
    let mut file = open(
        r"{\pict{\*\picprop{\sp{\sn fHorizRule}{\sv 1}}{\sp{\sn dxHeightHR}{\sv 30}}{\sp{\sn fillColor}{\sv 255}}{\sp{\sn fNoshadeHR}{\sv 1}}}}\par",
    );
    let first = paragraph(&mut file, 0);
    let Content::Drawing(drawing) = &first.content[0].content else { panic!() };
    assert!(matches!(drawing.graphic, Graphic::Rule { color: Some(Rgb(255, 0, 0)), height: 1.5 }), "{drawing:?}");
}

#[test]
fn shapes_beside_the_text() {
    let property = |name: &str, value: &str| format!(r"{{\sp{{\sn {name}}}{{\sv {value}}}}}");
    let group = [("groupLeft", "0"), ("groupTop", "0"), ("groupRight", "200"), ("groupBottom", "100")];
    let place = [("relLeft", "100"), ("relTop", "0"), ("relRight", "200"), ("relBottom", "100")];
    let list = |list: &[(&str, &str)]| -> String { list.iter().map(|(name, value)| property(name, value)).collect() };
    let body = format!(
        r"a{{\shp{{\*\shpinst\shpleft200\shptop400\shpright2200\shpbottom1400\shpbxpage\shpbypage\shpwr1\shpz3{}{}{{\shptxt In the box\par}}}}{{\shprslt twice}}}}
{{\shpgrp{{\*\shpinst\shpright1000\shpbottom500\shpfblwtxt1{}{{\shp{{\*\shpinst{}{}{{\sp{{\sn fillBlip}}{{\sv {{\pict\pngblip {PNG}}}}}}}}}}}}}}}b\par",
        list(&[("shapeType", "202"), ("dxTextLeft", "0"), ("fFilled", "0"), ("fillColor", "255")]),
        property("pVertices", "8;3;(0,0);(10,0);(10,10)"),
        list(&group),
        list(&[("shapeType", "1"), ("fillType", "3")]),
        list(&place),
    );
    let mut file = WordFile::open(format!("{HEAD}{body}}}").into_bytes(), None).unwrap();
    let mut fonts = fonts();
    while file.next_page(&mut fonts) {}
    assert_eq!(pages(&file), [["ab"]]);
    let first = paragraph(&mut file, 0);
    let anchors: Vec<&Rc<Anchor>> = first
        .content
        .iter()
        .filter_map(|inline| if let Content::Anchor(anchor) = &inline.content { Some(anchor) } else { None })
        .collect();
    let [single, group] = anchors[..] else { panic!("{anchors:?}") };
    assert_eq!((single.drawing.width, single.drawing.height, single.order), (100.0, 50.0, 3));
    assert_eq!((single.x, single.wrap, group.behind), (Position::Offset(10.0), Wrap::TopAndBottom, true));
    let drawn = file.draw(0, &mut fonts);
    assert!(drawn.text.contains("In the box") && !drawn.text.contains("twice"), "{}", drawn.text);
    assert_eq!(file.picture(0).unwrap().mime, "image/png");
}

#[test]
fn the_colour_of_the_page() {
    let file = open(r"\viewbksp1{\*\background{\shp{\*\shpinst{\sp{\sn fillColor}{\sv 65280}}}}}a\par");
    assert_eq!(file.layouter.document.settings.background, Some(Rgb(0, 255, 0)));
    assert_eq!(pages(&file), [["a"]]);
}

#[test]
fn lines_around_paragraphs_text_and_pages() {
    let mut file = open(
        r"\pgbrdropt32\pgbrdrt\brdrs\brdrw30\brsp80\pard\box\brdrdash\brdrw20\brsp40\brdrl\brdrnone x{\chbrdr\brdrs y}\par",
    );
    let first = paragraph(&mut file, 0);
    let props = &first.props;
    assert_eq!(props.border_top.unwrap().unwrap().style, LineStyle::Dashed);
    assert_eq!((props.border_right.unwrap().unwrap().space, props.border_left), (2.0, Some(None)));
    assert!(first.content[1].props.border.unwrap().is_some());
    let borders = &file.layouter.document.sections[0].borders;
    assert_eq!((borders.edges.top.unwrap().width, borders.from_page, borders.first_page), (1.5, true, true));
}

#[test]
fn empty_and_broken_files_open() {
    for body in ["", "}", r"\par", r"\cell\row", r"\nestrow\nestcell\row", r"{\footnote", r"{\header", r"{\shp{\*\shpinst{\shptxt a", r"{\field", r"\sect\sect\sect"] {
        let file = open(body);
        assert!(file.page_count() > 0, "{body}");
    }
    // Text without an end of its paragraph, of which the rest is missing.
    let file = open_bytes(br"{\rtf1 whole {\b half");
    assert_eq!(pages(&file), [["whole half"]]);
    assert!(WordFile::open(b"  \r\n{\\rtf1 late}".to_vec(), None).is_ok());
}

#[test]
fn what_is_nested_without_end() {
    for part in ["{", r"{\footnote ", r"{\shptxt ", r"{\shp{\*\shpinst{\shptxt ", r"{\shpgrp{\*\shpinst", r"{\field{\*\fldinst ", r"\itap2000000000\intbl a\nestcell "] {
        assert!(survives(format!("{HEAD}{}deep", part.repeat(3000)).into_bytes()), "{part}");
    }
    let deep = format!("{HEAD}{}in{}out}}", "{".repeat(3000), "}".repeat(3000));
    assert_eq!(pages(&open_bytes(deep.as_bytes())), [["inout"]]);
}

/// A bit of everything.
fn varied() -> Vec<u8> {
    let rows = r"\trowd\trgaph100\clvmgf\clbrdrt\brdrs\cellx1000\cellx3000\pard\intbl A\cell B\cell\row".repeat(6);
    let list = r"{\*\listtable{\list{\listlevel\levelnfc0{\leveltext\'02\'00.;}}\listid9}}{\*\listoverridetable{\listoverride\listid9\ls1}}";
    let shape = format!(
        r"{{\shp{{\*\shpinst\shpright900\shpbottom900\shpwr2{{\sp{{\sn shapeType}}{{\sv 1}}}}{{\sp{{\sn pib}}{{\sv {{\pict\pngblip {PNG}}}}}}}{{\shptxt box\par}}}}}}"
    );
    format!(
        r"{HEAD}{list}\facingp{{\header {{\field{{\*\fldinst PAGE}}{{\fldrslt 1}}}}\par}}\pard\ls1 caf\'e9 \u8364?{{\footnote note}}\par {shape}{rows}\pard\absw900\dropcapli2 D\par\pard x\sect\sectd\cols2 {{\pict\wmetafile8\picw900\pich900 0100090000}}{{\*\bkmkstart a}}end\par}}"
    )
    .into_bytes()
}

#[test]
fn damaged_files_do_not_stop_the_engine() {
    let whole = varied();
    assert!(survives(whole.clone()));
    for end in (0..whole.len()).step_by(7) {
        survives(whole[..end].to_vec());
    }
    let mut random = Random(5);
    let mut opened = 0;
    for _ in 0..600 {
        let mut bytes = whole.clone();
        for _ in 0..=random.below(8) {
            let at = random.below(bytes.len());
            match random.below(4) {
                0 => bytes[at] = b"{}\\0-9"[random.below(6)],
                1 => drop(bytes.drain(at..(at + random.below(40)).min(at + 1).max(at))),
                2 => bytes.insert(at, b"{}\\9"[random.below(4)]),
                _ => bytes[at] = random.number() as u8,
            }
        }
        opened += usize::from(survives(bytes));
    }
    assert!(opened > 500, "only {opened} of 600 opened");
}

#[test]
fn a_mark_before_the_first_brace() {
    let text = format!("\u{feff}{HEAD}text\\par}}");
    assert_eq!(pages(&open_bytes(text.as_bytes())), [["text"]]);
}

/// Readers that do not know Unicode see the second way to write a letter.
#[test]
fn words_for_letters_may_be_stand_ins() {
    let file = open(r"a\uc1\u8212\emdash b\u8217\rquote c\emdash d\par");
    assert_eq!(pages(&file), [["a—b’c—d"]]);
}

#[test]
fn names_of_fonts_in_unicode() {
    let text = r"{\rtf1\ansi\deff0{\fonttbl{\f0\fcharset128 \u65325 \'82\'6c\u12288 \'81\'40\u26126 \'96\'be;}}\pard\'93\'fa\par}";
    let mut file = open_bytes(text.as_bytes());
    assert_eq!(pages(&file), [["日"]]);
    let font = paragraph(&mut file, 0).content[0].props.clone();
    assert!(format!("{font:?}").contains("Ｍ"), "{font:?}");
}

/// Word 6 wrote drawings as a list of words.
#[test]
fn drawings_of_word_6() {
    let body = r"Text{\*\do\dobxpage\dobypage\dodhgt8192\dptxbx\dptxbxmar40{\dptxbxtext \pard In a box\par}
\dpx1000\dpy2000\dpxsize2000\dpysize800\dplinew15\dplinecor200\dplinecog0\dplinecob0\dpfillbgcr0\dpfillbgcg0\dpfillbgcb255\dpfillpat1}\par
{\*\do\dobxpage\dobypage\dpline\dpptx0\dppty0\dpptx1000\dppty500\dpx100\dpy100\dpxsize1000\dpysize500\dplinew20}\par";
    let mut file = WordFile::open(format!("{HEAD}{body}}}").into_bytes(), None).unwrap();
    let mut fonts = fonts();
    while file.next_page(&mut fonts) {}
    let drawn = file.draw(0, &mut fonts);
    assert!(drawn.text.contains("In a box"), "{:?}", drawn.text);
    let mut anchors = 0;
    for i in 0..2 {
        anchors += paragraph(&mut file, i).content.iter().filter(|inline| matches!(inline.content, Content::Anchor(_))).count();
    }
    assert_eq!(anchors, 2);
}

/// Counts and sizes that no real file has.
#[test]
fn numbers_out_of_all_bounds() {
    let big = i32::MAX;
    for (name, body) in [
        ("edges of cells", (0..20_000).map(|i| format!(r"\cellx{i}")).collect::<String>() + r"\pard\intbl a\cell\row"),
        ("cells in a wrong order", format!(r"\trowd\trleft-{big}\cellx{big}\cellx-{big}\cellx0\pard\intbl a\cell b\cell c\cell d\row").repeat(30)),
        ("rows without a definition", r"\intbl a\cell b\cell\row".repeat(500)),
        ("sizes", format!(r"\fs{big}\expndtw{big}\charscalex{big}\up{big} a\par\fs0 b\par\fs-5 c\par")),
        ("indents", format!(r"\li{big}\ri{big}\fi-{big}\sb{big}\sl-{big}\qj some text\par\tx{big}\tab a\par")),
        ("pages", format!(r"\sectd\pghsxn{big}\pgwsxn0\cols{big}\pgnstarts{big}\margtsxn{big} a\par\sect b\par")),
        ("bytes", format!(r"a\bin{big} bc\par")),
        ("bytes before the start", format!(r"a\bin-{big} bc\par")),
        ("letters", format!(r"\uc{big}\u{big} abc\uc0\u-{big} d\u55357\u55357 e\par")),
        ("pictures", format!(r"{{\pict\pngblip\picwgoal{big}\pichgoal{big}\picscalex{big} {PNG}}}{{\pict\wmetafile8\picw-1\pich0 0}}\par")),
        ("shapes", format!(r"{{\shp{{\*\shpinst\shpleft-{big}\shptop-{big}\shpright{big}\shpbottom{big}\shpwr2{{\sp{{\sn shapeType}}{{\sv {big}}}}}}}}}a\par").repeat(20)),
        ("drawings", format!(r"{{\*\do\dptxbx\dpx{big}\dpy{big}\dpxsize{big}\dpysize-{big}\dplinew{big}{{\dptxbxtext a{{\*\do\dptxbx{{\dptxbxtext b}}}}}}}}c\par")),
        ("lists", format!(r"\ls{big}\ilvl{big} a\par\ls-1\ilvl-1 b\par")),
        ("fonts and colours", format!(r"\f{big}\cf{big}\cb-{big}\highlight{big}\s{big} a\par")),
        ("fields", r"{\field{\*\fldinst EQ \\f(}{\fldrslt }}".repeat(5000) + r"\par"),
    ] {
        let start = std::time::Instant::now();
        assert!(survives(format!("{HEAD}{body}}}").into_bytes()), "{name}");
        println!("{name}: {} ms", start.elapsed().as_millis());
    }
}
