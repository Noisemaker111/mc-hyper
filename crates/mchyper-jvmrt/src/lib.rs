//! Runtime data structures for MC Hyper's JVM-facing side, in pure Rust.
//! The headline type is [`IndexedVec`]: an insertion-ordered list with a
//! lazily built hash index, so the hot path (append during a tick batch)
//! stays allocation-light and lookups by value return every position —
//! duplicates included — in insertion order.

pub mod host_abi;

use std::collections::HashMap;
use std::hash::Hash;

/// A list that preserves insertion order and duplicates, with a lazily
/// built hash index from value to positions.
///
/// `push` appends; if the index is warm it is maintained incrementally
/// in O(1), otherwise it stays dirty and is rebuilt on the first lookup
/// after a batch of pushes. Iteration always sees strict insertion
/// order, whether or not the index has been built.
#[derive(Debug, Clone, Default)]
pub struct IndexedVec<T> {
    items: Vec<T>,
    index: HashMap<T, Vec<usize>>,
    dirty: bool,
}

impl<T> IndexedVec<T> {
    /// Creates an empty list. The index is built on first lookup.
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            index: HashMap::new(),
            dirty: true,
        }
    }

    /// Number of items, duplicates included.
    pub const fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the list is empty.
    pub const fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The item at a position, in insertion order.
    pub fn get(&self, index: usize) -> Option<&T> {
        self.items.get(index)
    }

    /// All items in insertion order.
    pub fn items(&self) -> &[T] {
        &self.items
    }

    /// Iterator over all items in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }
}

impl<T: Clone + Eq + Hash> IndexedVec<T> {
    /// Appends a value. When the index is warm the new position is
    /// indexed incrementally (O(1), so alternating `contains`/`push`
    /// visited-list loops stay O(1) per step instead of rebuilding the
    /// whole index after every push); when the index is stale it stays
    /// dirty and is rebuilt lazily on the next lookup.
    pub fn push(&mut self, value: T) {
        let position = self.items.len();
        self.items.push(value);
        if !self.dirty {
            self.index
                .entry(self.items[position].clone())
                .or_default()
                .push(position);
        }
    }

    /// Rebuilds the hash index if pushes happened since it was built.
    fn ensure_index(&mut self) {
        if !self.dirty {
            return;
        }
        self.index.clear();
        for (position, item) in self.items.iter().enumerate() {
            self.index.entry(item.clone()).or_default().push(position);
        }
        self.dirty = false;
    }

    /// Removes and returns the last item, or `None` when empty.
    pub fn pop(&mut self) -> Option<T> {
        let popped = self.items.pop();
        if popped.is_some() {
            self.dirty = true;
        }
        popped
    }

    /// Removes the item at `index`, preserving order of the rest.
    ///
    /// # Panics
    /// Panics if `index` is out of bounds (same as `Vec::remove`).
    pub fn remove(&mut self, index: usize) -> T {
        let removed = self.items.remove(index);
        self.dirty = true;
        removed
    }

    /// Removes the item at `index` by swapping in the last item.
    /// Order of the remaining items is not preserved.
    ///
    /// # Panics
    /// Panics if `index` is out of bounds (same as `Vec::swap_remove`).
    pub fn swap_remove(&mut self, index: usize) -> T {
        let removed = self.items.swap_remove(index);
        self.dirty = true;
        removed
    }

    /// Inserts `value` at `index`, shifting later items right.
    /// `index == len` appends.
    ///
    /// # Panics
    /// Panics if `index > len` (same as `Vec::insert`).
    pub fn insert(&mut self, index: usize, value: T) {
        self.items.insert(index, value);
        self.dirty = true;
    }

    /// Removes the first occurrence of `value` in insertion order,
    /// using the hash index when it is warm. Returns whether a
    /// matching item was present.
    pub fn remove_first(&mut self, value: &T) -> bool {
        match self.index_of(value) {
            Some(position) => {
                self.remove(position);
                true
            }
            None => false,
        }
    }

    /// First position holding `value`, in insertion order.
    pub fn index_of(&mut self, value: &T) -> Option<usize> {
        self.ensure_index();
        self.index.get(value).and_then(|positions| positions.first().copied())
    }

    /// Last position holding `value`, in insertion order.
    pub fn last_index_of(&mut self, value: &T) -> Option<usize> {
        self.ensure_index();
        self.index.get(value).and_then(|positions| positions.last().copied())
    }

    /// Removes every item.
    pub fn clear(&mut self) {
        self.items.clear();
        self.index.clear();
        self.dirty = true;
    }

    /// Every position holding `value`, in insertion order (duplicates
    /// included). Empty when the value was never pushed.
    pub fn positions_of(&mut self, value: &T) -> &[usize] {
        self.ensure_index();
        self.index.get(value).map_or(&[], Vec::as_slice)
    }

    /// How many times `value` was pushed.
    pub fn count_of(&mut self, value: &T) -> usize {
        self.positions_of(value).len()
    }

    /// Whether `value` was pushed at least once.
    pub fn contains(&mut self, value: &T) -> bool {
        !self.positions_of(value).is_empty()
    }

    /// Consumes the list, returning the items in insertion order.
    pub fn into_vec(self) -> Vec<T> {
        self.items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mchyper_core::BlockPos;
    use mchyper_world::SectionIdx;

    fn words() -> IndexedVec<&'static str> {
        let mut v = IndexedVec::new();
        for word in ["a", "b", "a", "c", "b", "a"] {
            v.push(word);
        }
        v
    }

    #[test]
    fn preserves_insertion_order_and_duplicates() {
        let v = words();
        assert_eq!(v.len(), 6);
        assert!(!v.is_empty());
        assert_eq!(v.items(), &["a", "b", "a", "c", "b", "a"]);
        assert_eq!(v.get(3), Some(&"c"));
        assert_eq!(v.get(6), None);
        let collected: Vec<&str> = v.iter().copied().collect();
        assert_eq!(collected, ["a", "b", "a", "c", "b", "a"]);
    }

    #[test]
    fn positions_of_returns_every_duplicate_in_order() {
        let mut v = words();
        assert_eq!(v.positions_of(&"a"), &[0, 2, 5]);
        assert_eq!(v.positions_of(&"b"), &[1, 4]);
        assert_eq!(v.positions_of(&"c"), &[3]);
        assert!(v.positions_of(&"missing").is_empty());
        assert_eq!(v.count_of(&"a"), 3);
        assert!(v.contains(&"b"));
        assert!(!v.contains(&"missing"));
    }

    #[test]
    fn index_is_rebuilt_lazily_after_later_pushes() {
        let mut v = words();
        assert_eq!(v.count_of(&"a"), 3); // builds the index
        v.push("a"); // warm index is maintained incrementally
        assert_eq!(v.positions_of(&"a"), &[0, 2, 5, 6]);
        assert_eq!(v.count_of(&"a"), 4);
    }

    #[test]
    fn empty_list_lookups_are_empty() {
        let mut v: IndexedVec<i32> = IndexedVec::new();
        assert!(v.is_empty());
        assert!(v.positions_of(&1).is_empty());
        assert_eq!(v.count_of(&1), 0);
        assert!(!v.contains(&1));
    }

    #[test]
    fn indexes_core_and_world_keys() {
        let mut blocks: IndexedVec<BlockPos> = IndexedVec::new();
        blocks.push(BlockPos::new(1, 64, 1));
        blocks.push(BlockPos::new(2, 64, 2));
        blocks.push(BlockPos::new(1, 64, 1));
        assert_eq!(blocks.positions_of(&BlockPos::new(1, 64, 1)), &[0, 2]);

        let mut sections: IndexedVec<SectionIdx> = IndexedVec::new();
        sections.push(SectionIdx::from_block_y(-1));
        sections.push(SectionIdx::from_block_y(64));
        sections.push(SectionIdx::from_block_y(-20));
        assert_eq!(sections.count_of(&SectionIdx::new(-1)), 1);
        assert!(sections.contains(&SectionIdx::new(-2)));
    }

    #[test]
    fn mutations_keep_index_consistent_across_duplicates() {
        let mut v = words();
        assert_eq!(v.index_of(&"a"), Some(0));
        assert_eq!(v.last_index_of(&"a"), Some(5));
        assert_eq!(v.remove(0), "a");
        assert_eq!(v.items(), &["b", "a", "c", "b", "a"]);
        assert_eq!(v.positions_of(&"a"), &[1, 4]);
        assert!(v.remove_first(&"a"));
        assert_eq!(v.items(), &["b", "c", "b", "a"]);
        assert_eq!(v.positions_of(&"a"), &[3]);
        assert!(!v.remove_first(&"missing"));
        v.insert(1, "a");
        assert_eq!(v.items(), &["b", "a", "c", "b", "a"]);
        assert_eq!(v.swap_remove(0), "b");
        assert_eq!(v.items(), &["a", "a", "c", "b"]);
        assert_eq!(v.pop(), Some("b"));
        assert_eq!(v.count_of(&"a"), 2);
        v.clear();
        assert!(v.is_empty());
        assert_eq!(v.pop(), None);
        assert!(!v.contains(&"a"));
    }

    #[test]
    fn into_vec_returns_insertion_order() {
        assert_eq!(words().into_vec(), ["a", "b", "a", "c", "b", "a"]);
    }
}
