//! Reading one entity update: the list of field paths, then the value of each.

use super::EntityFault;
use super::state::{Item, PreparedEdits, State, Write, pack};
use crate::bits::BitReader;
use crate::decoder::{Decoder, Value};
use crate::field_path::{FieldPath, MAX_DEPTH, MAX_INDEX, read_field_paths};
use crate::serializers::{FieldKind, SerializerId, Serializers};

/// The buffers an update is read with, kept between updates so that reading does not allocate.
#[derive(Debug, Default)]
pub(super) struct Scratch {
    /// The paths of the update just read, which stay for the event that lists them.
    pub(super) paths: Vec<FieldPath>,
    items: Vec<Item>,
    /// The alternatives polymorphic pointers were set to earlier in the update: the state does
    /// not have them yet.
    alternatives: Vec<(u64, Option<u32>)>,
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
    let Scratch {
        paths,
        items,
        alternatives,
    } = scratch;
    paths.clear();
    items.clear();
    alternatives.clear();
    read_field_paths(reader, paths).map_err(EntityFault::Bits)?;
    items.reserve(paths.len());
    let mut previous: Option<(u64, FieldPath)> = None;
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
                let key = pack(pointer);
                match alternatives.iter().rev().find(|(set, _)| *set == key) {
                    Some(&(_, alternative)) => alternative,
                    None => match state.get_key(key) {
                        Some(Value::Pointer(alternative)) => *alternative,
                        _ => None,
                    },
                }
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
        let value = decoder.decode(reader).map_err(|fault| EntityFault::Value {
            number,
            path: *path,
            fault,
        })?;
        let write = match (field.kind(), value) {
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
                alternatives.push((key, alternative));
                Write::Alternative(alternative)
            }
            (_, value) => {
                debug_assert!(!matches!(
                    decoder,
                    Decoder::Pointer | Decoder::PolymorphicPointer { .. }
                ));
                Write::Value(value)
            }
        };
        items.push(Item {
            key,
            depth: path.depth(),
            write,
        });
    }
    state.prepare_apply(items).map_err(Into::into)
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
    edits.commit(state);
    Ok(())
}
