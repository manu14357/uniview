use super::*;
use crate::fonts::FixedWidths;

/// Every character is 5 wide, East Asian ones 10.
fn fonts() -> Fonts {
    Fonts::new(Box::new(FixedWidths))
}

fn style(builder: &mut ParagraphBuilder) -> StyleId {
    let font = builder.fonts().font("Test", false, false);
    builder.style(TextStyle { font, ..TextStyle::default() })
}

/// `\t` is a tab, `\n` a line break.
fn paragraph(props: ParaProps, text: &str) -> Paragraph {
    let mut fonts = fonts();
    let mut builder = ParagraphBuilder::new(&mut fonts, props);
    let style = style(&mut builder);
    for (i, part) in text.split('\t').enumerate() {
        if i > 0 {
            builder.tab(style);
        }
        for (i, part) in part.split('\n').enumerate() {
            if i > 0 {
                builder.break_(0, style);
            }
            builder.text(part, style);
        }
    }
    builder.finish(style)
}

fn lines(p: &Paragraph, width: f32) -> Vec<Line> {
    let mut lines = Vec::new();
    while let Some(line) = p.line(lines.last().map_or(0, |l: &Line| l.end), width) {
        assert!(line.end > line.start, "a line always moves on");
        lines.push(line);
    }
    lines
}

/// Text of every line as it is drawn, from left to right.
fn texts(p: &Paragraph, width: f32) -> Vec<String> {
    lines(p, width).iter().map(|line| drawn(p, line, width).0).collect()
}

fn drawn(p: &Paragraph, line: &Line, width: f32) -> (String, Vec<(f32, f32)>) {
    let mut placed = Placed::default();
    p.place(line, width, &mut placed);
    let text = placed.runs.iter().map(|run| placed.text(run)).collect();
    (text, placed.runs.iter().map(|run| (run.x, run.width)).collect())
}

#[test]
fn words_wrap_and_spaces_hang() {
    let p = paragraph(ParaProps::default(), "aaaa bbbb cc");
    assert_eq!(texts(&p, 45.0), ["aaaa bbbb ", "cc"]);
    assert_eq!(texts(&p, 44.0), ["aaaa ", "bbbb cc"]);
    assert_eq!(lines(&p, 45.0)[0].width, 45.0);
    assert_eq!(lines(&p, 45.0)[0].ends_with, LineEnd::Wrapped);
    assert_eq!(lines(&p, 45.0)[1].ends_with, LineEnd::Paragraph);
}

#[test]
fn an_empty_paragraph_has_one_line() {
    let p = paragraph(ParaProps::default(), "");
    let lines = lines(&p, 100.0);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].height > 5.0);
    assert!(p.is_empty());
}

#[test]
fn a_break_at_the_end_makes_an_empty_line() {
    let p = paragraph(ParaProps::default(), "a\n");
    let lines = lines(&p, 100.0);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].ends_with, LineEnd::Break(0));
}

#[test]
fn long_words_break_anywhere() {
    let p = paragraph(ParaProps::default(), "aaaaaaaaaa b");
    assert_eq!(texts(&p, 22.0), ["aaaa", "aaaa", "aa b"]);
    assert_eq!(texts(&p, 1.0).len(), 11);
    assert_eq!(texts(&p, 0.0).len(), 11);
    assert_eq!(texts(&p, -5.0).len(), 11);
}

#[test]
fn soft_hyphens_show_only_at_the_end() {
    let p = paragraph(ParaProps::default(), "aaa\u{ad}bbb ccc");
    assert_eq!(texts(&p, 20.0), ["aaa-", "bbb ", "ccc"]);
    assert_eq!(texts(&p, 100.0), ["aaabbb ccc"]);
    // No room for the hyphen: the word cannot end there.
    assert_eq!(texts(&p, 17.0)[0], "aaa");
}

#[test]
fn no_break_characters_hold_words_together() {
    let p = paragraph(ParaProps::default(), "aa bb\u{a0}cc");
    assert_eq!(texts(&p, 30.0), ["aa ", "bb\u{a0}cc"]);
}

#[test]
fn indents() {
    let props = ParaProps { indent_start: 20.0, indent_end: 10.0, first_line: -20.0, ..ParaProps::default() };
    let p = paragraph(props, "aaaa bbbb cccc");
    let lines = lines(&p, 60.0);
    assert_eq!(drawn(&p, &lines[0], 60.0).1[0].0, 0.0);
    assert_eq!(drawn(&p, &lines[1], 60.0).1[0].0, 20.0);
    assert_eq!(lines.len(), 2);
}

#[test]
fn alignment() {
    for (align, x) in [(Align::Start, 0.0), (Align::End, 80.0), (Align::Center, 40.0), (Align::Right, 80.0)] {
        let p = paragraph(ParaProps { align, ..ParaProps::default() }, "aaaa ");
        let line = p.line(0, 100.0).unwrap();
        assert_eq!(drawn(&p, &line, 100.0).1[0].0, x, "{align:?}");
    }
    for (align, x) in [(Align::Start, 80.0), (Align::End, 0.0), (Align::Right, 80.0), (Align::Left, 0.0)] {
        let p = paragraph(ParaProps { align, rtl: true, ..ParaProps::default() }, "אאאא");
        let line = p.line(0, 100.0).unwrap();
        assert_eq!(drawn(&p, &line, 100.0).1[0].0, x, "{align:?} from the right");
    }
}

#[test]
fn justified_lines_fill_the_width_but_the_last() {
    let p = paragraph(ParaProps { align: Align::Justify, ..ParaProps::default() }, "aa bb cc dd");
    let lines = lines(&p, 45.0);
    let mut placed = Placed::default();
    p.place(&lines[0], 45.0, &mut placed);
    let advances: Vec<f32> = placed.runs.iter().flat_map(|run| placed.clusters(run)).map(|c| c.advance).collect();
    assert_eq!(advances[2], 7.5);
    assert_eq!(advances[8], 0.0, "the space at the end has no room");
    assert_eq!(drawn(&p, &lines[1], 45.0).1, [(0.0, 10.0)]);
}

#[test]
fn spaces_may_shrink() {
    let text = "aaaa aaaa aa bb";
    let p = paragraph(ParaProps { align: Align::Justify, ..ParaProps::default() }, text);
    assert_eq!(texts(&p, 59.0)[0], "aaaa aaaa ");
    let p = paragraph(ParaProps { align: Align::Justify, shrink_spaces: 0.2, ..ParaProps::default() }, text);
    let line = p.line(0, 59.0).unwrap();
    let (drawn, runs) = drawn(&p, &line, 59.0);
    assert_eq!(drawn, "aaaa aaaa aa ");
    assert!((runs[0].1 - 59.0).abs() < 0.01);
}

#[test]
fn spaces_shrink_only_when_that_changes_less_than_growing() {
    let props = || ParaProps { align: Align::Justify, shrink_spaces: 0.5, ..ParaProps::default() };
    // Without "b" the spaces of the first line grow by 1 each, with it they shrink by more.
    assert_eq!(texts(&paragraph(props(), "aaaa aaaa aa b cc"), 62.0)[0], "aaaa aaaa aa ");
    // Without "bbbb" they would grow by 12.
    assert_eq!(texts(&paragraph(props(), "aaaa aaaa aa bbbb cc"), 79.0)[0], "aaaa aaaa aa bbbb ");
}

#[test]
fn tabs() {
    let stop = |position, kind| TabStop { position, kind, leader: Leader::None };
    let tabs = vec![stop(40.0, TabKind::Start), stop(100.0, TabKind::End), stop(150.0, TabKind::Center)];
    let p = paragraph(ParaProps { tabs, ..ParaProps::default() }, "a\tb\tcc\tdd\te");
    let line = p.line(0, 500.0).unwrap();
    let mut placed = Placed::default();
    p.place(&line, 500.0, &mut placed);
    let x: Vec<f32> = placed.runs.iter().filter(|r| r.kind == RunKind::Text).map(|r| r.x).collect();
    assert_eq!(x, [0.0, 40.0, 90.0, 145.0, 180.0]);
}

#[test]
fn placed_tabs_lead_to_the_middle_and_the_end() {
    let mut fonts = fonts();
    let tabs = vec![TabStop { position: 12.0, ..TabStop::default() }];
    let mut builder = ParagraphBuilder::new(&mut fonts, ParaProps { tabs, ..ParaProps::default() });
    let style = style(&mut builder);
    for (text, tab) in [("a", Some(TabKind::Center)), ("bb", Some(TabKind::End)), ("cc", None)] {
        builder.text(text, style);
        if let Some(kind) = tab {
            builder.placed_tab(kind, Leader::None, style);
        }
    }
    let p = builder.finish(style);
    for width in [100.0, 200.0] {
        let line = p.line(0, width).unwrap();
        let mut placed = Placed::default();
        p.place(&line, width, &mut placed);
        let x: Vec<f32> = placed.runs.iter().filter(|r| r.kind == RunKind::Text).map(|r| r.x).collect();
        assert_eq!(x, [0.0, width / 2.0 - 5.0, width - 10.0]);
    }
}

#[test]
fn decimal_tabs_align_the_point() {
    let tabs = vec![TabStop { position: 50.0, kind: TabKind::Decimal, leader: Leader::None }];
    for (text, x) in [("\t12.5", 40.0), ("\t1,234.5", 25.0), ("\t12", 40.0), ("\t3,5", 45.0), ("\t12 kg", 40.0)] {
        let p = paragraph(ParaProps { tabs: tabs.clone(), ..ParaProps::default() }, text);
        let line = p.line(0, 200.0).unwrap();
        assert_eq!(drawn(&p, &line, 200.0).1[1].0, x, "{text}");
    }
}

#[test]
fn a_contents_line_has_dots_up_to_the_page_number() {
    let tabs = vec![TabStop { position: 102.0, kind: TabKind::End, leader: Leader::Dot }];
    let p = paragraph(ParaProps { tabs, ..ParaProps::default() }, "Intro\t12");
    // The stop may lie a little outside the margin.
    let line = p.line(0, 100.0).unwrap();
    assert_eq!(line.ends_with, LineEnd::Paragraph);
    let mut placed = Placed::default();
    p.place(&line, 100.0, &mut placed);
    let kinds: Vec<RunKind> = placed.runs.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, [RunKind::Text, RunKind::Leader, RunKind::Tab, RunKind::Text]);
    assert_eq!(placed.runs[3].x, 92.0);
    let dots = &placed.runs[1];
    assert!(dots.x >= 25.0 && dots.x + dots.width <= 92.0);
    assert_eq!(dots.x % 2.5, 0.0);
}

#[test]
fn a_hanging_indent_is_a_tab_stop() {
    let props = ParaProps { indent_start: 18.0, first_line: -18.0, ..ParaProps::default() };
    let p = paragraph(props, "1.\tText");
    let line = p.line(0, 200.0).unwrap();
    assert_eq!(drawn(&p, &line, 200.0).1.last().unwrap().0, 18.0);
}

#[test]
fn a_tab_without_room_starts_the_next_line() {
    let p = paragraph(ParaProps::default(), "aaaaaaaaaaa\tb");
    let second = p.line(p.line(0, 60.0).unwrap().end, 60.0).unwrap();
    assert_eq!(second.start, 11);
    assert_eq!(drawn(&p, &second, 60.0).1, [(0.0, 36.0), (36.0, 5.0)]);
}

#[test]
fn line_spacing() {
    let height = |spacing| paragraph(ParaProps { spacing, ..ParaProps::default() }, "a").line(0, 50.0).unwrap();
    let single = height(LineSpacing::Multiple(1.0));
    let double = height(LineSpacing::Multiple(2.0));
    assert!((double.height - 2.0 * single.height).abs() < 0.01);
    assert_eq!(double.baseline, single.baseline);
    assert!(height(LineSpacing::Multiple(0.5)).baseline < single.baseline);
    assert_eq!(height(LineSpacing::Exactly(7.0)).height, 7.0);
    assert_eq!(height(LineSpacing::AtLeast(7.0)).height, single.height);
    assert_eq!(height(LineSpacing::AtLeast(30.0)).height, 30.0);
}

#[test]
fn the_grid_rounds_lines_up() {
    let p = paragraph(ParaProps { grid: Some(9.0), ..ParaProps::default() }, "a");
    assert_eq!(p.line(0, 50.0).unwrap().height, 18.0);
}

#[test]
fn mixed_sizes_and_objects_share_a_baseline() {
    let mut fonts = fonts();
    let mut builder = ParagraphBuilder::new(&mut fonts, ParaProps::default());
    let small = style(&mut builder);
    let font = builder.fonts().font("Test", true, false);
    let large = builder.style(TextStyle { font, size: 20.0, tag: 5, ..TextStyle::default() });
    builder.text("ab", small);
    builder.text("cd", large);
    builder.object(ObjectBox { id: 9, width: 30.0, ascent: 50.0, descent: 0.0 }, small);
    let p = builder.finish(small);
    let line = p.line(0, 500.0).unwrap();
    assert_eq!(line.ascent, 50.0);
    assert!((line.descent - 4.8).abs() < 0.01);
    let mut placed = Placed::default();
    p.place(&line, 500.0, &mut placed);
    assert_eq!(placed.runs.iter().map(|r| r.x).collect::<Vec<_>>(), [0.0, 10.0, 30.0]);
    assert_eq!(placed.runs[1].tag, 5);
    assert_eq!(placed.runs[2].kind, RunKind::Object(9));
}

#[test]
fn caps() {
    let mut fonts = fonts();
    let mut builder = ParagraphBuilder::new(&mut fonts, ParaProps::default());
    let font = builder.fonts().font("Test", false, false);
    let all = builder.style(TextStyle { font, caps: Caps::All, ..TextStyle::default() });
    let small = builder.style(TextStyle { font, caps: Caps::Small, ..TextStyle::default() });
    builder.text("straße ", all);
    builder.text("Small", small);
    let p = builder.finish(all);
    let line = p.line(0, 500.0).unwrap();
    let mut placed = Placed::default();
    p.place(&line, 500.0, &mut placed);
    let runs: Vec<_> = placed.runs.iter().map(|r| (placed.text(r), r.size)).collect();
    assert_eq!(runs, [("STRASSE ", 10.0), ("S", 10.0), ("MALL", 8.0)]);
}

#[test]
fn mixed_directions() {
    let p = paragraph(ParaProps::default(), "ab אב cd");
    let line = p.line(0, 500.0).unwrap();
    let mut placed = Placed::default();
    p.place(&line, 500.0, &mut placed);
    let runs: Vec<_> = placed.runs.iter().map(|r| (placed.text(r), r.x, r.rtl)).collect();
    assert_eq!(runs, [("ab ", 0.0, false), ("אב", 15.0, true), (" cd", 25.0, false)]);

    let p = paragraph(ParaProps { rtl: true, ..ParaProps::default() }, "אב 12 ab");
    let line = p.line(0, 100.0).unwrap();
    placed.clear();
    p.place(&line, 100.0, &mut placed);
    let first = &placed.runs[0];
    let last = placed.runs.last().unwrap();
    assert!(!first.rtl && placed.text(first) == "ab");
    assert!(last.rtl && placed.text(last).starts_with("אב"));
    assert_eq!(last.x + last.width, 100.0);
}

#[test]
fn east_asian_text_breaks_and_stretches_between_characters() {
    let p = paragraph(ParaProps { align: Align::Justify, ..ParaProps::default() }, "漢字漢字。漢字");
    let lines = lines(&p, 45.0);
    // The full stop must not start a line, so it takes a character along.
    assert_eq!(texts(&p, 45.0), ["漢字漢", "字。漢字"]);
    let mut placed = Placed::default();
    p.place(&lines[0], 45.0, &mut placed);
    assert_eq!(placed.clusters(&placed.runs[0])[0].advance, 17.5);
    let props = ParaProps { hanging_punctuation: true, ..ParaProps::default() };
    assert_eq!(texts(&paragraph(props, "漢字漢字。漢字"), 45.0), ["漢字漢字。", "漢字"]);
}

#[test]
fn combining_characters_and_emoji_stay_together() {
    let p = paragraph(ParaProps::default(), "e\u{301}x👩‍👧🇩🇪");
    let mut placed = Placed::default();
    p.place(&p.line(0, 500.0).unwrap(), 500.0, &mut placed);
    let lengths: Vec<u16> = placed.clusters(&placed.runs[0]).iter().map(|c| c.len).collect();
    assert_eq!(lengths, [2, 1, 5, 4]);
    assert_eq!(texts(&p, 1.0), ["e\u{301}", "x", "👩‍👧", "🇩🇪"]);
}

#[test]
fn words_of_scripts_without_spaces_come_from_the_dictionary() {
    struct Dictionary;
    impl crate::fonts::Measurer for Dictionary {
        fn advances(&mut self, _: &str, _: bool, _: bool, texts: &str, out: &mut Vec<f32>) {
            out.extend(texts.split('\n').map(|t| t.chars().count() as f32 * 0.5));
        }
        fn word_ends(&mut self, text: &str) -> Vec<usize> {
            assert_eq!(text, "สวัสดีครับ");
            vec!["สวัสดี".len(), text.len()]
        }
    }
    let mut fonts = Fonts::new(Box::new(Dictionary));
    let mut builder = ParagraphBuilder::new(&mut fonts, ParaProps::default());
    let style = style(&mut builder);
    builder.text("สวัสดีครับ", style);
    let p = builder.finish(style);
    assert_eq!(texts(&p, 32.0), ["สวัสดี", "ครับ"]);
}

#[test]
fn upright_characters_in_vertical_text() {
    let p = paragraph(ParaProps { vertical: true, ..ParaProps::default() }, "漢a");
    let mut placed = Placed::default();
    p.place(&p.line(0, 500.0).unwrap(), 500.0, &mut placed);
    assert_eq!(placed.runs.iter().map(|r| r.upright).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn a_line_next_to_a_picture() {
    let p = paragraph(ParaProps::default(), "aaaa bbbb cccc");
    let line = p.line_between(0, 100.0, 70.0, 100.0).unwrap();
    assert_eq!(drawn(&p, &line, 100.0), ("aaaa ".into(), vec![(70.0, 25.0)]));
}

#[test]
fn widths_for_table_columns() {
    let p = paragraph(ParaProps { indent_start: 3.0, ..ParaProps::default() }, "aaaa bb\ncc");
    assert_eq!(p.widths(), (38.0, 23.0));
}

#[test]
fn letter_spacing_and_scale() {
    let mut fonts = fonts();
    let mut builder = ParagraphBuilder::new(&mut fonts, ParaProps::default());
    let font = builder.fonts().font("Test", false, false);
    let wide = builder.style(TextStyle { font, spacing: 2.0, h_scale: 2.0, ..TextStyle::default() });
    builder.text("aaa", wide);
    let p = builder.finish(wide);
    // The room after the last letter may hang over the margin.
    assert_eq!(p.line(0, 100.0).unwrap().width, 34.0);
    assert_eq!(p.line(0, 34.0).unwrap().end, 4);
}

#[test]
fn anything_goes_in_without_a_panic() {
    let seed = std::cell::Cell::new(7u32);
    let random = |n: u32| {
        seed.set(seed.get().wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
        (seed.get() >> 8) % n
    };
    let odd = "ab -\u{ad}\u{a0}\u{200b}\u{200d}漢。「אب१กé\u{301}👩🇩\u{202e}\u{2066}\0\r\u{2028}\u{2029}\u{fffc}.,5";
    let alphabet: Vec<char> = odd.chars().collect();
    for _ in 0..3000 {
        let mut fonts = fonts();
        let props = ParaProps {
            align: [Align::Start, Align::Justify, Align::Distribute, Align::Center][random(4) as usize],
            rtl: random(2) == 0,
            indent_start: random(50) as f32 - 10.0,
            indent_end: random(50) as f32 - 10.0,
            first_line: random(60) as f32 - 30.0,
            tabs: (0..random(3))
                .map(|_| TabStop {
                    position: random(150) as f32 - 10.0,
                    kind: [TabKind::Start, TabKind::End, TabKind::Center, TabKind::Decimal][random(4) as usize],
                    leader: Leader::Dot,
                })
                .collect(),
            default_tab: random(40) as f32,
            shrink_spaces: 0.2,
            hanging_punctuation: random(2) == 0,
            whole_words: random(3) != 0,
            vertical: random(3) == 0,
            ..ParaProps::default()
        };
        let mut builder = ParagraphBuilder::new(&mut fonts, props);
        let style = style(&mut builder);
        for _ in 0..random(8) {
            match random(6) {
                0 => builder.tab(style),
                1 => builder.break_(1, style),
                2 => builder.object(ObjectBox { id: 1, width: random(60) as f32, ascent: 5.0, descent: 1.0 }, style),
                _ => {
                    let text: String =
                        (0..random(12)).map(|_| alphabet[random(alphabet.len() as u32) as usize]).collect();
                    builder.text(&text, style);
                }
            }
        }
        let p = builder.finish(style);
        let width = random(120) as f32;
        let mut at = 0;
        let mut placed = Placed::default();
        while let Some(line) = p.line(at, width) {
            assert!(line.end > at);
            at = line.end;
            p.place(&line, width, &mut placed);
            assert!(line.height.is_finite());
        }
        for run in &placed.runs {
            assert!(run.x.is_finite() && run.width.is_finite());
            let units: u32 = placed.clusters(run).iter().map(|c| u32::from(c.len)).sum();
            assert_eq!(units as usize, placed.text(run).encode_utf16().count());
        }
        p.widths();
    }
}
