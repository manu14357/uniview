//! Finds names in the table, all processors at once. The best ones are kept while it looks, so that
//! the many that only fit somehow are never sorted.

use std::collections::BinaryHeap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use rayon::prelude::*;

use super::table::{Names, GONE};
use crate::item::{Item, FOLDER, LINK};
use crate::scan::{Query, Wanted};

/// So many names are looked at before asking whether the search was ended.
const PIECE: usize = 32_768;

// How well a name fits. The smaller, the better.
const WHOLE: u8 = 0;
/// All but the ending.
const STEM: u8 = 1;
const STARTS: u8 = 2;
/// Each word begins where one in the name does.
const WORDS: u8 = 3;
const CONTAINS: u8 = 4;

/// Letters that are in many names, the most frequent first. A search goes from one rare letter to the next.
const FREQUENT: &[u8] = b"etanirso.lcd_0m1p-2ubfhg34598767vky wxjzq";

/// A word in small letters, to look for without regard to large ones.
#[derive(Debug, Clone)]
struct Needle {
    text: Vec<u8>,
    /// Where its rarest letter is.
    rare: usize,
}

fn rarity(letter: u8) -> usize {
    FREQUENT.iter().position(|frequent| *frequent == letter).unwrap_or(FREQUENT.len())
}

impl Needle {
    fn new(text: &str) -> Self {
        let text = text.as_bytes().to_vec();
        let rare = (0..text.len()).max_by_key(|at| rarity(text[*at])).unwrap_or(0);
        Self { text, rare }
    }

    /// The first place from `from` on.
    fn find(&self, hay: &[u8], from: usize) -> Option<usize> {
        let small = *self.text.get(self.rare)?;
        let large = small.to_ascii_uppercase();
        let mut at = from + self.rare;
        loop {
            let next = at + memchr::memchr2(small, large, hay.get(at..)?)?;
            let start = next - self.rare;
            if hay.get(start..start + self.text.len())?.eq_ignore_ascii_case(&self.text) {
                return Some(start);
            }
            at = next + 1;
        }
    }

    fn begins(&self, name: &[u8]) -> bool {
        name.get(..self.text.len()).is_some_and(|start| start.eq_ignore_ascii_case(&self.text))
    }
}

/// Whether a word begins here, as in `old plan`, `old_plan`, `oldPlan` and `plan2`.
fn begins_word(name: &[u8], at: usize) -> bool {
    let Some(before) = at.checked_sub(1).map(|before| name[before]) else { return true };
    let here = name[at];
    // Beyond ASCII there are mostly letters.
    let is_sign = before.is_ascii() && !before.is_ascii_alphanumeric();
    is_sign || (before.is_ascii_lowercase() && here.is_ascii_uppercase()) || before.is_ascii_digit() != here.is_ascii_digit()
}

/// A query, made ready for millions of names.
pub struct Hunt<'a> {
    wanted: Wanted<'a>,
    /// It has nothing but words of ASCII: `wanted` need not look at the names.
    is_plain: bool,
    /// Only names with letters beyond ASCII can have all words.
    is_wide: bool,
    words: Vec<Needle>,
    /// All words with a space between them, for a name that is just that.
    phrase: Needle,
    /// Is in each name that fits. None if nothing of the kind is known.
    needle: Option<Needle>,
    /// Empty for all, or when they are not that simple.
    endings: Vec<String>,
    takes_files: bool,
    takes_folders: bool,
    /// The size or the time counts too, which the table does not have.
    pub has_conditions: bool,
}

impl<'a> Hunt<'a> {
    pub fn new(query: &'a Query) -> Self {
        let small = query.words.to_lowercase();
        let (shapes, words): (Vec<&str>, Vec<&str>) = small.split_whitespace().partition(|word| word.contains(['*', '?']));
        let endings: Vec<String> = query.extensions.iter().map(|ending| ending.trim_start_matches('.').to_lowercase()).collect();
        let ending = if let [only] = &endings[..] { format!(".{only}") } else { String::new() };
        let parts = words.iter().chain(&shapes).copied().chain([ending.as_str()]);
        let parts = parts.flat_map(|part| part.split(|letter: char| !letter.is_ascii() || letter == '*' || letter == '?')).filter(|part| !part.is_empty());
        let needle = parts.map(Needle::new).max_by_key(|needle| (needle.text.len(), rarity(needle.text[needle.rare])));
        let has_size = query.min_size.is_some() || query.max_size.is_some();
        let is_simple = endings.iter().all(|ending| ending.is_ascii() && !ending.contains('.'));
        Self {
            wanted: Wanted::new(query),
            is_plain: shapes.is_empty() && endings.is_empty() && small.is_ascii(),
            is_wide: !small.is_ascii(),
            phrase: Needle::new(&words.join(" ")),
            words: words.into_iter().map(Needle::new).collect(),
            needle,
            takes_files: !query.is_folders_only,
            takes_folders: endings.is_empty() && !has_size,
            has_conditions: has_size || query.since.is_some() || query.until.is_some(),
            endings: if is_simple { endings } else { Vec::new() },
        }
    }

    /// Whether the size and the time of a file are as they are wanted.
    pub fn has_rest(&self, item: &Item) -> bool {
        self.wanted.has_rest(item)
    }

    /// How well a name fits, or None if a word is not in it.
    fn class_of(&self, name: &[u8]) -> Option<u8> {
        if !self.words.is_empty() && self.phrase.begins(name) {
            match &name[self.phrase.text.len()..] {
                [] => return Some(WHOLE),
                [b'.', ending @ ..] if !ending.contains(&b'.') => return Some(STEM),
                _ => {}
            }
        }
        let mut class = if self.words.first().is_some_and(|word| word.begins(name)) { STARTS } else { WORDS };
        for word in &self.words {
            let mut at = word.find(name, 0)?;
            while class == WORDS && !begins_word(name, at) {
                match word.find(name, at + 1) {
                    Some(next) => at = next,
                    None => class = CONTAINS,
                }
            }
        }
        Some(class)
    }

    /// A quick no, before the whole comparing of a name.
    fn may_fit(&self, name: &[u8]) -> bool {
        if self.is_wide && name.is_ascii() {
            return false;
        }
        let Some(dot) = name.iter().rposition(|letter| *letter == b'.') else { return self.endings.is_empty() };
        let ending = &name[dot + 1..];
        // Creo puts the number of a version behind the ending.
        self.endings.is_empty() || ending.iter().all(u8::is_ascii_digit) || self.endings.iter().any(|wanted| wanted.as_bytes().eq_ignore_ascii_case(ending))
    }

    fn judge(&self, names: &Names, at: usize, best: &mut Best) {
        let flags = names.flags(at);
        let is_wanted = if flags & FOLDER != 0 { self.takes_folders } else { self.takes_files };
        if flags & GONE != 0 || !is_wanted {
            return;
        }
        let name = names.name_bytes(at);
        let class = if self.is_plain {
            let Some(class) = self.class_of(name) else { return };
            class
        } else {
            if !self.may_fit(name) || !self.wanted.has_name(names.name(at as u32)) {
                return;
            }
            self.class_of(name).unwrap_or(CONTAINS)
        };
        if names.is_root(at) {
            return;
        }
        best.found += 1;
        // Most are out by this alone.
        let rank = u64::from(class) << 57;
        if rank > best.limit() {
            return;
        }
        let (depth, is_hidden) = names.place(at);
        let length = name.len().min(0xffff) as u64;
        best.take(rank | u64::from(is_hidden) << 56 | u64::from(depth.min(0xff)) << 48 | length << 32 | at as u64);
    }

    /// Whether a name fits, for a search that does not ask how well. What a link leads to is not known yet.
    fn fits(&self, names: &Names, at: usize) -> bool {
        let flags = names.flags(at);
        let is_wanted = flags & (LINK | FOLDER) == LINK || if flags & FOLDER != 0 { self.takes_folders } else { self.takes_files };
        if flags & GONE != 0 || !is_wanted {
            return false;
        }
        let name = names.name_bytes(at);
        if self.is_plain { self.class_of(name).is_some() } else { self.may_fit(name) && self.wanted.has_name(names.name(at as u32)) }
    }

    /// All names that fit in some folders, in the order of the table.
    pub fn all(&self, names: &Names, is_inside: &(dyn Fn(usize) -> bool + Sync), is_stopped: &(dyn Fn() -> bool + Sync)) -> Vec<u32> {
        let look = |piece: usize| {
            let mut found = Vec::new();
            if !is_stopped() {
                self.look(names, piece * PIECE..((piece + 1) * PIECE).min(names.slots()), |at| {
                    if is_inside(at) && self.fits(names, at) {
                        found.push(at as u32);
                    }
                });
            }
            found
        };
        (0..names.slots().div_ceil(PIECE)).into_par_iter().flat_map_iter(look).collect()
    }

    /// Gives all names that can fit to `each`.
    fn look(&self, names: &Names, range: Range<usize>, mut each: impl FnMut(usize)) {
        let Some(needle) = &self.needle else { return range.for_each(each) };
        let text = &names.text()[..names.start(range.end)];
        let mut at = range.start;
        // All names are one text: what is in none of them costs next to nothing.
        while let Some(hit) = needle.find(text, names.start(at)) {
            while names.start(at + 1) <= hit {
                at += 1;
            }
            each(at);
            at += 1;
            if at >= range.end {
                break;
            }
        }
    }

    /// The `most` best names, the best first, and how many fit in all. An ended search has only some of them.
    /// First comes how well the name fits, then what is not hidden, then what has fewer folders above it.
    pub fn best(&self, names: &Names, most: usize, is_stopped: &(dyn Fn() -> bool + Sync)) -> (Vec<u32>, usize) {
        let limit = AtomicU64::new(u64::MAX);
        let pieces = names.slots().div_ceil(PIECE);
        let found: Vec<(Vec<u64>, usize)> = (0..pieces)
            .into_par_iter()
            .map(|piece| {
                let mut best = Best { most: most.max(1), limit: &limit, ranks: BinaryHeap::new(), found: 0 };
                if !is_stopped() {
                    self.look(names, piece * PIECE..((piece + 1) * PIECE).min(names.slots()), |at| self.judge(names, at, &mut best));
                }
                (best.ranks.into_vec(), best.found)
            })
            .collect();
        let count = found.iter().map(|(_, count)| count).sum();
        let mut ranks: Vec<u64> = found.into_iter().flat_map(|(ranks, _)| ranks).collect();
        ranks.sort_unstable();
        ranks.truncate(most);
        // The number of the name is the last part of its rank.
        (ranks.into_iter().map(|rank| rank as u32).collect(), count)
    }
}

/// The best names of a piece of the table.
struct Best<'a> {
    most: usize,
    /// Nothing behind this can be among the best any more: some other piece has enough that is better.
    limit: &'a AtomicU64,
    /// The worst one is on top.
    ranks: BinaryHeap<u64>,
    found: usize,
}

impl Best<'_> {
    fn limit(&self) -> u64 {
        self.limit.load(Ordering::Relaxed)
    }

    fn take(&mut self, rank: u64) {
        if rank > self.limit() {
            return;
        }
        self.ranks.push(rank);
        if self.ranks.len() > self.most {
            self.ranks.pop();
        }
        if self.ranks.len() == self.most {
            if let Some(worst) = self.ranks.peek() {
                self.limit.fetch_min(*worst, Ordering::Relaxed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::{items, root};
    use super::*;

    fn words(words: &str) -> Query {
        Query { words: words.into(), ..Query::default() }
    }

    fn table(names: &[&str]) -> Names {
        let mut table = Names::default();
        table.set_roots(&[root()]);
        table.fill(table.roots()[0], 1, &items(names));
        table
    }

    fn find(names: &Names, query: &Query) -> Vec<String> {
        let (found, count) = Hunt::new(query).best(names, 100, &|| false);
        assert_eq!(found.len(), count);
        found.into_iter().map(|at| names.name(at).to_string()).collect()
    }

    #[test]
    fn finds_a_word_without_regard_to_large_letters() {
        let needle = Needle::new("plan");
        assert_eq!(needle.find(b"the PLan of the plan", 0), Some(4));
        assert_eq!(needle.find(b"the PLan of the plan", 5), Some(16));
        assert_eq!(needle.find(b"pla", 0), None);
        assert_eq!(needle.find(b"xplan", 1), Some(1));
        assert_eq!(needle.find(b"", 3), None);
        assert_eq!(Needle::new("").find(b"abc", 0), None);
    }

    #[test]
    fn puts_the_best_first() {
        let names = table(&["my_plan.dwg", "aeroplane.txt", "Plan", "plan.old.pdf", "plan.pdf", "plants.txt", "oldPlan.txt", "other.txt"]);
        assert_eq!(find(&names, &words("plan")), ["Plan", "plan.pdf", "plants.txt", "plan.old.pdf", "my_plan.dwg", "oldPlan.txt", "aeroplane.txt"]);
        assert_eq!(find(&names, &words("PLAN old")), ["plan.old.pdf", "oldPlan.txt"]);
        assert!(find(&names, &words("plan nobody")).is_empty());
    }

    #[test]
    fn fewer_folders_and_places_that_are_not_hidden_come_first() {
        let mut names = Names::default();
        names.set_roots(&[root()]);
        let root = names.roots()[0];
        let [a, hidden] = names.fill(root, 1, &[("a".into(), FOLDER), (".data".into(), FOLDER | crate::item::HIDDEN)]).come[..] else { panic!() };
        let [b] = names.fill(a, 1, &items(&["b/", "x1.txt"])).come[..] else { panic!() };
        names.fill(b, 1, &items(&["x2.txt"]));
        names.fill(hidden, 1, &items(&["x3.txt"]));
        assert_eq!(find(&names, &words("x")), ["x1.txt", "x2.txt", "x3.txt"]);
    }

    #[test]
    fn understands_what_a_query_has() {
        let names = table(&["Gärten.PDF", "garten.txt", "bolt.prt.12", "bolt.prt", "parts/", "parts.stp", "ПЛАН.txt", "日本.stp"]);
        assert_eq!(find(&names, &words("GÄRTEN")), ["Gärten.PDF"]);
        assert_eq!(find(&names, &words("план")), ["ПЛАН.txt"]);
        assert_eq!(find(&names, &words("g?rten*")), ["garten.txt", "Gärten.PDF"]);
        assert_eq!(find(&names, &words("*.stp")), ["parts.stp", "日本.stp"]);
        let ending = |extensions: &[&str]| Query { extensions: extensions.iter().map(|ending| ending.to_string()).collect(), ..Query::default() };
        assert_eq!(find(&names, &ending(&["prt"])), ["bolt.prt", "bolt.prt.12"]);
        assert_eq!(find(&names, &ending(&["pdf", "stp"])).len(), 3);
        assert_eq!(find(&names, &Query { words: "parts".into(), is_folders_only: true, ..Query::default() }), ["parts"]);
        assert_eq!(find(&names, &Query { words: "parts".into(), min_size: Some(1.0), ..Query::default() }), ["parts.stp"]);
    }

    #[test]
    fn leaves_out_what_is_gone_and_counts_all() {
        let mut names = table(&["one.txt", "two.txt", "three.txt"]);
        let root = names.roots()[0];
        names.set(root, &[("two.txt".into(), None)]);
        assert_eq!(find(&names, &words("txt")), ["one.txt", "three.txt"]);
        let query = words("txt");
        let (best, count) = Hunt::new(&query).best(&names, 1, &|| false);
        assert_eq!((best.len(), count), (1, 2));
        assert_eq!(Hunt::new(&query).best(&names, 9, &|| true), (Vec::new(), 0));
    }

    #[test]
    fn is_quick_with_many_names() {
        let mut names = Names::default();
        names.set_roots(&[root()]);
        let root = names.roots()[0];
        let folders: Vec<(String, u8)> = (0..1_000).map(|i| (format!("folder {i}"), FOLDER)).collect();
        for (place, folder) in names.fill(root, 1, &folders).come.into_iter().enumerate() {
            let files: Vec<(String, u8)> = (0..300).map(|i| (format!("Drawing {place}-{i} of the machine.sldprt"), 0)).collect();
            names.fill(folder, 1, &files);
        }
        assert_eq!(names.len(), 301_001);
        assert!(names.bytes() < 30_000_000, "{}", names.bytes());
        for (text, wanted) in [("drawing 77-123", 10), ("a", 300_000), ("nobody has this", 0), ("machine 999-", 300)] {
            let query = words(text);
            let started = std::time::Instant::now();
            let (best, count) = Hunt::new(&query).best(&names, 200, &|| false);
            // Without the help of the compiler, and beside other tests.
            assert!(started.elapsed().as_millis() < 6_000, "{text}: {:?}", started.elapsed());
            assert_eq!((best.len(), count), (wanted.min(200), wanted), "{text}");
        }
    }
}
