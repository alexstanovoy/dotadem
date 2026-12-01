//! How the names of field types are split into base, generic arguments, pointer star and element
//! count.

use dotadem::field_type::{FieldType, MAX_DEPTH};

fn assert_parts(name: &str, base: &str, generic: Option<&str>, pointer: bool, count: Option<&str>) {
    let parsed = FieldType::parse(name).expect("the name parses");
    assert_eq!(parsed.base(), base, "{name}");
    assert_eq!(
        parsed.generic().map(ToString::to_string).as_deref(),
        generic,
        "{name}"
    );
    assert_eq!(parsed.is_pointer(), pointer, "{name}");
    assert_eq!(parsed.element_count(), count, "{name}");
}

#[test]
fn type_names_split_into_base_generic_pointer_and_count() {
    let cases = [
        ("float32", "float32", None, false, None),
        (
            "CHandle< CBaseEntity >",
            "CHandle",
            Some("CBaseEntity"),
            false,
            None,
        ),
        (
            "CNetworkUtlVectorBase< CHandle< CBaseEntity > >",
            "CNetworkUtlVectorBase",
            Some("CHandle< CBaseEntity >"),
            false,
            None,
        ),
        ("CDOTAGameRules*", "CDOTAGameRules", None, true, None),
        ("uint8[8]", "uint8", None, false, Some("8")),
        (
            "Vector[MAX_ITEM_STOCKS]",
            "Vector",
            None,
            false,
            Some("MAX_ITEM_STOCKS"),
        ),
        ("CFoo< Bar >*[4]", "CFoo", Some("Bar"), true, Some("4")),
        ("a[1]b", "a[1]b", None, false, None),
        ("a< b", "a< b", None, false, None),
        ("[3]", "", None, false, Some("3")),
        ("a[b]c]", "a", None, false, Some("b]c")),
        ("a[b][c]", "a", None, false, Some("b][c")),
    ];
    for (name, base, generic, pointer, count) in cases {
        assert_parts(name, base, generic, pointer, count);
    }
}

#[test]
fn generic_arguments_parse_recursively_with_their_own_pointer() {
    let parsed = FieldType::parse("CUtlVector< CHandle< CBaseEntity > >").unwrap();
    let generic = parsed.generic().unwrap();
    assert_eq!(generic.base(), "CHandle");
    assert_eq!(generic.generic().unwrap().base(), "CBaseEntity");

    let ptr_arg = FieldType::parse("CUtlVector< CFoo* >").unwrap();
    assert!(!ptr_arg.is_pointer());
    assert!(ptr_arg.generic().unwrap().is_pointer());
}

#[test]
fn names_display_as_written_and_element_type_drops_count() {
    for name in [
        "float32",
        "CHandle< CBaseEntity >",
        "CNetworkUtlVectorBase< CHandle< CBaseEntity > >",
        "CDOTAGameRules*",
        "uint8[8]",
        "CFoo< Bar >*[4]",
        "WeightedAbilitySuggestion_t[250]",
    ] {
        assert_eq!(FieldType::parse(name).unwrap().to_string(), name);
    }

    let element = FieldType::parse("Vector[3]")
        .unwrap()
        .element_type()
        .unwrap()
        .unwrap();
    assert_eq!(element.to_string(), "Vector");
    assert_eq!(element.element_count(), None);
    assert_eq!(FieldType::parse("Vector").unwrap().element_type(), Ok(None));
}

#[test]
fn line_breaks_and_excessive_nesting_are_rejected() {
    assert_eq!(
        FieldType::parse("a\nb").unwrap_err().to_string(),
        "type name \"a\\nb\" contains a line break"
    );

    let at_limit = "A< ".repeat(MAX_DEPTH) + "x" + &" >".repeat(MAX_DEPTH);
    assert!(FieldType::parse(&at_limit).is_ok());

    let too_deep = "A< ".repeat(MAX_DEPTH + 2) + "x" + &" >".repeat(MAX_DEPTH + 2);
    let mut inner = too_deep.as_str();
    for _ in 0..=MAX_DEPTH {
        inner = inner
            .strip_prefix("A< ")
            .unwrap()
            .strip_suffix(" >")
            .unwrap();
    }
    assert_eq!(
        FieldType::parse(&too_deep).unwrap_err().to_string(),
        format!("type name {inner:?} nests generic arguments deeper than 16 levels")
    );
}
