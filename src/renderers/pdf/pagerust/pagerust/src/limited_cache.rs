use rustc_hash::FxHashMap;
use std::hash::Hash;

/// What was made before, until it takes more than `limit` bytes. Then it
/// starts again from nothing, which needs no record of what was used last.
pub(crate) struct LimitedCache<K, V> {
    entries: FxHashMap<K, V>,
    bytes: usize,
    limit: usize,
}

impl<K: Eq + Hash, V: Clone> LimitedCache<K, V> {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            entries: FxHashMap::default(),
            bytes: 0,
            limit,
        }
    }

    pub(crate) fn get(&self, key: &K) -> Option<V> {
        self.entries.get(key).cloned()
    }

    /// Keep `value`, which takes about `bytes` of memory.
    pub(crate) fn insert(&mut self, key: K, value: V, bytes: usize) {
        if bytes > self.limit {
            return;
        }

        if self.bytes + bytes > self.limit {
            self.entries.clear();
            self.bytes = 0;
        }

        self.bytes += bytes;
        self.entries.insert(key, value);
    }
}

#[cfg(test)]
mod tests {
    use super::LimitedCache;

    #[test]
    fn starts_again_when_it_is_full() {
        let mut cache = LimitedCache::new(100);
        cache.insert(1, 'a', 60);
        cache.insert(2, 'b', 40);
        assert_eq!((cache.get(&1), cache.get(&2)), (Some('a'), Some('b')));

        cache.insert(3, 'c', 1);
        assert_eq!((cache.get(&1), cache.get(&3)), (None, Some('c')));

        cache.insert(4, 'd', 101);
        assert_eq!((cache.get(&3), cache.get(&4)), (Some('c'), None));
    }
}
