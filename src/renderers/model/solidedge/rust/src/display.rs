//! How an assembly shows its parts, from `IOT/Default` and
//! `Preview/Structure/IOT`.

use uniview_model::Placement;

use crate::bytes::{matrix_at, u32_at};

/// Assemblies inside assemblies go deeper than this only in a broken file.
const MAX_DEPTH: usize = 64;
/// The flag of a part with a matrix.
const HAS_PLACEMENT: u32 = 0x400;

/// How one part is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// The part, by its number in the assembly it belongs to.
    pub part: u32,
    pub is_hidden: bool,
    /// Where an adjustable subassembly has the part here, when that is not
    /// where its own file has it.
    pub placement: Option<Placement>,
    /// Whether the file it comes from has moved it, and not this assembly.
    moved_by_file: bool,
    /// The parts of a subassembly.
    pub parts: Vec<State>,
}

impl State {
    fn new(part: u32, flags: u32) -> Self {
        const IS_ADJUSTABLE: u32 = 0x800;
        Self {
            part,
            is_hidden: flags & 2 != 0,
            placement: None,
            moved_by_file: flags & (IS_ADJUSTABLE | HAS_PLACEMENT) == IS_ADJUSTABLE,
            parts: Vec::new(),
        }
    }

    /// Whether a subassembly looks other than its own file says, and all of
    /// that is known here.
    pub fn is_adjusted(&self) -> bool {
        self.differs() && !self.needs_its_file()
    }

    fn differs(&self) -> bool {
        self.parts.iter().any(|part| part.is_hidden || part.placement.is_some() || part.differs())
    }

    /// Whether only its own file says where the parts of its subassemblies are.
    fn needs_its_file(&self) -> bool {
        let mut subassemblies = self.parts.iter().filter(|part| !part.parts.is_empty());
        subassemblies.any(|assembly| {
            assembly.moved_by_file || assembly.parts.iter().any(|part| part.moved_by_file) || assembly.needs_its_file()
        })
    }
}

pub struct States {
    pub parts: Vec<State>,
    /// Whether the list was understood up to its end.
    pub is_whole: bool,
}

impl States {
    pub fn read(stream: &[u8]) -> Self {
        let mut reader = Reader { stream, at: 0 };
        let mut parts = Vec::new();
        let end = reader.list(&mut parts);
        Self { parts, is_whole: end.is_some() && reader.at == stream.len() }
    }
}

struct Reader<'a> {
    stream: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn number(&mut self) -> Option<u32> {
        let number = u32_at(self.stream, self.at)?;
        self.at += 4;
        Some(number)
    }

    /// Passes by a list of `size` bytes an item.
    fn skip_list(&mut self, size: usize) -> Option<()> {
        let count = self.number()? as usize;
        self.at = self.at.checked_add(count.checked_mul(size)?)?;
        (self.at <= self.stream.len()).then_some(())
    }

    fn list(&mut self, parts: &mut Vec<State>) -> Option<()> {
        const HAS_DEFAULTS: u32 = 0x1000_0000;
        let version = self.number()?;
        let flags = self.number()?;
        self.number()?;
        if version == 1 {
            for _ in 0..self.number()? {
                let flags = self.number()?;
                parts.push(State::new(self.number()?, flags));
            }
            return Some(());
        }
        self.number()?;
        if flags & HAS_DEFAULTS != 0 {
            self.skip_list(12)?;
        }
        for _ in 0..self.number()? {
            parts.push(self.entry(0)?);
        }
        Some(())
    }

    /// One part. What follows its number depends on two words of flags; a
    /// subassembly ends with the entries of its own parts.
    fn entry(&mut self, depth: usize) -> Option<State> {
        const HAS_STYLE: u32 = 0x1;
        const HAS_LEVEL: u32 = 0x4800;
        const HAS_POSITIONS: u32 = 0x8000;
        const HAS_DEFAULTS: u32 = 0x1000_0000;
        const IS_ASSEMBLY: u32 = 0x8000_0000;
        const HAS_SETTINGS: u32 = 0x1_0000;
        const HAS_FILE: u32 = 0x40_0000;

        let (flags, more, part) = (self.number()?, self.number()?, self.number()?);
        let mut state = State::new(part, flags);
        if flags & HAS_STYLE != 0 {
            self.number()?;
        }
        if more & HAS_FILE != 0 {
            self.number()?;
        }
        if flags & HAS_DEFAULTS != 0 {
            self.skip_list(12)?;
        }
        if flags & HAS_POSITIONS != 0 {
            self.skip_list(8 + 128)?;
        }
        if flags & HAS_PLACEMENT != 0 {
            state.placement = matrix_at(self.stream, self.at);
            self.at += 128;
        }
        if flags & HAS_LEVEL != 0 {
            self.number()?;
        }
        if more & HAS_SETTINGS != 0 {
            self.skip_list(8)?;
        }
        if flags & IS_ASSEMBLY != 0 {
            if depth == MAX_DEPTH {
                return None;
            }
            for _ in 0..self.number()? {
                state.parts.push(self.entry(depth + 1)?);
            }
        }
        Some(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    fn matrix(shift: f64) -> Vec<u8> {
        let rows = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [shift, 0., 0., 1.]];
        rows.as_flattened().iter().flat_map(|n: &f64| n.to_le_bytes()).collect()
    }

    /// One of each kind: shown, hidden, with a style and settings, and a
    /// subassembly with a moved part.
    fn all_kinds() -> Vec<u8> {
        let mut bytes = stream(&[2, 0x9000_0000, 0, 0, 1, 7, 7, 7, 4]);
        bytes.extend(stream(&[0x4000_0000, 0, 11]));
        bytes.extend(stream(&[0x4000_0002, 0, 12]));
        bytes.extend(stream(&[0x4000_0001, 0x41_0000, 13, 0x8000_0027, 3, 2, 1, 0, 2, 0]));
        bytes.extend(stream(&[0x9000_4000, 0x1_0000, 14, 1, 7, 7, 7, 1, 1, 5, 0, 2]));
        bytes.extend(stream(&[0x4000_0c00, 0, 11]));
        bytes.extend(matrix(0.25));
        bytes.extend(stream(&[4, 0x4000_0800, 0, 12, 4]));
        bytes
    }

    #[test]
    fn reads_every_kind_of_part() {
        let states = States::read(&all_kinds());
        assert!(states.is_whole);
        let found: Vec<_> = states.parts.iter().map(|s| (s.part, s.is_hidden, s.is_adjusted())).collect();
        assert_eq!(found, [(11, false, false), (12, true, false), (13, false, false), (14, false, true)]);
        let inner = &states.parts[3].parts;
        assert_eq!(inner[0].placement.map(|p| p[0]), Some([1.0, 0.0, 0.0, 250.0]));
        assert_eq!((inner[1].part, inner[1].placement), (12, None));
    }

    #[test]
    fn what_a_subassembly_moves_itself_is_left_to_its_file() {
        let adjusted = |flags: u32, inner: u32| {
            let words = [2, 0x8000_0000, 0, 0, 1, 0x8000_0000, 0, 1, 2, 0x4000_0002, 0, 2];
            let nested = [0x8000_0000 | flags, 0, 3].into_iter().chain((flags != 0).then_some(1));
            let nested = nested.chain([1, 0x4000_0000 | inner, 0, 4]).chain((inner != 0).then_some(1));
            let states = States::read(&stream(&words.into_iter().chain(nested).collect::<Vec<_>>()));
            assert!(states.is_whole);
            states.parts[0].is_adjusted()
        };
        assert!(adjusted(0, 0));
        assert!(!adjusted(0x800, 0));
        assert!(!adjusted(0, 0x800));
    }

    #[test]
    fn reads_the_first_version() {
        let states = States::read(&stream(&[1, 0x8000_0000, 0, 2, 0x4000_0000, 5, 0x4000_0002, 6]));
        assert!(states.is_whole);
        assert_eq!(states.parts.iter().map(|s| (s.part, s.is_hidden)).collect::<Vec<_>>(), [(5, false), (6, true)]);
    }

    #[test]
    fn a_cut_list_is_not_whole() {
        let bytes = all_kinds();
        for end in 0..bytes.len() {
            assert!(!States::read(&bytes[..end]).is_whole, "{end}");
        }
        // Counts that nothing follows.
        assert!(!States::read(&stream(&[2, 0x9000_0000, 0, 0, u32::MAX])).is_whole);
        assert!(!States::read(&stream(&[2, 0x8000_0000, 0, 0, u32::MAX, 0x4000_0000, 0, 1])).is_whole);
        let deep: Vec<u32> = [2, 0x8000_0000, 0, 0].into_iter().chain([1, 0x8000_0000, 0, 1].repeat(1000)).collect();
        assert!(!States::read(&stream(&deep)).is_whole);
    }
}
