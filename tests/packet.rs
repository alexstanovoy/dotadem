//! The bit reader, the protobuf wire reader and the net messages of packets.

mod common;

use std::borrow::Cow;

use common::*;
use dotadem::bits::BitReader;
use dotadem::protobuf::{Field, Fields, MAX_GROUP_DEPTH, Value, bytes_field};
use dotadem::{
    Demo, DemoMessage, DemoReader, Error, Limits, NetMessage, PacketMessages, Serializers,
    full_packet_messages, packet_messages,
};

fn messages(payload: &[u8]) -> Vec<(u32, Vec<u8>)> {
    packet_messages(payload)
        .map(|m| {
            let m = m.unwrap();
            (m.kind, m.payload.into_owned())
        })
        .collect()
}

fn packet_error(payload: &[u8]) -> String {
    packet_messages(payload)
        .find_map(Result::err)
        .expect("a message fails")
        .to_string()
}

fn fields_error(message: &[u8]) -> String {
    Fields::new(message)
        .find_map(Result::err)
        .expect("a field fails")
        .to_string()
}

fn assert_net_msg_limit(
    results: &[Result<NetMessage<'_>, Error>],
    ok_count: usize,
    expected: &str,
) {
    assert_eq!(results.len(), ok_count + 1);
    assert!(results[..ok_count].iter().all(Result::is_ok));
    assert_eq!(
        results[ok_count].as_ref().unwrap_err().to_string(),
        expected
    );
}

// --- bit reader ---

#[test]
fn bits_read_lsb_first_unaligned_and_zero_at_eof() {
    let mut reader = BitReader::new(&[0b1010_0101, 0b0000_0011]);
    assert_eq!(reader.read_bits(3).unwrap(), 0b101);
    assert_eq!(reader.read_bits(7).unwrap(), 0b111_0100);
    assert_eq!((reader.position(), reader.bits_left()), (10, 6));

    let value = 0xdead_beefu32;
    let mut writer = BitWriter::default();
    writer.bits(0b101, 3).bits(value, 32);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    assert_eq!(reader.read_bits(3).unwrap(), 0b101);
    assert_eq!(reader.read_bits(32).unwrap(), value);

    assert_eq!(BitReader::new(&[]).read_bits(0).unwrap(), 0);

    let mut reader = BitReader::new(&[0xff]);
    reader.read_bits(1).unwrap();
    assert_eq!(
        reader.read_bits(8).unwrap_err().to_string(),
        "bits needs 8 bits but only 7 are left"
    );
    assert_eq!(reader.position(), 1);
}

#[test]
fn peeking_zero_pads_at_every_offset_and_leaves_position_unchanged() {
    let bytes = [0xda, 0x29, 0xcd, 0xff, 0x60, 0x96, 0x02, 0xac, 0x23, 0x41];
    for position in 0..=bytes.len() * 8 {
        let mut reader = BitReader::new(&bytes);
        reader.skip_bits("test", position as u64).unwrap();
        for count in 0..=32 {
            let expected = (0..count).fold(0, |value, bit| {
                let source = position + bit as usize;
                let byte = bytes.get(source / 8).copied().unwrap_or(0);
                value | (u32::from((byte >> (source % 8)) & 1) << bit)
            });
            assert_eq!(
                reader.peek_bits(count),
                expected,
                "position {position}, count {count}"
            );
            assert_eq!(reader.position(), position as u64);
        }
    }
}

#[test]
fn bit_runs_append_complete_and_partial_bytes_at_every_alignment() {
    let input = [0x23, 0x00, 0xff, 0x6d, 0xb4];
    for shift in 0..8 {
        for tail in 0..8 {
            let mut writer = BitWriter::default();
            writer.bits(0, shift).bytes(&input).bits(0xff, tail);
            let bytes = writer.finish();
            let mut reader = BitReader::new(&bytes);
            reader.read_bits(shift).unwrap();
            let mut out = vec![0x36];
            reader
                .read_bits_into(40 + u64::from(tail), &mut out)
                .unwrap();
            let mut expected = vec![0x36];
            expected.extend_from_slice(&input);
            if tail != 0 {
                expected.push((1 << tail) - 1);
            }
            assert_eq!(out, expected, "shift {shift}, tail {tail}");
            assert_eq!(reader.position(), 40 + u64::from(shift + tail));
        }
    }
}

#[test]
fn terminated_strings_and_bit_runs_handle_bounds_and_partial_bytes() {
    let mut writer = BitWriter::default();
    writer.bits(1, 3).bytes(b"key").bits(0, 8).bytes(b"next");
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.read_bits(3).unwrap();
    let mut out = Vec::new();
    assert_eq!(reader.read_terminated(&mut out, 10), Ok(true));
    assert_eq!((out.as_slice(), reader.position()), (&b"key"[..], 3 + 32));

    let raw = [b'a'; 8];
    let mut out = Vec::new();
    assert_eq!(BitReader::new(&raw).read_terminated(&mut out, 4), Ok(false));
    assert_eq!(out, b"aaaa");
    assert_eq!(
        BitReader::new(&raw[..2])
            .read_terminated(&mut Vec::new(), 4)
            .unwrap_err()
            .to_string(),
        "bits needs 8 bits but only 0 are left"
    );

    let mut writer = BitWriter::default();
    writer.bits(1, 1).bits(0xab, 8).bits(0b101, 3);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.read_bits(1).unwrap();
    let mut out = Vec::new();
    reader.read_bits_into(11, &mut out).unwrap();
    assert_eq!(out, [0xab, 0b101]);
    assert_eq!(
        reader.read_bits_into(8, &mut out).unwrap_err().to_string(),
        "bits needs 8 bits but only 4 are left"
    );
}

#[test]
#[should_panic(expected = "read_bits reads at most 32 bits, asked for 33")]
fn reading_more_than_thirty_two_bits_at_once_is_a_caller_mistake() {
    let _ = BitReader::new(&[0; 8]).read_bits(33);
}

#[test]
fn ubitvar_and_varint32_cover_all_widths_and_errors() {
    for value in [0, 15, 16, 255, 256, 4095, 4096, 1 << 20, u32::MAX] {
        let mut writer = BitWriter::default();
        writer.ubitvar(value);
        assert_eq!(
            BitReader::new(&writer.finish()).read_ubitvar().unwrap(),
            value,
            "value {value}"
        );
    }
    for (value, bits) in [(15, 6), (255, 10), (4095, 14), (4096, 34)] {
        let mut writer = BitWriter::default();
        writer.ubitvar(value).bits(0, 40);
        let bytes = writer.finish();
        let mut reader = BitReader::new(&bytes);
        reader.read_ubitvar().unwrap();
        assert_eq!(reader.position(), bits, "value {value}");
    }
    // 6 bits 0b01_0011: selector 01 (4 more bits), low part 3; extra 0b1010 -> 0xA3.
    let mut writer = BitWriter::default();
    writer.bits(0b01_0011, 6).bits(0b1010, 4);
    assert_eq!(
        BitReader::new(&writer.finish()).read_ubitvar().unwrap(),
        0xa3
    );

    let mut cut = BitWriter::default();
    cut.bits(0x30, 6).bits(0, 20);
    assert_eq!(
        BitReader::new(&cut.finish())
            .read_ubitvar()
            .unwrap_err()
            .to_string(),
        "bits needs 28 bits but only 26 are left"
    );

    let mut writer = BitWriter::default();
    writer.bits(1, 3).varint32(300).varint32(u32::MAX);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.read_bits(3).unwrap();
    assert_eq!(reader.read_varint32().unwrap(), 300);
    assert_eq!(reader.read_varint32().unwrap(), u32::MAX);

    let mut overflow = BitReader::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]);
    assert_eq!(
        overflow.read_varint32().unwrap_err().to_string(),
        "varint varint does not fit in 32 bits"
    );
}

#[test]
fn read_bytes_borrows_aligned_copies_unaligned_and_checks_bounds() {
    let data = [1, 2, 3, 4];
    let mut reader = BitReader::new(&data);
    reader.read_bits(8).unwrap();
    let bytes = reader.read_bytes(2).unwrap();
    assert_eq!(bytes.as_ref(), [2, 3]);
    assert!(matches!(bytes, Cow::Borrowed(_)));

    let mut writer = BitWriter::default();
    writer.bits(0b101, 3).bytes(&[0xab, 0xcd, 0xef]);
    let raw = writer.finish();
    let mut reader = BitReader::new(&raw);
    reader.read_bits(3).unwrap();
    let read = reader.read_bytes(3).unwrap();
    assert_eq!(read.as_ref(), [0xab, 0xcd, 0xef]);
    assert!(matches!(read, Cow::Owned(_)));
    assert_eq!(reader.bits_left(), 5);

    let mut reader = BitReader::new(&[0xff]);
    reader.read_bits(3).unwrap();
    assert!(reader.read_bytes(0).unwrap().is_empty());

    let mut reader = BitReader::new(&[1, 2]);
    reader.read_bits(3).unwrap();
    assert_eq!(
        reader.read_bytes(2).unwrap_err().to_string(),
        "bytes needs 16 bits but only 13 are left"
    );
}

// --- protobuf ---

#[test]
fn protobuf_reads_all_wire_types_groups_and_bytes_field() {
    let msg = message(&[
        field_varint(1, 150),
        field_fixed64(2, 1),
        field_bytes(3, b"abc"),
        field_fixed32(4, 2),
    ]);
    let fields: Vec<_> = Fields::new(&msg).map(Result::unwrap).collect();
    assert_eq!(
        fields,
        [
            Field {
                number: 1,
                value: Value::Varint(150)
            },
            Field {
                number: 2,
                value: Value::Fixed64(1)
            },
            Field {
                number: 3,
                value: Value::Bytes(b"abc")
            },
            Field {
                number: 4,
                value: Value::Fixed32(2)
            },
        ]
    );
    assert_eq!(
        Fields::new(&field_varint(1, u64::MAX))
            .next()
            .unwrap()
            .unwrap()
            .value,
        Value::Varint(u64::MAX)
    );

    let mut grouped = vec![1 << 3 | 3, 2 << 3 | 3];
    grouped.extend(field_varint(5, 9));
    grouped.extend([2 << 3 | 4, 1 << 3 | 4]);
    grouped.extend(field_varint(7, 1));
    assert_eq!(
        Fields::new(&grouped)
            .map(Result::unwrap)
            .collect::<Vec<_>>(),
        [Field {
            number: 7,
            value: Value::Varint(1)
        }]
    );

    let mut max_depth: Vec<u8> = (0..MAX_GROUP_DEPTH).map(|_| 1 << 3 | 3).collect();
    max_depth.extend((0..MAX_GROUP_DEPTH).map(|_| 1 << 3 | 4));
    assert_eq!(Fields::new(&max_depth).count(), 0);

    let repeated = message(&[
        field_bytes(3, b"first"),
        field_varint(1, 7),
        field_bytes(3, b"second"),
    ]);
    assert_eq!(bytes_field(&repeated, 3).unwrap(), Some(&b"second"[..]));
    assert_eq!(bytes_field(&repeated, 4).unwrap(), None);

    let wrong = message(&[field_varint(1, 7), field_varint(3, 7)]);
    let (offset, fault) = bytes_field(&wrong, 3).unwrap_err();
    assert_eq!(
        (offset, fault.to_string()),
        (2, "field 3 has wire type 0, expected 2".into())
    );
}

#[test]
fn protobuf_malformed_inputs_report_exact_errors_and_fuse() {
    let mut eleven_byte = vec![1 << 3];
    eleven_byte.extend([0x80; 10]);
    eleven_byte.push(0);
    let over_depth: Vec<u8> = (0..=MAX_GROUP_DEPTH).map(|_| 1 << 3 | 3).collect();

    let cases: &[(&[u8], &str)] = &[
        (&eleven_byte, "varint field varint does not fit in 64 bits"),
        (&over_depth, "protobuf groups are nested deeper than 16"),
        (
            &[1 << 3 | 3, 2 << 3 | 4],
            "protobuf group end of field 2 does not match an open group",
        ),
        (
            &[1 << 3 | 4],
            "protobuf group end of field 1 does not match an open group",
        ),
        (&[1 << 3 | 3], "field tag needs 1 bytes but only 0 are left"),
        (&[9 << 3 | 6], "field 9 has invalid wire type 6"),
        (&[1 << 3 | 3, 4 << 3 | 7], "field 4 has invalid wire type 7"),
        (&[0, 1], "field number 0 is invalid"),
        (
            &[1 << 3 | 2, 5, b'a'],
            "length-delimited field needs 5 bytes but only 1 are left",
        ),
        (
            &[1 << 3 | 2, 0xff, 0xff, 0xff, 0xff, 0x0f],
            "length-delimited field needs 4294967295 bytes but only 0 are left",
        ),
    ];
    for &(input, expected) in cases {
        assert_eq!(fields_error(input), expected);
    }

    let mut fields = Fields::new(&[0, 1, 1 << 3, 1]);
    assert!(fields.next().unwrap().is_err());
    assert!(fields.next().is_none());
}

// --- net messages ---

#[test]
fn packet_yields_messages_borrowing_aligned_and_handling_padding_and_full_packets() {
    let payload = packet_payload(&[(5, b"a"), (200, b"bcd"), (3000, b""), (70_000, b"xyz")]);
    assert_eq!(
        messages(&payload),
        [
            (5, b"a".to_vec()),
            (200, b"bcd".to_vec()),
            (3000, b"".to_vec()),
            (70_000, b"xyz".to_vec()),
        ]
    );

    // 6 + 8 + 16 bits, then 10 + 8 more: second payload starts on a byte boundary.
    let aligned = packet_payload(&[(1, b"ab"), (100, b"cd")]);
    let found: Vec<NetMessage<'_>> = packet_messages(&aligned).map(Result::unwrap).collect();
    assert!(matches!(found[0].payload, Cow::Owned(_)));
    assert!(matches!(found[1].payload, Cow::Borrowed(_)));
    assert_eq!(found[1].payload.as_ref(), b"cd");

    let big: Vec<u8> = (0..70_000).map(|i| (i % 251) as u8).collect();
    assert_eq!(
        messages(&packet_payload(&[(7, &big), (8, &big)])),
        [(7, big.clone()), (8, big)]
    );
    assert!(messages(&field_varint(1, 5)).is_empty());
    assert!(messages(&[]).is_empty());

    let surrounded = message(&[
        field_varint(1, 42),
        field_bytes(2, b"ignored"),
        packet_payload(&[(4, b"hi")]),
        field_varint(9, 1),
    ]);
    assert_eq!(messages(&surrounded), [(4, b"hi".to_vec())]);

    let mut padded = BitWriter::default();
    padded.message(9, b"x");
    assert_ne!(padded.bit_len() % 8, 0, "the test needs padding");
    assert_eq!(
        messages(&field_bytes(3, &padded.finish())),
        [(9, b"x".to_vec())]
    );

    let full = message(&[
        field_bytes(1, b"string tables"),
        field_bytes(2, &packet_payload(&[(10, b"nested")])),
    ]);
    let found: Vec<_> = full_packet_messages(&full).map(Result::unwrap).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].kind, found[0].payload.as_ref()),
        (10, &b"nested"[..])
    );
    assert!(full_packet_messages(&field_bytes(1, b"x")).next().is_none());
}

#[test]
fn malformed_packets_report_exact_errors_and_stop() {
    let mut cut_payload = BitWriter::default();
    cut_payload
        .message(1, b"ab")
        .ubitvar(2)
        .varint32(50)
        .bytes(b"short");
    let mut cut_size = BitWriter::default();
    cut_size.ubitvar(1).bits(0x80, 8).bits(0, 2);
    let mut bad_proto = field_varint(1, 1);
    bad_proto.extend([3 << 3 | 2, 9, b'a']);

    let cases: &[(Vec<u8>, &str)] = &[
        (
            field_bytes(3, &cut_payload.finish()),
            "net message 1 at bit 30: bytes needs 400 bits but only 44 are left",
        ),
        (
            field_bytes(3, &cut_size.finish()),
            "net message 0 at bit 0: bits needs 8 bits but only 2 are left",
        ),
        (
            bad_proto,
            "packet at byte 2: length-delimited field needs 9 bytes but only 1 are left",
        ),
        (
            field_varint(3, 5),
            "packet at byte 0: field 3 has wire type 0, expected 2",
        ),
    ];
    for (payload, expected) in cases {
        assert_eq!(packet_error(payload), *expected);
    }

    let mut writer = BitWriter::default();
    writer.message(1, b"ok").ubitvar(2).varint32(99);
    let partial = field_bytes(3, &writer.finish());
    let results: Vec<_> = packet_messages(&partial).collect();
    assert_eq!(results.len(), 2);
    assert!(results[0].is_ok() && results[1].is_err());

    let proto_err: Vec<_> = packet_messages(&[0xff]).collect();
    assert_eq!(proto_err.len(), 1);
    assert!(matches!(proto_err[0], Err(Error::Packet { offset: 0, .. })));
}

#[test]
fn packet_messages_and_bit_streams_enforce_all_limits() {
    let big_msg = packet_payload(&[(1, &[0; 100])]);
    let three_msgs = packet_payload(&[(1, b"a"), (2, b"b"), (3, b"c")]);
    let cases: &[(&[u8], Limits, usize, String)] = &[
        (
            &big_msg,
            Limits {
                max_payload_bytes: 99,
                ..Limits::DEFAULT
            },
            0,
            "net message 0 at bit 0: payload is 100 bytes, above the 99 limit".into(),
        ),
        (
            &three_msgs,
            Limits {
                max_net_messages: 2,
                ..Limits::DEFAULT
            },
            2,
            "net message 2 at bit 44: more than 2 net messages".into(),
        ),
        (
            &big_msg,
            Limits {
                max_decompressed_bytes: 50,
                ..Limits::DEFAULT
            },
            0,
            format!(
                "packet at byte 0: payload is {} bytes, above the 50 limit",
                big_msg.len()
            ),
        ),
    ];
    for (payload, limits, ok_count, expected) in cases {
        let results: Vec<_> = PacketMessages::new(payload, *limits).collect();
        assert_net_msg_limit(&results, *ok_count, expected);
    }

    let stream = net_stream(&[(1, &[0u8; 64])]);
    let err = PacketMessages::of_bit_stream(
        &stream,
        Limits {
            max_decompressed_bytes: 32,
            ..Limits::DEFAULT
        },
    )
    .next()
    .unwrap()
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        format!(
            "packet at byte 0: payload is {} bytes, above the 32 limit",
            stream.len()
        )
    );
}

#[test]
fn typed_ingestion_propagates_small_limits_end_to_end() {
    let three_msgs = packet_payload(&[(1, b"a"), (2, b"b"), (3, b"c")]);
    let small = Limits {
        max_net_messages: 2,
        max_symbols: 1,
        ..Limits::DEFAULT
    };
    let file = demo(&[frame(PACKET, 1, &three_msgs)]);
    let parsed = Demo::parse_with_limits(&file, small).unwrap();
    let streamed = DemoReader::with_limits(&file[..], small).unwrap();
    assert_eq!((parsed.limits(), streamed.limits()), (small, small));
    for frame in [
        parsed.frames().next().unwrap().unwrap(),
        streamed.into_iter().next().unwrap().unwrap(),
    ] {
        assert_eq!(frame.limits(), small);
        let packet = unwrap_pat!(frame.decode().unwrap(), DemoMessage::Packet(p) => p);
        assert_eq!(packet.limits(), small);
        for results in [
            packet.messages().collect::<Vec<_>>(),
            packet.messages_with_limits(small).collect::<Vec<_>>(),
        ] {
            assert_net_msg_limit(
                &results,
                2,
                "net message 2 at bit 44: more than 2 net messages",
            );
        }
    }

    let mut sb = SerializerBuilder::default();
    sb.serializer("CA", vec![value("int32", "m_a")]);
    let err = Serializers::from_bytes_with_limits(&sb.bytes(), &small).unwrap_err();
    assert!(err.to_string().contains("symbols"), "{err}");
}

#[test]
fn normal_typed_packet_messages_inherits_reader_limits() {
    let two_msgs = packet_payload(&[(1, b""), (2, b"")]);
    let full_payload = message(&[field_bytes(1, &[]), field_bytes(2, &two_msgs)]);
    let one_msg = Limits {
        max_net_messages: 1,
        ..Limits::DEFAULT
    };
    let file = demo(&[
        frame(PACKET, 1, &two_msgs),
        frame(FULL_PACKET, 2, &full_payload),
    ]);
    let slice_frames: Vec<_> = Demo::parse_with_limits(&file, one_msg)
        .unwrap()
        .frames()
        .map(Result::unwrap)
        .collect();
    let stream_frames: Vec<_> = DemoReader::with_limits(&file[..], one_msg)
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for frames in [slice_frames, stream_frames] {
        let packet = unwrap_pat!(frames[0].decode().unwrap(), DemoMessage::Packet(p) => p);
        assert_net_msg_limit(
            &packet.messages().collect::<Vec<_>>(),
            1,
            "net message 1 at bit 14: more than 1 net messages",
        );
        let full = unwrap_pat!(frames[1].decode().unwrap(), DemoMessage::FullPacket(f) => f);
        let nested = full.packet().unwrap().unwrap();
        assert_net_msg_limit(
            &nested.messages().collect::<Vec<_>>(),
            1,
            "net message 1 at bit 14: more than 1 net messages",
        );
    }
}

#[test]
fn d5_read_terminated_accepts_exact_limit_with_nul_and_zero_limit_with_nul() {
    let mut raw = vec![b'a'; 4];
    raw.push(0);
    raw.push(0x5A);
    let mut reader = BitReader::new(&raw);
    let mut out = Vec::new();
    assert_eq!(reader.read_terminated(&mut out, 4), Ok(true));
    assert_eq!(out, b"aaaa");
    assert_eq!(reader.read_bits(8), Ok(0x5A));

    let zero_only = [0u8, 0x3C];
    let mut zreader = BitReader::new(&zero_only);
    let mut zout = Vec::new();
    assert_eq!(zreader.read_terminated(&mut zout, 0), Ok(true));
    assert!(zout.is_empty());
    assert_eq!(zreader.read_bits(8), Ok(0x3C));
}

#[test]
#[should_panic(expected = "peek_bits reads at most 32 bits, asked for 33")]
fn peeking_more_than_thirty_two_bits_is_a_caller_mistake() {
    let _ = BitReader::new(&[0; 8]).peek_bits(33);
}

#[test]
fn zero_terminator_at_exact_payload_limit_is_consumed() {
    for (data, limit, consumed, terminated) in [
        (b"a\0z".as_slice(), 1, 16, true),
        (b"az\0".as_slice(), 1, 8, false),
        (b"\0z".as_slice(), 0, 8, true),
        (b"z\0".as_slice(), 0, 0, false),
        (b"a\0z".as_slice(), 3, 16, true),
    ] {
        let mut reader = BitReader::new(data);
        let mut out = vec![b'!'];
        assert_eq!(reader.read_terminated(&mut out, limit), Ok(terminated));
        assert_eq!(reader.position(), consumed);
        assert_eq!(out, if limit == 0 { &b"!"[..] } else { &b"!a"[..] });

        let mut reader = BitReader::new(data);
        assert_eq!(reader.skip_until_zero(limit), Ok(terminated));
        assert_eq!(reader.position(), consumed);
        assert_eq!(reader.read_bits(8), Ok(u32::from(b'z')));
    }
}

#[test]
fn truncation_reports_bit_and_byte_bounds_without_advancing() {
    let mut reader = BitReader::new(&[0x80]);
    reader.skip_bits("padding", 7).unwrap();
    assert_eq!(reader.read_bit(), Ok(true));
    assert_eq!(
        reader.read_bit(),
        Err(dotadem::Fault::TruncatedBits {
            what: "bits",
            needed: 1,
            available: 0,
        })
    );
    let fault = dotadem::Fault::TruncatedBits {
        what: "bits",
        needed: 8,
        available: 0,
    };
    assert_eq!(reader.skip_until_zero(0), Err(fault.clone()));
    assert_eq!(reader.read_terminated(&mut Vec::new(), 0), Err(fault));
    assert_eq!(reader.position(), 8);

    if usize::BITS == 64 {
        assert_eq!(
            reader.read_bytes(usize::MAX),
            Err(dotadem::Fault::TruncatedBits {
                what: "bytes",
                needed: u64::MAX,
                available: 0,
            })
        );
    }
}

#[test]
fn strict_64_bit_varints_preserve_high_bits_and_reject_invalid_tenth_byte() {
    let mut writer = BitWriter::default();
    writer.bits(0b101, 3).bytes(&[0xff; 9]).bytes(&[1, 0x5a]);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.skip_bits("prefix", 3).unwrap();
    assert_eq!(reader.read_varint64(), Ok(u64::MAX));
    assert_eq!(reader.position(), 83);
    assert_eq!(reader.read_bits(8), Ok(0x5a));

    for final_byte in [2, 0x80] {
        let mut bytes = [0xff; 11];
        bytes[9] = final_byte;
        bytes[10] = 0x5a;
        let mut reader = BitReader::new(&bytes);
        assert_eq!(
            reader.read_varint64(),
            Err(dotadem::Fault::VarintOverflow {
                what: "varint",
                bits: 64,
            })
        );
        assert_eq!(reader.read_bits(8), Ok(0x5a));
    }
}

#[test]
fn packet_and_net_payload_exact_byte_limits_accept_the_message() {
    let mut writer = BitWriter::default();
    writer.message(5, b"abc");
    let wire = writer.finish();
    let limits = Limits {
        max_decompressed_bytes: wire.len(),
        max_payload_bytes: 3,
        max_net_messages: 1,
        ..Limits::DEFAULT
    };
    let mut messages = PacketMessages::of_bit_stream(&wire, limits);
    let first = messages.next().unwrap().unwrap();
    assert_eq!((first.kind, first.payload.as_ref()), (5, b"abc".as_slice()));
    assert_eq!(messages.next(), None);
}

#[test]
fn eight_trailing_bits_are_read_as_truncated_message_and_then_fused() {
    let mut messages = PacketMessages::of_bit_stream(&[5], Limits::DEFAULT);
    assert_eq!(
        messages.next(),
        Some(Err(Error::NetMessage {
            index: 0,
            bit: 0,
            fault: dotadem::Fault::TruncatedBits {
                what: "bits",
                needed: 8,
                available: 2
            },
        }))
    );
    assert_eq!(messages.next(), None);
}
