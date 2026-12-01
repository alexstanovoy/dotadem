//! The field decoders on synthetic bit patterns: what each reads, where it stops and the exact
//! errors of malformed input; how a decoder is chosen for a type and an encoding.

mod common;

use common::*;
use dotadem::Fault;
use dotadem::bits::BitReader;
use dotadem::decoder::{
    Decoder, DecoderError, Encoding, FloatDecoder, MAX_BLOB_BYTES, MAX_STRING_BYTES, QAngleDecoder,
    Value, decode_field,
};
use dotadem::quantized::Quantized;

fn decode(decoder: Decoder, writer: &BitWriter) -> Result<Value, Fault> {
    let bytes = writer.finish();
    decode_field(&mut BitReader::new(&bytes), &decoder)
}

/// The value, and the bits left after it.
fn decode_with_rest(decoder: Decoder, writer: &BitWriter) -> (Value, u64) {
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    let value = decoder.decode(&mut reader).expect("the pattern is valid");
    (value, reader.bits_left())
}

fn bits(pattern: &[(u32, u32)]) -> BitWriter {
    let mut writer = BitWriter::default();
    for &(value, count) in pattern {
        writer.bits(value, count);
    }
    writer
}

fn varint_bits(value: u32) -> BitWriter {
    let mut writer = BitWriter::default();
    writer.varint32(value);
    writer
}

fn quantized(bits: u32, flags: u8, min: f32, max: f32) -> Quantized {
    Quantized::new(bits, flags, min, max).expect("the range can be represented")
}

// --- integers ---

#[test]
fn integer_decoders_read_bools_varints_and_fixed_widths() {
    let ten_ff = bits(&[
        (0xFF, 8),
        (0xFF, 8),
        (0xFF, 8),
        (0xFF, 8),
        (0xFF, 8),
        (0xFF, 8),
        (0xFF, 8),
        (0xFF, 8),
        (0xFF, 8),
        (0x01, 8),
    ]);
    let cases = [
        (Decoder::Bool, bits(&[(1, 1)]), Value::Bool(true)),
        (Decoder::Bool, bits(&[(0, 1)]), Value::Bool(false)),
        (Decoder::VarUnsigned32, varint_bits(300), Value::U32(300)),
        (
            Decoder::VarUnsigned32,
            varint_bits(u32::MAX),
            Value::U32(u32::MAX),
        ),
        // 35-bit varint drops bits above 32, matching the game reader.
        (
            Decoder::VarUnsigned32,
            bits(&[(0xFF, 8), (0xFF, 8), (0xFF, 8), (0xFF, 8), (0x1F, 8)]),
            Value::U32(u32::MAX),
        ),
        (Decoder::VarSigned64, bits(&[(5, 8)]), Value::I64(-3)),
        (Decoder::MinusOne, varint_bits(0), Value::I32(-1)),
        (Decoder::MinusOne, varint_bits(8), Value::I32(7)),
        (Decoder::Signed(8), bits(&[(0xFF, 8)]), Value::I32(-1)),
        (Decoder::Signed(8), bits(&[(0x80, 8)]), Value::I32(-128)),
        (Decoder::Signed(8), bits(&[(0x7F, 8)]), Value::I32(127)),
        (Decoder::Signed(4), bits(&[(0b1000, 4)]), Value::I32(-8)),
        (Decoder::Signed(32), bits(&[(u32::MAX, 32)]), Value::I32(-1)),
        (
            Decoder::Unsigned(32),
            bits(&[(0xDEAD_BEEF, 32)]),
            Value::U32(0xDEAD_BEEF),
        ),
        (
            Decoder::Fixed64,
            bits(&[(0x89AB_CDEF, 32), (0x0123_4567, 32)]),
            Value::U64(0x0123_4567_89AB_CDEF),
        ),
    ];
    for (decoder, writer, expected) in &cases {
        assert_eq!(decode(*decoder, writer), Ok(expected.clone()), "{decoder}");
    }
    assert_eq!(
        decode(Decoder::VarUnsigned64, &ten_ff),
        Ok(Value::U64(u64::MAX))
    );
    assert_eq!(
        decode(Decoder::VarSigned64, &ten_ff),
        Ok(Value::I64(i64::MIN))
    );
    // 65-bit varint loses the bit above 64.
    let mut sixty_five = bits(&[(0xFF, 8); 9]);
    sixty_five.bits(0x03, 8);
    assert_eq!(
        decode(Decoder::VarUnsigned64, &sixty_five),
        Ok(Value::U64(u64::MAX))
    );
    // Zigzag signed 32-bit varint.
    for (wire, expected) in [
        (0u32, 0i32),
        (1, -1),
        (2, 1),
        (3, -2),
        (4, 2),
        (u32::MAX - 1, i32::MAX),
        (u32::MAX, i32::MIN),
    ] {
        assert_eq!(
            decode(Decoder::VarSigned32, &varint_bits(wire)),
            Ok(Value::I32(expected)),
            "{wire}"
        );
    }
}

#[test]
fn truncated_varints_and_fixed_widths_stop_at_exact_bit_counts() {
    assert_eq!(
        decode_with_rest(Decoder::VarSigned32, &bits(&[(0xFF, 8); 6])),
        (Value::I32(0), 8)
    );
    assert_eq!(
        decode_with_rest(Decoder::VarUnsigned64, &bits(&[(0x80, 8); 11])),
        (Value::U64(0), 8)
    );
    assert_eq!(
        decode_with_rest(Decoder::Unsigned(8), &bits(&[(0xAB, 8), (0xFFFF, 16)])),
        (Value::U32(0xAB), 16)
    );
}

// --- strings and blobs ---

#[test]
fn string_and_blob_decoders_handle_terminators_raw_bytes_and_limits() {
    let mut w = BitWriter::default();
    w.bytes(b"abc\0").bits(0b101, 3);
    assert_eq!(
        decode_with_rest(Decoder::String, &w),
        (Value::String(b"abc"[..].into()), 8)
    );
    assert_eq!(
        decode(Decoder::String, &bits(&[(0, 8)])),
        Ok(Value::String([][..].into()))
    );
    let mut non_utf8 = BitWriter::default();
    non_utf8.bytes(&[0xFF, 0xFE, 0]);
    assert_eq!(
        decode(Decoder::String, &non_utf8),
        Ok(Value::String([0xFF, 0xFE][..].into()))
    );
    let mut long = BitWriter::default();
    long.bytes(&vec![b'x'; MAX_STRING_BYTES + 40]);
    assert_eq!(
        decode_with_rest(Decoder::String, &long),
        (Value::String(vec![b'x'; MAX_STRING_BYTES].into()), 40 * 8)
    );

    let mut unaligned = BitWriter::default();
    unaligned.bits(1, 3).varint32(3).bytes(&[7, 8, 9]);
    let raw = unaligned.finish();
    let mut reader = BitReader::new(&raw);
    reader.read_bits(3).unwrap();
    assert_eq!(
        Decoder::Blob.decode(&mut reader),
        Ok(Value::Blob([7, 8, 9][..].into()))
    );

    // Errors: unterminated string, oversized blob, truncated blob.
    let mut short_str = BitWriter::default();
    short_str.bytes(b"abc");
    let mut short_blob = BitWriter::default();
    short_blob.varint32(5).bytes(&[1, 2]);
    for (decoder, writer, expected) in [
        (
            Decoder::String,
            short_str,
            "bits needs 8 bits but only 0 are left",
        ),
        (
            Decoder::Blob,
            varint_bits(MAX_BLOB_BYTES as u32 + 1),
            "binary field is 1048577 bytes, above the 1048576 limit",
        ),
        (
            Decoder::Blob,
            short_blob,
            "bytes needs 40 bits but only 16 are left",
        ),
    ] {
        assert_eq!(decode(decoder, &writer).unwrap_err().to_string(), expected);
    }
}

// --- floats and coords ---

#[test]
fn noscale_and_coord_floats_decode_bits_parts_and_signs() {
    let noscale = Decoder::Float(FloatDecoder::NoScale);
    assert_eq!(
        decode(noscale, &bits(&[(1.5f32.to_bits(), 32)])),
        Ok(Value::F32(1.5))
    );
    let nan = 0x7FC0_1234;
    let Ok(Value::F32(val)) = decode(noscale, &bits(&[(nan, 32)])) else {
        panic!("a float");
    };
    assert_eq!(val.to_bits(), nan, "a NaN keeps its payload");

    assert_eq!(
        decode_with_rest(
            Decoder::Float(FloatDecoder::Coord),
            &bits(&[(0, 2), (0xFF, 8)])
        ),
        (Value::F32(0.0), 14)
    );
    let coord_cases: &[(&[(u32, u32)], u32)] = &[
        (&[(1, 1), (0, 1), (0, 1), (9, 14)], 10.0f32.to_bits()),
        (&[(0, 1), (1, 1), (1, 1), (3, 5)], (-0.09375f32).to_bits()),
        (
            &[(1, 1), (1, 1), (0, 1), (99, 14), (16, 5)],
            100.5f32.to_bits(),
        ),
        (&[(0, 1), (1, 1), (1, 1), (0, 5)], (-0.0f32).to_bits()),
        (
            &[(1, 1), (1, 1), (0, 1), (16383, 14), (31, 5)],
            (16384.0f32 + 31.0 / 32.0).to_bits(),
        ),
    ];
    for &(pattern, expected_bits) in coord_cases {
        let Ok(Value::F32(v)) = decode(Decoder::Float(FloatDecoder::Coord), &bits(pattern)) else {
            panic!("a float");
        };
        assert_eq!(v.to_bits(), expected_bits);
    }
}

// --- quantized floats ---

fn quantized_value(q: Quantized, pattern: &[(u32, u32)]) -> f32 {
    let Ok(Value::F32(value)) = decode(Decoder::Float(FloatDecoder::Quantized(q)), &bits(pattern))
    else {
        panic!("a float");
    };
    value
}

#[test]
fn quantized_floats_adjust_ranges_flags_and_integers() {
    let q8 = quantized(8, 0, 0.0, 255.0);
    assert_eq!(q8.multiplier(), 1.0 / 255.0);
    assert_eq!(quantized_value(q8, &[(0, 8)]), 0.0);
    assert!((quantized_value(q8, &[(255, 8)]) - 255.0).abs() < 1e-4);

    let q10 = quantized(10, 0, -4.0, 4.0);
    assert_eq!(quantized_value(q10, &[(0, 10)]), -4.0);
    assert!((quantized_value(q10, &[(1023, 10)]) - 4.0).abs() < 1e-5);

    let q13 = quantized(13, 0, 0.0, 256.0);
    let expected = (q13.max() - 0.0) * (1234.0f32 * q13.multiplier());
    assert_eq!(
        quantized_value(q13, &[(1234, 13)]).to_bits(),
        expected.to_bits()
    );

    // Round down shrinks range by one step and drops unneeded flag; 13-bit matches Clarity.
    let rd = quantized(8, 1, 0.0, 1.0);
    assert_eq!((rd.min(), rd.max(), rd.flags()), (0.0, 0.99609375, 0));
    let c13 = quantized(13, 1, 0.0, 256.0);
    assert_eq!(
        (
            c13.min().to_bits(),
            c13.max().to_bits(),
            c13.multiplier().to_bits(),
            c13.flags()
        ),
        (0x0000_0000, 0x437f_f800, 0x3900_0400, 0)
    );

    // Round up raises minimum and keeps flag bit.
    let ru = quantized(8, 2, 0.0, 60.0);
    assert_eq!((ru.min(), ru.max(), ru.flags()), (0.234375, 60.0, 2));
    assert_eq!(quantized_value(ru, &[(1, 1)]), 60.0);
    assert_eq!(quantized_value(ru, &[(0, 1), (0, 8)]), 0.234375);

    // Zero-exactly flag kept only when strictly inside range.
    let z_in = quantized(8, 4, -1.0, 1.0);
    assert_eq!(z_in.flags(), 4);
    assert_eq!(quantized_value(z_in, &[(1, 1)]), 0.0);
    assert_eq!(quantized_value(z_in, &[(0, 1), (0, 8)]), -1.0);
    let z_out = quantized(8, 4, 1.0, 2.0);
    assert_eq!(z_out.flags(), 0);
    assert_eq!(quantized_value(z_out, &[(0, 8)]), 1.0);
    let z_min = quantized(8, 4, 0.0, 1.0);
    assert_eq!((z_min.max(), z_min.flags()), (1.0, 0));

    // Integers-exactly flag.
    let ie = quantized(7, 8, 0.0, 100.0);
    assert_eq!(
        (ie.min(), ie.max(), ie.bits(), ie.flags()),
        (0.0, 1.984375, 7, 8)
    );
    let ie_rev = quantized(3, 8, 100.0, 0.0);
    assert_eq!(
        (ie_rev.bits(), ie_rev.min(), ie_rev.max()),
        (7, 100.0, 227.0)
    );
}

#[test]
fn quantized_float_errors_and_truncation() {
    assert_eq!(
        Quantized::new(0, 0, 0.0, 1.0).unwrap_err().to_string(),
        "a quantized float cannot have 0 bits, only 1 to 31"
    );
    assert_eq!(
        Quantized::new(32, 0, 0.0, 1.0).unwrap_err(),
        DecoderError::QuantizedBits { bits: 32 }
    );
    assert_eq!(
        Quantized::new(8, 0, 0.0, f32::INFINITY)
            .unwrap_err()
            .to_string(),
        "a quantized float of 8 bits cannot represent the range 0 to inf"
    );
    assert_eq!(
        Quantized::new(8, 0, f32::NAN, 1.0).unwrap_err().to_string(),
        "a quantized float of 8 bits cannot represent the range NaN to 1"
    );
    assert!(Quantized::new(8, 0, 0.0, f32::NEG_INFINITY).is_err());
    // Finite bounds whose span overflows single precision under rounding / integer-exact flags
    // must be rejected instead of producing non-finite bounds or NaN multipliers.
    assert!(matches!(
        Quantized::new(8, 0x0A, -2.0e38, 2.0e38),
        Err(DecoderError::QuantizedRange { .. })
    ));
    assert!(matches!(
        Quantized::new(8, 0x01, -2.0e38, 2.0e38),
        Err(DecoderError::QuantizedRange { .. })
    ));

    let decoder = Decoder::Float(FloatDecoder::Quantized(quantized(8, 2, 0.0, 60.0)));
    assert_eq!(
        decode(decoder, &bits(&[(0, 1)])).unwrap_err().to_string(),
        "bits needs 8 bits but only 7 are left"
    );
}

// --- angles, vectors, pointers ---

#[test]
fn angle_decoders_cover_all_encodings() {
    type Pattern<'a> = &'a [(u32, u32)];
    let cases: &[(QAngleDecoder, Pattern<'_>, [f32; 3])] = &[
        (
            QAngleDecoder::Bits(8),
            &[(64, 8), (0, 8), (255, 8)],
            [90.0, 0.0, 358.59375],
        ),
        (
            QAngleDecoder::Bits(31),
            &[(1 << 30, 31), (0, 31), (0, 31)],
            [-180.0, 0.0, 0.0],
        ),
        (
            QAngleDecoder::Coords,
            &[
                (1, 1),
                (0, 1),
                (1, 1),
                (1, 1),
                (0, 1),
                (0, 1),
                (9, 14),
                (0, 1),
                (1, 1),
                (1, 1),
                (3, 5),
            ],
            [10.0, 0.0, -0.09375],
        ),
        (
            QAngleDecoder::Precise,
            &[(0, 1), (1, 1), (0, 1), (1 << 19, 20)],
            [0.0, 180.0, 0.0],
        ),
        (
            QAngleDecoder::NoScale,
            &[
                (1.0f32.to_bits(), 32),
                (2.0f32.to_bits(), 32),
                (3.0f32.to_bits(), 32),
            ],
            [1.0, 2.0, 3.0],
        ),
        (
            QAngleDecoder::PitchYaw(8),
            &[(32, 8), (192, 8)],
            [45.0, 270.0, 0.0],
        ),
        (
            QAngleDecoder::PitchYaw(0),
            &[(1.5f32.to_bits(), 32), (2.5f32.to_bits(), 32)],
            [1.5, 2.5, 0.0],
        ),
        (
            QAngleDecoder::PitchYaw(32),
            &[(1.5f32.to_bits(), 32), (2.5f32.to_bits(), 32)],
            [1.5, 2.5, 0.0],
        ),
    ];
    for &(decoder, pattern, expected) in cases {
        assert_eq!(
            decode(Decoder::QAngle(decoder), &bits(pattern)),
            Ok(Value::Vector3(expected)),
            "{decoder:?}"
        );
    }
}

#[test]
fn vector_and_normal_vector_decoders() {
    assert_eq!(
        decode(
            Decoder::Vector {
                dimensions: 3,
                element: FloatDecoder::NoScale
            },
            &bits(&[
                (1.0f32.to_bits(), 32),
                (2.0f32.to_bits(), 32),
                (3.0f32.to_bits(), 32)
            ])
        ),
        Ok(Value::Vector3([1.0, 2.0, 3.0]))
    );
    let one = [(1, 1), (0, 1), (0, 1), (0, 14)];
    let pattern: Vec<_> = std::iter::repeat_n(one, 4).flatten().collect();
    assert_eq!(
        decode(
            Decoder::Vector {
                dimensions: 2,
                element: FloatDecoder::Coord
            },
            &bits(&pattern)
        ),
        Ok(Value::Vector2([1.0, 1.0]))
    );
    assert_eq!(
        decode(
            Decoder::Vector {
                dimensions: 4,
                element: FloatDecoder::Coord
            },
            &bits(&pattern)
        ),
        Ok(Value::Vector4([1.0; 4]))
    );

    assert_eq!(
        decode(Decoder::VectorNormal, &bits(&[(0, 2), (0, 1)])),
        Ok(Value::Vector3([0.0, 0.0, 1.0]))
    );
    assert_eq!(
        decode(Decoder::VectorNormal, &bits(&[(0, 2), (1, 1)])),
        Ok(Value::Vector3([0.0, 0.0, -1.0]))
    );
    let Ok(Value::Vector3([x, y, z])) = decode(
        Decoder::VectorNormal,
        &bits(&[
            (1, 1),
            (1, 1),
            (0, 1),
            (1023, 11),
            (1, 1),
            (2047, 11),
            (1, 1),
        ]),
    ) else {
        panic!("a vector");
    };
    assert_eq!(x, 1023.0 * (1.0 / 2047.0));
    assert_eq!(y, -(2047.0 * (1.0 / 2047.0)));
    assert_eq!(z.to_bits(), (-0.0f32).to_bits());

    let Ok(Value::Vector3([x, _, z])) = decode(
        Decoder::VectorNormal,
        &bits(&[(1, 1), (0, 1), (0, 1), (1023, 11), (1, 1)]),
    ) else {
        panic!("a vector");
    };
    assert!(((x * x + z * z) - 1.0).abs() < 1e-6 && z < 0.0, "{x} {z}");
}

#[test]
fn pointer_and_polymorphic_pointer_decoders() {
    assert_eq!(
        decode(Decoder::Pointer, &bits(&[(1, 1)])),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        decode_with_rest(
            Decoder::PolymorphicPointer { types: 3 },
            &bits(&[(0, 1), (0xFF, 7)])
        ),
        (Value::Pointer(None), 7)
    );
    let mut set = BitWriter::default();
    set.bits(1, 1).ubitvar(2);
    assert_eq!(
        decode(Decoder::PolymorphicPointer { types: 3 }, &set),
        Ok(Value::Pointer(Some(2)))
    );
    let mut oob = BitWriter::default();
    oob.bits(1, 1).ubitvar(3);
    assert_eq!(
        decode(Decoder::PolymorphicPointer { types: 3 }, &oob)
            .unwrap_err()
            .to_string(),
        "polymorphic pointer selects type 3, but it has 3"
    );
}

// --- truncation ---

#[test]
fn every_decoder_reports_an_empty_stream_with_the_bits_it_needs() {
    let float = FloatDecoder::NoScale;
    let cases = [
        (Decoder::Bool, "bits needs 1 bits but only 0 are left"),
        (
            Decoder::VarUnsigned32,
            "bits needs 8 bits but only 0 are left",
        ),
        (
            Decoder::VarSigned64,
            "bits needs 8 bits but only 0 are left",
        ),
        (Decoder::MinusOne, "bits needs 8 bits but only 0 are left"),
        (
            Decoder::Unsigned(8),
            "bits needs 8 bits but only 0 are left",
        ),
        (Decoder::Fixed64, "bits needs 32 bits but only 0 are left"),
        (Decoder::String, "bits needs 8 bits but only 0 are left"),
        (
            Decoder::Float(float),
            "bits needs 32 bits but only 0 are left",
        ),
        (
            Decoder::QAngle(QAngleDecoder::Precise),
            "bits needs 1 bits but only 0 are left",
        ),
        (
            Decoder::Vector {
                dimensions: 3,
                element: float,
            },
            "bits needs 32 bits but only 0 are left",
        ),
        (
            Decoder::VectorNormal,
            "bits needs 1 bits but only 0 are left",
        ),
        (Decoder::Pointer, "bits needs 1 bits but only 0 are left"),
        (
            Decoder::PolymorphicPointer { types: 2 },
            "bits needs 1 bits but only 0 are left",
        ),
    ];
    for (decoder, message) in cases {
        let fault = decoder.decode(&mut BitReader::new(&[])).unwrap_err();
        assert_eq!(fault.to_string(), message, "{decoder}");
    }
}

// --- choosing a decoder ---

fn resolve(base_type: &str, encoding: Encoding<'_>) -> Result<Decoder, DecoderError> {
    Decoder::resolve(&encoding, base_type)
}

#[test]
fn default_encoding_resolves_every_known_and_unknown_base_type() {
    let cases = [
        ("uint8", Decoder::VarUnsigned32),
        ("uint16", Decoder::VarUnsigned32),
        ("uint32", Decoder::VarUnsigned32),
        ("uint64", Decoder::VarUnsigned64),
        ("int8", Decoder::VarSigned32),
        ("int16", Decoder::VarSigned32),
        ("int32", Decoder::VarSigned32),
        ("int64", Decoder::VarSigned64),
        ("bool", Decoder::Bool),
        ("CHandle", Decoder::VarUnsigned32),
        ("CEntityHandle", Decoder::VarUnsigned32),
        ("CGameSceneNodeHandle", Decoder::VarUnsigned32),
        ("CBaseVRHandAttachmentHandle", Decoder::VarUnsigned32),
        ("CUtlStringToken", Decoder::VarUnsigned32),
        ("Color", Decoder::VarUnsigned32),
        ("color32", Decoder::VarUnsigned32),
        ("CStrongHandle", Decoder::VarUnsigned64),
        ("ResourceId_t", Decoder::VarUnsigned64),
        ("HeroFacetKey_t", Decoder::VarUnsigned64),
        ("MatchID_t", Decoder::VarUnsigned64),
        ("itemid_t", Decoder::VarUnsigned64),
        ("ButtonBitMask_t", Decoder::VarUnsigned64),
        ("TakeDamageFlags_t", Decoder::VarUnsigned64),
        ("HeroID_t", Decoder::VarSigned32),
        ("AbilityID_t", Decoder::VarUnsigned32),
        ("PlayerID_t", Decoder::VarUnsigned32),
        ("CUtlSymbolLarge", Decoder::String),
        ("char", Decoder::String),
        ("CUtlString", Decoder::String),
        ("CGlobalSymbol", Decoder::String),
        ("CUtlBinaryBlock", Decoder::Blob),
        ("HSequence", Decoder::MinusOne),
        ("GameTime_t", Decoder::Float(FloatDecoder::NoScale)),
        ("BloodType", Decoder::Unsigned(8)),
        ("ECourierState", Decoder::VarUnsigned32),
    ];
    for (base_type, decoder) in cases {
        assert_eq!(
            resolve(base_type, Encoding::default()),
            Ok(decoder),
            "{base_type}"
        );
    }
}

#[test]
fn encoders_and_bit_counts_select_expected_decoders() {
    let enc = |encoder, bit_count| Encoding {
        encoder,
        bit_count,
        ..Encoding::default()
    };
    let cases = [
        ("int8", enc(Some("fixed8"), None), Decoder::Signed(8)),
        ("uint8", enc(Some("fixed8"), None), Decoder::Unsigned(8)),
        ("uint32", enc(Some("fixed8"), None), Decoder::Unsigned(8)),
        ("uint64", enc(Some("fixed64"), None), Decoder::Fixed64),
        (
            "float32",
            enc(None, Some(8)),
            Decoder::Float(FloatDecoder::Quantized(quantized(8, 0, 0.0, 1.0))),
        ),
        (
            "CNetworkedQuantizedFloat",
            Encoding {
                bit_count: Some(8),
                flags: Some(0x10 | 2),
                low_value: Some(0.0),
                high_value: Some(60.0),
                ..Encoding::default()
            },
            Decoder::Float(FloatDecoder::Quantized(quantized(8, 2, 0.0, 60.0))),
        ),
        (
            "float32",
            enc(Some("coord"), Some(8)),
            Decoder::Float(FloatDecoder::Coord),
        ),
        (
            "Vector",
            enc(Some("coord"), None),
            Decoder::Vector {
                dimensions: 3,
                element: FloatDecoder::Coord,
            },
        ),
        (
            "VectorWS",
            enc(Some("coord"), None),
            Decoder::Vector {
                dimensions: 3,
                element: FloatDecoder::Coord,
            },
        ),
        (
            "Vector2D",
            enc(Some("coord"), None),
            Decoder::Vector {
                dimensions: 2,
                element: FloatDecoder::Coord,
            },
        ),
        (
            "Vector4D",
            enc(Some("coord"), None),
            Decoder::Vector {
                dimensions: 4,
                element: FloatDecoder::Coord,
            },
        ),
        (
            "Quaternion",
            enc(Some("coord"), None),
            Decoder::Vector {
                dimensions: 4,
                element: FloatDecoder::Coord,
            },
        ),
        ("Vector", enc(Some("normal"), None), Decoder::VectorNormal),
        (
            "Vector2D",
            enc(Some("normal"), None),
            Decoder::Vector {
                dimensions: 2,
                element: FloatDecoder::NoScale,
            },
        ),
        (
            "QAngle",
            enc(None, None),
            Decoder::QAngle(QAngleDecoder::Coords),
        ),
        (
            "QAngle",
            enc(None, Some(13)),
            Decoder::QAngle(QAngleDecoder::Bits(13)),
        ),
        (
            "QAngle",
            enc(None, Some(32)),
            Decoder::QAngle(QAngleDecoder::NoScale),
        ),
        (
            "QAngle",
            enc(Some("qangle_precise"), None),
            Decoder::QAngle(QAngleDecoder::Precise),
        ),
        (
            "QAngle",
            enc(Some("qangle_precise"), Some(32)),
            Decoder::QAngle(QAngleDecoder::NoScale),
        ),
        (
            "QAngle",
            enc(Some("qangle_pitch_yaw"), Some(8)),
            Decoder::QAngle(QAngleDecoder::PitchYaw(8)),
        ),
        (
            "QAngle",
            enc(Some("qangle_pitch_yaw"), Some(32)),
            Decoder::QAngle(QAngleDecoder::PitchYaw(32)),
        ),
    ];
    for (base_type, encoding, expected) in cases {
        assert_eq!(
            resolve(base_type, encoding),
            Ok(expected),
            "{base_type} {encoding:?}"
        );
    }

    for bit_count in [None, Some(0), Some(-1), Some(32), Some(40)] {
        let encoding = Encoding {
            bit_count,
            low_value: Some(0.0),
            high_value: Some(10.0),
            ..Encoding::default()
        };
        assert_eq!(
            resolve("float32", encoding),
            Ok(Decoder::Float(FloatDecoder::NoScale)),
            "{bit_count:?}"
        );
    }
}

#[test]
fn invalid_encodings_report_specific_errors() {
    let cases = [
        (
            "QAngle",
            Encoding {
                bit_count: Some(-3),
                ..Encoding::default()
            },
            "an angle cannot have -3 bits, only 0 to 32",
        ),
        (
            "QAngle",
            Encoding {
                encoder: Some("qangle_pitch_yaw"),
                bit_count: Some(33),
                ..Encoding::default()
            },
            "a pitch and yaw angle cannot have 33 bits, only 0 to 32",
        ),
        (
            "float32",
            Encoding {
                bit_count: Some(8),
                high_value: Some(f32::INFINITY),
                ..Encoding::default()
            },
            "a quantized float of 8 bits cannot represent the range 0 to inf",
        ),
    ];
    for (base_type, encoding, expected) in cases {
        assert_eq!(
            resolve(base_type, encoding).unwrap_err().to_string(),
            expected
        );
    }
}

// --- how decoders are written ---

#[test]
fn decoders_display_their_parameters() {
    let quantized = Decoder::Float(FloatDecoder::Quantized(quantized(13, 1, 0.0, 256.0)));
    let cases = [
        (Decoder::Bool, "bool"),
        (Decoder::VarUnsigned32, "varuint32"),
        (Decoder::VarSigned32, "varsint32"),
        (Decoder::VarUnsigned64, "varuint64"),
        (Decoder::VarSigned64, "varsint64"),
        (Decoder::MinusOne, "varuint32_minus_one"),
        (Decoder::Unsigned(8), "uint:8"),
        (Decoder::Signed(8), "sint:8"),
        (Decoder::Fixed64, "uint64:64"),
        (Decoder::String, "string"),
        (Decoder::Blob, "blob"),
        (Decoder::Float(FloatDecoder::NoScale), "float32"),
        (Decoder::Float(FloatDecoder::Coord), "coord"),
        (
            quantized,
            "quantized:bits=13,flags=0,min=0x00000000,max=0x437ff800,multiplier=0x39000400",
        ),
        (Decoder::QAngle(QAngleDecoder::NoScale), "qangle_noscale"),
        (Decoder::QAngle(QAngleDecoder::Precise), "qangle_precise"),
        (Decoder::QAngle(QAngleDecoder::Coords), "qangle"),
        (Decoder::QAngle(QAngleDecoder::Bits(13)), "qangle_bits:13"),
        (
            Decoder::QAngle(QAngleDecoder::PitchYaw(8)),
            "qangle_pitch_yaw:8",
        ),
        (
            Decoder::Vector {
                dimensions: 3,
                element: FloatDecoder::Coord,
            },
            "vector:3(coord)",
        ),
        (Decoder::VectorNormal, "vector_normal"),
        (Decoder::Pointer, "pointer"),
        (
            Decoder::PolymorphicPointer { types: 2 },
            "polymorphic_pointer",
        ),
    ];
    for (decoder, text) in cases {
        assert_eq!(decoder.to_string(), text);
    }
}

fn varint64_bits(value: u64) -> BitWriter {
    let mut writer = BitWriter::default();
    for byte in varint(value) {
        writer.bits(u32::from(byte), 8);
    }
    writer
}

#[test]
fn match_id_and_item_id_decode_64_bit_values_without_misaligning_bitstream() {
    let match_id_decoder = resolve("MatchID_t", Encoding::default()).unwrap();
    let item_id_decoder = resolve("itemid_t", Encoding::default()).unwrap();
    assert_eq!(match_id_decoder, Decoder::VarUnsigned64);
    assert_eq!(item_id_decoder, Decoder::VarUnsigned64);

    for match_id in [0x0000_0002_1ebf_20e2u64, 0x0000_0002_1ec4_ac07u64] {
        let mut writer = varint64_bits(match_id);
        writer.varint32(0x1234_5678);
        let raw = writer.finish();
        let mut reader = BitReader::new(&raw);
        assert_eq!(
            match_id_decoder.decode(&mut reader),
            Ok(Value::U64(match_id))
        );
        assert_eq!(
            Decoder::VarUnsigned32.decode(&mut reader),
            Ok(Value::U32(0x1234_5678))
        );
    }

    // A >32-bit itemid_t uses >5 varint bytes; VarUnsigned64 preserves both value and alignment.
    let item_id = (1u64 << 42) | 0xCAFE_BABEu64;
    let mut writer = varint64_bits(item_id);
    writer.varint32(99);
    let raw = writer.finish();
    let mut reader = BitReader::new(&raw);
    assert_eq!(item_id_decoder.decode(&mut reader), Ok(Value::U64(item_id)));
    assert_eq!(
        Decoder::VarUnsigned32.decode(&mut reader),
        Ok(Value::U32(99))
    );
}

#[test]
fn zigzag_helper_and_strict_string_decoder_handle_edge_cases() {
    for (raw, expected) in [
        (0u32, 0i32),
        (1, -1),
        (84, 42),
        (676, 338),
        (u32::MAX - 1, i32::MAX),
        (u32::MAX, i32::MIN),
    ] {
        assert_eq!(Value::U32(raw).as_zigzag_i32(), Some(expected), "{raw}");
    }
    assert_eq!(Value::I32(1).as_zigzag_i32(), None);

    let mut exact = BitWriter::default();
    exact.bytes(&vec![b'a'; MAX_STRING_BYTES - 1]).bits(0, 8);
    let raw = exact.finish();
    assert_eq!(
        Decoder::String.decode_strict(&mut BitReader::new(&raw)),
        Ok(Value::String(vec![b'a'; MAX_STRING_BYTES - 1].into()))
    );

    let mut unterminated = BitWriter::default();
    unterminated.bytes(&vec![b'x'; MAX_STRING_BYTES + 8]);
    let raw = unterminated.finish();
    assert_eq!(
        Decoder::String
            .decode_strict(&mut BitReader::new(&raw))
            .unwrap_err()
            .to_string(),
        "string field is not terminated within the 512 byte limit"
    );

    assert_eq!(Value::Vector2([1.0, 2.0]).as_vector2(), Some([1.0, 2.0]));
    assert_eq!(Value::Vector3([1.0, 2.0, 3.0]).as_vector2(), None);
    assert_eq!(
        Value::Vector4([1.0, 2.0, 3.0, 4.0]).as_vector4(),
        Some([1.0, 2.0, 3.0, 4.0])
    );
    assert_eq!(Value::Vector3([1.0, 2.0, 3.0]).as_vector4(), None);
    assert_eq!(Value::Pointer(Some(2)).as_pointer(), Some(Some(2)));
    assert_eq!(Value::Pointer(None).as_pointer(), Some(None));
    assert_eq!(Value::Bool(true).as_pointer(), None);
}
