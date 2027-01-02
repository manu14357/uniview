//! Going on after a break: before any file moves, the two ends agree on what is there already.
//!
//! The one who receives says which files it has whole, each with its checksum, and how much of the one in the middle is on
//! its drive, with the checksum of that part. The one who sends looks at its files again and says which of them have
//! changed: those begin again. Then both know the same, and only the rest goes over.

use std::fs::File;
use std::io::Read;
use std::time::Instant;

use rayon::ThreadPool;

use super::bytes::Bytes;
use super::end::End;
use super::list::{Item, Kind, SMALL};
use super::put::{EVERY, STEP};
use super::secure::{leaves_of, Ears, Mouth, Sum, TICK};
use super::transfer::Transfer;

type Check = [u8; 32];

/// What is there already. All numbers are places in the list.
#[derive(Debug, Default, PartialEq)]
pub struct There {
    pub whole: Vec<(usize, Check)>,
    /// The file in the middle, and how many of its bytes.
    pub part: Option<(usize, u64, Check)>,
}

/// A file that is not the same any more as in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub at: usize,
    pub size: u64,
    pub modified: u64,
}

/// A file that is open behind the bytes that are on both sides.
pub struct Part {
    pub at: usize,
    pub file: File,
    pub sum: Sum,
    pub length: u64,
}

const EACH_WHOLE: usize = 4 + 32;
const EACH_CHANGE: usize = 4 + 8 + 8;

/// So long is what follows `count` things of this length. `None` if the list has not so many.
fn length_of(count: u32, items: &[Item], each: usize) -> Option<usize> {
    let count = count as usize;
    (count <= items.len()).then_some(count * each)
}

/// The next place in the list. It has to be a file behind the last one.
fn next_place(rest: &mut Bytes, items: &[Item], next: &mut usize) -> Option<usize> {
    let at = u32::from_le_bytes(rest.array()?) as usize;
    let is_file = items.get(at).is_some_and(|item| item.kind != Kind::Folder);
    (is_file && at >= *next).then(|| {
        *next = at + 1;
        at
    })
}

impl There {
    pub fn pack(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.whole.len() * EACH_WHOLE + 1 + 44);
        out.extend_from_slice(&(self.whole.len() as u32).to_le_bytes());
        for (at, sum) in &self.whole {
            out.extend_from_slice(&(*at as u32).to_le_bytes());
            out.extend_from_slice(sum);
        }
        out.push(u8::from(self.part.is_some()));
        if let Some((at, length, sum)) = &self.part {
            out.extend_from_slice(&(*at as u32).to_le_bytes());
            out.extend_from_slice(&length.to_le_bytes());
            out.extend_from_slice(sum);
        }
        out
    }

    fn unpack_whole(what: &[u8], items: &[Item]) -> Option<Vec<(usize, Check)>> {
        let (mut rest, mut next) = (Bytes(what), 0);
        (0..what.len() / EACH_WHOLE).map(|_| Some((next_place(&mut rest, items, &mut next)?, rest.array()?))).collect()
    }

    fn unpack_part(&self, what: &[u8], items: &[Item]) -> Option<(usize, u64, Check)> {
        let mut rest = Bytes(what);
        let (at, length) = (next_place(&mut rest, items, &mut 0)?, rest.u64()?);
        let size = items[at].size;
        let is_good = size > SMALL && length > 0 && length <= size && length % STEP as u64 == 0;
        let is_whole = self.whole.binary_search_by_key(&at, |(at, _)| *at).is_ok();
        (is_good && !is_whole).then_some((at, length, rest.array()?))
    }

    pub fn hear(ears: &mut Ears, items: &[Item], goes_on: &dyn Fn() -> bool) -> Result<There, End> {
        let mut count = [0; 4];
        ears.take_while(&mut count, goes_on)?;
        let length = length_of(u32::from_le_bytes(count), items, EACH_WHOLE).ok_or(End::Nonsense)?;
        let whole = Self::unpack_whole(&ears.take_long(length, goes_on)?, items).ok_or(End::Nonsense)?;
        let mut there = There { whole, part: None };
        let mut has_part = [0];
        ears.take(&mut has_part)?;
        if has_part == [1] {
            let mut part = [0; 44];
            ears.take(&mut part)?;
            there.part = Some(there.unpack_part(&part, items).ok_or(End::Nonsense)?);
        }
        if has_part[0] > 1 || !ears.is_empty() {
            return Err(End::Nonsense);
        }
        Ok(there)
    }
}

impl Change {
    pub fn pack(changes: &[Change]) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + changes.len() * EACH_CHANGE);
        out.extend_from_slice(&(changes.len() as u32).to_le_bytes());
        for Change { at, size, modified } in changes {
            out.extend_from_slice(&(*at as u32).to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&modified.to_le_bytes());
        }
        out
    }

    fn unpack(what: &[u8], items: &[Item]) -> Option<Vec<Change>> {
        let (mut rest, mut next) = (Bytes(what), 0);
        (0..what.len() / EACH_CHANGE)
            .map(|_| Some(Change { at: next_place(&mut rest, items, &mut next)?, size: rest.u64()?, modified: rest.u64()? }))
            .collect()
    }

    pub fn hear(ears: &mut Ears, items: &[Item], goes_on: &dyn Fn() -> bool) -> Result<Vec<Change>, End> {
        let mut count = [0; 4];
        ears.take_while(&mut count, goes_on)?;
        let length = length_of(u32::from_le_bytes(count), items, EACH_CHANGE).ok_or(End::Nonsense)?;
        let changes = Self::unpack(&ears.take_long(length, goes_on)?, items).ok_or(End::Nonsense)?;
        if ears.is_empty() {
            Ok(changes)
        } else {
            Err(End::Nonsense)
        }
    }

    /// Puts them into the list, and gives the bytes of all files then. `None` if no computer has so many.
    pub fn apply(changes: &[Change], items: &mut [Item]) -> Option<u64> {
        for Change { at, size, modified } in changes {
            let item = items.get_mut(*at)?;
            (item.size, item.modified) = (*size, *modified);
        }
        items.iter().try_fold(0u64, |sum, item| sum.checked_add(item.size))
    }
}

/// Said between two steps of something long: whether it still goes on, and to the other end that it does.
pub struct Beat<'a> {
    pub mouth: Mouth,
    pub transfer: &'a Transfer,
    /// When something was last said.
    said: Instant,
}

impl Beat<'_> {
    pub fn new(mouth: Mouth, transfer: &Transfer) -> Beat<'_> {
        Beat { mouth, transfer, said: Instant::now() }
    }

    pub fn goes_on(&mut self) -> Result<(), End> {
        if self.transfer.is_cancelled() {
            return Err(End::Cancelled);
        }
        if self.transfer.is_left() {
            return Err(End::Closed);
        }
        if self.said.elapsed() >= EVERY {
            self.said = Instant::now();
            // If that is not possible, whoever reads from the connection knows better why.
            let _ = self.mouth.say(TICK, &[]);
        }
        Ok(())
    }
}

/// The checksum of the first bytes of a file, that is open behind them afterwards: one to go on with, and one of this part.
/// `None` if they cannot be read.
pub fn sum_front(file: &mut File, length: u64, beat: &mut Beat, pool: &ThreadPool) -> Result<Option<(Sum, Check)>, End> {
    let (mut sum, mut front) = (Sum::new(), Sum::new());
    let mut buffer = vec![0; length.min(STEP as u64) as usize];
    let mut left = length;
    while left > 0 {
        beat.goes_on()?;
        let count = left.min(STEP as u64) as usize;
        if file.read_exact(&mut buffer[..count]).is_err() {
            return Ok(None);
        }
        let leaves = pool.install(|| leaves_of(&buffer[..count]));
        sum.add_leaves(&leaves);
        front.add_leaves(&leaves);
        left -= count as u64;
    }
    Ok(Some((sum, front.end())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: u64 = STEP as u64 * 3 + 5;

    fn items() -> Vec<Item> {
        let item = |path: &str, kind, size| Item { path: path.into(), kind, size, modified: 7 };
        vec![item("a", Kind::Folder, 0), item("a/b", Kind::File, 1), item("c", Kind::File, LARGE), item("d", Kind::Program, LARGE)]
    }

    #[test]
    fn says_what_is_there() {
        let items = items();
        let there = There { whole: vec![(1, [1; 32]), (3, [3; 32])], part: Some((2, STEP as u64, [2; 32])) };
        let packed = there.pack();
        assert_eq!(packed.len(), 4 + 2 * EACH_WHOLE + 1 + 44);
        let whole = &packed[4..4 + 2 * EACH_WHOLE];
        assert_eq!(There::unpack_whole(whole, &items).unwrap(), there.whole);
        let part = &packed[packed.len() - 44..];
        assert_eq!(there.unpack_part(part, &items), there.part);
        // Folders, places that are not there, and the same twice.
        for wrong in [[(0, [0; 32]), (1, [0; 32])], [(1, [0; 32]), (4, [0; 32])], [(1, [0; 32]), (1, [0; 32])], [(3, [0; 32]), (1, [0; 32])]] {
            let packed = There { whole: wrong.to_vec(), part: None }.pack();
            assert!(There::unpack_whole(&packed[4..4 + 2 * EACH_WHOLE], &items).is_none());
        }
        // Small, whole already, longer than it is, nothing, and not on a whole step.
        for wrong in [(1, STEP as u64), (3, STEP as u64), (2, STEP as u64 * 4), (2, 0), (2, 5)] {
            let packed = There { whole: Vec::new(), part: Some((wrong.0, wrong.1, [0; 32])) }.pack();
            assert!(there.unpack_part(&packed[5..], &items).is_none(), "{wrong:?}");
        }
        assert!(length_of(5, &items, 1).is_none() && length_of(4, &items, 2) == Some(8));
    }

    #[test]
    fn says_what_has_changed() {
        let mut items = items();
        let changes = vec![Change { at: 1, size: 9, modified: 8 }, Change { at: 3, size: 0, modified: 0 }];
        let packed = Change::pack(&changes);
        assert_eq!(Change::unpack(&packed[4..], &items).unwrap(), changes);
        assert_eq!(Change::apply(&changes, &mut items), Some(9 + LARGE));
        assert_eq!((items[1].size, items[1].modified, items[3].size), (9, 8, 0));
        assert_eq!(Change::apply(&[Change { at: 1, size: u64::MAX, modified: 0 }], &mut items), None);
        let folder = Change::pack(&[Change { at: 0, size: 1, modified: 1 }]);
        assert!(Change::unpack(&folder[4..], &items).is_none());
    }
}
