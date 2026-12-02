//! The field decoders on synthetic bit patterns: what each reads, where it stops and the exact
//! errors of malformed input; how a decoder is chosen for a type and an encoding.

mod common;

use common::*;
use dotadem::Fault;
use dotadem::bits::BitReader;
use dotadem::decoder::{
    Decoder as D, DecoderError, Encoding, FloatDecoder as F, MAX_BLOB_BYTES, MAX_STRING_BYTES,
    QAngleDecoder as Q, Value as V, decode_field,
};
use dotadem::quantized::Quantized;

fn decode(decoder: D, writer: &BitWriter) -> Result<V, Fault> {
    let bytes = writer.finish();
    decode_field(&mut BitReader::new(&bytes), &decoder)
}

fn decode_with_rest(decoder: D, writer: &BitWriter) -> (V, u64) {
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

fn vec_dec(dimensions: u8, element: F) -> D {
    D::Vector {
        dimensions,
        element,
    }
}

fn resolve(base_type: &str, encoding: Encoding<'_>) -> Result<D, DecoderError> {
    D::resolve(&encoding, base_type)
}

// --- integers ---

#[test]
fn integer_decoders_read_bools_varints_and_fixed_widths() {
    let mut ten_ff = bits(&[(0xFF, 8); 9]);
    ten_ff.bits(0x01, 8);
    let cases = [
        (D::Bool, bits(&[(1, 1)]), V::Bool(true)),
        (D::Bool, bits(&[(0, 1)]), V::Bool(false)),
        (D::VarUnsigned32, varint_bits(300), V::U32(300)),
        (D::VarUnsigned32, varint_bits(u32::MAX), V::U32(u32::MAX)),
        // 35-bit varint drops bits above 32, matching the game reader.
        (
            D::VarUnsigned32,
            bits(&[(0xFF, 8), (0xFF, 8), (0xFF, 8), (0xFF, 8), (0x1F, 8)]),
            V::U32(u32::MAX),
        ),
        (D::VarSigned64, bits(&[(5, 8)]), V::I64(-3)),
        (D::MinusOne, varint_bits(0), V::I32(-1)),
        (D::MinusOne, varint_bits(8), V::I32(7)),
        (D::Signed(8), bits(&[(0xFF, 8)]), V::I32(-1)),
        (D::Signed(8), bits(&[(0x80, 8)]), V::I32(-128)),
        (D::Signed(8), bits(&[(0x7F, 8)]), V::I32(127)),
        (D::Signed(4), bits(&[(0b1000, 4)]), V::I32(-8)),
        (D::Signed(32), bits(&[(u32::MAX, 32)]), V::I32(-1)),
        (
            D::Unsigned(32),
            bits(&[(0xDEAD_BEEF, 32)]),
            V::U32(0xDEAD_BEEF),
        ),
        (
            D::Fixed64,
            bits(&[(0x89AB_CDEF, 32), (0x0123_4567, 32)]),
            V::U64(0x0123_4567_89AB_CDEF),
        ),
    ];
    for (decoder, writer, expected) in &cases {
        assert_eq!(decode(*decoder, writer), Ok(expected.clone()), "{decoder}");
    }
    assert_eq!(decode(D::VarUnsigned64, &ten_ff), Ok(V::U64(u64::MAX)));
    assert_eq!(decode(D::VarSigned64, &ten_ff), Ok(V::I64(i64::MIN)));

    let mut sixty_five = bits(&[(0xFF, 8); 9]);
    sixty_five.bits(0x03, 8);
    assert_eq!(decode(D::VarUnsigned64, &sixty_five), Ok(V::U64(u64::MAX)));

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
            decode(D::VarSigned32, &varint_bits(wire)),
            Ok(V::I32(expected)),
            "{wire}"
        );
    }
}

#[test]
fn truncated_varints_and_fixed_widths_stop_at_exact_bit_counts() {
    assert_eq!(
        decode_with_rest(D::VarSigned32, &bits(&[(0xFF, 8); 6])),
        (V::I32(0), 8)
    );
    assert_eq!(
        decode_with_rest(D::VarUnsigned64, &bits(&[(0x80, 8); 11])),
        (V::U64(0), 8)
    );
    assert_eq!(
        decode_with_rest(D::Unsigned(8), &bits(&[(0xAB, 8), (0xFFFF, 16)])),
        (V::U32(0xAB), 16)
    );
}

// --- strings and blobs ---

#[test]
fn string_and_blob_decoders_handle_terminators_raw_bytes_and_limits() {
    let mut w = BitWriter::default();
    w.bytes(b"abc\0").bits(0b101, 3);
    assert_eq!(
        decode_with_rest(D::String, &w),
        (V::String(b"abc"[..].into()), 8)
    );
    assert_eq!(
        decode(D::String, &bits(&[(0, 8)])),
        Ok(V::String([][..].into()))
    );
    let mut non_utf8 = BitWriter::default();
    non_utf8.bytes(&[0xFF, 0xFE, 0]);
    assert_eq!(
        decode(D::String, &non_utf8),
        Ok(V::String([0xFF, 0xFE][..].into()))
    );
    let mut long = BitWriter::default();
    long.bytes(&vec![b'x'; MAX_STRING_BYTES + 40]).bits(0, 8);
    assert_eq!(
        decode_with_rest(D::String, &long),
        (V::String(vec![b'x'; MAX_STRING_BYTES].into()), 0)
    );

    let mut unaligned = BitWriter::default();
    unaligned.bits(1, 3).varint32(3).bytes(&[7, 8, 9]);
    let raw = unaligned.finish();
    let mut reader = BitReader::new(&raw);
    reader.read_bits(3).unwrap();
    assert_eq!(
        D::Blob.decode(&mut reader),
        Ok(V::Blob([7, 8, 9][..].into()))
    );

    let mut short_str = BitWriter::default();
    short_str.bytes(b"abc");
    let mut short_blob = BitWriter::default();
    short_blob.varint32(5).bytes(&[1, 2]);
    for (decoder, writer, expected) in [
        (
            D::String,
            short_str,
            "bits needs 8 bits but only 0 are left",
        ),
        (
            D::Blob,
            varint_bits(MAX_BLOB_BYTES as u32 + 1),
            "binary field is 1048577 bytes, above the 1048576 limit",
        ),
        (
            D::Blob,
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
    let noscale = D::Float(F::NoScale);
    assert_eq!(
        decode(noscale, &bits(&[(1.5f32.to_bits(), 32)])),
        Ok(V::F32(1.5))
    );
    let nan = 0x7FC0_1234;
    let val = unwrap_pat!(decode(noscale, &bits(&[(nan, 32)])), Ok(V::F32(v)) => v);
    assert_eq!(val.to_bits(), nan, "a NaN keeps its payload");

    assert_eq!(
        decode_with_rest(D::Float(F::Coord), &bits(&[(0, 2), (0xFF, 8)])),
        (V::F32(0.0), 14)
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
        let v = unwrap_pat!(decode(D::Float(F::Coord), &bits(pattern)), Ok(V::F32(v)) => v);
        assert_eq!(v.to_bits(), expected_bits);
    }
}

// --- quantized floats ---

fn quantized_value(q: Quantized, pattern: &[(u32, u32)]) -> f32 {
    unwrap_pat!(decode(D::Float(F::Quantized(q)), &bits(pattern)), Ok(V::F32(v)) => v)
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
    assert_eq!((z_out.flags(), quantized_value(z_out, &[(0, 8)])), (0, 1.0));
    let z_min = quantized(8, 4, 0.0, 1.0);
    assert_eq!((z_min.max(), z_min.flags()), (0.99609375, 0));

    // Integers-exactly flag (`(int)high - (int)low`, clamped to at least 1).
    let ie = quantized(7, 8, 0.0, 100.0);
    assert_eq!(
        (ie.min(), ie.max(), ie.bits(), ie.flags()),
        (0.0, 127.0, 7, 8)
    );
    let ie_up = quantized(3, 8, 0.0, 100.0);
    assert_eq!((ie_up.bits(), ie_up.min(), ie_up.max()), (7, 0.0, 127.0));
    let ie_rev = quantized(7, 8, 100.0, 0.0);
    assert_eq!(
        (ie_rev.bits(), ie_rev.min(), ie_rev.max()),
        (7, 100.0, 101.984375)
    );
}

#[test]
fn quantized_float_errors_and_truncation() {
    for (args, expected) in [
        (
            (0, 0, 0.0, 1.0),
            "a quantized float cannot have 0 bits, only 1 to 31",
        ),
        (
            (8, 0, 0.0, f32::INFINITY),
            "a quantized float of 8 bits cannot represent the range 0 to inf",
        ),
        (
            (8, 0, f32::NAN, 1.0),
            "a quantized float of 8 bits cannot represent the range NaN to 1",
        ),
    ] {
        assert_eq!(
            Quantized::new(args.0, args.1, args.2, args.3)
                .unwrap_err()
                .to_string(),
            expected
        );
    }
    assert_eq!(
        Quantized::new(32, 0, 0.0, 1.0).unwrap_err(),
        DecoderError::QuantizedBits { bits: 32 }
    );
    assert!(Quantized::new(8, 0, 0.0, f32::NEG_INFINITY).is_err());
    for flags in [0x0A, 0x01] {
        assert!(matches!(
            Quantized::new(8, flags, -2.0e38, 2.0e38),
            Err(DecoderError::QuantizedRange { .. })
        ));
    }

    let decoder = D::Float(F::Quantized(quantized(8, 2, 0.0, 60.0)));
    assert_eq!(
        decode(decoder, &bits(&[(0, 1)])).unwrap_err().to_string(),
        "bits needs 8 bits but only 7 are left"
    );
}

// --- angles, vectors, pointers ---

#[test]
fn angle_decoders_cover_all_encodings() {
    type AngleCase<'a> = (Q, &'a [(u32, u32)], [f32; 3]);
    let cases: &[AngleCase<'_>] = &[
        (
            Q::Bits(8),
            &[(64, 8), (0, 8), (255, 8)],
            [90.0, 0.0, 358.59375],
        ),
        (
            Q::Bits(31),
            &[(1 << 30, 31), (0, 31), (0, 31)],
            [-180.0, 0.0, 0.0],
        ),
        (
            Q::Coords,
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
            Q::Precise,
            &[(0, 1), (1, 1), (0, 1), (1 << 19, 20)],
            [0.0, 180.0, 0.0],
        ),
        (
            Q::NoScale,
            &[
                (1.0f32.to_bits(), 32),
                (2.0f32.to_bits(), 32),
                (3.0f32.to_bits(), 32),
            ],
            [1.0, 2.0, 3.0],
        ),
        (Q::PitchYaw(8), &[(32, 8), (192, 8)], [45.0, 270.0, 0.0]),
        (
            Q::PitchYaw(0),
            &[(1.5f32.to_bits(), 32), (2.5f32.to_bits(), 32)],
            [1.5, 2.5, 0.0],
        ),
        (
            Q::PitchYaw(32),
            &[(1.5f32.to_bits(), 32), (2.5f32.to_bits(), 32)],
            [1.5, 2.5, 0.0],
        ),
    ];
    for &(decoder, pattern, expected) in cases {
        assert_eq!(
            decode(D::QAngle(decoder), &bits(pattern)),
            Ok(V::Vector3(expected)),
            "{decoder:?}"
        );
    }
}

#[test]
fn vector_and_normal_vector_decoders() {
    assert_eq!(
        decode(
            vec_dec(3, F::NoScale),
            &bits(&[
                (1.0f32.to_bits(), 32),
                (2.0f32.to_bits(), 32),
                (3.0f32.to_bits(), 32)
            ])
        ),
        Ok(V::Vector3([1.0, 2.0, 3.0]))
    );
    let one = [(1, 1), (0, 1), (0, 1), (0, 14)];
    let pattern: Vec<_> = std::iter::repeat_n(one, 4).flatten().collect();
    assert_eq!(
        decode(vec_dec(2, F::Coord), &bits(&pattern)),
        Ok(V::Vector2([1.0, 1.0]))
    );
    assert_eq!(
        decode(vec_dec(4, F::Coord), &bits(&pattern)),
        Ok(V::Vector4([1.0; 4]))
    );

    assert_eq!(
        decode(D::VectorNormal, &bits(&[(0, 2), (0, 1)])),
        Ok(V::Vector3([0.0, 0.0, 1.0]))
    );
    assert_eq!(
        decode(D::VectorNormal, &bits(&[(0, 2), (1, 1)])),
        Ok(V::Vector3([0.0, 0.0, -1.0]))
    );
    let [x, y, z] = unwrap_pat!(
        decode(D::VectorNormal, &bits(&[(1, 1), (1, 1), (0, 1), (1023, 11), (1, 1), (2047, 11), (1, 1)])),
        Ok(V::Vector3(v)) => v
    );
    assert_eq!(x, 1023.0 * (1.0 / 2047.0));
    assert_eq!(y, -(2047.0 * (1.0 / 2047.0)));
    assert_eq!(z.to_bits(), (-0.0f32).to_bits());

    let [x, _, z] = unwrap_pat!(
        decode(D::VectorNormal, &bits(&[(1, 1), (0, 1), (0, 1), (1023, 11), (1, 1)])),
        Ok(V::Vector3(v)) => v
    );
    assert!(((x * x + z * z) - 1.0).abs() < 1e-6 && z < 0.0, "{x} {z}");
}

#[test]
fn pointer_and_polymorphic_pointer_decoders() {
    assert_eq!(decode(D::Pointer, &bits(&[(1, 1)])), Ok(V::Bool(true)));
    assert_eq!(
        decode_with_rest(
            D::PolymorphicPointer { types: 3 },
            &bits(&[(0, 1), (0xFF, 7)])
        ),
        (V::Pointer(None), 7)
    );
    let mut set = BitWriter::default();
    set.bits(1, 1).ubitvar(2);
    assert_eq!(
        decode(D::PolymorphicPointer { types: 3 }, &set),
        Ok(V::Pointer(Some(2)))
    );
    let mut oob = BitWriter::default();
    oob.bits(1, 1).ubitvar(3);
    assert_eq!(
        decode(D::PolymorphicPointer { types: 3 }, &oob)
            .unwrap_err()
            .to_string(),
        "polymorphic pointer selects type 3, but it has 3"
    );
}

// --- truncation ---

#[test]
fn every_decoder_reports_an_empty_stream_with_the_bits_it_needs() {
    let cases = [
        (D::Bool, "bits needs 1 bits but only 0 are left"),
        (D::VarUnsigned32, "bits needs 8 bits but only 0 are left"),
        (D::VarSigned64, "bits needs 8 bits but only 0 are left"),
        (D::MinusOne, "bits needs 8 bits but only 0 are left"),
        (D::Unsigned(8), "bits needs 8 bits but only 0 are left"),
        (D::Fixed64, "bits needs 32 bits but only 0 are left"),
        (D::String, "bits needs 8 bits but only 0 are left"),
        (
            D::Float(F::NoScale),
            "bits needs 32 bits but only 0 are left",
        ),
        (
            D::QAngle(Q::Precise),
            "bits needs 1 bits but only 0 are left",
        ),
        (
            vec_dec(3, F::NoScale),
            "bits needs 32 bits but only 0 are left",
        ),
        (D::VectorNormal, "bits needs 1 bits but only 0 are left"),
        (D::Pointer, "bits needs 1 bits but only 0 are left"),
        (
            D::PolymorphicPointer { types: 2 },
            "bits needs 1 bits but only 0 are left",
        ),
    ];
    for (decoder, message) in cases {
        assert_eq!(
            decoder
                .decode(&mut BitReader::new(&[]))
                .unwrap_err()
                .to_string(),
            message,
            "{decoder}"
        );
    }
}

// --- choosing a decoder ---

#[test]
fn default_encoding_resolves_every_known_and_unknown_base_type() {
    let cases = [
        ("uint8", D::VarUnsigned32),
        ("uint16", D::VarUnsigned32),
        ("uint32", D::VarUnsigned32),
        ("uint64", D::VarUnsigned64),
        ("int8", D::VarSigned32),
        ("int16", D::VarSigned32),
        ("int32", D::VarSigned32),
        ("int64", D::VarSigned64),
        ("bool", D::Bool),
        ("CHandle", D::VarUnsigned32),
        ("CEntityHandle", D::VarUnsigned32),
        ("CGameSceneNodeHandle", D::VarUnsigned32),
        ("CBaseVRHandAttachmentHandle", D::VarUnsigned32),
        ("CUtlStringToken", D::VarUnsigned32),
        ("Color", D::VarUnsigned32),
        ("color32", D::VarUnsigned32),
        ("CStrongHandle", D::VarUnsigned64),
        ("ResourceId_t", D::VarUnsigned64),
        ("HeroFacetKey_t", D::VarUnsigned64),
        ("MatchID_t", D::VarUnsigned64),
        ("itemid_t", D::VarUnsigned64),
        ("ButtonBitMask_t", D::VarUnsigned64),
        ("TakeDamageFlags_t", D::VarUnsigned64),
        ("HeroID_t", D::VarSigned32),
        ("AbilityID_t", D::VarUnsigned32),
        ("PlayerID_t", D::VarUnsigned32),
        ("CUtlSymbolLarge", D::String),
        ("char", D::String),
        ("CUtlString", D::String),
        ("CGlobalSymbol", D::String),
        ("CUtlBinaryBlock", D::Blob),
        ("HSequence", D::MinusOne),
        ("GameTime_t", D::Float(F::NoScale)),
        ("BloodType", D::Unsigned(8)),
        ("ECourierState", D::VarUnsigned32),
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
        ("int8", enc(Some("fixed8"), None), D::Signed(8)),
        ("uint8", enc(Some("fixed8"), None), D::Unsigned(8)),
        ("uint32", enc(Some("fixed8"), None), D::Unsigned(8)),
        ("uint64", enc(Some("fixed64"), None), D::Fixed64),
        (
            "float32",
            enc(None, Some(8)),
            D::Float(F::Quantized(quantized(8, 0, 0.0, 1.0))),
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
            D::Float(F::Quantized(quantized(8, 2, 0.0, 60.0))),
        ),
        ("float32", enc(Some("coord"), Some(8)), D::Float(F::Coord)),
        ("Vector", enc(Some("coord"), None), vec_dec(3, F::Coord)),
        ("VectorWS", enc(Some("coord"), None), vec_dec(3, F::Coord)),
        ("Vector2D", enc(Some("coord"), None), vec_dec(2, F::Coord)),
        ("Vector4D", enc(Some("coord"), None), vec_dec(4, F::Coord)),
        ("Quaternion", enc(Some("coord"), None), vec_dec(4, F::Coord)),
        ("Vector", enc(Some("normal"), None), D::VectorNormal),
        (
            "Vector2D",
            enc(Some("normal"), None),
            vec_dec(2, F::NoScale),
        ),
        ("QAngle", enc(None, None), D::QAngle(Q::Coords)),
        ("QAngle", enc(None, Some(13)), D::QAngle(Q::Bits(13))),
        ("QAngle", enc(None, Some(32)), D::QAngle(Q::NoScale)),
        (
            "QAngle",
            enc(Some("qangle_precise"), None),
            D::QAngle(Q::Precise),
        ),
        (
            "QAngle",
            enc(Some("qangle_precise"), Some(32)),
            D::QAngle(Q::NoScale),
        ),
        (
            "QAngle",
            enc(Some("qangle_pitch_yaw"), Some(8)),
            D::QAngle(Q::PitchYaw(8)),
        ),
        (
            "QAngle",
            enc(Some("qangle_pitch_yaw"), Some(32)),
            D::QAngle(Q::PitchYaw(32)),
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
            Ok(D::Float(F::NoScale)),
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

// --- display, 64-bit IDs, strict strings, Value helpers ---

#[test]
fn decoders_display_their_parameters() {
    let q = D::Float(F::Quantized(quantized(13, 1, 0.0, 256.0)));
    let cases = [
        (D::Bool, "bool"),
        (D::VarUnsigned32, "varuint32"),
        (D::VarSigned32, "varsint32"),
        (D::VarUnsigned64, "varuint64"),
        (D::VarSigned64, "varsint64"),
        (D::MinusOne, "varuint32_minus_one"),
        (D::Unsigned(8), "uint:8"),
        (D::Signed(8), "sint:8"),
        (D::Fixed64, "uint64:64"),
        (D::String, "string"),
        (D::Blob, "blob"),
        (D::Float(F::NoScale), "float32"),
        (D::Float(F::Coord), "coord"),
        (
            q,
            "quantized:bits=13,flags=0,min=0x00000000,max=0x437ff800,multiplier=0x39000400",
        ),
        (D::QAngle(Q::NoScale), "qangle_noscale"),
        (D::QAngle(Q::Precise), "qangle_precise"),
        (D::QAngle(Q::Coords), "qangle"),
        (D::QAngle(Q::Bits(13)), "qangle_bits:13"),
        (D::QAngle(Q::PitchYaw(8)), "qangle_pitch_yaw:8"),
        (vec_dec(3, F::Coord), "vector:3(coord)"),
        (D::VectorNormal, "vector_normal"),
        (D::Pointer, "pointer"),
        (D::PolymorphicPointer { types: 2 }, "polymorphic_pointer"),
    ];
    for (decoder, text) in cases {
        assert_eq!(decoder.to_string(), text);
    }
}

#[test]
fn match_id_and_item_id_decode_64_bit_values_without_misaligning_bitstream() {
    for (base_type, id, trailing) in [
        ("MatchID_t", 0x0000_0002_1ebf_20e2u64, 0x1234_5678u32),
        ("MatchID_t", 0x0000_0002_1ec4_ac07, 0x1234_5678),
        ("itemid_t", (1u64 << 42) | 0xCAFE_BABE, 99),
    ] {
        let dec = resolve(base_type, Encoding::default()).unwrap();
        assert_eq!(dec, D::VarUnsigned64);
        let mut writer = BitWriter::default();
        writer.varint64(id).varint32(trailing);
        let raw = writer.finish();
        let mut reader = BitReader::new(&raw);
        assert_eq!(dec.decode(&mut reader), Ok(V::U64(id)));
        assert_eq!(D::VarUnsigned32.decode(&mut reader), Ok(V::U32(trailing)));
    }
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
        assert_eq!(V::U32(raw).as_zigzag_i32(), Some(expected), "{raw}");
    }
    assert_eq!(V::I32(1).as_zigzag_i32(), None);

    let mut exact = BitWriter::default();
    exact.bytes(&vec![b'a'; MAX_STRING_BYTES - 1]).bits(0, 8);
    assert_eq!(
        D::String.decode_strict(&mut BitReader::new(&exact.finish())),
        Ok(V::String(vec![b'a'; MAX_STRING_BYTES - 1].into()))
    );

    let mut unterminated = BitWriter::default();
    unterminated.bytes(&vec![b'x'; MAX_STRING_BYTES + 8]);
    assert_eq!(
        D::String
            .decode_strict(&mut BitReader::new(&unterminated.finish()))
            .unwrap_err()
            .to_string(),
        "string field is not terminated within the 512 byte limit"
    );

    assert_eq!(V::Vector2([1.0, 2.0]).as_vector2(), Some([1.0, 2.0]));
    assert_eq!(V::Vector3([1.0, 2.0, 3.0]).as_vector2(), None);
    assert_eq!(
        V::Vector4([1.0, 2.0, 3.0, 4.0]).as_vector4(),
        Some([1.0, 2.0, 3.0, 4.0])
    );
    assert_eq!(V::Vector3([1.0, 2.0, 3.0]).as_vector4(), None);
    assert_eq!(V::Pointer(Some(2)).as_pointer(), Some(Some(2)));
    assert_eq!(V::Pointer(None).as_pointer(), Some(None));
    assert_eq!(V::Bool(true).as_pointer(), None);
}

#[test]
fn d5_strict_string_accepts_exact_max_string_bytes_with_nul() {
    let mut exact = BitWriter::default();
    exact
        .bytes(&vec![b'a'; MAX_STRING_BYTES])
        .bits(0, 8)
        .bits(0xAB, 8);
    let bytes = exact.finish();
    let mut reader = BitReader::new(&bytes);
    assert_eq!(
        D::String.decode_strict(&mut reader),
        Ok(V::String(vec![b'a'; MAX_STRING_BYTES].into()))
    );
    assert_eq!(reader.read_bits(8), Ok(0xAB));
}

#[test]
fn d7_quantized_31_bits_handles_round_down_round_up_and_encode_integers() {
    // At bits == 31, `step` must be positive (+1.0 for range 2^31), not negative (-1.0 from i32::MIN).
    let span = (1u64 << 31) as f32;
    let rd = Quantized::new(31, 1, -span, 0.0).unwrap();
    assert!(
        rd.max() < 0.0,
        "ROUND_DOWN at 31 bits must shrink max below 0.0, got {}",
        rd.max()
    );
    let ru = Quantized::new(31, 2, 0.0, span).unwrap();
    assert!(
        ru.min() > 0.0,
        "ROUND_UP at 31 bits must raise min above 0.0, got {}",
        ru.min()
    );

    // ENCODE_INTEGERS_EXACTLY with span needing 31 bits (e.g. min=0, max=2_000_000_000):
    // must raise bits from 1 to 31 and keep max > min (not negative true_range = i32::MIN).
    let ie = Quantized::new(1, 8, 0.0, 2_000_000_000.0).unwrap();
    assert_eq!(ie.bits(), 31);
    assert!(
        ie.max() > ie.min(),
        "ENCODE_INTEGERS_EXACTLY at 31 bits must have max > min, got min={} max={}",
        ie.min(),
        ie.max()
    );
}

#[test]
fn r2_p1_3_ctransform_resolves_6_float_decoder_and_keeps_bitstream_aligned() {
    let coord = Encoding {
        encoder: Some("coord"),
        ..Encoding::default()
    };
    let bits32 = Encoding {
        bit_count: Some(32),
        ..Encoding::default()
    };
    assert_eq!(
        resolve("CTransform", Encoding::default()),
        Ok(vec_dec(6, F::NoScale))
    );
    assert_eq!(resolve("CTransform", coord), Ok(vec_dec(6, F::Coord)));
    assert_eq!(resolve("CTransform", bits32), Ok(vec_dec(6, F::NoScale)));
    assert_eq!(resolve("CTransformWS", coord), Ok(vec_dec(6, F::Coord)));

    let dec = resolve("CTransform", bits32).unwrap();
    let expected = [1.0f32, -2.5, 3.25, 45.0, 90.0, 180.0];
    let mut w = BitWriter::default();
    for v in expected {
        w.bits(v.to_bits(), 32);
    }
    w.varint32(0x1234_5678);
    let raw = w.finish();
    let mut reader = BitReader::new(&raw);
    let val = dec.decode(&mut reader).unwrap();
    assert_eq!(val.as_transform(), Some(expected));
    assert_eq!(
        D::VarUnsigned32.decode(&mut reader),
        Ok(V::U32(0x1234_5678)),
        "CTransform must consume all 6 floats so subsequent fields stay aligned"
    );

    // Coord-encoded CTransform (as used by CBaseAnimGraph.m_RelativeTransforms in Dota 7.42a).
    let coord_dec = resolve("CTransform", coord).unwrap();
    let one = [(1, 1), (0, 1), (0, 1), (0, 14)]; // coord 1.0
    let mut cw = BitWriter::default();
    for _ in 0..6 {
        for &(val, width) in &one {
            cw.bits(val, width);
        }
    }
    cw.varint32(77);
    let craw = cw.finish();
    let mut creader = BitReader::new(&craw);
    assert_eq!(
        coord_dec.decode(&mut creader).unwrap().as_transform(),
        Some([1.0; 6])
    );
    assert_eq!(D::VarUnsigned32.decode(&mut creader), Ok(V::U32(77)));
}

#[test]
fn r2_p1_5_nonstrict_long_string_drains_to_nul_and_enforces_dos_cap() {
    let mut w = BitWriter::default();
    w.bytes(&vec![b'x'; MAX_STRING_BYTES + 88])
        .bits(0, 8)
        .varint32(0x1234_5678);
    let raw = w.finish();
    let mut reader = BitReader::new(&raw);
    assert_eq!(
        D::String.decode(&mut reader),
        Ok(V::String(vec![b'x'; MAX_STRING_BYTES].into()))
    );
    assert_eq!(
        D::VarUnsigned32.decode(&mut reader),
        Ok(V::U32(0x1234_5678)),
        "non-strict long string must drain through NUL so following fields stay aligned"
    );

    let huge = vec![b'a'; 70_000];
    let mut huge_reader = BitReader::new(&huge);
    let err = D::String.decode(&mut huge_reader).unwrap_err();
    assert!(
        matches!(err, dotadem::Fault::StringTooLong { .. }),
        "unterminated oversized string must hit DoS ceiling, got: {err}"
    );
}

#[test]
fn r3_a12_quantized_range_adjustment_uses_effective_encoded_flags() {
    // Low-bit ENCODE_ZERO_EXACTLY with min == 0.0 promotes to ROUND_DOWN and must shrink max by one
    // step: for 4 bits over [0.0, 16.0], step = 1.0 so adjusted range is [0.0, 15.0] (exact 1.0
    // spacing across codes 0..=15) rather than unadjusted [0.0, 16.0].
    let z_min_low = quantized(4, 4, 0.0, 16.0);
    let rd_low = quantized(4, 1, 0.0, 16.0);
    assert_eq!(z_min_low, rd_low);
    assert_eq!(
        (z_min_low.min(), z_min_low.max(), z_min_low.flags()),
        (0.0, 15.0, 0)
    );
    assert_eq!(quantized_value(z_min_low, &[(0, 4)]), 0.0);
    assert_eq!(quantized_value(z_min_low, &[(8, 4)]), 8.0);
    assert_eq!(quantized_value(z_min_low, &[(15, 4)]), 15.0);

    // Low-bit ENCODE_ZERO_EXACTLY with max == 0.0 promotes to ROUND_UP and must raise min by one
    // step: for 4 bits over [-16.0, 0.0], step = 1.0 so adjusted range is [-15.0, 0.0].
    let z_max_low = quantized(4, 4, -16.0, 0.0);
    let ru_low = quantized(4, 2, -16.0, 0.0);
    assert_eq!(z_max_low, ru_low);
    assert_eq!(
        (z_max_low.min(), z_max_low.max(), z_max_low.flags()),
        (-15.0, 0.0, 0)
    );
    assert_eq!(quantized_value(z_max_low, &[(0, 4)]), -15.0);
    assert_eq!(quantized_value(z_max_low, &[(15, 4)]), 0.0);

    // ENCODE_ZERO_EXACTLY with max == 0.0 when promoted ROUND_UP flag is retained on the wire.
    let z_max_retained = quantized(8, 4, -60.0, 0.0);
    let ru_retained = quantized(8, 2, -60.0, 0.0);
    assert_eq!(z_max_retained, ru_retained);
    assert_eq!(
        (
            z_max_retained.min(),
            z_max_retained.max(),
            z_max_retained.flags()
        ),
        (-59.765625, 0.0, 2)
    );
    assert_eq!(quantized_value(z_max_retained, &[(1, 1)]), 0.0);
    assert_eq!(
        quantized_value(z_max_retained, &[(0, 1), (0, 8)]),
        -59.765625
    );

    // Live Dota 7.42a field CBasePlayerPawn/CDOTAPlayerPawn::m_vecZ (bits=20, flags=0x4, [0, 128]):
    // promoted ROUND_DOWN shrinks max to 128 - 128/2^20 = 127.9998779296875 (0x42fffff0) so every
    // step is an exact 1/8192 and code 0x80000 decodes to exact 64.0.
    let vec_z = quantized(20, 4, 0.0, 128.0);
    let vec_z_rd = quantized(20, 1, 0.0, 128.0);
    assert_eq!(vec_z, vec_z_rd);
    assert_eq!(vec_z.max(), 128.0 - 128.0 / (1u32 << 20) as f32);
    assert_eq!(vec_z.max().to_bits(), 0x42ff_fff0);
    assert_eq!(vec_z.flags(), 0);
    assert_eq!(quantized_value(vec_z, &[(1 << 19, 20)]), 64.0);

    // ENCODE_INTEGERS_EXACTLY clears ROUND_DOWN and ROUND_UP in effective_flags before range
    // adjustment, so combining it with ROUND_DOWN (0x09) or ROUND_UP (0x0A) must match 0x08.
    let ie_plain = quantized(7, 0x08, 0.0, 100.0);
    assert_eq!(quantized(7, 0x09, 0.0, 100.0), ie_plain);
    assert_eq!(quantized(7, 0x0A, 0.0, 100.0), ie_plain);
}

#[test]
fn r3_encode_integers_exactly_uses_high_minus_low() {
    // Live Dota 7.42a field m_flPlaybackRate (bits=10, flags=0x8, [0, 5]):
    // span = (int)5 - (int)0 = 5 -> true_range = 8, step = 8 / 1024 = 1/128,
    // max = 8 - 1/128 = 7.9921875 (0x40ffc000), so codes 128 * k decode to exact integers k.
    let rate = quantized(10, 0x08, 0.0, 5.0);
    assert_eq!(
        (rate.bits(), rate.flags(), rate.min(), rate.max().to_bits()),
        (10, 0x08, 0.0, 0x40ff_c000)
    );
    assert_eq!(quantized_value(rate, &[(0, 10)]), 0.0);
    assert_eq!(quantized_value(rate, &[(128, 10)]), 1.0);
    assert_eq!(quantized_value(rate, &[(256, 10)]), 2.0);
    assert_eq!(quantized_value(rate, &[(640, 10)]), 5.0);
    assert_eq!(quantized_value(rate, &[(896, 10)]), 7.0);
    assert_eq!(quantized_value(rate, &[(1023, 10)]), 7.9921875);

    // Signed integer range [-5, 5]: span = 5 - (-5) = 10 -> true_range = 16 -> ups bits 2 -> 4,
    // adjusted range [-5.0, 10.0] with exact integer spacing across codes 0..=15.
    let signed = quantized(2, 0x08, -5.0, 5.0);
    assert_eq!(
        (signed.bits(), signed.flags(), signed.min(), signed.max()),
        (4, 0x08, -5.0, 10.0)
    );
    assert_eq!(quantized_value(signed, &[(0, 4)]), -5.0);
    assert_eq!(quantized_value(signed, &[(5, 4)]), 0.0);
    assert_eq!(quantized_value(signed, &[(10, 4)]), 5.0);
    assert_eq!(quantized_value(signed, &[(15, 4)]), 10.0);

    // Unit range [0, 1] (e.g. m_flCycle, m_flWaterLevel): span = 1 -> true_range = 2.
    let water = quantized(8, 0x08, 0.0, 1.0);
    assert_eq!(
        (water.bits(), water.flags(), water.min(), water.max()),
        (8, 0x08, 0.0, 1.9921875)
    );
    assert_eq!(quantized_value(water, &[(128, 8)]), 1.0);
}

#[test]
fn quantized_tiny_range_keeps_explicit_round_up_and_reads_following_bits() {
    let high = 1.0 / 1024.0;
    let q = quantized(8, 2, 0.0, high);
    assert_eq!(q.min(), 1.0 / 262_144.0);
    assert_eq!(q.max(), high);
    assert_eq!(q.flags(), 2);

    let mut reader = BitReader::new(&[0b1010_1011]);
    assert_eq!(q.read(&mut reader), Ok(high));
    assert_eq!(reader.position(), 1);
    assert_eq!(reader.read_bits(7), Ok(0b101_0101));
    assert_eq!(quantized_value(q, &[(0, 1), (0, 8)]), 1.0 / 262_144.0);
}

#[test]
fn reversed_quantized_range_retains_lower_flag_and_consumes_only_one_bit() {
    let q = quantized(2, 1, 8.0, 0.0);
    assert_eq!((q.min(), q.max(), q.flags()), (8.0, 2.0, 1));
    let mut reader = BitReader::new(&[0x55]);
    assert_eq!(q.read(&mut reader), Ok(8.0));
    assert_eq!(reader.position(), 1);
    assert_eq!(reader.read_bits(7), Ok(0x2a));
    assert_eq!(quantized_value(q, &[(0, 1), (3, 2)]), 2.0);
}

#[test]
fn quantized_rejects_both_infinite_bounds_and_finite_bounds_with_infinite_span() {
    for (min, max) in [
        (f32::NEG_INFINITY, 1.0),
        (0.0, f32::INFINITY),
        (-f32::MAX, f32::MAX),
    ] {
        assert_eq!(
            Quantized::new(5, 0, min, max),
            Err(dotadem::decoder::DecoderError::QuantizedRange { bits: 5, min, max })
        );
    }
}

#[test]
fn exact_zero_coexists_with_rounding_for_ranges_that_cross_zero() {
    for flags in [0x05, 0x06] {
        let q = quantized(8, flags, -1.0, 2.0);
        assert_eq!(q.flags() & 0x04, 0x04, "flags {flags:#x}");
    }

    // The upper and lower endpoints compare equal but carry different zero signs.
    // Explicit ROUND_UP takes precedence over the redundant exact-zero flag.
    let q = quantized(8, 0x06, -0.0, 0.0);
    assert_eq!(q.min().to_bits(), 0.0f32.to_bits());
    assert_eq!(q.flags(), 0);
}

#[test]
fn quantized_zero_endpoint_without_flags_and_combined_integer_flags_have_no_prefix() {
    let plain = quantized(8, 0, -1.0, 0.0);
    assert_eq!((plain.min(), plain.max(), plain.flags()), (-1.0, 0.0, 0));

    let integers = quantized(8, 0x08, -1.0, 2.0);
    assert_eq!(quantized(8, 0x0e, -1.0, 2.0), integers);
    assert_eq!(quantized_value(integers, &[(64, 8)]), 0.0);
}

#[test]
fn quantized_round_up_flag_is_elided_when_top_code_reaches_exactly() {
    let q = quantized(4, 2, 0.0, 32.0);
    assert_eq!((q.min(), q.max(), q.flags()), (2.0, 32.0, 0));
    assert_eq!(quantized_value(q, &[(15, 4)]), 32.0);
}

#[test]
fn integer_quantization_clears_round_down_before_computing_power_of_two_span() {
    let q = quantized(2, 0x09, 0.0, 8.0);
    assert_eq!((q.bits(), q.min(), q.max(), q.flags()), (4, 0.0, 15.0, 8));
    assert_eq!(quantized_value(q, &[(8, 4)]), 8.0);
}
