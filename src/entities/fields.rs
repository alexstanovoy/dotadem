//! Reading one entity update: the list of field paths, then the value of each.

use super::EntityFault;
use super::state::{
    ENTRY_BASE_BYTES, Edits, Item, PreparedEdits, StagingReservation, State, Write, pack,
};
use crate::bits::BitReader;
use crate::decoder::{Decoder, MAX_BLOB_BYTES, Value};
use crate::error::Fault;
use crate::field_path::{FieldPath, MAX_DEPTH, MAX_INDEX, read_field_paths};
use crate::serializers::{FieldKind, SerializerId, Serializers};

/// Cap retained scratch buffer capacities so a single large update does not park megabytes.
const MAX_SCRATCH_ALTERNATIVES: usize = 64;

/// The buffers an update is read with, kept between updates so that reading does not allocate.
#[derive(Debug, Default)]
pub(super) struct Scratch {
    /// The paths of the update just read, which stay for the event that lists them.
    pub(super) paths: Vec<FieldPath>,
    /// The alternatives polymorphic pointers were set to earlier in the update: the state does
    /// not have them yet. Sorted strictly ascending by packed key.
    alternatives: Vec<(u64, Option<u32>)>,
    recycled_edits: Vec<Edits>,
}

impl Scratch {
    pub(super) fn recycle(&mut self, mut edits: Edits) {
        const MAX_RECYCLED_EDITS: usize = 512;
        const MAX_BUFFER_CAPACITY: usize = 32;
        if self.recycled_edits.len() < MAX_RECYCLED_EDITS
            && edits.retain_capacity(MAX_BUFFER_CAPACITY)
        {
            self.recycled_edits.push(edits);
        }
    }

    fn trim(&mut self) {
        self.alternatives.clear();
        if self.alternatives.capacity() > MAX_SCRATCH_ALTERNATIVES {
            self.alternatives = Vec::new();
        }
    }
}

/// The most elements a vector at `depth` (the number of components of its path) can have: the
/// range of the next level's index.
fn vector_limit(depth: usize) -> u32 {
    if depth < MAX_DEPTH {
        u32::from(MAX_INDEX[depth]) + 1
    } else {
        0
    }
}

/// Decodes an update of an entity of `root` and stages it against `state` without mutating `state`.
pub(super) fn stage_update(
    serializers: &Serializers,
    root: SerializerId,
    reader: &mut BitReader<'_>,
    state: &State,
    scratch: &mut Scratch,
    max_string_bytes: usize,
) -> Result<PreparedEdits, EntityFault> {
    scratch.paths.clear();
    scratch.alternatives.clear();
    read_field_paths(reader, &mut scratch.paths).map_err(EntityFault::Bits)?;
    let mut staged = StagingReservation::new(state.budget());
    let mut edits = scratch.recycled_edits.pop().unwrap_or_default();
    if let Err(error) = decode_items(
        serializers,
        root,
        reader,
        state,
        scratch,
        &mut edits,
        &mut staged,
        max_string_bytes,
    ) {
        scratch.trim();
        return Err(error);
    }
    let prepared = edits.prepare(state, staged).map_err(Into::into);
    scratch.trim();
    prepared
}

#[allow(clippy::too_many_arguments)]
fn decode_items(
    serializers: &Serializers,
    root: SerializerId,
    reader: &mut BitReader<'_>,
    state: &State,
    scratch: &mut Scratch,
    edits: &mut Edits,
    staged: &mut StagingReservation,
    max_string_bytes: usize,
) -> Result<(), EntityFault> {
    let Scratch {
        paths,
        alternatives,
        ..
    } = scratch;
    let mut previous: Option<(u64, FieldPath)> = None;
    let mut position = 0;
    for (number, path) in paths.iter().enumerate() {
        let key = pack(path);
        if let Some((previous_key, previous_path)) = previous
            && key <= previous_key
        {
            return Err(EntityFault::PathsNotAscending {
                number,
                path: *path,
                previous: previous_path,
            });
        }
        previous = Some((key, *path));
        let field = serializers
            .resolve(root, path, |pointer| {
                lookup_alternative(alternatives, state, pack(pointer))
            })
            .map_err(|error| EntityFault::Path {
                number,
                path: *path,
                error,
            })?;
        let Some(decoder) = field.decoder() else {
            return Err(EntityFault::StoresNothing {
                number,
                path: *path,
            });
        };
        let value =
            decode_bounded_value(&decoder, reader, number, *path, staged, max_string_bytes)?;
        let write = classify_write(field.kind(), value, number, path, key, alternatives)?;
        let item = Item {
            key,
            depth: path.depth(),
            write,
        };
        state.stage_item(item, &mut position, edits, staged)?;
    }
    Ok(())
}

fn lookup_alternative(alternatives: &[(u64, Option<u32>)], state: &State, key: u64) -> Option<u32> {
    if let Ok(pos) = alternatives.binary_search_by_key(&key, |&(set, _)| set) {
        return alternatives[pos].1;
    }
    match state.get_key(key) {
        Some(Value::Pointer(alternative)) => *alternative,
        _ => None,
    }
}

fn decode_bounded_value(
    decoder: &Decoder,
    reader: &mut BitReader<'_>,
    number: usize,
    path: FieldPath,
    staged: &StagingReservation,
    max_string_bytes: usize,
) -> Result<Value, EntityFault> {
    let remaining = staged.remaining_bytes().saturating_sub(ENTRY_BASE_BYTES);
    let string_cap = remaining.min(max_string_bytes);
    let blob_cap = remaining.min(MAX_BLOB_BYTES);
    decoder
        .decode_with_limits(reader, string_cap, blob_cap, true)
        .map_err(|fault| match fault {
            Fault::BlobTooLarge { limit, .. } if limit < MAX_BLOB_BYTES as u64 => {
                EntityFault::TooManyBytes {
                    limit: staged.limit_bytes(),
                }
            }
            Fault::StringTooLong { limit } if limit < max_string_bytes as u64 => {
                EntityFault::TooManyBytes {
                    limit: staged.limit_bytes(),
                }
            }
            other => EntityFault::Value {
                number,
                path,
                fault: other,
            },
        })
}

fn classify_write(
    kind: &FieldKind,
    value: Value,
    number: usize,
    path: &FieldPath,
    key: u64,
    alternatives: &mut Vec<(u64, Option<u32>)>,
) -> Result<Write, EntityFault> {
    Ok(match (kind, value) {
        (FieldKind::Vector { .. }, Value::U32(count)) => {
            let limit = vector_limit(path.depth());
            if count > limit {
                return Err(EntityFault::VectorLength {
                    number,
                    path: *path,
                    count,
                    limit,
                });
            }
            Write::VectorLength(count)
        }
        (FieldKind::Pointer(_), Value::Bool(set)) => Write::Pointer(set),
        (FieldKind::PolymorphicPointer(_), Value::Pointer(alternative)) => {
            debug_assert!(alternatives.last().is_none_or(|&(prev, _)| prev < key));
            alternatives.push((key, alternative));
            Write::Alternative(alternative)
        }
        (_, value) => {
            debug_assert!(!matches!(
                kind,
                FieldKind::Pointer(_)
                    | FieldKind::PolymorphicPointer(_)
                    | FieldKind::Value(Decoder::Pointer | Decoder::PolymorphicPointer { .. })
            ));
            Write::Value(value)
        }
    })
}

/// Reads an update of an entity of the class laid out by `root` and applies it to `state`: all
/// its paths first, then the value of each, as the game writes them. `state` is unchanged when
/// reading fails.
///
/// The paths of an update ascend strictly, as the game writes them; that keeps applying an
/// update a single pass over the state.
pub(super) fn read_update(
    serializers: &Serializers,
    root: SerializerId,
    reader: &mut BitReader<'_>,
    state: &mut State,
    scratch: &mut Scratch,
    max_string_bytes: usize,
) -> Result<(), EntityFault> {
    let edits = stage_update(serializers, root, reader, state, scratch, max_string_bytes)?;
    scratch.recycle(edits.commit(state));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::state::Budget;

    fn insert_buffer(entries: u16) -> Edits {
        let budget = Budget::new(usize::MAX, usize::MAX);
        let mut state = State::new(&budget);
        let mut edits = Edits::default();
        let mut staged = StagingReservation::new(&budget);
        let mut position = 0;
        for index in 0..entries {
            state
                .stage_item(
                    Item {
                        key: pack(&FieldPath::new(&[index]).unwrap()),
                        depth: 1,
                        write: Write::Value(Value::U32(u32::from(index))),
                    },
                    &mut position,
                    &mut edits,
                    &mut staged,
                )
                .unwrap();
        }
        edits.prepare(&state, staged).unwrap().commit(&mut state)
    }

    #[test]
    fn scratch_retains_small_edit_buffers_up_to_the_count_limit() {
        let mut scratch = Scratch::default();
        scratch.recycle(Edits::default());
        scratch.recycle(insert_buffer(33));
        assert!(scratch.recycled_edits.is_empty());

        for _ in 0..513 {
            scratch.recycle(insert_buffer(1));
        }
        assert_eq!(scratch.recycled_edits.len(), 512);
    }

    #[test]
    fn scratch_resets_alternatives_and_releases_only_large_buffers() {
        for capacity in [64, 65] {
            let mut scratch = Scratch {
                alternatives: Vec::with_capacity(capacity),
                ..Scratch::default()
            };
            scratch.alternatives.push((1, Some(2)));
            scratch.trim();
            assert!(scratch.alternatives.is_empty());
            assert_eq!(
                scratch.alternatives.capacity(),
                if capacity == 64 { 64 } else { 0 }
            );
        }
    }

    #[test]
    fn vector_capacity_follows_next_path_component_and_ends_at_maximum_depth() {
        assert_eq!(vector_limit(1), 4096);
        assert_eq!(vector_limit(2), 2048);
        assert_eq!(vector_limit(MAX_DEPTH - 1), 16);
        assert_eq!(vector_limit(MAX_DEPTH), 0);
    }

    #[test]
    fn value_limits_distinguish_declared_blob_cap_from_remaining_budget() {
        let path = FieldPath::new(&[3]).unwrap();
        let budget = Budget::new(1, ENTRY_BASE_BYTES + 3);
        let staged = StagingReservation::new(&budget);
        let decode = |bytes| {
            decode_bounded_value(
                &Decoder::Blob,
                &mut BitReader::new(bytes),
                2,
                path,
                &staged,
                10,
            )
        };
        assert!(matches!(
            decode(&[4]),
            Err(EntityFault::TooManyBytes { limit }) if limit == ENTRY_BASE_BYTES + 3
        ));
        assert!(matches!(
            decode(&[0x81, 0x80, 0x40]),
            Err(EntityFault::Value {
                number: 2,
                path: actual,
                fault: Fault::BlobTooLarge { size: 1_048_577, limit: 1_048_576 }
            }) if actual == path
        ));
    }

    #[test]
    fn value_limits_report_string_exhausting_remaining_state_bytes() {
        let path = FieldPath::new(&[3]).unwrap();
        let budget = Budget::new(1, ENTRY_BASE_BYTES + 3);
        let staged = StagingReservation::new(&budget);
        assert!(matches!(
            decode_bounded_value(
                &Decoder::String, &mut BitReader::new(b"abcd\0"), 2, path, &staged, 10
            ),
            Err(EntityFault::TooManyBytes { limit }) if limit == ENTRY_BASE_BYTES + 3
        ));
    }
}
