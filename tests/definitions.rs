//! The tables of `dotadem::definitions` against the vendored `.proto` text: every message,
//! field number and type, enumeration and value the decoders use must be the one the files
//! declare. Only the files are read; no replay is needed.

use std::collections::{BTreeMap, BTreeSet};

use dotadem::definitions::{self, Label};

const FILES: [(&str, &str); 6] = [
    ("demo.proto", include_str!("../proto/demo.proto")),
    (
        "netmessages.proto",
        include_str!("../proto/netmessages.proto"),
    ),
    (
        "networkbasetypes.proto",
        include_str!("../proto/networkbasetypes.proto"),
    ),
    (
        "gameevents.proto",
        include_str!("../proto/gameevents.proto"),
    ),
    (
        "usermessages.proto",
        include_str!("../proto/usermessages.proto"),
    ),
    (
        "dota_usermessages.proto",
        include_str!("../proto/dota_usermessages.proto"),
    ),
];
const SOURCE_NOTE: &str = include_str!("../proto/SOURCE.md");

#[derive(Debug, PartialEq, Eq)]
struct ProtoField {
    number: u32,
    proto_type: String,
    repeated: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Proto {
    /// Messages by full name (nested ones joined by dots), fields by name.
    messages: BTreeMap<String, BTreeMap<String, ProtoField>>,
    /// Enumerations by full name, values in declaration order.
    enums: BTreeMap<String, Vec<(String, i32)>>,
}

/// Reads the declarations the tables are checked against: messages and enumerations, nested
/// ones included, with `name = number` fields and values. Everything else (imports, options,
/// extensions, comments) is skipped.
fn parse(text: &str) -> Proto {
    #[derive(Clone, Copy, PartialEq)]
    enum Scope {
        Message,
        Enum,
        Other,
    }
    let mut proto = Proto::default();
    let mut scopes: Vec<(Scope, String)> = Vec::new();
    for line in text.lines() {
        let line = line.split("//").next().unwrap().trim();
        let words: Vec<&str> = line.split_whitespace().collect();
        let (scope, path) = scopes
            .last()
            .map_or((Scope::Other, String::new()), |(scope, path)| {
                (*scope, path.clone())
            });
        let nested = |name: &str| {
            if path.is_empty() {
                name.to_owned()
            } else {
                format!("{path}.{name}")
            }
        };
        match words.as_slice() {
            [] | ["import", ..] | ["option", ..] => {}
            ["}"] => {
                scopes.pop().expect("braces are balanced");
            }
            ["message", name, "{"] => {
                let full = nested(name);
                proto.messages.entry(full.clone()).or_default();
                scopes.push((Scope::Message, full));
            }
            ["enum", name, "{"] => {
                let full = nested(name);
                proto.enums.entry(full.clone()).or_default();
                scopes.push((Scope::Enum, full));
            }
            [.., "{"] => scopes.push((Scope::Other, path)),
            [
                label @ ("optional" | "required" | "repeated"),
                proto_type,
                name,
                "=",
                number,
                ..,
            ] if scope == Scope::Message => {
                let number = number.trim_end_matches(';').parse().expect("field number");
                let field = ProtoField {
                    number,
                    proto_type: proto_type.trim_start_matches('.').to_owned(),
                    repeated: *label == "repeated",
                };
                let previous = proto
                    .messages
                    .get_mut(&path)
                    .unwrap()
                    .insert((*name).to_owned(), field);
                assert!(previous.is_none(), "{path}.{name} is declared twice");
            }
            [name, "=", value, ..] if scope == Scope::Enum => {
                let value = value.trim_end_matches(';').parse().expect("enum value");
                proto
                    .enums
                    .get_mut(&path)
                    .unwrap()
                    .push(((*name).to_owned(), value));
            }
            _ => {}
        }
    }
    assert!(scopes.is_empty(), "braces are balanced");
    proto
}

fn vendored() -> BTreeMap<&'static str, Proto> {
    FILES
        .iter()
        .map(|(name, text)| (*name, parse(text)))
        .collect()
}

// --- the parser ---

#[test]
fn the_parser_reads_nested_messages_fields_and_enumerations() {
    let proto = parse(
        r#"
import "other.proto";
option java_package = "x";

enum Top {
    A = -1;
    B = 2; // trailing comment
}

message Outer {
    option (size) = 5;
    message Inner {
        optional int32 count = 1;
    }
    optional .Outer.Inner inner = 4 [default = 7, deprecated = true];
    repeated string names = 2;
    enum Mode {
        M = 0;
    }
}

extend .google.protobuf.MessageOptions {
    optional int32 size = 50000;
}
"#,
    );
    assert_eq!(proto.enums["Top"], [("A".into(), -1), ("B".into(), 2)]);
    assert_eq!(proto.enums["Outer.Mode"], [("M".into(), 0)]);
    assert_eq!(
        proto.messages["Outer.Inner"]["count"],
        ProtoField {
            number: 1,
            proto_type: "int32".into(),
            repeated: false
        }
    );
    assert_eq!(
        proto.messages["Outer"]["inner"],
        ProtoField {
            number: 4,
            proto_type: "Outer.Inner".into(),
            repeated: false
        }
    );
    assert!(proto.messages["Outer"]["names"].repeated);
    assert!(!proto.messages.contains_key("MessageOptions"));
}

#[test]
#[should_panic(expected = "Outer.count is declared twice")]
fn the_parser_rejects_a_field_declared_twice() {
    parse("message Outer {\n optional int32 count = 1;\n optional int32 count = 2;\n}\n");
}

// --- the tables ---

/// Why `message` differs from the vendored declaration, if it does.
fn mismatch(
    protos: &BTreeMap<&str, Proto>,
    message: &definitions::MessageDefinition,
) -> Option<String> {
    let Some(proto) = protos.get(message.file) else {
        return Some(format!("{} is not vendored", message.file));
    };
    let Some(declared) = proto.messages.get(message.name) else {
        return Some(format!(
            "{} declares no message {}",
            message.file, message.name
        ));
    };
    for field in message.fields {
        let context = format!("{}.{}", message.name, field.name);
        let Some(declared) = declared.get(field.name) else {
            return Some(format!("{context} is not declared in {}", message.file));
        };
        if declared.number != field.number {
            return Some(format!(
                "{context} is number {} in {}, not {}",
                declared.number, message.file, field.number
            ));
        }
        if declared.proto_type != field.proto_type {
            return Some(format!(
                "{context} is {} in {}, not {}",
                declared.proto_type, message.file, field.proto_type
            ));
        }
        if declared.repeated != (field.label == Label::Repeated) {
            return Some(format!("{context} has another label in {}", message.file));
        }
    }
    None
}

#[test]
fn every_message_field_the_decoders_read_is_declared_with_its_number_type_and_label() {
    let protos = vendored();
    let mut messages = 0;
    for message in definitions::messages() {
        assert_eq!(mismatch(&protos, message), None);
        messages += 1;
    }
    assert!(messages > 0, "no message is defined");
}

#[test]
fn a_renumbered_retyped_or_unknown_field_is_a_mismatch() {
    use definitions::{FieldDefinition, MessageDefinition};
    let protos = vendored();
    let field = |name, number, proto_type, label| FieldDefinition {
        name,
        number,
        proto_type,
        label,
    };
    let message = |fields| MessageDefinition {
        file: "demo.proto",
        name: "CDemoPacket",
        fields,
    };
    // The definitions hold 'static slices: leaking a few bytes in a test is the cheapest way.
    let leak = |field| -> &'static [FieldDefinition] { Box::leak(Box::new([field])) };
    let good = leak(field("data", 3, "bytes", Label::Single));
    assert_eq!(mismatch(&protos, &message(good)), None);
    for (wrong, expected) in [
        (
            field("data", 4, "bytes", Label::Single),
            "CDemoPacket.data is number 3 in demo.proto, not 4",
        ),
        (
            field("data", 3, "string", Label::Single),
            "CDemoPacket.data is bytes in demo.proto, not string",
        ),
        (
            field("data", 3, "bytes", Label::Repeated),
            "CDemoPacket.data has another label in demo.proto",
        ),
        (
            field("body", 3, "bytes", Label::Single),
            "CDemoPacket.body is not declared in demo.proto",
        ),
    ] {
        assert_eq!(
            mismatch(&protos, &message(leak(wrong))).as_deref(),
            Some(expected)
        );
    }
    let unknown = MessageDefinition {
        file: "demo.proto",
        name: "CDemoNothing",
        fields: &[],
    };
    assert_eq!(
        mismatch(&protos, &unknown).as_deref(),
        Some("demo.proto declares no message CDemoNothing")
    );
}

#[test]
fn a_decoder_reads_a_field_number_and_a_name_once() {
    for message in definitions::messages() {
        let numbers: BTreeSet<_> = message.fields.iter().map(|field| field.number).collect();
        let names: BTreeSet<_> = message.fields.iter().map(|field| field.name).collect();
        assert_eq!(numbers.len(), message.fields.len(), "{}", message.name);
        assert_eq!(names.len(), message.fields.len(), "{}", message.name);
    }
}

#[test]
fn a_message_is_defined_once() {
    let mut seen = BTreeSet::new();
    for message in definitions::messages() {
        assert!(
            seen.insert((message.file, message.name)),
            "{} twice",
            message.name
        );
    }
}

#[test]
fn every_enumeration_has_exactly_the_values_the_file_declares() {
    let protos = vendored();
    let mut seen = BTreeSet::new();
    for enumeration in definitions::enumerations() {
        assert!(seen.insert(enumeration.name), "{} twice", enumeration.name);
        let declared = protos
            .get(enumeration.file)
            .unwrap_or_else(|| panic!("{} is not vendored", enumeration.file))
            .enums
            .get(enumeration.name)
            .unwrap_or_else(|| panic!("{} declares no {}", enumeration.file, enumeration.name));
        let ours: Vec<_> = enumeration
            .values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect();
        assert_eq!(&ours, declared, "values of {}", enumeration.name);
    }
    assert!(seen.len() >= 7, "only {} enumerations", seen.len());
}

#[test]
fn every_vendored_file_is_used_and_named_in_the_source_note() {
    let used: BTreeSet<_> = definitions::messages()
        .map(|message| message.file)
        .chain(definitions::enumerations().map(|enumeration| enumeration.file))
        .collect();
    for (name, _) in FILES {
        assert!(
            used.contains(name),
            "{name} is vendored but nothing reads it"
        );
        assert!(
            SOURCE_NOTE.contains(&format!("`{name}`")),
            "{name} is not in proto/SOURCE.md"
        );
    }
    let on_disk = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/proto"))
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter(|name| name.ends_with(".proto"))
        .collect::<BTreeSet<_>>();
    let listed: BTreeSet<_> = FILES.iter().map(|(name, _)| (*name).to_owned()).collect();
    assert_eq!(on_disk, listed, "proto/ and FILES of this test differ");
}

#[test]
fn the_source_note_pins_a_commit() {
    let line = SOURCE_NOTE
        .lines()
        .find(|line| line.starts_with("- Commit: "))
        .expect("a commit line");
    let hash = line.trim_start_matches("- Commit: ").trim_matches('`');
    assert_eq!(hash.len(), 40, "{line}");
    assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()), "{line}");
}
