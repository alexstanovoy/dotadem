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

/// Fixed memory cost of one stored `(key, value)` entry before heap string/blob payloads.
pub(super) const ENTRY_BASE_BYTES: usize =
    std::mem::size_of::<u64>() + std::mem::size_of::<Value>();

/// Memory cost of one stored `(key, value)` entry, including heap payload bytes of strings,
/// binary blocks, and transforms so shared baselines cannot amplify memory beyond the budget.
pub(super) fn value_bytes(value: &Value) -> usize {
    let payload = match value {
        Value::String(bytes) | Value::Blob(bytes) => bytes.len(),
        Value::Transform(_) => std::mem::size_of::<[f32; 6]>(),
        _ => 0,
    };
    ENTRY_BASE_BYTES + payload
}

/// How many values and bytes all states of one `Entities` store: shared so that every state counts
/// itself in and out.
#[derive(Clone, Debug)]
pub(super) struct Budget {
    used_values: Arc<AtomicUsize>,
    limit_values: usize,
    used_bytes: Arc<AtomicUsize>,
    limit_bytes: usize,
}

impl Budget {
    pub(super) fn new(limit_values: usize, limit_bytes: usize) -> Self {
        Self {
            used_values: Arc::new(AtomicUsize::new(0)),
            limit_values,
            used_bytes: Arc::new(AtomicUsize::new(0)),
            limit_bytes,
        }
    }

    pub(super) fn reserve(&self, values: usize, bytes: usize) -> Result<(), OverBudget> {
        let cur_values = self.used_values.load(Ordering::Relaxed);
        let next_values = cur_values
            .checked_add(values)
            .filter(|&next| next <= self.limit_values)
            .ok_or(OverBudget::Values {
                limit: self.limit_values,
            })?;
        let cur_bytes = self.used_bytes.load(Ordering::Relaxed);
        let next_bytes = cur_bytes
            .checked_add(bytes)
            .filter(|&next| next <= self.limit_bytes)
            .ok_or(OverBudget::Bytes {
                limit: self.limit_bytes,
            })?;
        self.used_values.store(next_values, Ordering::Relaxed);
        self.used_bytes.store(next_bytes, Ordering::Relaxed);
        Ok(())
    }

    pub(super) fn remaining_bytes(&self) -> usize {
        self.limit_bytes
            .saturating_sub(self.used_bytes.load(Ordering::Relaxed))
    }

    fn release(&self, values: usize, bytes: usize) {
        let before_values = self.used_values.fetch_sub(values, Ordering::Relaxed);
        debug_assert!(
            before_values >= values,
            "released more values than were reserved"
        );
        let before_bytes = self.used_bytes.fetch_sub(bytes, Ordering::Relaxed);
        debug_assert!(
            before_bytes >= bytes,
            "released more bytes than were reserved"
        );
    }
}

/// RAII reservation of gross staged bytes while decoding an entity update.
pub(super) struct StagingReservation {
    budget: Budget,
    bytes: usize,
}

impl StagingReservation {
    pub(super) fn new(budget: &Budget) -> Self {
        Self {
            budget: budget.clone(),
            bytes: 0,
        }
    }

    pub(super) fn add(&mut self, bytes: usize) -> Result<(), OverBudget> {
        if bytes > 0 {
            self.budget.reserve(0, bytes)?;
            self.bytes += bytes;
        }
        Ok(())
    }

    pub(super) fn remaining_bytes(&self) -> usize {
        self.budget.remaining_bytes()
    }

    pub(super) fn limit_bytes(&self) -> usize {
        self.budget.limit_bytes
    }

    fn into_bytes(mut self) -> usize {
        std::mem::take(&mut self.bytes)
    }
}

impl Drop for StagingReservation {
    fn drop(&mut self) {
        if self.bytes > 0 {
            self.budget.release(0, self.bytes);
        }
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
#[derive(Debug)]
struct Insert {
    /// The position in the old list the value goes before.
    before: usize,
    key: u64,
    value: Value,
}

/// The values of an entity. Dropping a state gives its values and bytes back to the budget.
#[derive(Debug)]
pub(super) struct State {
    keys: Vec<u64>,
    values: Vec<Value>,
    bytes: usize,
    budget: Budget,
}

impl Drop for State {
    fn drop(&mut self) {
        self.budget.release(self.keys.len(), self.bytes);
    }
}

/// A state would hold more values or bytes than the budget allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OverBudget {
    Values { limit: usize },
    Bytes { limit: usize },
}

impl State {
    pub(super) fn new(budget: &Budget) -> Self {
        Self {
            keys: Vec::new(),
            values: Vec::new(),
            bytes: 0,
            budget: budget.clone(),
        }
    }

    /// A copy, which counts against the budget too.
    pub(super) fn try_clone(&self) -> Result<Self, OverBudget> {
        self.budget.reserve(self.keys.len(), self.bytes)?;
        Ok(Self {
            keys: self.keys.clone(),
            values: self.values.clone(),
            bytes: self.bytes,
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

    pub(super) fn budget(&self) -> &Budget {
        &self.budget
    }

    /// Stages one ascending `item` into `edits`, reserving its exact gross byte cost first.
    pub(super) fn stage_item(
        &self,
        item: Item,
        position: &mut usize,
        edits: &mut Edits,
        staged: &mut StagingReservation,
    ) -> Result<(), OverBudget> {
        *position += self.keys[*position..].partition_point(|&key| key < item.key);
        let pos = *position;
        let key = item.key;
        match item.write {
            Write::Value(value) => self.stage_put(pos, key, value, edits, staged)?,
            Write::VectorLength(count) => {
                if self.live_at(pos, key, edits) || count > 0 {
                    self.stage_put(pos, key, Value::U32(count), edits, staged)?;
                }
                self.drop_below(pos, key, item.depth, count, false, edits);
            }
            Write::Pointer(true) => {
                if !self.live_at(pos, key, edits) {
                    self.stage_put(pos, key, Value::Bool(true), edits, staged)?;
                }
            }
            Write::Pointer(false) | Write::Alternative(None) => {
                self.drop_below(pos, key, item.depth, 0, true, edits);
            }
            Write::Alternative(Some(alternative)) => {
                let value = Value::Pointer(Some(alternative));
                if !(self.live_at(pos, key, edits) && self.values[pos] == value) {
                    staged.add(value_bytes(&value))?;
                    self.drop_below(pos, key, item.depth, 0, false, edits);
                    self.put(pos, key, value, edits);
                }
            }
        }
        Ok(())
    }

    #[inline(always)]
    fn stage_put(
        &self,
        position: usize,
        key: u64,
        value: Value,
        edits: &mut Edits,
        staged: &mut StagingReservation,
    ) -> Result<(), OverBudget> {
        staged.add(value_bytes(&value))?;
        self.put(position, key, value, edits);
        Ok(())
    }

    /// Whether the value at `position` is stored under `key` and is not about to be dropped.
    fn live_at(&self, position: usize, key: u64, edits: &Edits) -> bool {
        self.keys.get(position) == Some(&key) && !edits.drops_position(position)
    }

    /// Stores `value` under `key`, whose place in the list is `position`.
    fn put(&self, position: usize, key: u64, value: Value, edits: &mut Edits) {
        if self.live_at(position, key, edits) {
            edits.updates.push((position, value));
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
}

/// The overwrites, inserts and drops of one update, in ascending order of position.
#[derive(Debug, Default)]
pub(super) struct Edits {
    updates: Vec<(usize, Value)>,
    inserts: Vec<Insert>,
    drops: Vec<Range<usize>>,
}

impl Edits {
    /// Retain only small buffers from earlier packets.
    pub(super) fn retain_capacity(&mut self, limit: usize) -> bool {
        if self.updates.capacity() > limit {
            self.updates = Vec::new();
        }
        if self.inserts.capacity() > limit {
            self.inserts = Vec::new();
        }
        if self.drops.capacity() > limit {
            self.drops = Vec::new();
        }
        self.updates.capacity() + self.inserts.capacity() + self.drops.capacity() > 0
    }

    /// Inserts `range` into `self.drops`, keeping all ranges sorted and strictly disjoint.
    fn drop(&mut self, mut range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let first = self
            .drops
            .partition_point(|existing| existing.end < range.start);
        let mut last = first;
        while last < self.drops.len() && self.drops[last].start <= range.end {
            range.start = range.start.min(self.drops[last].start);
            range.end = range.end.max(self.drops[last].end);
            last += 1;
        }
        self.drops.splice(first..last, [range]);
    }

    /// Whether `position` falls inside any dropped range.
    fn drops_position(&self, position: usize) -> bool {
        let index = self
            .drops
            .partition_point(|existing| existing.end <= position);
        self.drops
            .get(index)
            .is_some_and(|existing| existing.start <= position)
    }

    /// Reserves net value growth and transfers gross staged byte reservations into [`PreparedEdits`].
    pub(super) fn prepare(
        self,
        state: &State,
        staged: StagingReservation,
    ) -> Result<PreparedEdits, OverBudget> {
        let removed_values: usize = self.drops.iter().map(ExactSizeIterator::len).sum();
        let added_values = self.inserts.len();
        let mut removed_bytes: usize = self
            .drops
            .iter()
            .flat_map(|range| state.values[range.clone()].iter())
            .map(value_bytes)
            .sum();
        for &(position, _) in &self.updates {
            removed_bytes += value_bytes(&state.values[position]);
        }
        let reserved_values = added_values.saturating_sub(removed_values);
        if reserved_values > 0 {
            state.budget.reserve(reserved_values, 0)?;
        }
        let added_bytes = staged.into_bytes();
        debug_assert_eq!(
            added_bytes,
            self.inserts
                .iter()
                .map(|insert| value_bytes(&insert.value))
                .sum::<usize>()
                + self
                    .updates
                    .iter()
                    .map(|(_, value)| value_bytes(value))
                    .sum::<usize>()
        );
        let reservation = (reserved_values > 0 || added_bytes > 0)
            .then(|| (state.budget.clone(), reserved_values, added_bytes));
        Ok(PreparedEdits {
            edits: self,
            removed_values,
            added_values,
            removed_bytes,
            added_bytes,
            reservation,
        })
    }
}

/// Staged edits to a [`State`] whose net value growth and gross staged bytes are already reserved;
/// dropping without [`commit`](Self::commit) releases the reservation.
#[derive(Debug)]
pub(super) struct PreparedEdits {
    edits: Edits,
    removed_values: usize,
    added_values: usize,
    removed_bytes: usize,
    added_bytes: usize,
    reservation: Option<(Budget, usize, usize)>,
}

impl Drop for PreparedEdits {
    fn drop(&mut self) {
        if let Some((budget, values, bytes)) = &self.reservation {
            budget.release(*values, *bytes);
        }
    }
}

impl PreparedEdits {
    /// Applies the staged edits to `state` and returns the emptied buffers.
    pub(super) fn commit(mut self, state: &mut State) -> Edits {
        self.reservation = None;
        let release_values = self.removed_values.saturating_sub(self.added_values);
        if release_values > 0 || self.removed_bytes > 0 {
            state.budget.release(release_values, self.removed_bytes);
        }
        if self.edits.updates.is_empty()
            && self.edits.inserts.is_empty()
            && self.edits.drops.is_empty()
        {
            return std::mem::take(&mut self.edits);
        }
        state.bytes = state.bytes - self.removed_bytes + self.added_bytes;
        for (position, value) in self.edits.updates.drain(..) {
            state.values[position] = value;
        }
        if !self.edits.inserts.is_empty() || !self.edits.drops.is_empty() {
            self.rewrite(state);
        }
        debug_assert_eq!(
            state.bytes,
            state.values.iter().map(value_bytes).sum::<usize>()
        );
        std::mem::take(&mut self.edits)
    }

    fn rewrite(&mut self, state: &mut State) {
        let new_len = state.keys.len() - self.removed_values + self.added_values;
        let mut keys = Vec::with_capacity(new_len);
        let mut values = Vec::with_capacity(new_len);
        let mut inserts = self.edits.inserts.drain(..).peekable();
        let mut drops = self.edits.drops.iter().peekable();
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
        self.edits.drops.clear();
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

    #[test]
    fn budget_checked_add_rejects_overflow_at_usize_max() {
        let budget = Budget::new(usize::MAX, usize::MAX);
        budget.reserve(1, usize::MAX).unwrap();
        assert_eq!(
            budget.reserve(1, 1),
            Err(OverBudget::Bytes { limit: usize::MAX })
        );
        budget.release(1, usize::MAX);
    }

    fn prepare(state: &State, writes: &[(&[u16], Write)]) -> Result<PreparedEdits, OverBudget> {
        let mut edits = Edits::default();
        let mut staged = StagingReservation::new(state.budget());
        let mut position = 0;
        for (components, write) in writes {
            let path = path(components);
            state.stage_item(
                Item {
                    key: pack(&path),
                    depth: path.depth(),
                    write: write.clone(),
                },
                &mut position,
                &mut edits,
                &mut staged,
            )?;
        }
        edits.prepare(state, staged)
    }

    #[test]
    fn adjacent_subtree_removals_keep_boundary_values_and_allow_reinsertion() {
        let budget = Budget::new(8, usize::MAX);
        let mut state = State::new(&budget);
        let fixed = Write::Pointer(true);
        prepare(
            &state,
            &[
                (&[1], fixed.clone()),
                (&[1, 0], Write::Value(Value::U32(10))),
                (&[2], fixed),
                (&[2, 0], Write::Value(Value::U32(20))),
                (&[3], Write::Value(Value::U32(30))),
            ],
        )
        .unwrap()
        .commit(&mut state);

        prepare(
            &state,
            &[
                (&[0], Write::Value(Value::U32(4))),
                (&[1], Write::Pointer(false)),
                (&[2], Write::Pointer(false)),
                (&[2, 0], Write::Value(Value::U32(25))),
                (&[3], Write::Value(Value::U32(31))),
                (&[4], Write::Value(Value::U32(40))),
            ],
        )
        .unwrap()
        .commit(&mut state);
        assert_eq!(
            state
                .iter()
                .map(|(path, value)| (path, value.clone()))
                .collect::<Vec<_>>(),
            [
                (path(&[0]), Value::U32(4)),
                (path(&[2, 0]), Value::U32(25)),
                (path(&[3]), Value::U32(31)),
                (path(&[4]), Value::U32(40)),
            ]
        );
        assert_eq!(state.keys.capacity(), 4);
        assert_eq!(state.values.capacity(), 4);
    }

    #[test]
    fn dropping_prepared_edits_refunds_values_and_payload_bytes() {
        let payload: Arc<[u8]> = Arc::from(b"owner".as_slice());
        let cost = ENTRY_BASE_BYTES + payload.len();
        let budget = Budget::new(1, cost);
        let mut state = State::new(&budget);
        let writes = [(&[3u16][..], Write::Value(Value::String(payload)))];

        let edits = prepare(&state, &writes).unwrap();
        assert_eq!(budget.remaining_bytes(), 0);
        assert_eq!(budget.reserve(1, 0), Err(OverBudget::Values { limit: 1 }));
        assert_eq!(state.len(), 0);

        drop(edits);
        assert_eq!(budget.remaining_bytes(), cost);
        prepare(&state, &writes).unwrap().commit(&mut state);
        assert_eq!(
            state.get(&path(&[3])).and_then(Value::as_str),
            Some("owner")
        );
        assert_eq!(budget.remaining_bytes(), 0);

        drop(state);
        assert_eq!(budget.remaining_bytes(), cost);
        let _ = prepare(&State::new(&budget), &writes).unwrap();
    }

    #[test]
    fn vector_shrink_preserves_children_below_length_and_handles_maximum_index() {
        let budget = Budget::new(8, usize::MAX);
        let mut state = State::new(&budget);
        prepare(
            &state,
            &[
                (&[1], Write::VectorLength(4096)),
                (&[1, 0], Write::Value(Value::U32(1))),
                (&[1, 4095], Write::Value(Value::U32(4096))),
                (&[2], Write::Value(Value::U32(5))),
            ],
        )
        .unwrap()
        .commit(&mut state);
        assert_eq!(state.get(&path(&[1, 4095])), Some(&Value::U32(4096)));

        prepare(&state, &[(&[1], Write::VectorLength(4095))])
            .unwrap()
            .commit(&mut state);
        assert_eq!(state.get(&path(&[1, 4095])), None);
        assert_eq!(state.get(&path(&[1, 0])), Some(&Value::U32(1)));
        assert_eq!(state.get(&path(&[2])), Some(&Value::U32(5)));

        prepare(&state, &[(&[1], Write::VectorLength(0))])
            .unwrap()
            .commit(&mut state);
        assert_eq!(state.get(&path(&[1])), Some(&Value::U32(0)));
        assert_eq!(state.get(&path(&[1, 0])), None);
    }

    #[test]
    fn deepest_path_has_no_child_and_highest_valid_child_fits() {
        let deep = path(&[0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(child_key(pack(&deep), deep.depth(), 0), None);
        let parent = path(&[0, 0, 0, 0, 0, 0]);
        assert_eq!(
            child_key(pack(&parent), parent.depth(), 15).map(unpack),
            Some(path(&[0, 0, 0, 0, 0, 0, 15]))
        );
        assert_eq!(child_key(pack(&parent), parent.depth(), 16), None);
    }

    #[test]
    fn transform_charges_all_six_components_against_entity_bytes() {
        let cost = ENTRY_BASE_BYTES + 6 * std::mem::size_of::<f32>();
        let value = Value::Transform(Arc::new([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]));
        let budget = Budget::new(1, cost - 1);
        let writes = [(&[0u16][..], Write::Value(value))];
        assert_eq!(
            prepare(&State::new(&budget), &writes).unwrap_err(),
            OverBudget::Bytes { limit: cost - 1 }
        );
        assert_eq!(budget.remaining_bytes(), cost - 1);

        let budget = Budget::new(1, cost);
        let mut state = State::new(&budget);
        prepare(&state, &writes).unwrap().commit(&mut state);
        assert_eq!(budget.remaining_bytes(), 0);
        assert_eq!(
            state.get(&path(&[0])).and_then(Value::as_transform),
            Some([1.0, 2.0, 3.0, 4.0, 5.0, 6.0])
        );
    }

    #[test]
    fn recycling_releases_oversized_buffers_for_each_edit_kind() {
        let mut edits = Edits {
            updates: Vec::with_capacity(33),
            inserts: Vec::with_capacity(33),
            drops: Vec::with_capacity(33),
        };
        assert!(!edits.retain_capacity(32));
        assert_eq!(
            (
                edits.updates.capacity(),
                edits.inserts.capacity(),
                edits.drops.capacity()
            ),
            (0, 0, 0)
        );

        let mut edits = Edits {
            updates: Vec::with_capacity(32),
            inserts: Vec::with_capacity(32),
            drops: Vec::with_capacity(32),
        };
        assert!(edits.retain_capacity(32));
        assert_eq!(
            (
                edits.updates.capacity(),
                edits.inserts.capacity(),
                edits.drops.capacity()
            ),
            (32, 32, 32)
        );
    }

    #[test]
    fn rejecting_an_edit_refunds_the_prefix_and_leaves_unset_vectors_absent() {
        let budget = Budget::new(2, ENTRY_BASE_BYTES);
        let mut state = State::new(&budget);
        let writes = [
            (&[1u16][..], Write::Value(Value::U32(10))),
            (&[2u16][..], Write::Value(Value::U32(20))),
        ];
        assert_eq!(
            prepare(&state, &writes).unwrap_err(),
            OverBudget::Bytes {
                limit: ENTRY_BASE_BYTES
            }
        );
        assert_eq!(budget.remaining_bytes(), ENTRY_BASE_BYTES);
        assert_eq!(state.len(), 0);

        prepare(&state, &[(&[0], Write::VectorLength(0))])
            .unwrap()
            .commit(&mut state);
        assert_eq!(state.get(&path(&[0])), None);
        prepare(&state, &writes[..1]).unwrap().commit(&mut state);
        assert_eq!(state.get(&path(&[1])), Some(&Value::U32(10)));
    }

    #[test]
    fn recycled_edits_use_any_available_buffer() {
        let mut updates = Edits {
            updates: Vec::with_capacity(4),
            ..Edits::default()
        };
        let mut drops = Edits {
            drops: Vec::with_capacity(4),
            ..Edits::default()
        };
        assert!(updates.retain_capacity(32));
        assert!(drops.retain_capacity(32));
    }

    #[test]
    fn drop_ranges_are_sorted_and_merge_at_shared_boundaries() {
        let mut edits = Edits::default();
        edits.drop(1..3);
        edits.drop(5..7);
        edits.drop(8..9);
        assert_eq!(edits.drops, [1..3, 5..7, 8..9]);
        edits.drop(3..5);
        edits.drop(9..9);
        assert_eq!(edits.drops, [1..7, 8..9]);
        assert!(edits.drops_position(1));
        assert!(!edits.drops_position(7));
        assert!(edits.drops_position(8));
    }

    #[test]
    fn overwriting_at_value_limit_refunds_staged_or_replaced_bytes() {
        let budget = Budget::new(1, 2 * ENTRY_BASE_BYTES);
        let mut state = State::new(&budget);
        prepare(&state, &[(&[0], Write::Value(Value::U32(1)))])
            .unwrap()
            .commit(&mut state);
        let replacement = [(&[0u16][..], Write::Value(Value::U32(2)))];

        let pending = prepare(&state, &replacement).unwrap();
        assert_eq!(budget.remaining_bytes(), 0);
        drop(pending);
        assert_eq!(budget.remaining_bytes(), ENTRY_BASE_BYTES);
        assert_eq!(state.get(&path(&[0])), Some(&Value::U32(1)));

        prepare(&state, &replacement).unwrap().commit(&mut state);
        assert_eq!(budget.remaining_bytes(), ENTRY_BASE_BYTES);
        assert_eq!(state.get(&path(&[0])), Some(&Value::U32(2)));
    }
}
