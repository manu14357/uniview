//! Finds rows of a table by their number.

/// Numbers in the file have at most 21 bits, so a plain list is small enough
/// and much faster than a hash map.
pub struct Index(Vec<u32>);

const MOST: u32 = 1 << 21;

impl Index {
    /// Of two rows with the same number, the last one counts.
    pub fn new(ids: impl Iterator<Item = u32> + Clone) -> Self {
        let length = ids.clone().filter(|id| *id < MOST).max().map_or(0, |id| id as usize + 1);
        let mut places = vec![0; length];
        for (i, id) in ids.enumerate() {
            if let Some(place) = places.get_mut(id as usize) {
                *place = i as u32 + 1;
            }
        }
        Self(places)
    }

    pub fn find(&self, id: u32) -> Option<usize> {
        self.0.get(id as usize)?.checked_sub(1).map(|i| i as usize)
    }
}
