//! A flattened serializer message, and a class table made of it: no input panics, the layout the
//! message resolves to keeps its invariants, and every field the tree reaches resolves by its
//! path and by its dotted name. The first bytes pick the limits, so that the limit errors are
//! reached with small inputs.
#![no_main]

use dotadem::message::demo::ClassInfo;
use dotadem::message::net::FlattenedSerializer;
use dotadem::serializers::{Field, FieldKind, SerializerId, Serializers};
use dotadem::{Classes, FieldPath, Limits};
use libfuzzer_sys::fuzz_target;

/// How many fields of the tree a run walks.
const WALK_BUDGET: usize = 20_000;

fn walk(
    serializers: &Serializers,
    root: SerializerId,
    field: &Field,
    path: &mut Vec<u16>,
    budget: &mut usize,
) {
    if *budget == 0 || path.len() >= 7 {
        return;
    }
    *budget -= 1;
    let Ok(here) = FieldPath::new(path) else {
        return;
    };
    // Whatever the tree says is at a path is what the path resolves to. A polymorphic pointer is
    // taken to be set to its first alternative.
    let first = |_: &FieldPath| Some(0);
    let resolved = serializers
        .resolve(root, &here, first)
        .expect("a path of the tree resolves");
    assert!(std::ptr::eq(resolved, field));
    // The name of a field is always made, and a name that leads to a path leads to a path that
    // resolves. (It need not be this path: names of fields may repeat or contain dots.)
    let name = serializers
        .name_of(root, &here, first)
        .expect("the path of a field has a name");
    if let Ok(back) = serializers.path_of(root, &name, first) {
        assert!(serializers.resolve(root, &back, first).is_ok());
    }
    let mut descend = |index: u16, child: &Field, path: &mut Vec<u16>| {
        path.push(index);
        walk(serializers, root, child, path, budget);
        path.pop();
    };
    match field.kind() {
        FieldKind::Value(_) => {}
        FieldKind::Array { length, element } => {
            for index in 0..(*length).min(3) {
                descend(index, element, path);
            }
        }
        FieldKind::Vector { element } => descend(0, element, path),
        FieldKind::Struct(id) | FieldKind::Pointer(id) => {
            for (index, child) in serializers.fields(*id).enumerate().take(64) {
                descend(index as u16, child, path);
            }
        }
        FieldKind::PolymorphicPointer(types) => {
            assert!(!types.is_empty());
            for (index, child) in serializers.fields(types[0]).enumerate().take(64) {
                descend(index as u16, child, path);
            }
        }
        _ => {}
    }
}

fuzz_target!(|data: &[u8]| {
    let [
        symbols,
        serializers_limit,
        fields,
        listings,
        split,
        rest @ ..,
    ] = data
    else {
        return;
    };
    let limits = Limits {
        max_symbols: 1 + usize::from(*symbols) * 4,
        max_symbol_bytes: 8 + usize::from(*symbols),
        max_serializers: 1 + usize::from(*serializers_limit),
        max_serializer_fields: 1 + usize::from(*fields) * 4,
        max_field_listings: 1 + usize::from(*listings) * 16,
        max_polymorphic_types: 1 + usize::from(*serializers_limit % 8),
        max_classes: 1 + usize::from(*split) * 4,
        ..Limits::DEFAULT
    };
    // The data is the flattened serializer, then the class info behind it.
    let (message, classes) = rest.split_at(rest.len() * usize::from(*split) / 256);
    let Ok(message) = FlattenedSerializer::decode(message) else {
        return;
    };
    let Ok(serializers) = Serializers::with_limits(&message, &limits) else {
        return;
    };
    assert!(serializers.len() <= limits.max_serializers);
    let mut budget = WALK_BUDGET;
    for (id, serializer) in serializers.iter() {
        assert_eq!(
            serializers.find(serializer.name(), serializer.version()),
            Some(id)
        );
        assert_eq!(serializers.fields(id).len(), serializer.len());
        for (index, field) in serializers.fields(id).enumerate().take(64) {
            let mut path = vec![index as u16];
            walk(&serializers, id, field, &mut path, &mut budget);
        }
    }
    if let Ok(info) = ClassInfo::decode(classes) {
        if let Ok(table) = Classes::with_limits(&serializers, &info, 1 + i32::from(*split), &limits)
        {
            assert!(table.len() <= limits.max_classes);
            for class in table.iter() {
                assert_eq!(table.get(class.id()), Some(class));
                assert_eq!(
                    serializers.serializer(class.serializer()).name(),
                    class.name()
                );
            }
        }
    }
});
