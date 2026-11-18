//! How the names of field types are split into base, generic arguments, pointer star and element
//! count.

use dotadem::field_type::{FieldType, MAX_DEPTH};

/// base, generic arguments, pointer, count
type Parts = (
    &'static str,
    Option<&'static str>,
    bool,
    Option<&'static str>,
);

fn parts(name: &str) -> (String, Option<String>, bool, Option<String>) {
    let parsed = FieldType::parse(name).expect("the name parses");
    (
        parsed.base().to_owned(),
        parsed.generic().map(ToString::to_string),
        parsed.is_pointer(),
        parsed.element_count().map(str::to_owned),
    )
}

fn owned(parts: Parts) -> (String, Option<String>, bool, Option<String>) {
    (
        parts.0.to_owned(),
        parts.1.map(str::to_owned),
        parts.2,
        parts.3.map(str::to_owned),
    )
}

#[test]
fn a_plain_name_is_all_base() {
    assert_eq!(parts("float32"), owned(("float32", None, false, None)));
}

#[test]
fn generic_arguments_sit_between_angle_brackets_with_spaces() {
    assert_eq!(
        parts("CHandle< CBaseEntity >"),
        owned(("CHandle", Some("CBaseEntity"), false, None))
    );
}

#[test]
fn generic_arguments_take_everything_up_to_the_last_closing_bracket() {
    assert_eq!(
        parts("CNetworkUtlVectorBase< CHandle< CBaseEntity > >"),
        owned((
            "CNetworkUtlVectorBase",
            Some("CHandle< CBaseEntity >"),
            false,
            None
        ))
    );
}

#[test]
fn the_arguments_parse_as_a_type_themselves() {
    let parsed = FieldType::parse("CUtlVector< CHandle< CBaseEntity > >").unwrap();
    let generic = parsed.generic().unwrap();
    assert_eq!(generic.base(), "CHandle");
    assert_eq!(generic.generic().unwrap().base(), "CBaseEntity");
}

#[test]
fn a_star_marks_a_pointer() {
    assert_eq!(
        parts("CDOTAGameRules*"),
        owned(("CDOTAGameRules", None, true, None))
    );
}

#[test]
fn a_count_in_brackets_is_the_text_between_them() {
    assert_eq!(parts("uint8[8]"), owned(("uint8", None, false, Some("8"))));
    assert_eq!(
        parts("Vector[MAX_ITEM_STOCKS]"),
        owned(("Vector", None, false, Some("MAX_ITEM_STOCKS")))
    );
}

#[test]
fn all_parts_together() {
    assert_eq!(
        parts("CFoo< Bar >*[4]"),
        owned(("CFoo", Some("Bar"), true, Some("4")))
    );
}

#[test]
fn a_pointer_inside_the_arguments_belongs_to_them() {
    let parsed = FieldType::parse("CUtlVector< CFoo* >").unwrap();
    assert!(!parsed.is_pointer());
    assert!(parsed.generic().unwrap().is_pointer());
}

#[test]
fn a_bracket_that_does_not_end_the_name_stays_in_the_base() {
    assert_eq!(parts("a[1]b"), owned(("a[1]b", None, false, None)));
    assert_eq!(parts("a< b"), owned(("a< b", None, false, None)));
}

#[test]
fn a_name_that_is_only_a_count_has_an_empty_base() {
    assert_eq!(parts("[3]"), owned(("", None, false, Some("3"))));
}

#[test]
fn a_count_holds_everything_from_the_first_bracket_to_the_last() {
    assert_eq!(parts("a[b]c]"), owned(("a", None, false, Some("b]c"))));
    assert_eq!(parts("a[b][c]"), owned(("a", None, false, Some("b][c"))));
}

#[test]
fn names_display_as_they_were_written() {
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
}

#[test]
fn the_element_type_of_an_array_has_no_count() {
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
fn a_line_break_in_a_name_is_an_error() {
    assert_eq!(
        FieldType::parse("a\nb").unwrap_err().to_string(),
        "type name \"a\\nb\" contains a line break"
    );
}

#[test]
fn arguments_nested_too_deep_are_an_error() {
    let name = "A< ".repeat(MAX_DEPTH + 2) + "x" + &" >".repeat(MAX_DEPTH + 2);
    assert_eq!(
        FieldType::parse(&name).unwrap_err().to_string(),
        format!(
            "type name {:?} nests generic arguments deeper than 16 levels",
            {
                // The error names the arguments of the level that went too deep.
                let mut inner = name.as_str();
                for _ in 0..=MAX_DEPTH {
                    inner = inner
                        .strip_prefix("A< ")
                        .unwrap()
                        .strip_suffix(" >")
                        .unwrap();
                }
                inner
            }
        )
    );
}

#[test]
fn arguments_nested_as_deep_as_the_limit_are_fine() {
    let name = "A< ".repeat(MAX_DEPTH) + "x" + &" >".repeat(MAX_DEPTH);
    assert!(FieldType::parse(&name).is_ok());
}
