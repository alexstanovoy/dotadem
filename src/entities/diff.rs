//! Diffing recreated entity states to emit changed, added, and removed leaf field paths.

use super::state::{State, unpack};
use super::{Entities, Entity};
use crate::decoder::Value;
use crate::field_path::FieldPath;
use crate::serializers::FieldKind;

impl Entities {
    /// Returns the leaf paths of `new` that differ from `old`, were added, or were removed from
    /// `old`. Pointers and vector lengths are no values of their own: what they say is in the
    /// values below them.
    pub(super) fn diff_states(&self, class_id: u32, old: &State, new: &State) -> Vec<FieldPath> {
        let class = self
            .classes
            .get(class_id)
            .expect("an entity's class exists");
        let is_leaf = |state: &State, path: &FieldPath| {
            self.serializers
                .resolve(class.serializer(), path, |pointer| {
                    pointer_of_state(state, pointer)
                })
                .is_ok_and(|field| matches!(field.kind(), FieldKind::Value(_)))
        };
        let mut previous = old.iter_keys().peekable();
        let mut emitted = Vec::new();
        let old_leaf_path = |old_key| {
            let path = unpack(old_key);
            is_leaf(old, &path).then_some(path)
        };
        for (key, value) in new.iter_keys() {
            while let Some((old_key, _)) = previous.next_if(|&(old_key, _)| old_key < key) {
                emitted.extend(old_leaf_path(old_key));
            }
            let path = unpack(key);
            let new_leaf = is_leaf(new, &path);
            if let Some((_, old_value)) = previous.next_if(|&(old_key, _)| old_key == key) {
                let old_leaf = is_leaf(old, &path);
                if (old_leaf || new_leaf) && (old_leaf != new_leaf || !same_value(old_value, value))
                {
                    emitted.push(path);
                }
            } else if new_leaf {
                emitted.push(path);
            }
        }
        emitted.extend(previous.filter_map(|(old_key, _)| old_leaf_path(old_key)));
        emitted
    }
}

pub(super) fn pointer_of(entity: &Entity, pointer: &FieldPath) -> Option<u32> {
    pointer_of_state(&entity.state, pointer)
}

fn pointer_of_state(state: &State, pointer: &FieldPath) -> Option<u32> {
    match state.get(pointer) {
        Some(Value::Pointer(alternative)) => *alternative,
        _ => None,
    }
}

/// Whether two values are the same bit for bit (all NaNs are one value, as when comparing the
/// bits a float is stored in).
fn same_value(a: &Value, b: &Value) -> bool {
    fn bits(number: f32) -> u32 {
        if number.is_nan() {
            0x7fc0_0000
        } else {
            number.to_bits()
        }
    }
    fn all_bits(numbers: &[f32]) -> impl Iterator<Item = u32> + '_ {
        numbers.iter().map(|&number| bits(number))
    }
    match (a, b) {
        (Value::F32(a), Value::F32(b)) => bits(*a) == bits(*b),
        (Value::Vector2(a), Value::Vector2(b)) => all_bits(a).eq(all_bits(b)),
        (Value::Vector3(a), Value::Vector3(b)) => all_bits(a).eq(all_bits(b)),
        (Value::Vector4(a), Value::Vector4(b)) => all_bits(a).eq(all_bits(b)),
        (Value::Transform(a), Value::Transform(b)) => {
            all_bits(a.as_slice()).eq(all_bits(b.as_slice()))
        }
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recreation_treats_nan_payloads_as_equal_and_preserves_signed_zero() {
        let other_nan = f32::from_bits(0xffc0_0012);
        for (before, equal, changed) in [
            (Value::F32(f32::NAN), Value::F32(other_nan), Value::F32(1.0)),
            (Value::F32(0.0), Value::F32(0.0), Value::F32(-0.0)),
            (
                Value::Vector2([f32::NAN, 0.0]),
                Value::Vector2([other_nan, 0.0]),
                Value::Vector2([other_nan, -0.0]),
            ),
            (
                Value::Vector3([2.0, f32::NAN, 0.0]),
                Value::Vector3([2.0, other_nan, 0.0]),
                Value::Vector3([2.0, other_nan, -0.0]),
            ),
            (
                Value::Vector4([1.0, 2.0, f32::NAN, 0.0]),
                Value::Vector4([1.0, 2.0, other_nan, 0.0]),
                Value::Vector4([1.0, 2.0, other_nan, -0.0]),
            ),
            (
                Value::Transform(std::sync::Arc::new([1.0, 2.0, 3.0, 4.0, f32::NAN, 0.0])),
                Value::Transform(std::sync::Arc::new([1.0, 2.0, 3.0, 4.0, other_nan, 0.0])),
                Value::Transform(std::sync::Arc::new([1.0, 2.0, 3.0, 4.0, other_nan, -0.0])),
            ),
        ] {
            assert!(same_value(&before, &equal), "{before:?}, {equal:?}");
            assert!(!same_value(&before, &changed), "{before:?}, {changed:?}");
        }
    }
}
