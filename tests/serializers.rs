//! Flattened serializers on synthetic messages: how fields become layouts and decoders, how
//! paths and names resolve, the quirks of the data and the exact errors of malformed messages.

mod common;

use common::*;
use dotadem::decoder::{Decoder, FloatDecoder, QAngleDecoder};
use dotadem::message::demo::ClassInfo;
use dotadem::message::net::FlattenedSerializer;
use dotadem::serializers::{
    Field, FieldKind, MAX_ARRAY_LENGTH, SerializerError, SerializerId, Serializers,
};
use dotadem::{Classes, FieldPath, Limits};

// --- builders ---

/// A field description with the parts the tests vary.
#[derive(Clone, Default)]
struct Spec {
    var_type: &'static str,
    name: &'static str,
    bit_count: Option<i32>,
    low: Option<f32>,
    high: Option<f32>,
    flags: Option<i32>,
    encoder: Option<&'static str>,
    serializer: Option<(&'static str, i32)>,
    alternatives: Vec<(&'static str, i32)>,
}

fn value(var_type: &'static str, name: &'static str) -> Spec {
    Spec {
        var_type,
        name,
        ..Spec::default()
    }
}

fn naming(var_type: &'static str, name: &'static str, serializer: &'static str) -> Spec {
    Spec {
        serializer: Some((serializer, 0)),
        ..value(var_type, name)
    }
}

#[derive(Default)]
struct Builder {
    symbols: Vec<&'static str>,
    fields: Vec<Vec<u8>>,
    serializers: Vec<Vec<u8>>,
}

impl Builder {
    fn symbol(&mut self, text: &'static str) -> u64 {
        let index = self.symbols.iter().position(|&known| known == text);
        index.unwrap_or_else(|| {
            self.symbols.push(text);
            self.symbols.len() - 1
        }) as u64
    }

    fn field(&mut self, spec: Spec) -> usize {
        let mut parts = vec![
            field_varint(1, self.symbol(spec.var_type)),
            field_varint(2, self.symbol(spec.name)),
        ];
        if let Some(bits) = spec.bit_count {
            parts.push(field_varint(3, bits as i64 as u64));
        }
        if let Some(low) = spec.low {
            parts.push(field_fixed32(4, low.to_bits()));
        }
        if let Some(high) = spec.high {
            parts.push(field_fixed32(5, high.to_bits()));
        }
        if let Some(flags) = spec.flags {
            parts.push(field_varint(6, flags as i64 as u64));
        }
        if let Some((name, version)) = spec.serializer {
            parts.push(field_varint(7, self.symbol(name)));
            parts.push(field_varint(8, version as i64 as u64));
        }
        if let Some(encoder) = spec.encoder {
            parts.push(field_varint(10, self.symbol(encoder)));
        }
        for (name, version) in spec.alternatives {
            parts.push(field_bytes(
                11,
                &message(&[
                    field_varint(1, self.symbol(name)),
                    field_varint(2, version as i64 as u64),
                ]),
            ));
        }
        self.fields.push(message(&parts));
        self.fields.len() - 1
    }

    /// A serializer of version 0 listing fields of the given specs; returns its position.
    fn serializer(&mut self, name: &'static str, fields: Vec<Spec>) -> usize {
        let indices: Vec<usize> = fields.into_iter().map(|spec| self.field(spec)).collect();
        self.listing(name, 0, &indices)
    }

    fn listing(&mut self, name: &'static str, version: i32, indices: &[usize]) -> usize {
        let mut parts = vec![
            field_varint(1, self.symbol(name)),
            field_varint(2, version as i64 as u64),
        ];
        parts.extend(indices.iter().map(|&index| field_varint(3, index as u64)));
        self.serializers.push(message(&parts));
        self.serializers.len() - 1
    }

    fn bytes(&self) -> Vec<u8> {
        let mut parts = Vec::new();
        parts.extend(self.serializers.iter().map(|bytes| field_bytes(1, bytes)));
        parts.extend(
            self.symbols
                .iter()
                .map(|text| field_bytes(2, text.as_bytes())),
        );
        parts.extend(self.fields.iter().map(|bytes| field_bytes(3, bytes)));
        message(&parts)
    }

    fn build(&self) -> Serializers {
        Serializers::from_bytes(&self.bytes()).expect("the message is valid")
    }

    fn error(&self) -> SerializerError {
        Serializers::from_bytes(&self.bytes()).expect_err("the message is malformed")
    }
}

fn id(serializers: &Serializers, name: &str) -> SerializerId {
    serializers.find(name, 0).expect("the serializer exists")
}

fn field<'a>(serializers: &'a Serializers, serializer: &str, index: usize) -> &'a Field {
    serializers
        .field(id(serializers, serializer), index)
        .expect("the field exists")
}

fn path(components: &[u16]) -> FieldPath {
    FieldPath::new(components).unwrap()
}

fn never(_: &FieldPath) -> Option<u32> {
    None
}

// --- fields and decoders ---

#[test]
fn a_serializer_lists_its_fields_with_names_types_and_decoders() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![
            value("int32", "m_iHealth"),
            value("bool", "m_bAlive"),
            value("CHandle< CBaseEntity >", "m_hOwner"),
        ],
    );
    let serializers = message.build();
    let foo = id(&serializers, "CFoo");
    let described: Vec<_> = serializers
        .fields(foo)
        .map(|field| {
            (
                field.name(),
                field.field_type().to_string(),
                field.decoder(),
            )
        })
        .collect();
    assert_eq!(
        described,
        [
            ("m_iHealth", "int32".to_owned(), Some(Decoder::VarSigned32)),
            ("m_bAlive", "bool".to_owned(), Some(Decoder::Bool)),
            (
                "m_hOwner",
                "CHandle< CBaseEntity >".to_owned(),
                Some(Decoder::VarUnsigned32)
            ),
        ]
    );
    assert_eq!(serializers.serializer(foo).name(), "CFoo");
    assert_eq!(serializers.serializer(foo).len(), 3);
}

#[test]
fn a_field_listed_by_two_serializers_is_one_field_in_both() {
    let mut message = Builder::default();
    let shared = message.field(value("int32", "m_iShared"));
    let own = message.field(value("bool", "m_bOwn"));
    message.listing("CA", 0, &[shared, own]);
    message.listing("CB", 0, &[shared]);
    let serializers = message.build();
    assert_eq!(field(&serializers, "CA", 0), field(&serializers, "CB", 0));
    assert_eq!(field(&serializers, "CA", 1).name(), "m_bOwn");
}

#[test]
fn quantized_floats_get_their_bits_range_and_flags() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![Spec {
            bit_count: Some(8),
            flags: Some(2),
            low: Some(0.0),
            high: Some(60.0),
            ..value("float32", "m_flQuantized")
        }],
    );
    let serializers = message.build();
    let Some(Decoder::Float(FloatDecoder::Quantized(quantized))) =
        field(&serializers, "CFoo", 0).decoder()
    else {
        panic!("a quantized float");
    };
    assert_eq!(
        (
            quantized.bits(),
            quantized.min(),
            quantized.max(),
            quantized.flags()
        ),
        (8, 0.234375, 60.0, 2)
    );
}

#[test]
fn encoders_choose_decoders_by_name() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![
            Spec {
                encoder: Some("coord"),
                ..value("float32", "m_flCoord")
            },
            Spec {
                encoder: Some("normal"),
                ..value("Vector", "m_vecNormal")
            },
            Spec {
                encoder: Some("fixed64"),
                ..value("uint64", "m_ulFixed")
            },
            Spec {
                bit_count: Some(13),
                ..value("QAngle", "m_angle")
            },
        ],
    );
    let serializers = message.build();
    let decoders: Vec<_> = serializers
        .fields(id(&serializers, "CFoo"))
        .map(Field::decoder)
        .collect();
    assert_eq!(
        decoders,
        [
            Some(Decoder::Float(FloatDecoder::Coord)),
            Some(Decoder::VectorNormal),
            Some(Decoder::Fixed64),
            Some(Decoder::QAngle(QAngleDecoder::Bits(13))),
        ]
    );
}

#[test]
fn the_ranges_of_simulation_time_fields_are_ignored_because_they_are_integers() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![
            Spec {
                bit_count: Some(8),
                ..value("float32", "m_flSimulationTime")
            },
            Spec {
                bit_count: Some(8),
                ..value("float32", "m_flAnimTime")
            },
        ],
    );
    let serializers = message.build();
    for index in 0..2 {
        let field = field(&serializers, "CFoo", index);
        assert_eq!(field.decoder(), Some(Decoder::VarUnsigned32));
        assert_eq!(field.field_type().to_string(), "uint32");
    }
}

#[test]
fn a_rune_time_declared_with_the_range_of_all_floats_is_read_whole() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![
            Spec {
                low: Some(-f32::MAX),
                high: Some(f32::MAX),
                ..value("float32", "m_flRuneTime")
            },
            Spec {
                bit_count: Some(8),
                low: Some(0.0),
                high: Some(1.0),
                ..value("float32", "m_flRuneTime")
            },
        ],
    );
    let serializers = message.build();
    assert_eq!(
        field(&serializers, "CFoo", 0).decoder(),
        Some(Decoder::Float(FloatDecoder::NoScale))
    );
    assert!(matches!(
        field(&serializers, "CFoo", 1).decoder(),
        Some(Decoder::Float(FloatDecoder::Quantized(_)))
    ));
}

// --- arrays, vectors, structs and pointers ---

#[test]
fn an_array_has_a_length_and_an_element_without_a_name() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("uint8[3]", "m_arr")]);
    let serializers = message.build();
    let array = field(&serializers, "CFoo", 0);
    assert_eq!(array.decoder(), None);
    let FieldKind::Array { length, element } = array.kind() else {
        panic!("an array");
    };
    assert_eq!(*length, 3);
    assert_eq!(element.kind(), &FieldKind::Value(Decoder::VarUnsigned32));
    assert_eq!(element.field_type().to_string(), "uint8");
    assert_eq!(element.name(), "");
    assert_eq!(array.field_type().to_string(), "uint8[3]");
}

#[test]
fn array_lengths_may_be_named_constants() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![
            value("int32[MAX_ITEM_STOCKS]", "m_stocks"),
            value("int32[MAX_ABILITY_DRAFT_ABILITIES]", "m_draft"),
        ],
    );
    let serializers = message.build();
    let lengths: Vec<_> = (0..2)
        .map(|index| match field(&serializers, "CFoo", index).kind() {
            FieldKind::Array { length, .. } => *length,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(lengths, [8, 48]);
}

#[test]
fn a_char_array_is_a_string() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("char[16]", "m_szName")]);
    let serializers = message.build();
    let name = field(&serializers, "CFoo", 0);
    assert_eq!(name.kind(), &FieldKind::Value(Decoder::String));
    assert_eq!(name.field_type().to_string(), "char[16]");
}

#[test]
fn an_array_length_that_is_no_number_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int32[MAX_SOMETHING]", "m_arr")]);
    assert_eq!(
        message.error().to_string(),
        "field 0 (m_arr) is an array of \"MAX_SOMETHING\", which is not a number from 0 to 4096"
    );
}

#[test]
fn an_array_longer_than_the_limit_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int32[4097]", "m_arr")]);
    assert!(matches!(
        message.error(),
        SerializerError::ArrayLength { .. }
    ));
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int32[4096]", "m_arr")]);
    assert_eq!(MAX_ARRAY_LENGTH, 4096);
    message.build();
}

#[test]
fn a_vector_has_its_length_as_its_value_and_elements_of_the_generic_type() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![value("CNetworkUtlVectorBase< int32 >", "m_vec")],
    );
    let serializers = message.build();
    let vector = field(&serializers, "CFoo", 0);
    assert_eq!(vector.decoder(), Some(Decoder::VarUnsigned32));
    let FieldKind::Vector { element } = vector.kind() else {
        panic!("a vector");
    };
    assert_eq!(element.kind(), &FieldKind::Value(Decoder::VarSigned32));
    assert_eq!(element.field_type().to_string(), "int32");
}

#[test]
fn a_vector_of_serializers_has_struct_elements() {
    let mut message = Builder::default();
    message.serializer("CBar", vec![value("int32", "m_iKills")]);
    message.serializer(
        "CFoo",
        vec![naming(
            "CUtlVectorEmbeddedNetworkVar< CBar >",
            "m_vec",
            "CBar",
        )],
    );
    let serializers = message.build();
    let FieldKind::Vector { element } = field(&serializers, "CFoo", 0).kind() else {
        panic!("a vector");
    };
    assert_eq!(element.kind(), &FieldKind::Struct(id(&serializers, "CBar")));
}

#[test]
fn a_field_naming_a_serializer_without_a_pointer_or_vector_type_is_a_vector() {
    // The game's data does this for fields it nests in place; the layout follows the name of
    // the serializer, not the type.
    let mut message = Builder::default();
    message.serializer("CBar", vec![value("int32", "m_iKills")]);
    message.serializer("CFoo", vec![naming("CBar", "m_bar", "CBar")]);
    let serializers = message.build();
    let bar = field(&serializers, "CFoo", 0);
    assert_eq!(bar.decoder(), Some(Decoder::VarUnsigned32));
    assert!(matches!(bar.kind(), FieldKind::Vector { .. }));
}

#[test]
fn a_vector_of_values_without_an_element_type_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("CUtlVector", "m_vec")]);
    assert_eq!(
        message.error().to_string(),
        "field 0 (m_vec) is a vector of type \"CUtlVector\", which names no element type"
    );
}

#[test]
fn a_pointer_is_a_flag_in_front_of_its_serializers_fields() {
    let mut message = Builder::default();
    message.serializer("CBar", vec![value("int32", "m_iKills")]);
    message.serializer(
        "CFoo",
        vec![
            naming("CBar*", "m_pBar", "CBar"),
            naming("CBodyComponent", "CBodyComponent", "CBar"),
        ],
    );
    let serializers = message.build();
    let bar = id(&serializers, "CBar");
    for index in 0..2 {
        let pointer = field(&serializers, "CFoo", index);
        assert_eq!(pointer.kind(), &FieldKind::Pointer(bar));
        assert_eq!(pointer.decoder(), Some(Decoder::Pointer));
    }
}

#[test]
fn a_pointer_with_alternatives_is_polymorphic() {
    let mut message = Builder::default();
    message.serializer("CA", vec![value("int32", "m_iA")]);
    message.serializer("CB", vec![value("int32", "m_iB")]);
    message.serializer(
        "CFoo",
        vec![Spec {
            alternatives: vec![("CB", 0)],
            ..naming("CBase*", "m_pBase", "CA")
        }],
    );
    let serializers = message.build();
    let pointer = field(&serializers, "CFoo", 0);
    assert_eq!(
        pointer.kind(),
        &FieldKind::PolymorphicPointer(vec![id(&serializers, "CA"), id(&serializers, "CB")].into())
    );
    assert_eq!(
        pointer.decoder(),
        Some(Decoder::PolymorphicPointer { types: 2 })
    );
}

// --- paths and names ---

/// `CRoot` has a vector of `CTeam`, an array, a pointer to `CFoo` and a polymorphic pointer.
fn tree() -> Serializers {
    let mut message = Builder::default();
    message.serializer(
        "CTeam",
        vec![value("int32", "m_iKills"), value("int32", "m_iDeaths")],
    );
    message.serializer("CFoo", vec![value("int32", "m_iX")]);
    message.serializer("CA", vec![value("int32", "m_iA")]);
    message.serializer("CB", vec![value("bool", "m_bB"), value("bool", "m_bC")]);
    message.serializer(
        "CRoot",
        vec![
            naming("CUtlVector< CTeam >", "m_vecTeams", "CTeam"),
            value("uint8[3]", "m_arr"),
            naming("CFoo*", "m_pFoo", "CFoo"),
            Spec {
                alternatives: vec![("CB", 0)],
                ..naming("CBase*", "m_pPoly", "CA")
            },
            value("int32", "m_iPlain"),
        ],
    );
    message.build()
}

#[test]
fn a_path_leads_to_the_field_and_has_a_dotted_name() {
    let serializers = tree();
    let root = id(&serializers, "CRoot");
    let cases: [(&[u16], &str, Option<Decoder>); 6] = [
        (&[4], "m_iPlain", Some(Decoder::VarSigned32)),
        (&[0], "m_vecTeams", Some(Decoder::VarUnsigned32)),
        (
            &[0, 3, 1],
            "m_vecTeams.0003.m_iDeaths",
            Some(Decoder::VarSigned32),
        ),
        (&[1, 2], "m_arr.0002", Some(Decoder::VarUnsigned32)),
        (&[2], "m_pFoo", Some(Decoder::Pointer)),
        (&[2, 0], "m_pFoo.m_iX", Some(Decoder::VarSigned32)),
    ];
    for (components, name, decoder) in cases {
        let path = path(components);
        let field = serializers.resolve(root, &path, never).unwrap();
        assert_eq!(field.decoder(), decoder, "{path}");
        assert_eq!(serializers.name_of(root, &path, never).unwrap(), name);
        assert_eq!(
            serializers.path_of(root, name, never).unwrap(),
            path,
            "{name}"
        );
    }
}

#[test]
fn an_array_has_no_decoder_of_its_own_but_its_path_resolves() {
    let serializers = tree();
    let field = serializers
        .resolve(id(&serializers, "CRoot"), &path(&[1]), never)
        .unwrap();
    assert_eq!(field.decoder(), None);
}

#[test]
fn the_children_of_a_polymorphic_pointer_are_those_of_the_alternative_it_is_set_to() {
    let serializers = tree();
    let root = id(&serializers, "CRoot");
    let set_to = |alternative| move |_: &FieldPath| Some(alternative);
    let first = serializers
        .resolve(root, &path(&[3, 0]), set_to(0))
        .unwrap();
    assert_eq!(
        (first.name(), first.decoder()),
        ("m_iA", Some(Decoder::VarSigned32))
    );
    let second = serializers
        .resolve(root, &path(&[3, 1]), set_to(1))
        .unwrap();
    assert_eq!(
        (second.name(), second.decoder()),
        ("m_bC", Some(Decoder::Bool))
    );
    assert_eq!(
        serializers
            .name_of(root, &path(&[3, 1]), set_to(1))
            .unwrap(),
        "m_pPoly.m_bC"
    );
    assert_eq!(
        serializers
            .path_of(root, "m_pPoly.m_bB", set_to(1))
            .unwrap(),
        path(&[3, 0])
    );
}

#[test]
fn the_pointer_callback_is_given_the_path_of_the_pointer() {
    let serializers = tree();
    let mut asked = Vec::new();
    serializers
        .resolve(
            id(&serializers, "CRoot"),
            &path(&[3, 0]),
            |pointer: &FieldPath| {
                asked.push(*pointer);
                Some(0)
            },
        )
        .unwrap();
    assert_eq!(asked, [path(&[3])]);
}

#[test]
fn the_polymorphic_pointer_itself_resolves_without_being_set() {
    let serializers = tree();
    let field = serializers
        .resolve(id(&serializers, "CRoot"), &path(&[3]), never)
        .unwrap();
    assert_eq!(
        field.decoder(),
        Some(Decoder::PolymorphicPointer { types: 2 })
    );
}

#[test]
fn a_path_below_a_polymorphic_pointer_that_is_not_set_is_an_error() {
    let serializers = tree();
    assert_eq!(
        serializers
            .resolve(id(&serializers, "CRoot"), &path(&[3, 0]), never)
            .unwrap_err()
            .to_string(),
        "component 1 of the field path goes below a polymorphic pointer that is not set"
    );
}

#[test]
fn a_polymorphic_pointer_set_to_a_missing_alternative_is_an_error() {
    let serializers = tree();
    assert_eq!(
        serializers
            .resolve(
                id(&serializers, "CRoot"),
                &path(&[3, 0]),
                |_: &FieldPath| Some(2)
            )
            .unwrap_err()
            .to_string(),
        "a polymorphic pointer is set to type 2, but it has 2"
    );
}

#[test]
fn a_component_past_the_fields_of_a_serializer_is_an_error() {
    let serializers = tree();
    assert_eq!(
        serializers
            .resolve(id(&serializers, "CRoot"), &path(&[5]), never)
            .unwrap_err()
            .to_string(),
        "component 0 of the field path is 5, but there are only 5 here"
    );
}

#[test]
fn a_component_past_the_length_of_an_array_is_an_error() {
    let serializers = tree();
    assert_eq!(
        serializers
            .resolve(id(&serializers, "CRoot"), &path(&[1, 3]), never)
            .unwrap_err()
            .to_string(),
        "component 1 of the field path is 3, but there are only 3 here"
    );
}

#[test]
fn any_element_of_a_vector_resolves() {
    let serializers = tree();
    let field = serializers
        .resolve(id(&serializers, "CRoot"), &path(&[0, 2000, 0]), never)
        .unwrap();
    assert_eq!(field.name(), "m_iKills");
}

#[test]
fn a_path_below_a_value_is_an_error() {
    let serializers = tree();
    assert_eq!(
        serializers
            .resolve(id(&serializers, "CRoot"), &path(&[4, 0]), never)
            .unwrap_err()
            .to_string(),
        "component 1 of the field path goes below a field that has no children"
    );
}

#[test]
fn a_name_that_matches_no_field_is_an_error() {
    let serializers = tree();
    let root = id(&serializers, "CRoot");
    assert_eq!(
        serializers
            .path_of(root, "m_pFoo.m_iY", never)
            .unwrap_err()
            .to_string(),
        "no field named \"m_iY\" at name segment 1"
    );
    assert_eq!(
        serializers
            .path_of(root, "m_vecTeams.x.m_iKills", never)
            .unwrap_err()
            .to_string(),
        "\"x\" at name segment 1 is not an element index"
    );
    assert_eq!(
        serializers
            .path_of(root, "m_arr.0003", never)
            .unwrap_err()
            .to_string(),
        "component 1 of the field path is 3, but there are only 3 here"
    );
}

#[test]
fn a_name_below_a_value_is_an_error() {
    let serializers = tree();
    assert_eq!(
        serializers
            .path_of(id(&serializers, "CRoot"), "m_iPlain.m_iX", never)
            .unwrap_err()
            .to_string(),
        "component 1 of the field path goes below a field that has no children"
    );
}

#[test]
fn a_name_deeper_than_a_path_may_be_is_an_error() {
    // Eight nested pointers, each the only field of a serializer, then a value.
    let mut message = Builder::default();
    message.serializer("C7", vec![value("int32", "m_i")]);
    let mut inner = "C7";
    for (serializer, field) in [
        ("C6", "c6"),
        ("C5", "c5"),
        ("C4", "c4"),
        ("C3", "c3"),
        ("C2", "c2"),
        ("C1", "c1"),
        ("C0", "c0"),
    ] {
        message.serializer(serializer, vec![naming("CX*", field, inner)]);
        inner = serializer;
    }
    let serializers = message.build();
    let root = id(&serializers, "C0");
    assert_eq!(
        serializers
            .path_of(root, "c0.c1.c2.c3.c4.c5.c6", never)
            .unwrap()
            .components()
            .len(),
        7
    );
    assert_eq!(
        serializers
            .path_of(root, "c0.c1.c2.c3.c4.c5.c6.m_i", never)
            .unwrap_err()
            .to_string(),
        "field path would get deeper than 7 levels"
    );
}

// --- malformed messages ---

#[test]
fn an_empty_message_has_no_serializers() {
    let serializers = Serializers::from_bytes(&[]).unwrap();
    assert!(serializers.is_empty());
    assert_eq!(serializers.find("CFoo", 0), None);
}

#[test]
fn serializers_are_found_by_name_and_version() {
    let mut message = Builder::default();
    let field = message.field(value("int32", "m_i"));
    message.listing("CFoo", 0, &[field]);
    message.listing("CFoo", 3, &[]);
    let serializers = message.build();
    assert_eq!(
        serializers.find("CFoo", 0).map(SerializerId::index),
        Some(0)
    );
    assert_eq!(
        serializers.find("CFoo", 3).map(SerializerId::index),
        Some(1)
    );
    assert_eq!(serializers.find("CFoo", 1), None);
    let versions: Vec<_> = serializers
        .iter()
        .map(|(_, serializer)| serializer.version())
        .collect();
    assert_eq!(versions, [0, 3]);
    assert!(serializers.iter().nth(1).unwrap().1.is_empty());
}

#[test]
fn a_truncated_message_is_a_protobuf_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int32", "m_i")]);
    let bytes = message.bytes();
    let error = Serializers::from_bytes(&bytes[..bytes.len() - 1]).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("CSVCMsg_FlattenedSerializer at byte "),
        "{error}"
    );
}

#[test]
fn a_symbol_index_past_the_symbols_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int32", "m_i")]);
    // Field 0's type symbol, rewritten to symbol 99.
    message.fields[0] = message_of(&[field_varint(1, 99), field_varint(2, 1)]);
    assert_eq!(
        message.error().to_string(),
        "field 0 has var_type_sym 99, but the message has only 3 symbols"
    );
}

fn message_of(parts: &[Vec<u8>]) -> Vec<u8> {
    message(parts)
}

#[test]
fn a_negative_symbol_index_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int32", "m_i")]);
    message.fields[0] = message_of(&[field_varint(1, (-1i64) as u64), field_varint(2, 1)]);
    assert_eq!(
        message.error().to_string(),
        "field 0 has var_type_sym -1, but the message has only 3 symbols"
    );
}

#[test]
fn a_serializer_naming_a_field_the_message_does_not_have_is_an_error() {
    let mut message = Builder::default();
    let field = message.field(value("int32", "m_i"));
    message.listing("CFoo", 2, &[field, 5]);
    assert_eq!(
        message.error().to_string(),
        "serializer CFoo/2 lists field 5 at position 1, but the message has only 1 fields"
    );
}

#[test]
fn a_serializer_with_a_symbol_past_the_symbols_is_an_error() {
    let mut message = Builder::default();
    message.serializers.push(message_of(&[field_varint(1, 7)]));
    assert_eq!(
        message.error().to_string(),
        "serializer 0 has serializer_name_sym 7, but the message has only 0 symbols"
    );
}

#[test]
fn a_field_using_a_serializer_defined_later_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![naming("CBar*", "m_pBar", "CBar")]);
    message.serializer("CBar", vec![value("int32", "m_i")]);
    assert_eq!(
        message.error().to_string(),
        "field 0 (m_pBar) uses the serializer CBar/0, which is not defined before it"
    );
}

#[test]
fn a_polymorphic_alternative_that_is_not_defined_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CA", vec![value("int32", "m_i")]);
    message.serializer(
        "CFoo",
        vec![Spec {
            alternatives: vec![("CMissing", 4)],
            ..naming("CBase*", "m_pBase", "CA")
        }],
    );
    assert_eq!(
        message.error().to_string(),
        "field 1 (m_pBase) uses the serializer CMissing/4, which is not defined before it"
    );
}

#[test]
fn two_serializers_of_one_name_and_version_are_an_error() {
    let mut message = Builder::default();
    message.listing("CFoo", 1, &[]);
    message.listing("CBar", 1, &[]);
    message.listing("CFoo", 1, &[]);
    assert_eq!(
        message.error().to_string(),
        "serializers 0 and 2 are both CFoo/1"
    );
}

#[test]
fn a_type_with_a_line_break_is_an_error() {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int\n32", "m_i")]);
    assert_eq!(
        message.error().to_string(),
        "field 0 (m_i): type name \"int\\n32\" contains a line break"
    );
}

#[test]
fn a_decoder_that_cannot_be_made_names_the_field() {
    let mut message = Builder::default();
    message.serializer(
        "CFoo",
        vec![Spec {
            bit_count: Some(-3),
            ..value("QAngle", "m_angle")
        }],
    );
    assert_eq!(
        message.error().to_string(),
        "field 0 (m_angle): an angle cannot have -3 bits, only 0 to 32"
    );
}

#[test]
fn a_field_that_no_serializer_lists_is_never_made() {
    let mut message = Builder::default();
    message.field(value("CUtlVector", "m_broken"));
    message.serializer("CFoo", vec![value("int32", "m_i")]);
    assert_eq!(message.build().len(), 1);
}

#[test]
fn the_limits_bound_symbols_fields_serializers_and_listings() {
    let mut message = Builder::default();
    let a = message.field(value("int32", "m_a"));
    let b = message.field(value("int32", "m_b"));
    message.listing("CFoo", 0, &[a, b]);
    message.listing("CBar", 0, &[a, b]);
    let bytes = message.bytes();
    let decoded = FlattenedSerializer::decode(&bytes).unwrap();
    let check = |limits: Limits| {
        Serializers::with_limits(&decoded, &limits)
            .expect_err("a limit is exceeded")
            .to_string()
    };
    assert_eq!(
        check(Limits {
            max_symbols: 3,
            ..Limits::DEFAULT
        }),
        "4 symbols, more than the limit of 3"
    );
    assert_eq!(
        check(Limits {
            max_serializer_fields: 1,
            ..Limits::DEFAULT
        }),
        "2 fields, more than the limit of 1"
    );
    assert_eq!(
        check(Limits {
            max_serializers: 1,
            ..Limits::DEFAULT
        }),
        "2 serializers, more than the limit of 1"
    );
    assert_eq!(
        check(Limits {
            max_field_listings: 3,
            ..Limits::DEFAULT
        }),
        "4 field listings, more than the limit of 3"
    );
    assert_eq!(
        check(Limits {
            max_symbol_bytes: 3,
            ..Limits::DEFAULT
        }),
        "symbol 0 is 5 bytes, above the 3 limit"
    );
}

#[test]
fn the_limit_on_alternatives_bounds_a_polymorphic_pointer() {
    let mut message = Builder::default();
    message.serializer("CA", vec![]);
    message.serializer(
        "CFoo",
        vec![Spec {
            alternatives: vec![("CA", 0), ("CA", 0)],
            ..naming("CBase*", "m_pBase", "CA")
        }],
    );
    let bytes = message.bytes();
    let decoded = FlattenedSerializer::decode(&bytes).unwrap();
    let limits = Limits {
        max_polymorphic_types: 2,
        ..Limits::DEFAULT
    };
    assert_eq!(
        Serializers::with_limits(&decoded, &limits)
            .unwrap_err()
            .to_string(),
        "3 polymorphic types of a field, more than the limit of 2"
    );
}

// --- classes ---

fn class_info(classes: &[(i32, &str)]) -> Vec<u8> {
    let entries: Vec<Vec<u8>> = classes
        .iter()
        .map(|&(id, name)| {
            field_bytes(
                1,
                &message(&[
                    field_varint(1, id as i64 as u64),
                    field_bytes(2, name.as_bytes()),
                ]),
            )
        })
        .collect();
    message(&entries)
}

fn classes_of(
    serializers: &Serializers,
    classes: &[(i32, &str)],
    max_classes: i32,
) -> Result<Classes, SerializerError> {
    let bytes = class_info(classes);
    Classes::new(
        serializers,
        &ClassInfo::decode(&bytes).unwrap(),
        max_classes,
    )
}

fn two_serializers() -> Serializers {
    let mut message = Builder::default();
    message.serializer("CFoo", vec![value("int32", "m_i")]);
    message.serializer("CBar", vec![]);
    message.build()
}

#[test]
fn classes_map_ids_to_the_serializers_of_their_names() {
    let serializers = two_serializers();
    let classes = classes_of(&serializers, &[(7, "CBar"), (2, "CFoo")], 8).unwrap();
    let class = classes.get(7).unwrap();
    assert_eq!((class.id(), class.name()), (7, "CBar"));
    assert_eq!(class.serializer(), id(&serializers, "CBar"));
    assert_eq!(classes.get(2).unwrap().name(), "CFoo");
    assert!(classes.get(3).is_none() && classes.get(8).is_none());
    assert_eq!(classes.len(), 2);
    let ids: Vec<u32> = classes.iter().map(|class| class.id()).collect();
    assert_eq!(ids, [2, 7]);
}

#[test]
fn a_class_id_takes_the_bits_of_the_class_count() {
    let serializers = two_serializers();
    let bits = |max_classes| {
        classes_of(&serializers, &[], max_classes)
            .unwrap()
            .id_bits()
    };
    assert_eq!(
        [
            bits(1),
            bits(2),
            bits(3),
            bits(3229),
            bits(2047),
            bits(2048)
        ],
        [1, 2, 2, 12, 11, 12]
    );
}

#[test]
fn a_class_count_that_is_not_positive_is_an_error() {
    let serializers = two_serializers();
    assert_eq!(
        classes_of(&serializers, &[], 0).unwrap_err().to_string(),
        "the server states 0 classes, which is not a positive number"
    );
}

#[test]
fn a_class_without_a_serializer_is_an_error() {
    let serializers = two_serializers();
    assert_eq!(
        classes_of(&serializers, &[(4, "CBaz")], 8)
            .unwrap_err()
            .to_string(),
        "class 4 \"CBaz\" has no serializer CBaz/0"
    );
}

#[test]
fn a_negative_or_oversized_class_id_is_an_error() {
    let serializers = two_serializers();
    assert_eq!(
        classes_of(&serializers, &[(-1, "CFoo")], 8)
            .unwrap_err()
            .to_string(),
        "class \"CFoo\" has the id -1, but ids are 0 to 65535"
    );
    assert_eq!(
        classes_of(&serializers, &[(65536, "CFoo")], 8)
            .unwrap_err()
            .to_string(),
        "class \"CFoo\" has the id 65536, but ids are 0 to 65535"
    );
}

#[test]
fn two_classes_with_one_id_are_an_error() {
    let serializers = two_serializers();
    assert_eq!(
        classes_of(&serializers, &[(1, "CFoo"), (1, "CBar")], 8)
            .unwrap_err()
            .to_string(),
        "classes \"CFoo\" and \"CBar\" both have the id 1"
    );
}
