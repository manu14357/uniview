//! Numbered and bulleted lists.

use crate::model::{Label, NumberFormat, Suffix};
use crate::numbers::format_number;
use crate::props::{Align, ParaProps, RunProps, TabStop};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub const LEVELS: usize = 9;

/// One level of a list.
#[derive(Clone, Debug, Default)]
pub struct Level {
    pub start: i64,
    pub format: NumberFormat,
    /// `%1` to `%9` stand for the numbers of the levels.
    pub text: Rc<str>,
    pub align: Align,
    pub suffix: Suffix,
    /// Numbers of all levels are written with digits.
    pub legal: bool,
    /// Starts again after this level (1 = the first); 0: never.
    pub restart: Option<u8>,
    pub picture: Option<Rc<str>>,
    pub para: ParaProps,
    pub tabs: Vec<TabStop>,
    pub run: RunProps,
    /// Paragraph style that stands for this level.
    pub style: Option<Rc<str>>,
}

/// What a list looks like. Several lists may share one and then count on together.
#[derive(Clone, Debug, Default)]
pub struct Definition {
    pub levels: Vec<Level>,
    /// The definition is the one of this list style.
    pub same_as: Option<Rc<str>>,
    /// It is the definition of this list style.
    pub defines: Option<Rc<str>>,
}

#[derive(Clone, Debug, Default)]
pub struct List {
    pub definition: u32,
    /// Levels that start with another number or look different in this list.
    pub starts: Vec<(u8, i64)>,
    pub levels: Vec<(u8, Level)>,
}

#[derive(Debug, Default)]
pub struct Lists {
    pub definitions: HashMap<u32, Definition>,
    pub lists: HashMap<u32, List>,
}

impl Lists {
    fn definition(&self, list: &List) -> Option<(u32, &Definition)> {
        let found = self.definitions.get(&list.definition)?;
        if let Some(style) = found.same_as.as_ref().filter(|_| found.levels.is_empty()) {
            let same = self.definitions.iter().find(|(_, d)| d.defines.as_ref() == Some(style));
            return same.map(|(id, d)| (*id, d));
        }
        Some((list.definition, found))
    }

    pub fn level(&self, number: u32, level: u8) -> Option<&Level> {
        let list = self.lists.get(&number)?;
        if let Some((_, own)) = list.levels.iter().find(|(l, _)| *l == level) {
            return Some(own);
        }
        self.definition(list)?.1.levels.get(usize::from(level))
    }

    /// The level that a paragraph style stands for, when the style does not say which.
    pub fn level_of_style(&self, number: u32, style: &str) -> Option<u8> {
        let list = self.lists.get(&number)?;
        let (_, definition) = self.definition(list)?;
        definition.levels.iter().position(|l| l.style.as_deref() == Some(style)).map(|i| i as u8)
    }
}

/// Counts the items of all lists, in the order of the text.
#[derive(Clone, Debug, Default)]
pub struct Counters {
    /// Last number of every level, by definition.
    counts: HashMap<u32, [Option<i64>; LEVELS]>,
    /// Lists whose own start numbers were used.
    started: HashSet<(u32, u8)>,
}

impl Counters {
    /// The label of the next item.
    pub fn next(&mut self, lists: &Lists, number: u32, level: u8) -> Option<Label> {
        let at = usize::from(level).min(LEVELS - 1);
        let list = lists.lists.get(&number)?;
        let (key, _) = lists.definition(list)?;
        let found = lists.level(number, level)?;
        let counts = self.counts.entry(key).or_default();
        let own_start = list.starts.iter().find(|(l, _)| *l == level).map(|(_, start)| *start);
        let start_of = |l: usize| {
            let own = list.starts.iter().find(|(own, _)| usize::from(*own) == l).map(|(_, start)| *start);
            own.or_else(|| lists.level(number, l as u8).map(|l| l.start)).unwrap_or(1)
        };
        let restarted = own_start.is_some() && self.started.insert((number, level));
        counts[at] = Some(match counts[at] {
            Some(count) if !restarted => count.saturating_add(1),
            _ => start_of(at),
        });
        for (l, count) in counts.iter_mut().enumerate().skip(at + 1) {
            // `lvlRestart` names the level that makes this one start again.
            let restart = lists.level(number, l as u8).and_then(|l| l.restart);
            if restart.is_none_or(|r| r != 0 && at < usize::from(r)) {
                *count = None;
            }
        }
        let mut text = String::new();
        let mut chars = found.text.chars().peekable();
        while let Some(c) = chars.next() {
            let digit = chars.peek().and_then(|d| d.to_digit(10)).filter(|d| c == '%' && *d > 0);
            let Some(digit) = digit else {
                text.push(c);
                continue;
            };
            chars.next();
            let l = digit as usize - 1;
            let value = match counts[l] {
                Some(value) => value,
                None if l < at => *counts[l].insert(start_of(l)),
                None => start_of(l),
            };
            let format = lists.level(number, l as u8).map_or(NumberFormat::Decimal, |l| l.format);
            let digits = found.legal && !matches!(format, NumberFormat::None | NumberFormat::Bullet);
            text.push_str(&format_number(value, if digits { NumberFormat::Decimal } else { format }));
        }
        if found.format == NumberFormat::None && !found.text.contains('%') && found.text.trim().is_empty() {
            text.clear();
        }
        let tab = found.tabs.iter().find(|tab| tab.kind != crate::props::TabKind::Clear).map(|tab| tab.position);
        Some(Label {
            text,
            props: found.run.clone(),
            picture: found.picture.clone(),
            align: found.align,
            suffix: found.suffix,
            tab,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline() -> Lists {
        let level = |start, format, text: &str| Level { start, format, text: text.into(), ..Level::default() };
        let levels = vec![
            level(1, NumberFormat::UpperRoman, "%1."),
            level(1, NumberFormat::Decimal, "%1.%2"),
            Level { legal: true, ..level(3, NumberFormat::LowerLetter, "%1.%2.%3)") },
        ];
        let mut lists = Lists::default();
        lists.definitions.insert(7, Definition { levels, ..Definition::default() });
        lists.lists.insert(1, List { definition: 7, ..List::default() });
        lists.lists.insert(2, List { definition: 7, starts: vec![(0, 10)], ..List::default() });
        lists
    }

    #[test]
    fn levels_count_and_start_again() {
        let (lists, mut counters) = (outline(), Counters::default());
        let mut next = |number, level| counters.next(&lists, number, level).unwrap().text;
        assert_eq!(next(1, 0), "I.");
        assert_eq!(next(1, 1), "I.1");
        assert_eq!(next(1, 1), "I.2");
        assert_eq!(next(1, 2), "1.2.3)");
        assert_eq!(next(1, 0), "II.");
        assert_eq!(next(1, 1), "II.1");
        // Another list of the same definition starts where it says, then counts on.
        assert_eq!(next(2, 0), "X.");
        assert_eq!(next(2, 0), "XI.");
        assert_eq!(next(1, 0), "XII.");
    }

    #[test]
    fn missing_levels_above_count_from_their_start() {
        let (lists, mut counters) = (outline(), Counters::default());
        assert_eq!(counters.next(&lists, 1, 1).unwrap().text, "I.1");
        assert_eq!(counters.next(&lists, 1, 0).unwrap().text, "II.");
        assert!(counters.next(&lists, 99, 0).is_none());
        assert!(counters.next(&lists, 1, 8).is_none());
    }

    #[test]
    fn a_list_may_borrow_the_definition_of_a_style() {
        let mut lists = outline();
        lists.definitions.get_mut(&7).unwrap().defines = Some("Outline".into());
        lists.definitions.insert(8, Definition { same_as: Some("Outline".into()), ..Definition::default() });
        lists.lists.insert(3, List { definition: 8, ..List::default() });
        assert_eq!(Counters::default().next(&lists, 3, 0).unwrap().text, "I.");
    }
}
