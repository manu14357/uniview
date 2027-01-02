//! Gives equal corners of triangles one number, so that a vertex is stored
//! once and not with each of its triangles.

const FREE: u32 = u32::MAX;

/// What makes a corner the same as another one: for example its place and its
/// colour, or the numbers that a file has for these.
pub type Key = [u32; 4];

/// A table with open addressing and a cheap hash: it is asked for every corner.
pub struct Corners {
    slots: Vec<u32>,
    keys: Vec<Key>,
}

impl Corners {
    /// With room for about `count` different ones.
    pub fn new(count: usize) -> Self {
        Self { slots: vec![FREE; (count * 2).next_power_of_two().max(64)], keys: Vec::with_capacity(count) }
    }

    /// The number of a corner, and whether it is new. They count up from 0.
    pub fn number(&mut self, key: Key) -> (u32, bool) {
        let slot = self.slot(&key);
        if self.slots[slot] != FREE {
            return (self.slots[slot], false);
        }
        let number = self.keys.len() as u32;
        self.slots[slot] = number;
        self.keys.push(key);
        if self.keys.len() * 2 > self.slots.len() {
            self.grow();
        }
        (number, true)
    }

    /// The slot with this key, or the free one where it belongs.
    fn slot(&self, key: &Key) -> usize {
        let mask = self.slots.len() - 1;
        let mut hash = 0_u64;
        for part in key {
            hash = (hash ^ u64::from(*part)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            hash ^= hash >> 32;
        }
        let mut slot = hash as usize & mask;
        while self.slots[slot] != FREE && self.keys[self.slots[slot] as usize] != *key {
            slot = (slot + 1) & mask;
        }
        slot
    }

    fn grow(&mut self) {
        self.slots = vec![FREE; self.slots.len() * 2];
        for number in 0..self.keys.len() {
            let slot = self.slot(&self.keys[number]);
            self.slots[slot] = number as u32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Corners;

    #[test]
    fn counts_equal_corners_once() {
        let mut corners = Corners::new(0);
        for round in 0..2 {
            for i in 0..10_000 {
                assert_eq!(corners.number([i, i / 7, 0, i % 3]), (i, round == 0));
            }
        }
    }
}
