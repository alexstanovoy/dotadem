//! Every field decoder, chosen by a fuzzed type and encoding and run on a fuzzed bit stream
//! until it fails: no input panics, a read never moves the reader backwards or past the end, and
//! strings and binary blocks respect their limits. The first 12 bytes pick the decoder: a type, an
//! encoder, the bit count, the range and the flags.
#![no_main]

use dotadem::bits::BitReader;
use dotadem::decoder::{Decoder, Encoding, MAX_BLOB_BYTES, MAX_STRING_BYTES};
use dotadem::{Value, decode_field};
use libfuzzer_sys::fuzz_target;

const TYPES: [&str; 24] = [
    "float32",
    "CNetworkedQuantizedFloat",
    "QAngle",
    "Vector2D",
    "Vector",
    "VectorWS",
    "Vector4D",
    "Quaternion",
    "bool",
    "uint8",
    "uint32",
    "uint64",
    "int8",
    "int32",
    "int64",
    "char",
    "CUtlBinaryBlock",
    "CHandle",
    "CStrongHandle",
    "HSequence",
    "GameTime_t",
    "BloodType",
    "HeroID_t",
    "EUnknownEnum",
];
const ENCODERS: [Option<&str>; 8] = [
    None,
    Some("coord"),
    Some("normal"),
    Some("fixed8"),
    Some("fixed64"),
    Some("qangle_precise"),
    Some("qangle_pitch_yaw"),
    Some("unknown"),
];

fuzz_target!(|data: &[u8]| {
    let Some((header, stream)) = data.split_first_chunk::<12>() else {
        return;
    };
    let [kind, encoder, bits, flags, l0, l1, l2, l3, h0, h1, h2, h3] = *header;
    let encoding = Encoding {
        bit_count: Some(i32::from(bits as i8)),
        low_value: Some(f32::from_bits(u32::from_le_bytes([l0, l1, l2, l3]))),
        high_value: Some(f32::from_bits(u32::from_le_bytes([h0, h1, h2, h3]))),
        flags: Some(i32::from(flags)),
        encoder: ENCODERS[usize::from(encoder) % ENCODERS.len()],
    };
    let Ok(decoder) = Decoder::resolve(&encoding, TYPES[usize::from(kind) % TYPES.len()]) else {
        return;
    };
    let mut reader = BitReader::new(stream);
    // Every decoder but a zero-width one takes bits, so the stream bounds the loop.
    for _ in 0..=stream.len() * 8 {
        let before = reader.position();
        let Ok(value) = decode_field(&mut reader, &decoder) else {
            break;
        };
        assert!(reader.position() >= before);
        assert!(reader.position() <= stream.len() as u64 * 8);
        match value {
            Value::String(bytes) => assert!(bytes.len() <= MAX_STRING_BYTES),
            Value::Blob(bytes) => assert!(bytes.len() <= MAX_BLOB_BYTES),
            _ => {}
        }
        if reader.position() == before {
            break;
        }
    }
    assert!(!decoder.to_string().is_empty());
});
