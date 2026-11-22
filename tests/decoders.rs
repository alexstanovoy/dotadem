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

fn quantized(bits: u32, flags: u8, min: f32, max: f32) -> Quantized {
    Quantized::new(bits, flags, min, max).expect("the range can be represented")
}

// --- integers ---

#[test]
fn a_bool_is_one_bit() {
    assert_eq!(
        decode(Decoder::Bool, &bits(&[(1, 1)])),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        decode(Decoder::Bool, &bits(&[(0, 1)])),
        Ok(Value::Bool(false))
    );
}

#[test]
fn an_unsigned_varint_has_seven_bits_per_byte() {
    let mut writer = BitWriter::default();
    writer.varint32(300);
    assert_eq!(decode(Decoder::VarUnsigned32, &writer), Ok(Value::U32(300)));
}

#[test]
fn an_unsigned_varint_reads_the_largest_32_bit_number() {
    let mut writer = BitWriter::default();
    writer.varint32(u32::MAX);
    assert_eq!(
        decode(Decoder::VarUnsigned32, &writer),
        Ok(Value::U32(u32::MAX))
    );
}

#[test]
fn a_varint_of_35_bits_loses_the_bits_above_32_as_the_game_reads_it() {
    // The 5th byte holds bits 28 to 34; a 64-bit id declared under an alias is written so.
    let writer = bits(&[(0xFF, 8), (0xFF, 8), (0xFF, 8), (0xFF, 8), (0x1F, 8)]);
    assert_eq!(
        decode(Decoder::VarUnsigned32, &writer),
        Ok(Value::U32(u32::MAX))
    );
}

#[test]
fn a_varint_that_never_ends_stops_after_five_bytes() {
    let writer = bits(&[(0xFF, 8); 6]);
    let (value, rest) = decode_with_rest(Decoder::VarSigned32, &writer);
    // The sign is undone on the 35 bits the 5 bytes hold, then the result cut to 32.
    assert_eq!(value, Value::I32(0));
    assert_eq!(rest, 8);
}

#[test]
fn a_signed_varint_is_zigzag_encoded() {
    for (wire, value) in [
        (0u32, 0i32),
        (1, -1),
        (2, 1),
        (3, -2),
        (4, 2),
        (u32::MAX - 1, i32::MAX),
        (u32::MAX, i32::MIN),
    ] {
        let mut writer = BitWriter::default();
        writer.varint32(wire);
        assert_eq!(
            decode(Decoder::VarSigned32, &writer),
            Ok(Value::I32(value)),
            "{wire}"
        );
    }
}

#[test]
fn a_64_bit_varint_reads_ten_bytes() {
    let mut writer = BitWriter::default();
    for _ in 0..9 {
        writer.bits(0xFF, 8);
    }
    writer.bits(0x01, 8);
    assert_eq!(
        decode(Decoder::VarUnsigned64, &writer),
        Ok(Value::U64(u64::MAX))
    );
}

#[test]
fn a_signed_64_bit_varint_is_zigzag_encoded() {
    let mut writer = BitWriter::default();
    for _ in 0..9 {
        writer.bits(0xFF, 8);
    }
    writer.bits(0x01, 8);
    assert_eq!(
        decode(Decoder::VarSigned64, &writer),
        Ok(Value::I64(i64::MIN))
    );
    let writer = bits(&[(5, 8)]);
    assert_eq!(decode(Decoder::VarSigned64, &writer), Ok(Value::I64(-3)));
}

#[test]
fn a_64_bit_varint_of_65_bits_loses_the_bit_above_64() {
    let mut writer = BitWriter::default();
    for _ in 0..9 {
        writer.bits(0xFF, 8);
    }
    writer.bits(0x03, 8);
    assert_eq!(
        decode(Decoder::VarUnsigned64, &writer),
        Ok(Value::U64(u64::MAX))
    );
}

#[test]
fn a_64_bit_varint_that_never_ends_stops_after_ten_bytes() {
    let writer = bits(&[(0x80, 8); 11]);
    let (value, rest) = decode_with_rest(Decoder::VarUnsigned64, &writer);
    assert_eq!(value, Value::U64(0));
    assert_eq!(rest, 8);
}

#[test]
fn minus_one_reads_zero_as_minus_one() {
    let mut writer = BitWriter::default();
    writer.varint32(0);
    assert_eq!(decode(Decoder::MinusOne, &writer), Ok(Value::I32(-1)));
    let mut writer = BitWriter::default();
    writer.varint32(8);
    assert_eq!(decode(Decoder::MinusOne, &writer), Ok(Value::I32(7)));
}

#[test]
fn a_fixed_width_unsigned_number_takes_exactly_its_bits() {
    let (value, rest) = decode_with_rest(Decoder::Unsigned(8), &bits(&[(0xAB, 8), (0xFFFF, 16)]));
    assert_eq!((value, rest), (Value::U32(0xAB), 16));
}

#[test]
fn a_fixed_width_signed_number_is_sign_extended() {
    let eight = |pattern| decode(Decoder::Signed(8), &bits(&[(pattern, 8)]));
    assert_eq!(eight(0xFF), Ok(Value::I32(-1)));
    assert_eq!(eight(0x80), Ok(Value::I32(-128)));
    assert_eq!(eight(0x7F), Ok(Value::I32(127)));
    assert_eq!(
        decode(Decoder::Signed(4), &bits(&[(0b1000, 4)])),
        Ok(Value::I32(-8))
    );
    assert_eq!(
        decode(Decoder::Signed(32), &bits(&[(u32::MAX, 32)])),
        Ok(Value::I32(-1))
    );
}

#[test]
fn a_fixed_width_number_of_32_bits_is_whole() {
    assert_eq!(
        decode(Decoder::Unsigned(32), &bits(&[(0xDEAD_BEEF, 32)])),
        Ok(Value::U32(0xDEAD_BEEF))
    );
}

#[test]
fn a_fixed64_number_is_two_words_low_first() {
    let writer = bits(&[(0x89AB_CDEF, 32), (0x0123_4567, 32)]);
    assert_eq!(
        decode(Decoder::Fixed64, &writer),
        Ok(Value::U64(0x0123_4567_89AB_CDEF))
    );
}

// --- strings and blobs ---

#[test]
fn a_string_ends_at_its_zero_byte() {
    let mut writer = BitWriter::default();
    writer.bytes(b"abc\0").bits(0b101, 3);
    let (value, rest) = decode_with_rest(Decoder::String, &writer);
    assert_eq!(value, Value::String(b"abc"[..].into()));
    // The 3 bits behind the string and the 5 that pad the last byte.
    assert_eq!(rest, 8);
}

#[test]
fn an_empty_string_is_one_zero_byte() {
    assert_eq!(
        decode(Decoder::String, &bits(&[(0, 8)])),
        Ok(Value::String([][..].into()))
    );
}

#[test]
fn a_string_keeps_bytes_that_are_not_utf8() {
    let mut writer = BitWriter::default();
    writer.bytes(&[0xFF, 0xFE, 0]);
    assert_eq!(
        decode(Decoder::String, &writer),
        Ok(Value::String([0xFF, 0xFE][..].into()))
    );
}

#[test]
fn a_string_stops_after_the_longest_it_can_be_without_reading_a_terminator() {
    let mut writer = BitWriter::default();
    writer.bytes(&vec![b'x'; MAX_STRING_BYTES + 40]);
    let (value, rest) = decode_with_rest(Decoder::String, &writer);
    assert_eq!(value, Value::String(vec![b'x'; MAX_STRING_BYTES].into()));
    assert_eq!(rest, 40 * 8);
}

#[test]
fn a_string_without_a_terminator_in_a_short_stream_is_truncated() {
    let mut writer = BitWriter::default();
    writer.bytes(b"abc");
    assert_eq!(
        decode(Decoder::String, &writer).unwrap_err().to_string(),
        "bits needs 8 bits but only 0 are left"
    );
}

#[test]
fn a_blob_is_a_length_and_that_many_bytes() {
    let mut writer = BitWriter::default();
    writer.bits(1, 3).varint32(3).bytes(&[7, 8, 9]);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.read_bits(3).unwrap();
    assert_eq!(
        Decoder::Blob.decode(&mut reader),
        Ok(Value::Blob([7, 8, 9][..].into()))
    );
}

#[test]
fn a_blob_above_the_limit_is_an_error() {
    let mut writer = BitWriter::default();
    writer.varint32(MAX_BLOB_BYTES as u32 + 1);
    assert_eq!(
        decode(Decoder::Blob, &writer).unwrap_err().to_string(),
        "binary field is 1048577 bytes, above the 1048576 limit"
    );
}

#[test]
fn a_blob_longer_than_the_stream_is_truncated() {
    let mut writer = BitWriter::default();
    writer.varint32(5).bytes(&[1, 2]);
    assert_eq!(
        decode(Decoder::Blob, &writer).unwrap_err().to_string(),
        "bytes needs 40 bits but only 16 are left"
    );
}

// --- floats ---

#[test]
fn a_noscale_float_is_its_32_bits() {
    let decoder = Decoder::Float(FloatDecoder::NoScale);
    assert_eq!(
        decode(decoder, &bits(&[(1.5f32.to_bits(), 32)])),
        Ok(Value::F32(1.5))
    );
    let nan = 0x7FC0_1234;
    let Ok(Value::F32(value)) = decode(decoder, &bits(&[(nan, 32)])) else {
        panic!("a float");
    };
    assert_eq!(value.to_bits(), nan, "a NaN keeps its payload");
}

fn coord(pattern: &[(u32, u32)]) -> f32 {
    let Ok(Value::F32(value)) = decode(Decoder::Float(FloatDecoder::Coord), &bits(pattern)) else {
        panic!("a float");
    };
    value
}

#[test]
fn a_coord_without_parts_is_zero_and_takes_two_bits() {
    // 16 bits are written, 2 are read.
    let (value, rest) = decode_with_rest(
        Decoder::Float(FloatDecoder::Coord),
        &bits(&[(0, 2), (0xFF, 8)]),
    );
    assert_eq!((value, rest), (Value::F32(0.0), 14));
}

#[test]
fn a_coord_integer_part_is_stored_minus_one_in_14_bits() {
    // Flags: integer present, fraction absent; sign positive; 9 stands for 10.
    assert_eq!(coord(&[(1, 1), (0, 1), (0, 1), (9, 14)]), 10.0);
}

#[test]
fn a_coord_fraction_is_in_32nds() {
    // Fraction only, negative, 3/32.
    assert_eq!(coord(&[(0, 1), (1, 1), (1, 1), (3, 5)]), -0.09375);
}

#[test]
fn a_coord_with_both_parts_adds_them() {
    assert_eq!(coord(&[(1, 1), (1, 1), (0, 1), (99, 14), (16, 5)]), 100.5);
}

#[test]
fn a_negative_coord_without_value_is_negative_zero() {
    let value = coord(&[(0, 1), (1, 1), (1, 1), (0, 5)]);
    assert_eq!(value.to_bits(), (-0.0f32).to_bits());
}

#[test]
fn the_largest_coord_is_16384_and_31_32nds() {
    assert_eq!(
        coord(&[(1, 1), (1, 1), (0, 1), (16383, 14), (31, 5)]),
        16384.0 + 31.0 / 32.0
    );
}

// --- quantized floats ---

fn quantized_value(quantized: Quantized, pattern: &[(u32, u32)]) -> f32 {
    let decoder = Decoder::Float(FloatDecoder::Quantized(quantized));
    let Ok(Value::F32(value)) = decode(decoder, &bits(pattern)) else {
        panic!("a float");
    };
    value
}

#[test]
fn a_quantized_float_spreads_its_range_over_its_numbers() {
    let quantized = quantized(8, 0, 0.0, 255.0);
    assert_eq!(quantized.multiplier(), 1.0 / 255.0);
    assert_eq!(quantized_value(quantized, &[(0, 8)]), 0.0);
    let top = quantized_value(quantized, &[(255, 8)]);
    assert!((top - 255.0).abs() < 1e-4, "{top}");
}

#[test]
fn the_top_number_of_a_quantized_float_is_the_maximum_up_to_rounding() {
    let quantized = quantized(10, 0, -4.0, 4.0);
    let value = quantized_value(quantized, &[(1023, 10)]);
    assert!((value - 4.0).abs() < 1e-5, "{value}");
    assert_eq!(quantized_value(quantized, &[(0, 10)]), -4.0);
}

#[test]
fn a_quantized_float_multiplies_the_number_with_one_over_the_highest_number() {
    let quantized = quantized(13, 0, 0.0, 256.0);
    let expected = 0.0f32 + (quantized.max() - 0.0) * (1234.0f32 * quantized.multiplier());
    assert_eq!(
        quantized_value(quantized, &[(1234, 13)]).to_bits(),
        expected.to_bits()
    );
}

#[test]
fn rounding_down_shrinks_the_range_by_one_step_and_needs_no_flag_bit() {
    // Rounding down 0..1 in 8 bits: 1 - 1/256 is the highest number; the minimum is reached
    // by the number 0 anyway, so the stream carries no flag.
    let quantized = quantized(8, 1, 0.0, 1.0);
    assert_eq!(
        (quantized.min(), quantized.max(), quantized.flags()),
        (0.0, 0.99609375, 0)
    );
}

#[test]
fn the_range_the_game_ends_up_with_for_a_13_bit_float_is_the_one_clarity_dumps() {
    let quantized = quantized(13, 1, 0.0, 256.0);
    assert_eq!(quantized.min().to_bits(), 0x0000_0000);
    assert_eq!(quantized.max().to_bits(), 0x437f_f800);
    assert_eq!(quantized.multiplier().to_bits(), 0x3900_0400);
    assert_eq!(quantized.flags(), 0);
}

#[test]
fn rounding_up_raises_the_minimum_by_one_step_and_keeps_a_flag_bit() {
    let quantized = quantized(8, 2, 0.0, 60.0);
    assert_eq!(
        (quantized.min(), quantized.max(), quantized.flags()),
        (0.234375, 60.0, 2)
    );
    // A set flag bit is the maximum; a clear one is followed by the number.
    assert_eq!(quantized_value(quantized, &[(1, 1)]), 60.0);
    assert_eq!(quantized_value(quantized, &[(0, 1), (0, 8)]), 0.234375);
}

#[test]
fn zero_exactly_adds_a_flag_bit_when_the_range_spans_zero() {
    let quantized = quantized(8, 4, -1.0, 1.0);
    assert_eq!(quantized.flags(), 4);
    assert_eq!(quantized_value(quantized, &[(1, 1)]), 0.0);
    assert_eq!(quantized_value(quantized, &[(0, 1), (0, 8)]), -1.0);
}

#[test]
fn zero_exactly_with_a_range_that_does_not_span_zero_is_dropped() {
    let quantized = quantized(8, 4, 1.0, 2.0);
    assert_eq!(quantized.flags(), 0);
    assert_eq!(quantized_value(quantized, &[(0, 8)]), 1.0);
}

#[test]
fn zero_exactly_at_a_minimum_of_zero_becomes_rounding_down_which_the_quantizer_reaches_anyway() {
    // The range is adjusted by the flags as declared, so it stays; the rounding flag it is
    // turned into is dropped as unneeded.
    let quantized = quantized(8, 4, 0.0, 1.0);
    assert_eq!((quantized.max(), quantized.flags()), (1.0, 0));
}

#[test]
fn integers_exactly_makes_the_range_two_wide() {
    // The game takes the span as minimum minus maximum, which is never above 1 for a normal
    // range: the integer range is 2 wide, less one step.
    let quantized = quantized(7, 8, 0.0, 100.0);
    assert_eq!(
        (quantized.min(), quantized.max(), quantized.bits()),
        (0.0, 1.984375, 7)
    );
    assert_eq!(quantized.flags(), 8);
}

#[test]
fn integers_exactly_raises_the_bits_when_they_do_not_hold_the_integers() {
    // A reversed range gives a span of 100, which needs 7 bits.
    let quantized = quantized(3, 8, 100.0, 0.0);
    assert_eq!(
        (quantized.bits(), quantized.min(), quantized.max()),
        (7, 100.0, 227.0)
    );
}

#[test]
fn a_quantized_float_of_zero_bits_is_an_error() {
    assert_eq!(
        Quantized::new(0, 0, 0.0, 1.0).unwrap_err().to_string(),
        "a quantized float cannot have 0 bits, only 1 to 31"
    );
}

#[test]
fn a_quantized_float_of_32_bits_is_an_error() {
    assert_eq!(
        Quantized::new(32, 0, 0.0, 1.0).unwrap_err(),
        DecoderError::QuantizedBits { bits: 32 }
    );
}

#[test]
fn a_quantized_float_over_an_infinite_range_is_an_error() {
    assert_eq!(
        Quantized::new(8, 0, 0.0, f32::INFINITY)
            .unwrap_err()
            .to_string(),
        "a quantized float of 8 bits cannot represent the range 0 to inf"
    );
}

#[test]
fn a_quantized_float_over_a_range_that_is_not_a_number_is_an_error() {
    assert_eq!(
        Quantized::new(8, 0, f32::NAN, 1.0).unwrap_err().to_string(),
        "a quantized float of 8 bits cannot represent the range NaN to 1"
    );
    assert!(Quantized::new(8, 0, 0.0, f32::NEG_INFINITY).is_err());
}

#[test]
fn a_quantized_float_in_a_truncated_stream_names_the_bits_missing() {
    let decoder = Decoder::Float(FloatDecoder::Quantized(quantized(8, 2, 0.0, 60.0)));
    let writer = bits(&[(0, 1)]);
    assert_eq!(
        decode(decoder, &writer).unwrap_err().to_string(),
        "bits needs 8 bits but only 7 are left"
    );
}

// --- angles ---

fn angles(decoder: QAngleDecoder, pattern: &[(u32, u32)]) -> [f32; 3] {
    match decode(Decoder::QAngle(decoder), &bits(pattern)) {
        Ok(Value::Vector3(value)) => value,
        other => panic!("{other:?}"),
    }
}

#[test]
fn bit_angles_are_fractions_of_the_circle() {
    // 64/256 of 360 degrees is 90, 255/256 is 358.59375.
    let angles = angles(QAngleDecoder::Bits(8), &[(64, 8), (0, 8), (255, 8)]);
    assert_eq!(angles, [90.0, 0.0, 358.59375]);
}

#[test]
fn angles_of_31_bits_use_the_games_signed_divisor() {
    // `1 << 31` is negative in the game's 32-bit arithmetic.
    let angles = angles(QAngleDecoder::Bits(31), &[(1 << 30, 31), (0, 31), (0, 31)]);
    assert_eq!(angles[0], -180.0);
}

#[test]
fn coordinate_angles_read_a_coord_for_each_flagged_component() {
    // Flags x and z; x is 10.0, z is -0.09375; y stays 0.
    let angles = angles(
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
    );
    assert_eq!(angles, [10.0, 0.0, -0.09375]);
}

#[test]
fn precise_angles_use_20_bits_for_each_flagged_component() {
    let angles = angles(
        QAngleDecoder::Precise,
        &[(0, 1), (1, 1), (0, 1), (1 << 19, 20)],
    );
    assert_eq!(angles, [0.0, 180.0, 0.0]);
}

#[test]
fn unscaled_angles_are_three_floats() {
    let angles = angles(
        QAngleDecoder::NoScale,
        &[
            (1.0f32.to_bits(), 32),
            (2.0f32.to_bits(), 32),
            (3.0f32.to_bits(), 32),
        ],
    );
    assert_eq!(angles, [1.0, 2.0, 3.0]);
}

#[test]
fn pitch_and_yaw_read_two_angles_and_leave_the_roll_zero() {
    let angles = angles(QAngleDecoder::PitchYaw(8), &[(32, 8), (192, 8)]);
    assert_eq!(angles, [45.0, 270.0, 0.0]);
}

#[test]
fn pitch_and_yaw_of_zero_or_32_bits_are_unscaled_floats() {
    for bits_declared in [0, 32] {
        let angles = angles(
            QAngleDecoder::PitchYaw(bits_declared),
            &[(1.5f32.to_bits(), 32), (2.5f32.to_bits(), 32)],
        );
        assert_eq!(angles, [1.5, 2.5, 0.0], "{bits_declared} bits");
    }
}

// --- vectors ---

#[test]
fn a_vector_is_its_components_one_after_the_other() {
    let decoder = Decoder::Vector {
        dimensions: 3,
        element: FloatDecoder::NoScale,
    };
    let writer = bits(&[
        (1.0f32.to_bits(), 32),
        (2.0f32.to_bits(), 32),
        (3.0f32.to_bits(), 32),
    ]);
    assert_eq!(
        decode(decoder, &writer),
        Ok(Value::Vector3([1.0, 2.0, 3.0]))
    );
}

#[test]
fn vectors_of_two_and_four_components_are_vectors_of_two_and_four() {
    let element = FloatDecoder::Coord;
    let one = [(1, 1), (0, 1), (0, 1), (0, 14)];
    let pattern: Vec<_> = std::iter::repeat_n(one, 4).flatten().collect();
    assert_eq!(
        decode(
            Decoder::Vector {
                dimensions: 2,
                element
            },
            &bits(&pattern)
        ),
        Ok(Value::Vector2([1.0, 1.0]))
    );
    assert_eq!(
        decode(
            Decoder::Vector {
                dimensions: 4,
                element
            },
            &bits(&pattern)
        ),
        Ok(Value::Vector4([1.0; 4]))
    );
}

#[test]
fn a_normal_vector_gets_its_third_component_from_the_other_two() {
    // x absent, y absent, sign clear: (0, 0, 1); with the sign set: (0, 0, -1).
    assert_eq!(
        decode(Decoder::VectorNormal, &bits(&[(0, 2), (0, 1)])),
        Ok(Value::Vector3([0.0, 0.0, 1.0]))
    );
    assert_eq!(
        decode(Decoder::VectorNormal, &bits(&[(0, 2), (1, 1)])),
        Ok(Value::Vector3([0.0, 0.0, -1.0]))
    );
}

#[test]
fn a_normal_vector_component_is_11_bits_of_a_fraction_of_one_and_a_sign() {
    // x present: positive, 1023/2047; y present: negative, 2047/2047; the sign bit is set.
    let writer = bits(&[
        (1, 1),
        (1, 1),
        (0, 1),
        (1023, 11),
        (1, 1),
        (2047, 11),
        (1, 1),
    ]);
    let Ok(Value::Vector3([x, y, z])) = decode(Decoder::VectorNormal, &writer) else {
        panic!("a vector");
    };
    assert_eq!(x, 1023.0 * (1.0 / 2047.0));
    assert_eq!(y, -(2047.0 * (1.0 / 2047.0)));
    // The squares exceed 1: no third component, but the sign applies to its zero.
    assert_eq!(z.to_bits(), (-0.0f32).to_bits());
}

#[test]
fn a_normal_vector_of_unit_length_has_a_third_component_by_pythagoras() {
    let writer = bits(&[(1, 1), (0, 1), (0, 1), (1023, 11), (1, 1)]);
    let Ok(Value::Vector3([x, _, z])) = decode(Decoder::VectorNormal, &writer) else {
        panic!("a vector");
    };
    assert!(((x * x + z * z) - 1.0).abs() < 1e-6 && z < 0.0, "{x} {z}");
}

// --- pointers ---

#[test]
fn a_pointer_is_one_flag() {
    assert_eq!(
        decode(Decoder::Pointer, &bits(&[(1, 1)])),
        Ok(Value::Bool(true))
    );
}

#[test]
fn a_polymorphic_pointer_that_is_not_set_is_one_bit() {
    let (value, rest) = decode_with_rest(
        Decoder::PolymorphicPointer { types: 3 },
        &bits(&[(0, 1), (0xFF, 7)]),
    );
    assert_eq!((value, rest), (Value::Pointer(None), 7));
}

#[test]
fn a_polymorphic_pointer_that_is_set_names_its_alternative_as_a_ubitvar() {
    let mut writer = BitWriter::default();
    writer.bits(1, 1).ubitvar(2);
    assert_eq!(
        decode(Decoder::PolymorphicPointer { types: 3 }, &writer),
        Ok(Value::Pointer(Some(2)))
    );
}

#[test]
fn a_polymorphic_pointer_selecting_a_missing_alternative_is_an_error() {
    let mut writer = BitWriter::default();
    writer.bits(1, 1).ubitvar(3);
    assert_eq!(
        decode(Decoder::PolymorphicPointer { types: 3 }, &writer)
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
fn integer_types_get_varints() {
    for (base_type, decoder) in [
        ("uint8", Decoder::VarUnsigned32),
        ("uint16", Decoder::VarUnsigned32),
        ("uint32", Decoder::VarUnsigned32),
        ("uint64", Decoder::VarUnsigned64),
        ("int8", Decoder::VarSigned32),
        ("int16", Decoder::VarSigned32),
        ("int32", Decoder::VarSigned32),
        ("int64", Decoder::VarSigned64),
        ("bool", Decoder::Bool),
    ] {
        assert_eq!(
            resolve(base_type, Encoding::default()),
            Ok(decoder),
            "{base_type}"
        );
    }
}

#[test]
fn handles_colors_and_tokens_get_the_varint_of_their_width() {
    for (base_type, decoder) in [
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
        ("HeroID_t", Decoder::VarSigned32),
    ] {
        assert_eq!(
            resolve(base_type, Encoding::default()),
            Ok(decoder),
            "{base_type}"
        );
    }
}

#[test]
fn strings_blobs_and_special_types_get_their_own_decoders() {
    for (base_type, decoder) in [
        ("CUtlSymbolLarge", Decoder::String),
        ("char", Decoder::String),
        ("CUtlString", Decoder::String),
        ("CGlobalSymbol", Decoder::String),
        ("CUtlBinaryBlock", Decoder::Blob),
        ("HSequence", Decoder::MinusOne),
        ("GameTime_t", Decoder::Float(FloatDecoder::NoScale)),
        ("BloodType", Decoder::Unsigned(8)),
    ] {
        assert_eq!(
            resolve(base_type, Encoding::default()),
            Ok(decoder),
            "{base_type}"
        );
    }
}

#[test]
fn a_type_nothing_is_known_about_is_read_as_an_unsigned_varint() {
    assert_eq!(
        resolve("ECourierState", Encoding::default()),
        Ok(Decoder::VarUnsigned32)
    );
}

#[test]
fn the_fixed8_encoder_makes_a_byte_signed_for_int8_only() {
    let encoding = Encoding {
        encoder: Some("fixed8"),
        ..Encoding::default()
    };
    assert_eq!(resolve("int8", encoding), Ok(Decoder::Signed(8)));
    assert_eq!(resolve("uint8", encoding), Ok(Decoder::Unsigned(8)));
    assert_eq!(resolve("uint32", encoding), Ok(Decoder::Unsigned(8)));
}

#[test]
fn the_fixed64_encoder_overrides_the_type() {
    let encoding = Encoding {
        encoder: Some("fixed64"),
        ..Encoding::default()
    };
    assert_eq!(resolve("uint64", encoding), Ok(Decoder::Fixed64));
}

#[test]
fn a_float_without_bits_is_unscaled_whatever_its_range() {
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
fn a_float_with_bits_is_quantized_with_a_default_range_of_zero_to_one() {
    let encoding = Encoding {
        bit_count: Some(8),
        ..Encoding::default()
    };
    assert_eq!(
        resolve("float32", encoding),
        Ok(Decoder::Float(FloatDecoder::Quantized(quantized(
            8, 0, 0.0, 1.0
        ))))
    );
}

#[test]
fn only_the_low_four_flags_of_a_quantized_float_apply() {
    let encoding = Encoding {
        bit_count: Some(8),
        flags: Some(0x10 | 2),
        low_value: Some(0.0),
        high_value: Some(60.0),
        ..Encoding::default()
    };
    assert_eq!(
        resolve("CNetworkedQuantizedFloat", encoding),
        Ok(Decoder::Float(FloatDecoder::Quantized(quantized(
            8, 2, 0.0, 60.0
        ))))
    );
}

#[test]
fn the_coord_encoder_makes_a_float_a_coord_whatever_its_bits() {
    let encoding = Encoding {
        encoder: Some("coord"),
        bit_count: Some(8),
        ..Encoding::default()
    };
    assert_eq!(
        resolve("float32", encoding),
        Ok(Decoder::Float(FloatDecoder::Coord))
    );
}

#[test]
fn vectors_are_made_of_the_float_decoder_of_their_encoding() {
    let encoding = Encoding {
        encoder: Some("coord"),
        ..Encoding::default()
    };
    let element = FloatDecoder::Coord;
    assert_eq!(
        resolve("Vector", encoding),
        Ok(Decoder::Vector {
            dimensions: 3,
            element
        })
    );
    assert_eq!(
        resolve("VectorWS", encoding),
        Ok(Decoder::Vector {
            dimensions: 3,
            element
        })
    );
    assert_eq!(
        resolve("Vector2D", encoding),
        Ok(Decoder::Vector {
            dimensions: 2,
            element
        })
    );
    assert_eq!(
        resolve("Vector4D", encoding),
        Ok(Decoder::Vector {
            dimensions: 4,
            element
        })
    );
    assert_eq!(
        resolve("Quaternion", encoding),
        Ok(Decoder::Vector {
            dimensions: 4,
            element
        })
    );
}

#[test]
fn the_normal_encoder_makes_only_a_three_component_vector_a_normal_vector() {
    let encoding = Encoding {
        encoder: Some("normal"),
        ..Encoding::default()
    };
    assert_eq!(resolve("Vector", encoding), Ok(Decoder::VectorNormal));
    assert_eq!(
        resolve("Vector2D", encoding),
        Ok(Decoder::Vector {
            dimensions: 2,
            element: FloatDecoder::NoScale
        })
    );
}

#[test]
fn angles_are_chosen_by_encoder_and_bits() {
    let angle = |encoder, bit_count| {
        resolve(
            "QAngle",
            Encoding {
                encoder,
                bit_count,
                ..Encoding::default()
            },
        )
    };
    assert_eq!(
        angle(None, None),
        Ok(Decoder::QAngle(QAngleDecoder::Coords))
    );
    assert_eq!(
        angle(None, Some(13)),
        Ok(Decoder::QAngle(QAngleDecoder::Bits(13)))
    );
    assert_eq!(
        angle(None, Some(32)),
        Ok(Decoder::QAngle(QAngleDecoder::NoScale))
    );
    assert_eq!(
        angle(Some("qangle_precise"), None),
        Ok(Decoder::QAngle(QAngleDecoder::Precise))
    );
    // Raw floats win over the name of the encoder.
    assert_eq!(
        angle(Some("qangle_precise"), Some(32)),
        Ok(Decoder::QAngle(QAngleDecoder::NoScale))
    );
    assert_eq!(
        angle(Some("qangle_pitch_yaw"), Some(8)),
        Ok(Decoder::QAngle(QAngleDecoder::PitchYaw(8)))
    );
    assert_eq!(
        angle(Some("qangle_pitch_yaw"), Some(32)),
        Ok(Decoder::QAngle(QAngleDecoder::PitchYaw(32)))
    );
}

#[test]
fn an_angle_with_a_bit_count_it_cannot_have_is_an_error() {
    let angle = |encoder, bit_count| {
        resolve(
            "QAngle",
            Encoding {
                encoder,
                bit_count,
                ..Encoding::default()
            },
        )
    };
    assert_eq!(
        angle(None, Some(-3)).unwrap_err().to_string(),
        "an angle cannot have -3 bits, only 0 to 32"
    );
    assert_eq!(
        angle(Some("qangle_pitch_yaw"), Some(33))
            .unwrap_err()
            .to_string(),
        "a pitch and yaw angle cannot have 33 bits, only 0 to 32"
    );
}

#[test]
fn an_unrepresentable_quantized_range_is_an_error_naming_it() {
    let encoding = Encoding {
        bit_count: Some(8),
        high_value: Some(f32::INFINITY),
        ..Encoding::default()
    };
    assert_eq!(
        resolve("float32", encoding).unwrap_err().to_string(),
        "a quantized float of 8 bits cannot represent the range 0 to inf"
    );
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
