//! The values of one entity: a sorted list of (field path, value), the paths packed into 63 bits.
//!
//! Why a sorted list: an entity update lists its paths in ascending order, so applying it is a
//! walk forward through the list, a state is copied from a baseline with one `memcpy` per list,
//! reading is a binary search over contiguous keys, and listing the properties is a plain walk.
//! Inserting and dropping values would shift the tail of the list once for each, which a hostile
//! update could turn into a quadratic cost: an update therefore collects its inserts and drops
//! and rewrites the list once, in a single pass.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::decoder::Value;
use crate::field_path::{FieldPath, MAX_DEPTH, MAX_INDEX};

/// The bits of each level of a packed path: its greatest index plus the one value that stands for
/// "no component here", so that a path sorts before the paths below it.
const LEVEL_BITS: [u32; MAX_DEPTH] = [11, 13, 12, 9, 8, 5, 5];

const _: () = {
    let mut level = 0;
    let mut total = 0;
    while level < MAX_DEPTH {
        // An index and the "absent" value fit the level's bits.
        assert!(MAX_INDEX[level] as u32 + 1 < 1 << LEVEL_BITS[level]);
        total += LEVEL_BITS[level];
        level += 1;
    }
    assert!(total <= 63);
};

/// The bit each level's component starts at.
const SHIFTS: [u32; MAX_DEPTH] = {
    let mut shifts = [0; MAX_DEPTH];
    let mut shift = 63;
    let mut level = 0;
    while level < MAX_DEPTH {
        shift -= LEVEL_BITS[level];
        shifts[level] = shift;
        level += 1;
    }
    shifts
};

/// The packed path: component + 1 at each level, 0 below the last component. The order of the
/// keys is the order of the paths.
pub(super) fn pack(path: &FieldPath) -> u64 {
    let mut key = 0u64;
    for (level, &component) in path.components().iter().enumerate() {
        key |= (u64::from(component) + 1) << SHIFTS[level];
    }
    key
}

/// The path of a key made by [`pack`].
pub(super) fn unpack(key: u64) -> FieldPath {
    let mut components = [0u16; MAX_DEPTH];
    let mut depth = 0;
    for level in 0..MAX_DEPTH {
        let encoded = (key >> SHIFTS[level]) & ((1 << LEVEL_BITS[level]) - 1);
        if encoded == 0 {
            break;
        }
        components[level] = (encoded - 1) as u16;
        depth += 1;
    }
    FieldPath::new(&components[..depth]).expect("a packed key holds a valid path")
}

/// The greatest key of the paths that start with the path of `key`: its descendants.
fn subtree_end(key: u64) -> u64 {
    let mut depth = 0;
    while depth < MAX_DEPTH && (key >> SHIFTS[depth]) & ((1 << LEVEL_BITS[depth]) - 1) != 0 {
        depth += 1;
    }
    match depth {
        0 => u64::MAX >> 1,
        MAX_DEPTH => key,
        _ => key | ((1u64 << SHIFTS[depth - 1]) - 1),
    }
}

/// The key of the child `index` of the path of `key`, which has `depth` components, or `None`
/// when no child has that index.
fn child_key(key: u64, depth: usize, index: u32) -> Option<u64> {
    if depth >= MAX_DEPTH || index > u32::from(MAX_INDEX[depth]) {
        return None;
    }
    Some(key | (u64::from(index) + 1) << SHIFTS[depth])
}

/// How many values all states of one `Entities` store: the sum of their lengths, shared so that
/// every state counts itself in and out.
#[derive(Clone, Debug)]
pub(super) struct Budget {
    used: Arc<AtomicUsize>,
    limit: usize,
}

impl Budget {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            used: Arc::new(AtomicUsize::new(0)),
            limit,
        }
    }

    pub(super) fn limit(&self) -> usize {
        self.limit
    }

    fn reserve(&self, count: usize) -> Result<(), ()> {
        let used = self.used.load(Ordering::Relaxed);
        if used.saturating_add(count) > self.limit {
            return Err(());
        }
        self.used.fetch_add(count, Ordering::Relaxed);
        Ok(())
    }

    fn release(&self, count: usize) {
        let before = self.used.fetch_sub(count, Ordering::Relaxed);
        debug_assert!(before >= count, "released more values than were reserved");
    }
}

/// What one decoded path of an update does to the state.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Write {
    /// Stores a value.
    Value(Value),
    /// Sets the length of a vector: the elements from it on are dropped.
    VectorLength(u32),
    /// Sets or clears a fixed pointer; clearing drops everything below it.
    Pointer(bool),
    /// Sets a polymorphic pointer to an alternative, or clears it; a change drops everything
    /// below it.
    Alternative(Option<u32>),
}

/// One decoded path of an update.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Item {
    pub(super) key: u64,
    /// How many components the path has.
    pub(super) depth: usize,
    pub(super) write: Write,
}

/// A change that has to wait for the single rewriting pass.
struct Insert {
    /// The position in the old list the value goes before.
    before: usize,
    key: u64,
    value: Value,
}

/// The values of an entity. Dropping a state gives its values back to the budget.
#[derive(Debug)]
pub(super) struct State {
    keys: Vec<u64>,
    values: Vec<Value>,
    budget: Budget,
}

impl Drop for State {
    fn drop(&mut self) {
        self.budget.release(self.keys.len());
    }
}

/// A state would hold more values than the budget allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OverBudget {
    pub(super) limit: usize,
}

impl State {
    pub(super) fn new(budget: &Budget) -> Self {
        Self {
            keys: Vec::new(),
            values: Vec::new(),
            budget: budget.clone(),
        }
    }

    /// A copy, which counts against the budget too.
    pub(super) fn try_clone(&self) -> Result<Self, OverBudget> {
        self.budget
            .reserve(self.keys.len())
            .map_err(|()| OverBudget {
                limit: self.budget.limit(),
            })?;
        Ok(Self {
            keys: self.keys.clone(),
            values: self.values.clone(),
            budget: self.budget.clone(),
        })
    }

    pub(super) fn len(&self) -> usize {
        self.keys.len()
    }

    pub(super) fn get(&self, path: &FieldPath) -> Option<&Value> {
        self.get_key(pack(path))
    }

    pub(super) fn get_key(&self, key: u64) -> Option<&Value> {
        let position = self.keys.binary_search(&key).ok()?;
        Some(&self.values[position])
    }

    /// Every stored path with its value, in ascending path order.
    pub(super) fn iter(&self) -> impl ExactSizeIterator<Item = (FieldPath, &Value)> {
        self.keys
            .iter()
            .zip(&self.values)
            .map(|(&key, value)| (unpack(key), value))
    }

    /// Every stored key with its value, in ascending order.
    pub(super) fn iter_keys(&self) -> impl ExactSizeIterator<Item = (u64, &Value)> {
        self.keys.iter().copied().zip(&self.values)
    }

    /// Applies the items of one update. Their keys must ascend strictly (the caller checks).
    ///
    /// # Errors
    ///
    /// When the state would hold more values than the budget allows; it is unchanged then.
    pub(super) fn apply(&mut self, items: &[Item]) -> Result<(), OverBudget> {
        debug_assert!(items.windows(2).all(|pair| pair[0].key < pair[1].key));
        let mut edits = Edits::default();
        let mut position = 0;
        for item in items {
            position += self.keys[position..].partition_point(|&key| key < item.key);
            self.edit(item, position, &mut edits);
        }
        edits.finish(self)
    }

    /// Whether the value at `position` is stored under `key` and is not about to be dropped.
    fn live_at(&self, position: usize, key: u64, edits: &Edits) -> bool {
        self.keys.get(position) == Some(&key) && !edits.drops_position(position)
    }

    /// Stores `value` under `key`, whose place in the list is `position`.
    fn put(&mut self, position: usize, key: u64, value: Value, edits: &mut Edits) {
        if self.live_at(position, key, edits) {
            self.values[position] = value;
        } else {
            edits.inserts.push(Insert {
                before: position,
                key,
                value,
            });
        }
    }

    /// Drops the values below the path of `key` (`depth` components) whose child index is at
    /// least `first_child`, and the value of the path itself when `with_node`.
    fn drop_below(
        &self,
        position: usize,
        key: u64,
        depth: usize,
        first_child: u32,
        with_node: bool,
        edits: &mut Edits,
    ) {
        let start = if with_node {
            Some(key)
        } else {
            child_key(key, depth, first_child)
        };
        let Some(start) = start else { return };
        let from = position + self.keys[position..].partition_point(|&other| other < start);
        let to = from + self.keys[from..].partition_point(|&other| other <= subtree_end(key));
        edits.drop(from..to);
    }

    fn edit(&mut self, item: &Item, position: usize, edits: &mut Edits) {
        let key = item.key;
        match &item.write {
            Write::Value(value) => self.put(position, key, value.clone(), edits),
            Write::VectorLength(count) => {
                let live = self.live_at(position, key, edits);
                if live || *count > 0 {
                    self.put(position, key, Value::U32(*count), edits);
                }
                self.drop_below(position, key, item.depth, *count, false, edits);
            }
            Write::Pointer(true) => {
                if !self.live_at(position, key, edits) {
                    self.put(position, key, Value::Bool(true), edits);
                }
            }
            Write::Pointer(false) | Write::Alternative(None) => {
                self.drop_below(position, key, item.depth, 0, true, edits);
            }
            Write::Alternative(Some(alternative)) => {
                let same = self.live_at(position, key, edits)
                    && self.values[position] == Value::Pointer(Some(*alternative));
                if !same {
                    self.drop_below(position, key, item.depth, 0, false, edits);
                    self.put(position, key, Value::Pointer(Some(*alternative)), edits);
                }
            }
        }
    }
}

/// The inserts and drops of one update, in ascending order of position.
#[derive(Default)]
struct Edits {
    inserts: Vec<Insert>,
    drops: Vec<Range<usize>>,
}

impl Edits {
    fn drop(&mut self, mut range: Range<usize>) {
        // Ranges are collected in ascending order; one that starts inside the last (a subtree
        // below an already dropped one) only adds what lies after it.
        if let Some(last) = self.drops.last_mut() {
            range.start = range.start.max(last.end);
            if range.start >= range.end {
                return;
            }
            if range.start == last.end {
                last.end = range.end;
                return;
            }
        } else if range.start >= range.end {
            return;
        }
        self.drops.push(range);
    }

    /// Whether the position is in a dropped range. Positions are asked in ascending order, and
    /// a later item never falls in an earlier range than the last: a range that ends before the
    /// subtree of the last drop starts holds only keys below the node that dropped the last.
    fn drops_position(&self, position: usize) -> bool {
        self.drops
            .last()
            .is_some_and(|last| last.contains(&position))
    }

    /// Rewrites the state once with every insert and drop, if there is any.
    fn finish(self, state: &mut State) -> Result<(), OverBudget> {
        if self.inserts.is_empty() && self.drops.is_empty() {
            return Ok(());
        }
        let dropped: usize = self.drops.iter().map(ExactSizeIterator::len).sum();
        let added = self.inserts.len();
        let over = || OverBudget {
            limit: state.budget.limit(),
        };
        if added > dropped {
            state.budget.reserve(added - dropped).map_err(|()| over())?;
        }
        let new_len = state.keys.len() - dropped + added;
        let mut keys = Vec::with_capacity(new_len);
        let mut values = Vec::with_capacity(new_len);
        let mut inserts = self.inserts.into_iter().peekable();
        let mut drops = self.drops.iter().peekable();
        let old = std::mem::take(&mut state.keys)
            .into_iter()
            .zip(std::mem::take(&mut state.values));
        for (position, (key, value)) in old.enumerate() {
            while let Some(insert) = inserts.next_if(|insert| insert.before <= position) {
                keys.push(insert.key);
                values.push(insert.value);
            }
            while drops.next_if(|range| range.end <= position).is_some() {}
            if drops.peek().is_some_and(|range| range.start <= position) {
                continue;
            }
            keys.push(key);
            values.push(value);
        }
        for insert in inserts {
            keys.push(insert.key);
            values.push(insert.value);
        }
        state.keys = keys;
        state.values = values;
        if dropped > added {
            state.budget.release(dropped - added);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(components: &[u16]) -> FieldPath {
        FieldPath::new(components).unwrap()
    }

    #[test]
    fn packed_keys_order_like_paths_and_unpack_to_them() {
        let paths = [
            path(&[0]),
            path(&[0, 0]),
            path(&[0, 4095, 2047, 255, 127, 15, 15]),
            path(&[1]),
            path(&[2046]),
            path(&[2046, 4095]),
        ];
        for pair in paths.windows(2) {
            assert!(pack(&pair[0]) < pack(&pair[1]), "{:?}", pair);
        }
        for path in paths {
            assert_eq!(unpack(pack(&path)), path);
        }
    }

    #[test]
    fn subtree_end_bounds_the_descendants_and_stops_before_the_next_sibling() {
        let key = pack(&path(&[3, 7]));
        let deepest = pack(&path(&[3, 7, 2047, 255, 127, 15, 15]));
        assert!(subtree_end(key) >= deepest);
        assert!(subtree_end(key) < pack(&path(&[3, 8])));
        assert_eq!(subtree_end(deepest), deepest);
    }
}
