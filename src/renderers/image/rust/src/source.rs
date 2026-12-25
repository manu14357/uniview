//! Where the bytes of a file come from: from memory, or from someone who reads
//! them when they are needed, so that a file can be larger than the memory.

use std::borrow::Cow;
use std::cell::RefCell;

/// Gives so many bytes from a place on.
pub type Read = Box<dyn Fn(u64, usize) -> Vec<u8>>;

/// Stretches of the file that are kept: planes are read in turn, each in order.
const KEPT: usize = 6;
/// Each read costs time of its own, so it takes more than was asked for: as
/// much as this at first, and twice as much each time that what follows is asked for.
const LEAST: usize = 128 << 10;
const MOST: usize = 8 << 20;
/// No strip or tile that can be shown is larger.
const LARGEST: usize = 1 << 30;

pub enum Source {
    Memory(Vec<u8>),
    OnDemand(OnDemand),
}

pub struct OnDemand {
    size: u64,
    read: Read,
    /// The one used last is at the end.
    kept: RefCell<Vec<Stretch>>,
}

struct Stretch {
    start: u64,
    bytes: Vec<u8>,
}

impl From<Vec<u8>> for Source {
    fn from(data: Vec<u8>) -> Source {
        Source::Memory(data)
    }
}

impl Source {
    pub fn on_demand(size: u64, read: Read) -> Source {
        Source::OnDemand(OnDemand { size, read, kept: RefCell::default() })
    }

    pub fn len(&self) -> u64 {
        match self {
            Source::Memory(data) => data.len() as u64,
            Source::OnDemand(file) => file.size,
        }
    }

    /// Up to `size` bytes, as far as the file has them.
    pub fn bytes(&self, at: u64, size: usize) -> Cow<'_, [u8]> {
        let there = usize::try_from(self.len().saturating_sub(at)).unwrap_or(usize::MAX);
        let size = size.min(there);
        match self {
            Source::Memory(data) if size > 0 => Cow::Borrowed(&data[at as usize..][..size]),
            Source::OnDemand(file) if size > 0 => Cow::Owned(file.bytes(at, size.min(LARGEST))),
            _ => Cow::Borrowed(&[]),
        }
    }
}

impl OnDemand {
    fn bytes(&self, at: u64, size: usize) -> Vec<u8> {
        let mut kept = self.kept.borrow_mut();
        // In a stretch, or not far behind it: the pages of a scan follow each other.
        let within = |times: u64| kept.iter().rposition(|s| (s.start..=s.start + times * s.bytes.len() as u64).contains(&at));
        let near = within(1).or_else(|| within(2));
        let mut wanted = LEAST;
        if let Some(near) = near {
            let stretch = kept.remove(near);
            let from = (at - stretch.start) as usize;
            if let Some(found) = stretch.bytes.get(from..).and_then(|bytes| bytes.get(..size)) {
                let found = found.to_vec();
                kept.push(stretch);
                return found;
            }
            wanted = (stretch.bytes.len() * 2).clamp(LEAST, MOST);
        }
        if size >= wanted {
            return (self.read)(at, size);
        }
        let bytes = (self.read)(at, wanted.min(usize::try_from(self.size - at).unwrap_or(usize::MAX)));
        let found = bytes[..size.min(bytes.len())].to_vec();
        if kept.len() >= KEPT {
            kept.remove(0);
        }
        kept.push(Stretch { start: at, bytes });
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn reads_neighbours_together() {
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let reads = Rc::new(Cell::new(0));
        let (all, count) = (data.clone(), reads.clone());
        let read = move |at: u64, size: usize| {
            count.set(count.get() + 1);
            all[at as usize..][..size].to_vec()
        };
        let source = Source::on_demand(data.len() as u64, Box::new(read));
        // Two places that are read in turn, in small steps.
        for step in 0..14_000 {
            for start in [0, 1_500_000] {
                let at = start + step * 100;
                assert_eq!(source.bytes(at as u64, 100)[..], data[at..at + 100]);
            }
        }
        assert!(reads.get() <= 10, "{} reads", reads.get());
        // Small steps with something between them, as from page to page.
        reads.set(0);
        for at in (0..3_000_000).step_by(100_000) {
            assert_eq!(source.bytes(at, 10)[..], data[at as usize..][..10]);
        }
        assert!(reads.get() <= 6, "{} reads", reads.get());
        assert_eq!(source.bytes(2_999_990, 100).len(), 10);
        assert_eq!(source.bytes(3_000_000, 1).len(), 0);
        assert_eq!(source.bytes(u64::MAX, 1).len(), 0);
    }
}
