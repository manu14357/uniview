//! Single changes to the properties of text ("sprm"): a number that says what
//! changes, and the new value.

use uniview_drawing::data::Data;

#[derive(Clone, Copy, Debug)]
pub struct Sprm<'a> {
    pub code: u16,
    pub value: Data<'a>,
}

impl Sprm<'_> {
    pub fn is_on(&self) -> bool {
        self.value.u8(0) & 1 != 0
    }

    /// Twentieths of a point.
    pub fn points(&self) -> f32 {
        f32::from(self.value.i16(0)) / 20.0
    }
}

/// The changes in a list, one after the other.
pub fn sprms(list: &[u8]) -> impl Iterator<Item = Sprm<'_>> {
    let list = Data(list);
    let mut at = 0;
    std::iter::from_fn(move || {
        if at + 2 > list.len() {
            return None;
        }
        let code = list.u16(at);
        at += 2;
        // The upper three bits say how long the value is.
        let (skip, length) = match code >> 13 {
            0 | 1 => (0, 1),
            2 | 4 | 5 => (0, 2),
            3 => (0, 4),
            7 => (0, 3),
            _ => match (code, list.u8(at)) {
                (0xD608, _) => (2, usize::from(list.u16(at)).saturating_sub(1)),
                (0xC615, 255) => {
                    let removed = 4 * usize::from(list.u8(at + 1));
                    (1, 2 + removed + 3 * usize::from(list.u8(at + 2 + removed)))
                }
                (_, length) => (1, usize::from(length)),
            },
        };
        let value = Data(list.part(at + skip, length));
        at += skip + length;
        Some(Sprm { code, value })
    })
}

/// The change in a piece of the text that has only one, with one byte as value.
pub fn short(change: u16) -> Option<[u8; 3]> {
    let code: u16 = match change >> 1 & 0x7F {
        0x05 => 0x2403,
        0x07 => 0x2405,
        0x08 => 0x2406,
        0x09 => 0x2407,
        0x18 => 0x2416,
        0x19 => 0x2417,
        0x41 => 0x0800,
        0x42 => 0x0801,
        0x43 => 0x0802,
        0x4D => 0x2A0C,
        0x53 => 0x2A33,
        toggle @ 0x55..=0x5C => 0x0835 + (toggle - 0x55),
        0x5E => 0x2A3E,
        0x62 => 0x2A42,
        0x68 => 0x2A48,
        0x73 => 0x2A53,
        0x74 => 0x0854,
        _ => return None,
    };
    let [low, high] = code.to_le_bytes();
    Some([low, high, (change >> 8) as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_have_the_length_that_their_number_says() {
        let list = [
            0x35, 0x08, 1, // bold
            0x43, 0x4A, 24, 0, // size
            0x70, 0x68, 1, 2, 3, 0, // colour
            0x0D, 0xC6, 4, 0, 1, 0x40, 0x01, // tabs
            0x08, 0xD6, 4, 0, 9, 8, 7, // definition of a table
            0x43, 0x4A, 1, // cut off
        ];
        let found: Vec<(u16, usize)> = sprms(&list).map(|sprm| (sprm.code, sprm.value.len())).collect();
        assert_eq!(found, [(0x0835, 1), (0x4A43, 2), (0x6870, 4), (0xC60D, 4), (0xD608, 3), (0x4A43, 1)]);
    }

    #[test]
    fn short_changes_of_pieces() {
        assert_eq!(short(0x55 << 1 | 1 << 8), Some([0x35, 0x08, 1]));
        assert_eq!(short(0), None);
    }
}
