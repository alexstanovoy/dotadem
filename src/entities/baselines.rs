//! Class and per-entity baseline caching, synchronized with [`StringTables`] generations.

use super::fields::read_update;
use super::scheduler::Body;
use super::state::{OverBudget, State};
use super::{BASELINE_TABLE, Entities, EntityError};
use crate::bits::BitReader;
use crate::string_tables::StringTables;

/// The parsed baseline of a class, keyed by table generation and entry revision.
#[derive(Debug)]
pub(super) struct ClassBaseline {
    generation: u64,
    revision: u64,
    class_id: u32,
    state: State,
}

impl Entities {
    /// Drops cached class baselines when `tables` was cleared since the last check.
    pub(super) fn invalidate_baselines(&mut self, tables: &StringTables) -> u64 {
        let generation = tables.generation();
        if self.baseline_generation != generation {
            self.class_baselines.clear();
            self.baseline_generation = generation;
        }
        generation
    }

    /// Publishes the class baselines read by a packet that staged successfully.
    pub(super) fn commit_class_baselines(&mut self) {
        for (entry, baseline) in self.staged_class_baselines.drain() {
            if self.class_baselines.len() <= entry {
                self.class_baselines.resize_with(entry + 1, || None);
            }
            self.class_baselines[entry] = Some(baseline);
        }
    }

    /// The values a new entity of class `class_id` in slot `index` starts from, using `alternate`
    /// (the entry in `instancebaseline`, already generation-checked) when set, or the kept
    /// per-entity baseline when `use_entity_baseline` is true.
    pub(super) fn baseline(
        &mut self,
        class_id: u32,
        index: u32,
        alternate: Option<usize>,
        use_entity_baseline: bool,
        body: &Body<'_>,
        tables: &StringTables,
    ) -> Result<State, EntityError> {
        let generation = self.invalidate_baselines(tables);
        let over = |over: OverBudget| EntityError::new(over.into());
        if use_entity_baseline
            && body.is_delta
            && alternate.is_none()
            && let Some((kept_class, kept)) = &self.entity_baselines[index as usize][body.baseline]
            && *kept_class == class_id
        {
            return kept.try_clone().map_err(over);
        }
        let table = tables.by_name(BASELINE_TABLE);
        let entry = alternate.or_else(|| {
            let mut digits = [0u8; 10];
            table?.index_of(decimal(class_id, &mut digits))
        });
        let Some(entry) = entry else {
            return Ok(State::new(&self.budget));
        };
        let Some((Some(raw), revision)) = table
            .and_then(|table| table.value_and_revision(entry))
            .filter(|(raw, _)| raw.is_some_and(|bytes| !bytes.is_empty()))
        else {
            if let Some(slot) = self.class_baselines.get_mut(entry) {
                *slot = None;
            }
            return Ok(State::new(&self.budget));
        };
        let cached = self
            .staged_class_baselines
            .get(&entry)
            .or_else(|| self.class_baselines.get(entry).and_then(Option::as_ref));
        if let Some(cached) = cached
            && cached.generation == generation
            && cached.revision == revision
            && cached.class_id == class_id
        {
            return cached.state.try_clone().map_err(over);
        }
        // Evict the obsolete interpretation before reserving budget for its replacement.
        // Only a successfully staged packet may publish the replacement.
        self.staged_class_baselines.remove(&entry);
        if let Some(slot) = self.class_baselines.get_mut(entry) {
            *slot = None;
        }
        let class = self
            .classes
            .get(class_id)
            .expect("the class was looked up by the caller");
        let mut state = State::new(&self.budget);
        read_update(
            &self.serializers,
            class.serializer(),
            &mut BitReader::new(raw),
            &mut state,
            &mut self.scratch,
            self.limits.max_entity_string_bytes,
        )
        .map_err(|fault| {
            let mut error = EntityError::new(fault);
            error.in_baseline = true;
            error
        })?;
        let result = state.try_clone().map_err(over)?;
        self.staged_class_baselines.insert(
            entry,
            ClassBaseline {
                generation,
                revision,
                class_id,
                state,
            },
        );
        Ok(result)
    }
}

/// The decimal digits of a number, in `buffer`.
fn decimal(mut number: u32, buffer: &mut [u8; 10]) -> &[u8] {
    let mut start = buffer.len();
    loop {
        start -= 1;
        buffer[start] = b'0' + (number % 10) as u8;
        number /= 10;
        if number == 0 {
            return &buffer[start..];
        }
    }
}
