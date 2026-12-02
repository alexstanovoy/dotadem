//! Flattened serializers on synthetic messages: how fields become layouts and decoders, how
//! paths and names resolve, the quirks of the data and the exact errors of malformed messages.

mod common;

use common::*;
use dotadem::decoder::{Decoder, FloatDecoder, QAngleDecoder};
use dotadem::message::net::FlattenedSerializer;
use dotadem::serializers::{
    Field, FieldKind, MAX_ARRAY_LENGTH, SerializerError, SerializerId, Serializers,
};
use dotadem::{FieldPath, Limits};

type Builder = SerializerBuilder;

fn id(serializers: &Serializers, name: &str) -> SerializerId {
    serializers.find(name, 0).expect("the serializer exists")
}

fn field<'a>(serializers: &'a Serializers, serializer: &str, index: usize) -> &'a Field {
    serializers
        .field(id(serializers, serializer), index)
        .expect("the field exists")
}

fn never(_: &FieldPath) -> Option<u32> {
    None
}

fn tree() -> Serializers {
    let mut m = Builder::default();
    m.serializer(
        "CTeam",
        vec![value("int32", "m_iKills"), value("int32", "m_iDeaths")],
    );
    m.serializer("CFoo", vec![value("int32", "m_iX")]);
    m.serializer("CA", vec![value("int32", "m_iA")]);
    m.serializer("CB", vec![value("bool", "m_bB"), value("bool", "m_bC")]);
    m.serializer(
        "CRoot",
        vec![
            naming("CUtlVector< CTeam >", "m_vecTeams", "CTeam"),
            value("uint8[3]", "m_arr"),
            naming("CFoo*", "m_pFoo", "CFoo"),
            naming("CBase*", "m_pPoly", "CA").alt("CB", 0),
            value("int32", "m_iPlain"),
        ],
    );
    m.build()
}

fn two_serializers() -> Serializers {
    let mut m = Builder::default();
    m.serializer("CFoo", vec![value("int32", "m_i")]);
    m.serializer("CBar", vec![]);
    m.build()
}

// --- fields, decoders, and quirks ---

#[test]
fn serializers_list_shared_fields_choose_decoders_and_apply_quirks() {
    let mut m = Builder::default();
    m.serializer(
        "CFoo",
        vec![
            value("int32", "m_iHealth"),
            value("bool", "m_bAlive"),
            value("CHandle< CBaseEntity >", "m_hOwner"),
        ],
    );
    let s = m.build();
    let foo = id(&s, "CFoo");
    let described: Vec<_> = s
        .fields(foo)
        .map(|f| (f.name(), f.field_type().to_string(), f.decoder()))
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
    assert_eq!(
        (s.serializer(foo).name(), s.serializer(foo).len()),
        ("CFoo", 3)
    );

    // Shared field across serializers
    let mut shared_b = Builder::default();
    let shared = shared_b.field(value("int32", "m_iShared"));
    let own = shared_b.field(value("bool", "m_bOwn"));
    shared_b.listing("CA", 0, &[shared, own]);
    shared_b.listing("CB", 0, &[shared]);
    let s = shared_b.build();
    assert_eq!(field(&s, "CA", 0), field(&s, "CB", 0));
    assert_eq!(field(&s, "CA", 1).name(), "m_bOwn");

    // Quantized float, named encoders, sim/anim time quirks, rune time quirk, var_serializer_sym
    let mut q = Builder::default();
    q.serializer(
        "CFoo",
        vec![
            value("float32", "m_flQuantized")
                .bits(8)
                .flags(2)
                .range(0.0, 60.0),
            value("float32", "m_flCoord").encoder("coord"),
            value("Vector", "m_vecNormal").encoder("normal"),
            value("uint64", "m_ulFixed").encoder("fixed64"),
            value("QAngle", "m_angle").bits(13),
            value("float32", "m_flSimulationTime").bits(8),
            value("float32", "m_flAnimTime").bits(8),
            value("float32", "m_flRuneTime").range(-f32::MAX, f32::MAX),
            value("float32", "m_flRuneTime").bits(8).range(0.0, 1.0),
            value("int32", "m_iClip1").var_ser("minusone"),
            value("float32", "m_flCustomSimTime").var_ser("simulationTimeSerializer"),
            value("float32", "m_flRotSimTime").var_ser("funcRotatingSimulationTimeSerializer"),
            value("float32", "m_flCustomAnimTime").var_ser("animTimeSerializer"),
            value("int32", "m_iPlainSigned"),
        ],
    );
    let s = q.build();
    let quantized = unwrap_pat!(
        field(&s, "CFoo", 0).decoder(),
        Some(Decoder::Float(FloatDecoder::Quantized(qf))) => qf
    );
    assert_eq!(
        (
            quantized.bits(),
            quantized.min(),
            quantized.max(),
            quantized.flags()
        ),
        (8, 0.234375, 60.0, 2)
    );
    let expected_decoders = [
        (1, Some(Decoder::Float(FloatDecoder::Coord))),
        (2, Some(Decoder::VectorNormal)),
        (3, Some(Decoder::Fixed64)),
        (4, Some(Decoder::QAngle(QAngleDecoder::Bits(13)))),
        (5, Some(Decoder::VarUnsigned32)),
        (6, Some(Decoder::VarUnsigned32)),
        (7, Some(Decoder::Float(FloatDecoder::NoScale))),
        (9, Some(Decoder::MinusOne)),
        (10, Some(Decoder::VarUnsigned32)),
        (11, Some(Decoder::VarUnsigned32)),
        (12, Some(Decoder::VarUnsigned32)),
        (13, Some(Decoder::VarSigned32)),
    ];
    for (idx, dec) in expected_decoders {
        assert_eq!(field(&s, "CFoo", idx).decoder(), dec, "field {idx}");
    }
    assert_eq!(field(&s, "CFoo", 5).field_type().to_string(), "uint32");
    assert_eq!(field(&s, "CFoo", 6).field_type().to_string(), "uint32");
    assert!(matches!(
        field(&s, "CFoo", 8).decoder(),
        Some(Decoder::Float(FloatDecoder::Quantized(_)))
    ));
}

// --- arrays, vectors, structs, and pointers ---

#[test]
fn arrays_vectors_structs_and_pointers_build_expected_kinds() {
    let mut m = Builder::default();
    m.serializer("CBar", vec![value("int32", "m_iKills")]);
    m.serializer("CA", vec![value("int32", "m_iA")]);
    m.serializer("CB", vec![value("int32", "m_iB")]);
    m.serializer(
        "CFoo",
        vec![
            value("uint8[3]", "m_arr"),
            value("int32[MAX_ITEM_STOCKS]", "m_stocks"),
            value("int32[MAX_ABILITY_DRAFT_ABILITIES]", "m_draft"),
            value("char[16]", "m_szName"),
            value("int32[4096]", "m_max"),
            value("CNetworkUtlVectorBase< int32 >", "m_vec"),
            naming("CUtlVectorEmbeddedNetworkVar< CBar >", "m_vecBar", "CBar"),
            naming("CBar", "m_inlineBar", "CBar"),
            naming("CBar*", "m_pBar", "CBar"),
            naming("CBodyComponent", "CBodyComponent", "CBar"),
            naming("CBase*", "m_pBase", "CA").alt("CB", 0),
        ],
    );
    assert_eq!(MAX_ARRAY_LENGTH, 4096);
    let s = m.build();

    let array = field(&s, "CFoo", 0);
    assert_eq!(
        (array.decoder(), array.field_type().to_string()),
        (None, "uint8[3]".to_owned())
    );
    let (length, element) =
        unwrap_pat!(array.kind(), FieldKind::Array { length, element } => (*length, element));
    assert_eq!(length, 3);
    assert_eq!(element.kind(), &FieldKind::Value(Decoder::VarUnsigned32));
    assert_eq!(
        (element.field_type().to_string(), element.name()),
        ("uint8".to_owned(), "")
    );

    assert_eq!(
        [1, 2].map(
            |i| unwrap_pat!(field(&s, "CFoo", i).kind(), FieldKind::Array { length, .. } => *length)
        ),
        [8, 48]
    );
    let ch = field(&s, "CFoo", 3);
    assert_eq!(
        (ch.kind(), ch.field_type().to_string()),
        (&FieldKind::Value(Decoder::String), "char[16]".to_owned())
    );

    let vec_f = field(&s, "CFoo", 5);
    assert_eq!(vec_f.decoder(), Some(Decoder::VarUnsigned32));
    let el = unwrap_pat!(vec_f.kind(), FieldKind::Vector { element } => element);
    assert_eq!(
        (el.kind(), el.field_type().to_string()),
        (&FieldKind::Value(Decoder::VarSigned32), "int32".to_owned())
    );

    let vec_bar =
        unwrap_pat!(field(&s, "CFoo", 6).kind(), FieldKind::Vector { element } => element);
    assert_eq!(vec_bar.kind(), &FieldKind::Struct(id(&s, "CBar")));

    let inline_bar = field(&s, "CFoo", 7);
    assert_eq!(inline_bar.decoder(), Some(Decoder::VarUnsigned32));
    assert!(matches!(inline_bar.kind(), FieldKind::Vector { .. }));

    let bar = id(&s, "CBar");
    for idx in [8, 9] {
        let ptr = field(&s, "CFoo", idx);
        assert_eq!(
            (ptr.kind(), ptr.decoder()),
            (&FieldKind::Pointer(bar), Some(Decoder::Pointer))
        );
    }

    let poly = field(&s, "CFoo", 10);
    assert_eq!(
        poly.kind(),
        &FieldKind::PolymorphicPointer(vec![id(&s, "CA"), id(&s, "CB")].into())
    );
    assert_eq!(
        poly.decoder(),
        Some(Decoder::PolymorphicPointer { types: 2 })
    );
}

// --- paths and names ---

#[test]
fn paths_and_names_resolve_through_arrays_vectors_and_polymorphic_pointers() {
    let s = tree();
    let root = id(&s, "CRoot");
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
        let p = fp(components);
        assert_eq!(
            s.resolve(root, &p, never).unwrap().decoder(),
            decoder,
            "{p}"
        );
        assert_eq!(s.name_of(root, &p, never).unwrap(), name);
        assert_eq!(s.path_of(root, name, never).unwrap(), p, "{name}");
    }
    assert_eq!(s.resolve(root, &fp(&[1]), never).unwrap().decoder(), None);
    assert_eq!(
        s.resolve(root, &fp(&[0, 2000, 0]), never).unwrap().name(),
        "m_iKills"
    );

    // Polymorphic pointer callback & alternatives
    let set_to = |alt| move |_: &FieldPath| Some(alt);
    let f0 = s.resolve(root, &fp(&[3, 0]), set_to(0)).unwrap();
    assert_eq!(
        (f0.name(), f0.decoder()),
        ("m_iA", Some(Decoder::VarSigned32))
    );
    let f1 = s.resolve(root, &fp(&[3, 1]), set_to(1)).unwrap();
    assert_eq!((f1.name(), f1.decoder()), ("m_bC", Some(Decoder::Bool)));
    assert_eq!(
        s.name_of(root, &fp(&[3, 1]), set_to(1)).unwrap(),
        "m_pPoly.m_bC"
    );
    assert_eq!(
        s.path_of(root, "m_pPoly.m_bB", set_to(1)).unwrap(),
        fp(&[3, 0])
    );
    assert_eq!(
        s.resolve(root, &fp(&[3]), never).unwrap().decoder(),
        Some(Decoder::PolymorphicPointer { types: 2 })
    );

    let mut asked = Vec::new();
    s.resolve(root, &fp(&[3, 0]), |p| {
        asked.push(*p);
        Some(0)
    })
    .unwrap();
    assert_eq!(asked, [fp(&[3])]);
}

#[test]
fn path_and_name_resolution_errors_report_exact_messages() {
    let s = tree();
    let root = id(&s, "CRoot");
    assert_eq!(
        s.resolve(root, &fp(&[3, 0]), never)
            .unwrap_err()
            .to_string(),
        "component 1 of the field path goes below a polymorphic pointer that is not set"
    );
    assert_eq!(
        s.resolve(root, &fp(&[3, 0]), |_| Some(2))
            .unwrap_err()
            .to_string(),
        "a polymorphic pointer is set to type 2, but it has 2"
    );
    for (components, expected) in [
        (
            &[5][..],
            "component 0 of the field path is 5, but there are only 5 here",
        ),
        (
            &[1, 3][..],
            "component 1 of the field path is 3, but there are only 3 here",
        ),
        (
            &[4, 0][..],
            "component 1 of the field path goes below a field that has no children",
        ),
    ] {
        assert_eq!(
            s.resolve(root, &fp(components), never)
                .unwrap_err()
                .to_string(),
            expected
        );
    }
    for (name, expected) in [
        ("m_pFoo.m_iY", "no field named \"m_iY\" at name segment 1"),
        (
            "m_vecTeams.x.m_iKills",
            "\"x\" at name segment 1 is not an element index",
        ),
        (
            "m_arr.0003",
            "component 1 of the field path is 3, but there are only 3 here",
        ),
        (
            "m_iPlain.m_iX",
            "component 1 of the field path goes below a field that has no children",
        ),
    ] {
        assert_eq!(
            s.path_of(root, name, never).unwrap_err().to_string(),
            expected
        );
    }

    // Path depth limit (7 levels)
    let mut deep = Builder::default();
    deep.serializer("C7", vec![value("int32", "m_i")]);
    let mut inner = "C7";
    for (ser, f) in [
        ("C6", "c6"),
        ("C5", "c5"),
        ("C4", "c4"),
        ("C3", "c3"),
        ("C2", "c2"),
        ("C1", "c1"),
        ("C0", "c0"),
    ] {
        deep.serializer(ser, vec![naming("CX*", f, inner)]);
        inner = ser;
    }
    let ds = deep.build();
    let r = id(&ds, "C0");
    assert_eq!(
        ds.path_of(r, "c0.c1.c2.c3.c4.c5.c6", never)
            .unwrap()
            .components()
            .len(),
        7
    );
    assert_eq!(
        ds.path_of(r, "c0.c1.c2.c3.c4.c5.c6.m_i", never)
            .unwrap_err()
            .to_string(),
        "field path would get deeper than 7 levels"
    );
}

// --- versions, malformed messages, and limits ---

#[test]
fn empty_versions_unused_fields_and_malformed_serializers() {
    let empty = Serializers::from_bytes(&[]).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.find("CFoo", 0), None);

    let mut m = Builder::default();
    let f = m.field(value("int32", "m_i"));
    m.listing("CFoo", 0, &[f]);
    m.listing("CFoo", 3, &[]);
    let s = m.build();
    assert_eq!(
        (
            s.find("CFoo", 0).map(SerializerId::index),
            s.find("CFoo", 3).map(SerializerId::index),
            s.find("CFoo", 1),
        ),
        (Some(0), Some(1), None)
    );
    assert_eq!(s.len(), 2);
    assert!(!s.is_empty());
    assert!(!s.serializer(id(&s, "CFoo")).is_empty());
    let versions: Vec<_> = s.iter().map(|(_, ser)| ser.version()).collect();
    assert_eq!(versions, [0, 3]);
    assert!(s.iter().nth(1).unwrap().1.is_empty());

    // Unused broken field is ignored
    let mut unused = Builder::default();
    unused.field(value("CUtlVector", "m_broken"));
    unused.serializer("CFoo", vec![value("int32", "m_i")]);
    assert_eq!(unused.build().len(), 1);

    // Truncated protobuf error
    let mut trunc = Builder::default();
    trunc.serializer("CFoo", vec![value("int32", "m_i")]);
    let bytes = trunc.bytes();
    let err = Serializers::from_bytes(&bytes[..bytes.len() - 1]).unwrap_err();
    assert!(
        err.to_string()
            .starts_with("CSVCMsg_FlattenedSerializer at byte "),
        "{err}"
    );

    // Array length overflow
    let mut big_arr = Builder::default();
    big_arr.serializer("CFoo", vec![value("int32[4097]", "m_arr")]);
    assert!(matches!(
        big_arr.error(),
        SerializerError::ArrayLength { .. }
    ));

    // Table of exact build errors
    let bad_builders: Vec<(Builder, &str)> = vec![
        (
            {
                let mut b = Builder::default();
                b.serializer("CFoo", vec![value("int32[MAX_SOMETHING]", "m_arr")]);
                b
            },
            "field 0 (m_arr) is an array of \"MAX_SOMETHING\", which is not a number from 0 to 4096",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializer("CFoo", vec![value("CUtlVector", "m_vec")]);
                b
            },
            "field 0 (m_vec) is a vector of type \"CUtlVector\", which names no element type",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializer("CFoo", vec![value("int32", "m_i")]);
                b.fields[0] = message(&[field_varint(1, 99), field_varint(2, 1)]);
                b
            },
            "field 0 has var_type_sym 99, but the message has only 3 symbols",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializer("CFoo", vec![value("int32", "m_i")]);
                b.fields[0] = message(&[field_i32(1, -1), field_varint(2, 1)]);
                b
            },
            "field 0 has var_type_sym -1, but the message has only 3 symbols",
        ),
        (
            {
                let mut b = Builder::default();
                let f = b.field(value("int32", "m_i"));
                b.listing("CFoo", 2, &[f, 5]);
                b
            },
            "serializer CFoo/2 lists field 5 at position 1, but the message has only 1 fields",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializers.push(field_varint(1, 7));
                b
            },
            "serializer 0 has serializer_name_sym 7, but the message has only 0 symbols",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializer("CFoo", vec![naming("CBar*", "m_pBar", "CBar")]);
                b.serializer("CBar", vec![value("int32", "m_i")]);
                b
            },
            "field 0 (m_pBar) uses the serializer CBar/0, which is not defined before it",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializer("CA", vec![value("int32", "m_i")]);
                b.serializer(
                    "CFoo",
                    vec![naming("CBase*", "m_pBase", "CA").alt("CMissing", 4)],
                );
                b
            },
            "field 1 (m_pBase) uses the serializer CMissing/4, which is not defined before it",
        ),
        (
            {
                let mut b = Builder::default();
                b.listing("CFoo", 1, &[]);
                b.listing("CBar", 1, &[]);
                b.listing("CFoo", 1, &[]);
                b
            },
            "serializers 0 and 2 are both CFoo/1",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializer("CFoo", vec![value("int\n32", "m_i")]);
                b
            },
            "field 0 (m_i): type name \"int\\n32\" contains a line break",
        ),
        (
            {
                let mut b = Builder::default();
                b.serializer("CFoo", vec![value("QAngle", "m_angle").bits(-3)]);
                b
            },
            "field 0 (m_angle): an angle cannot have -3 bits, only 0 to 32",
        ),
    ];
    for (b, expected) in bad_builders {
        assert_eq!(b.error().to_string(), expected);
    }
}

#[test]
fn limits_bound_symbols_fields_serializers_listings_and_alternatives() {
    let mut m = Builder::default();
    let a = m.field(value("int32", "m_a"));
    let b = m.field(value("int32", "m_b"));
    m.listing("CFoo", 0, &[a, b]);
    m.listing("CBar", 0, &[a, b]);
    let bytes = m.bytes();
    let decoded = FlattenedSerializer::decode(&bytes).unwrap();
    for (limits, expected) in [
        (
            Limits {
                max_symbols: 3,
                ..Limits::DEFAULT
            },
            "4 symbols, more than the limit of 3",
        ),
        (
            Limits {
                max_serializer_fields: 1,
                ..Limits::DEFAULT
            },
            "2 fields, more than the limit of 1",
        ),
        (
            Limits {
                max_serializers: 1,
                ..Limits::DEFAULT
            },
            "2 serializers, more than the limit of 1",
        ),
        (
            Limits {
                max_field_listings: 3,
                ..Limits::DEFAULT
            },
            "4 field listings, more than the limit of 3",
        ),
        (
            Limits {
                max_symbol_bytes: 3,
                ..Limits::DEFAULT
            },
            "symbol 0 is 5 bytes, above the 3 limit",
        ),
    ] {
        assert_eq!(
            Serializers::with_limits(&decoded, &limits)
                .unwrap_err()
                .to_string(),
            expected
        );
    }

    let mut poly = Builder::default();
    poly.serializer("CA", vec![]);
    poly.serializer(
        "CFoo",
        vec![naming("CBase*", "m_pBase", "CA").alt("CA", 0).alt("CA", 0)],
    );
    let pbytes = poly.bytes();
    let pdec = FlattenedSerializer::decode(&pbytes).unwrap();
    let limits = Limits {
        max_polymorphic_types: 2,
        ..Limits::DEFAULT
    };
    assert_eq!(
        Serializers::with_limits(&pdec, &limits)
            .unwrap_err()
            .to_string(),
        "3 polymorphic types of a field, more than the limit of 2"
    );
}

// --- classes & FlattenedSerializer extras ---

#[test]
fn classes_map_ids_bits_and_report_errors() {
    let s = two_serializers();
    let classes = try_classes_for(&s, &[(7, "CBar"), (2, "CFoo")], 8).unwrap();
    let c = classes.get(7).unwrap();
    assert_eq!(
        (c.id(), c.name(), c.serializer()),
        (7, "CBar", id(&s, "CBar"))
    );
    assert_eq!(classes.get(2).unwrap().name(), "CFoo");
    assert!(classes.get(3).is_none() && classes.get(8).is_none());
    assert_eq!(classes.len(), 2);
    assert!(!classes.is_empty());
    assert!(try_classes_for(&s, &[], 8).unwrap().is_empty());
    assert_eq!(classes.iter().map(|c| c.id()).collect::<Vec<_>>(), [2, 7]);

    assert_eq!(
        [1, 2, 3, 3229, 2047, 2048].map(|n| try_classes_for(&s, &[], n).unwrap().id_bits()),
        [1, 2, 2, 12, 11, 12]
    );

    type ClassErr<'a> = (&'a [(i32, &'a str)], i32, &'a str);
    let err_cases: &[ClassErr<'_>] = &[
        (
            &[],
            0,
            "the server states 0 classes, which is not a positive number",
        ),
        (
            &[(4, "CBaz")],
            8,
            "class 4 \"CBaz\" has no serializer CBaz/0",
        ),
        (
            &[(-1, "CFoo")],
            8,
            "class \"CFoo\" has the id -1, but ids are 0 to 65535",
        ),
        (
            &[(65536, "CFoo")],
            8,
            "class \"CFoo\" has the id 65536, but ids are 0 to 65535",
        ),
        (
            &[(1, "CFoo"), (1, "CBar")],
            8,
            "classes \"CFoo\" and \"CBar\" both have the id 1",
        ),
    ];
    for &(entries, max_classes, expected) in err_cases {
        assert_eq!(
            try_classes_for(&s, entries, max_classes)
                .unwrap_err()
                .to_string(),
            expected
        );
    }
}

#[test]
fn flattened_serializer_decodes_coord_size_params_and_enum_info() {
    let coord_params = message(&varints(&[
        (1, 14),
        (2, 5),
        (3, 11),
        (4, 3),
        (5, 11),
        (6, 20),
    ]));
    let field_entry = message(&[
        field_varint(1, 0),
        field_varint(2, 1),
        field_varint(9, 2),
        field_varint(12, 3),
        field_bytes(13, &field_varint(1, 1)),
    ]);
    let raw = message(&[
        text(2, "int32"),
        text(2, "m_iClip1"),
        text(2, "m_node"),
        text(2, "minusone"),
        field_bytes(3, &field_entry),
        field_bytes(4, &coord_params),
    ]);
    let fs = FlattenedSerializer::decode(&raw).unwrap();
    let params = fs.coord_size_params().unwrap().unwrap();
    fields!(
        params,
        coord_integer_bits = 14,
        coord_fractional_bits = 5,
        coord_integer_bits_mp = 11,
        coord_fractional_bits_mp = 3,
        normal_fractional_bits = 11,
        angle_bits = 20
    );
    let entry = fs.fields().next().unwrap().unwrap();
    fields!(entry, send_node_sym = 2, var_serializer_sym = 3);
    assert_eq!(
        entry.var_enum_info().unwrap().unwrap().is_signed_enum,
        Some(true)
    );
}

#[test]
fn r2_p2_8_ability_draft_heroes_named_length_resolves_to_12() {
    let mut b = Builder::default();
    b.serializer(
        "CDOTAGameRules",
        vec![value(
            "HeroID_t[DOTA_ABILITY_DRAFT_HEROES_PER_GAME]",
            "m_AbilityDraftHeroes",
        )],
    );
    let serializers = b.build();
    let id = serializers.find("CDOTAGameRules", 0).unwrap();
    let field = serializers.field(id, 0).unwrap();
    assert!(matches!(field.kind(), FieldKind::Array { length: 12, .. }));
}

#[test]
fn class_id_storage_accepts_exact_maximum_slot_under_custom_limit() {
    use dotadem::message::demo::ClassInfo;
    let serializers = two_serializers();
    let limits = Limits {
        max_classes: 3,
        ..Limits::DEFAULT
    };
    let bytes = field_bytes(1, &message(&[field_i32(1, 2), text(2, "CFoo")]));
    let info = ClassInfo::decode(&bytes).unwrap();
    let classes = dotadem::Classes::with_limits(&serializers, &info, 3, &limits).unwrap();
    assert_eq!(classes.get(2).unwrap().name(), "CFoo");
    assert_eq!(classes.get(0), None);
    assert_eq!(classes.len(), 1);

    let bytes = field_bytes(1, &message(&[field_i32(1, 3), text(2, "CFoo")]));
    let info = ClassInfo::decode(&bytes).unwrap();
    assert!(matches!(
        dotadem::Classes::with_limits(&serializers, &info, 3, &limits),
        Err(SerializerError::ClassId {
            id: 3,
            limit: 2,
            ..
        })
    ));
}

#[test]
fn symbol_limits_count_the_first_symbol_and_allow_exact_byte_length() {
    let raw = text(2, "alpha");
    let message = FlattenedSerializer::decode(&raw).unwrap();
    assert_eq!(
        Serializers::with_limits(
            &message,
            &Limits {
                max_symbols: 0,
                ..Limits::DEFAULT
            }
        )
        .unwrap_err(),
        SerializerError::Limit {
            what: "symbols",
            count: 1,
            limit: 0
        }
    );
    let layout = Serializers::with_limits(
        &message,
        &Limits {
            max_symbols: 1,
            max_symbol_bytes: 5,
            ..Limits::DEFAULT
        },
    )
    .unwrap();
    assert!(layout.is_empty());
}

#[test]
fn rune_time_sentinel_quirk_requires_both_extreme_bounds_and_exact_field_name() {
    let mut builder = Builder::default();
    builder.serializer(
        "CRunes",
        vec![
            value("float32", "m_flRuneTime")
                .bits(8)
                .range(-f32::MAX, f32::MAX),
            value("float32", "m_flRuneTime")
                .bits(8)
                .range(-f32::MAX, 1.0),
            value("float32", "m_flRuneTime")
                .bits(8)
                .range(0.0, f32::MAX),
        ],
    );
    let layout = builder.build();
    for (index, expected) in [
        (0, (0.0f32, 1.0f32)),
        (1, (-f32::MAX, 1.0)),
        (2, (0.0, f32::MAX)),
    ] {
        let decoder = field(&layout, "CRunes", index).decoder();
        let range = unwrap_pat!(decoder, Some(Decoder::Float(FloatDecoder::Quantized(q))) => q);
        assert_eq!((range.min(), range.max()), expected);
    }

    let mut unrelated = Builder::default();
    unrelated.serializer(
        "CRunes",
        vec![
            value("float32", "m_flAnotherTime")
                .bits(8)
                .range(-f32::MAX, f32::MAX),
        ],
    );
    assert!(matches!(unrelated.error(), SerializerError::Decoder { .. }));
}

#[test]
fn field_listing_equal_to_field_count_reports_the_listing_error() {
    let mut builder = Builder::default();
    builder.field(value("int32", "m_first"));
    builder.listing("CFoo", 7, &[0, 1]);
    assert_eq!(
        builder.error(),
        SerializerError::FieldIndex {
            serializer: "CFoo/7".into(),
            position: 1,
            index: 1,
            fields: 1
        }
    );
}
