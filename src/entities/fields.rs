//! Reading one entity update: the list of field paths, then the value of each.

use super::EntityFault;
use super::state::{
    Edits, Item, PreparedEdits, StagingReservation, State, Write, pack, subtree_end, value_bytes,
};
use crate::bits::BitReader;
use crate::decoder::{Decoder, MAX_BLOB_BYTES, Value};
use crate::error::Fault;
use crate::field_path::{FieldPath, MAX_DEPTH, MAX_INDEX, read_field_paths};
use crate::serializers::{FieldKind, SerializerId, Serializers};

/// Cap retained scratch buffer capacities so a single large update does not park megabytes.
const MAX_SCRATCH_ITEMS: usize = 512;
const MAX_SCRATCH_ALTERNATIVES: usize = 64;

/// The buffers an update is read with, kept between updates so that reading does not allocate.
#[derive(Debug, Default)]
pub(super) struct Scratch {
    /// The paths of the update just read, which stay for the event that lists them.
    pub(super) paths: Vec<FieldPath>,
    items: Vec<Item>,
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
        self.items.clear();
        self.alternatives.clear();
        if self.items.capacity() > MAX_SCRATCH_ITEMS {
            self.items = Vec::new();
        }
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
) -> Result<PreparedEdits, EntityFault> {
    scratch.paths.clear();
    scratch.items.clear();
    scratch.alternatives.clear();
    read_field_paths(reader, &mut scratch.paths).map_err(EntityFault::Bits)?;
    let mut staged = StagingReservation::new(state.budget());
    if let Err(error) = decode_items(serializers, root, reader, state, scratch, &mut staged) {
        scratch.trim();
        return Err(error);
    }
    let edits = scratch.recycled_edits.pop().unwrap_or_default();
    let prepared = state
        .prepare_apply(&mut scratch.items, edits, staged)
        .map_err(Into::into);
    scratch.trim();
    prepared
}

fn decode_items(
    serializers: &Serializers,
    root: SerializerId,
    reader: &mut BitReader<'_>,
    state: &State,
    scratch: &mut Scratch,
    staged: &mut StagingReservation,
) -> Result<(), EntityFault> {
    let Scratch {
        paths,
        items,
        alternatives,
        ..
    } = scratch;
    items.reserve(paths.len().min(MAX_SCRATCH_ITEMS));
    let mut previous: Option<(u64, FieldPath)> = None;
    let mut dropped_until = 0u64;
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
        let value = decode_bounded_value(&decoder, reader, number, *path, staged)?;
        let write = classify_write(field.kind(), value, number, path, key, alternatives)?;
        staged.add(staged_write_bytes(state, key, &write, &mut dropped_until))?;
        items.push(Item {
            key,
            depth: path.depth(),
            write,
        });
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
) -> Result<Value, EntityFault> {
    let entry_base = std::mem::size_of::<u64>() + std::mem::size_of::<Value>();
    let blob_cap = staged
        .remaining_bytes()
        .saturating_sub(entry_base)
        .min(MAX_BLOB_BYTES);
    decoder
        .decode_with_limits(reader, blob_cap, false)
        .map_err(|fault| match fault {
            Fault::BlobTooLarge { limit, .. } if limit < MAX_BLOB_BYTES as u64 => {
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

fn staged_write_bytes(state: &State, key: u64, write: &Write, dropped_until: &mut u64) -> usize {
    match write {
        Write::Value(value) => value_bytes(value),
        Write::VectorLength(count) => {
            *dropped_until = (*dropped_until).max(subtree_end(key));
            if *count > 0 || state.get_key(key).is_some() {
                value_bytes(&Value::U32(*count))
            } else {
                0
            }
        }
        Write::Pointer(true) => {
            if key > *dropped_until && state.get_key(key).is_some() {
                0
            } else {
                value_bytes(&Value::Bool(true))
            }
        }
        Write::Pointer(false) | Write::Alternative(None) => {
            *dropped_until = (*dropped_until).max(subtree_end(key));
            0
        }
        Write::Alternative(Some(alternative)) => {
            let same = key > *dropped_until
                && state.get_key(key) == Some(&Value::Pointer(Some(*alternative)));
            if same {
                0
            } else {
                *dropped_until = (*dropped_until).max(subtree_end(key));
                value_bytes(&Value::Pointer(Some(*alternative)))
            }
        }
    }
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
) -> Result<(), EntityFault> {
    let edits = stage_update(serializers, root, reader, state, scratch)?;
    scratch.recycle(edits.commit(state));
    Ok(())
}
