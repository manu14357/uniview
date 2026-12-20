//! Fonts, styles, lists, sections and settings of a `.doc` file.

use super::file::{Plc, Streams, Table};
use super::props::{para, run, section, style_name, ParaLook, RunLook};
use crate::lists::{Definition, Level, List, Lists, LEVELS};
use crate::model::{Furniture, Section, Settings, Suffix};
use crate::numbers::format_of_code;
use crate::props::{Align, FontName, RunProps};
use crate::styles::{PartProps, Style, Styles};
use std::rc::Rc;
use uniview_drawing::data::Data;

const NO_STYLE: u16 = 0xFFF;
const MOST_LISTS: usize = 10_000;

fn string(data: Data, at: usize, units: usize) -> String {
    let text: Vec<u16> = data.part(at, units.saturating_mul(2)).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&text)
}

/// Names of the fonts, which the rest of the file knows by number.
pub fn fonts(streams: &Streams) -> Vec<Rc<str>> {
    let data = streams.table(Table::Fonts);
    let mut at = 4;
    let mut fonts = Vec::new();
    for _ in 0..data.u16(0) {
        if at >= data.len() {
            break;
        }
        let length = usize::from(data.u8(at));
        let name = string(Data(data.part(at + 1, length)), 39, length);
        fonts.push(name.split('\0').next().unwrap_or_default().into());
        at += 1 + length;
    }
    fonts
}

pub fn styles(streams: &Streams, fonts: &[Rc<str>]) -> Styles {
    let data = streams.table(Table::Styles);
    let head = Data(data.part(2, usize::from(data.u16(0))));
    let mut styles = Styles::default();
    (styles.paragraph, styles.character) = (Some(style_name(0)), Some(style_name(10)));
    let font = |at: usize| fonts.get(usize::from(head.u16(at))).filter(|name| !name.is_empty()).map(|name| FontName::Name(name.clone()));
    let mut usual = RunLook {
        props: RunProps {
            font_latin: font(12),
            font_east_asian: font(14),
            font_high: font(16),
            font_complex: font(18).or(font(12)),
            size: Some(10.0),
            size_complex: Some(10.0),
            ..RunProps::default()
        },
        ..RunLook::default()
    };
    // Files of later versions say what text looks like without any style.
    if head.len() > 22 {
        let at = 22 + usize::from(head.u16(20)) * usize::from(head.u16(6));
        let length = usize::from(head.u16(at));
        run(&mut usual, head.part(at + 2, length), fonts);
        let at = at + 2 + length;
        let mut look = ParaLook::default();
        para(&mut look, head.part(at + 2, usize::from(head.u16(at))));
        styles.default_para = look.props;
        styles.default_tabs = look.tabs;
    }
    styles.default_run = usual.props;

    let base = usize::from(head.u16(2));
    let mut at = 2 + head.len();
    for number in 0..head.u16(0) {
        if at >= data.len() {
            break;
        }
        let length = usize::from(data.u16(at));
        let own = Data(data.part(at + 2, length));
        if !own.is_empty() {
            styles.all.insert(style_name(number), style(own, base, number, fonts));
        }
        at += 2 + length;
    }
    styles
}

fn style(data: Data, base: usize, number: u16, fonts: &[Rc<str>]) -> Style {
    let (kind, below) = (data.u16(2) & 0xF, data.u16(2) >> 4);
    let units = usize::from(data.u16(base));
    let name = string(data, base + 2, units.min(255));
    // The name ends with a zero, and everything after it starts at an even place.
    let mut at = base + 2 + 2 * units + 2;
    let mut next = || {
        at += at & 1;
        let part = data.part(at + 2, usize::from(data.u16(at)));
        at += 2 + part.len();
        part
    };
    let (mut look, mut own) = (ParaLook::default(), RunLook::default());
    if kind == 3 {
        next();
    }
    if kind == 1 || kind == 3 {
        para(&mut look, next().get(2..).unwrap_or_default());
    }
    if kind <= 3 && kind != 0 {
        run(&mut own, next(), fonts);
    }
    for code in own.opposite {
        if let Some(switch) = super::props::switch(&mut own.props, code) {
            *switch = Some(true);
        }
    }
    let own = PartProps { para: look.props, tabs: look.tabs, run: RunProps { style: None, ..own.props }, ..PartProps::default() };
    let based_on = (below != NO_STYLE && below != number).then(|| style_name(below));
    Style { name: name.into(), based_on, own, parts: Vec::new() }
}

pub fn lists(streams: &Streams, fonts: &[Rc<str>]) -> Lists {
    let mut lists = Lists::default();
    let table = streams.table(Table::ListDefinitions);
    let levels = streams.after(Table::ListDefinitions);
    let mut at = 0;
    for i in 0..usize::from(table.u16(0)).min(MOST_LISTS) {
        let one = Data(table.part(2 + 28 * i, 28));
        if one.len() < 28 {
            break;
        }
        let count = if one.u8(26) & 1 != 0 { 1 } else { LEVELS };
        let levels = (0..count).map(|_| level(levels, &mut at, fonts)).collect();
        lists.definitions.insert(one.u32(0), Definition { levels, ..Definition::default() });
    }

    let table = streams.table(Table::Lists);
    let count = (table.u32(0) as usize).min(MOST_LISTS).min(table.len() / 16);
    let mut at = 4 + 16 * count;
    for i in 0..count {
        let one = Data(table.part(4 + 16 * i, 16));
        let mut list = List { definition: one.u32(0), ..List::default() };
        at += 4;
        for _ in 0..one.u8(12).min(LEVELS as u8) {
            let (start, look) = (table.i32(at), table.u32(at + 4));
            at += 8;
            let number = (look & 0xF) as u8;
            if look & 0x10 != 0 && look & 0x20 == 0 {
                list.starts.push((number, i64::from(start)));
            }
            if look & 0x20 != 0 {
                let own = level(table, &mut at, fonts);
                if look & 0x10 != 0 {
                    list.starts.push((number, own.start));
                }
                list.levels.push((number, own));
            }
        }
        lists.lists.insert(i as u32 + 1, list);
    }
    lists
}

/// One level of a list, which starts at `at`.
fn level(data: Data, at: &mut usize, fonts: &[Rc<str>]) -> Level {
    let head = Data(data.part(*at, 28));
    let (run_length, para_length) = (usize::from(head.u8(24)), usize::from(head.u8(25)));
    let mut look = ParaLook::default();
    para(&mut look, data.part(*at + 28, para_length));
    let mut own = RunLook::default();
    run(&mut own, data.part(*at + 28 + para_length, run_length), fonts);
    *at += 28 + para_length + run_length;
    let units = usize::from(data.u16(*at));
    let text: String = string(data, *at + 2, units.min(1000))
        .chars()
        .flat_map(|c| match c as u32 {
            level @ 0..=8 => vec!['%', (b'1' + level as u8) as char],
            _ => vec![c],
        })
        .collect();
    *at += 2 + 2 * units;
    let flags = head.u8(5);
    Level {
        start: i64::from(head.i32(0)),
        format: format_of_code(u32::from(head.u8(4))),
        text: text.into(),
        align: [Align::Start, Align::Center, Align::End, Align::Start][usize::from(flags & 3)],
        suffix: [Suffix::Tab, Suffix::Space, Suffix::Nothing][usize::from(head.u8(15).min(2))],
        legal: flags & 4 != 0,
        restart: (flags & 8 != 0).then(|| head.u8(26)),
        picture: None,
        para: look.props,
        tabs: look.tabs,
        run: own.props,
        style: None,
    }
}

pub fn settings(streams: &Streams) -> Settings {
    let data = streams.table(Table::Settings);
    Settings {
        default_tab: match data.u16(10) {
            0 => 36.0,
            twips => f32::from(twips) / 20.0,
        },
        even_and_odd: data.u16(0) & 1 != 0,
        mirror_margins: data.u16(6) & 0x20 != 0,
        compatibility: 11,
        no_html_spacing: data.len() < 516 || data.u32(512) & 4 != 0,
        ..Settings::default()
    }
}

/// Where each section ends, and its shape.
pub fn sections(streams: &Streams, settings: &Settings) -> Vec<(usize, Section)> {
    let table = Plc::new(streams.table(Table::Sections), 12);
    let stories = Plc::new(streams.table(Table::Headers), 0);
    let mut sections: Vec<(usize, Section)> = Vec::new();
    for i in 0..table.len() {
        let place = table.item(i).u32(2) as usize;
        let list = if place == 0xFFFF_FFFF { &[][..] } else { streams.fib().part(place.saturating_add(2), usize::from(streams.fib().u16(place))) };
        let mut section = section(list, settings);
        let story = |number: usize| {
            let number = 6 + 6 * i + number;
            stories.range(number).filter(|(from, to)| from < to).map(|_| Rc::from(number.to_string()))
        };
        section.headers = Furniture { even: story(0), default: story(1), first: story(4) };
        section.footers = Furniture { even: story(2), default: story(3), first: story(5) };
        if let Some((_, before)) = sections.last() {
            section.headers.inherit(&before.headers);
            section.footers.inherit(&before.footers);
        }
        sections.push((table.at(i + 1), section));
    }
    if sections.is_empty() {
        sections.push((usize::MAX, section(&[], settings)));
    }
    sections
}

/// Places that links lead to, in the order of the text.
pub fn bookmarks(streams: &Streams) -> Vec<(usize, Rc<str>)> {
    let names = streams.table(Table::BookmarkNames);
    let starts = Plc::new(streams.table(Table::BookmarkStarts), 4);
    let mut at = 6;
    let mut found = Vec::new();
    for i in 0..usize::from(names.u16(2)).min(starts.len()) {
        let units = usize::from(names.u16(at));
        found.push((starts.at(i), string(names, at + 2, units).into()));
        at += 2 + 2 * units;
    }
    found.sort_by_key(|(at, _)| *at);
    found
}
