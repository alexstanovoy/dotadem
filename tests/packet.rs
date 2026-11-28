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

// --- bit reader ---

#[test]
fn bits_are_read_lowest_bit_of_the_first_byte_first() {
    let mut reader = BitReader::new(&[0b1010_0101, 0b0000_0011]);
    assert_eq!(reader.read_bits(3).unwrap(), 0b101);
    assert_eq!(reader.read_bits(7).unwrap(), 0b111_0100);
    assert_eq!(reader.position(), 10);
    assert_eq!(reader.bits_left(), 6);
}

#[test]
fn thirty_two_bits_are_read_from_a_position_inside_a_byte() {
    let value = 0xdead_beefu32;
    let mut writer = BitWriter::default();
    writer.bits(0b101, 3).bits(value, 32);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    assert_eq!(reader.read_bits(3).unwrap(), 0b101);
    assert_eq!(reader.read_bits(32).unwrap(), value);
}

#[test]
fn zero_bits_read_zero_at_the_end_of_the_data() {
    let mut reader = BitReader::new(&[]);
    assert_eq!(reader.read_bits(0).unwrap(), 0);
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
fn a_terminated_string_stops_at_the_zero_and_leaves_the_rest() {
    let mut writer = BitWriter::default();
    writer.bits(1, 3).bytes(b"key").bits(0, 8).bytes(b"next");
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.read_bits(3).unwrap();
    let mut out = Vec::new();
    assert_eq!(reader.read_terminated(&mut out, 10), Ok(true));
    assert_eq!(out, b"key");
    assert_eq!(reader.position(), 3 + 4 * 8);
}

#[test]
fn a_string_without_a_zero_within_the_limit_is_reported_as_unterminated() {
    let bytes = [b'a'; 8];
    let mut out = Vec::new();
    assert_eq!(
        BitReader::new(&bytes).read_terminated(&mut out, 4),
        Ok(false)
    );
    assert_eq!(out, b"aaaa");
    assert_eq!(
        BitReader::new(&bytes[..2])
            .read_terminated(&mut Vec::new(), 4)
            .unwrap_err()
            .to_string(),
        "bits needs 8 bits but only 0 are left"
    );
}

#[test]
fn bits_are_read_into_bytes_lowest_first_with_zero_high_bits_in_the_last() {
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
fn reading_more_bits_than_are_left_names_both_counts() {
    let mut reader = BitReader::new(&[0xff]);
    reader.read_bits(1).unwrap();
    assert_eq!(
        reader.read_bits(8).unwrap_err().to_string(),
        "bits needs 8 bits but only 7 are left"
    );
    assert_eq!(reader.position(), 1);
}

#[test]
#[should_panic(expected = "read_bits reads at most 32 bits, asked for 33")]
fn reading_more_than_thirty_two_bits_at_once_is_a_caller_mistake() {
    let _ = BitReader::new(&[0; 8]).read_bits(33);
}

#[test]
fn ubitvar_reads_all_four_forms() {
    for value in [0, 15, 16, 255, 256, 4095, 4096, 1 << 20, u32::MAX] {
        let mut writer = BitWriter::default();
        writer.ubitvar(value);
        let bytes = writer.finish();
        assert_eq!(
            BitReader::new(&bytes).read_ubitvar().unwrap(),
            value,
            "value {value}"
        );
    }
}

#[test]
fn ubitvar_sizes_are_six_ten_fourteen_and_thirty_four_bits() {
    for (value, bits) in [(15, 6), (255, 10), (4095, 14), (4096, 34)] {
        let mut writer = BitWriter::default();
        writer.ubitvar(value).bits(0, 40);
        let bytes = writer.finish();
        let mut reader = BitReader::new(&bytes);
        reader.read_ubitvar().unwrap();
        assert_eq!(reader.position(), bits, "value {value}");
    }
}

#[test]
fn ubitvar_selector_with_a_specific_bit_pattern_is_decoded() {
    // 6 bits 0b01_0011: selector 01 (4 more bits), low part 3; extra bits 0b1010 -> 0xA3.
    let mut writer = BitWriter::default();
    writer.bits(0b01_0011, 6).bits(0b1010, 4);
    assert_eq!(
        BitReader::new(&writer.finish()).read_ubitvar().unwrap(),
        0xa3
    );
}

#[test]
fn ubitvar_cut_off_in_its_extra_bits_is_refused() {
    let mut writer = BitWriter::default();
    writer.bits(0x30, 6).bits(0, 20);
    let bytes = writer.finish();
    assert_eq!(
        BitReader::new(&bytes)
            .read_ubitvar()
            .unwrap_err()
            .to_string(),
        "bits needs 28 bits but only 26 are left"
    );
}

#[test]
fn varint32_is_read_a_byte_at_a_time_from_any_bit_position() {
    let mut writer = BitWriter::default();
    writer.bits(1, 3).varint32(300).varint32(u32::MAX);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.read_bits(3).unwrap();
    assert_eq!(reader.read_varint32().unwrap(), 300);
    assert_eq!(reader.read_varint32().unwrap(), u32::MAX);
}

#[test]
fn varint32_of_six_bytes_overflows() {
    let mut reader = BitReader::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]);
    assert_eq!(
        reader.read_varint32().unwrap_err().to_string(),
        "varint varint does not fit in 32 bits"
    );
}

#[test]
fn bytes_on_a_byte_boundary_are_borrowed() {
    let data = [1, 2, 3, 4];
    let mut reader = BitReader::new(&data);
    reader.read_bits(8).unwrap();
    let bytes = reader.read_bytes(2).unwrap();
    assert_eq!(bytes.as_ref(), [2, 3]);
    assert!(matches!(bytes, Cow::Borrowed(_)));
}

#[test]
fn bytes_off_a_byte_boundary_are_shifted_into_a_copy() {
    let mut writer = BitWriter::default();
    writer.bits(0b101, 3).bytes(&[0xab, 0xcd, 0xef]);
    let bytes = writer.finish();
    let mut reader = BitReader::new(&bytes);
    reader.read_bits(3).unwrap();
    let read = reader.read_bytes(3).unwrap();
    assert_eq!(read.as_ref(), [0xab, 0xcd, 0xef]);
    assert!(matches!(read, Cow::Owned(_)));
    assert_eq!(reader.bits_left(), 5);
}

#[test]
fn zero_bytes_off_a_byte_boundary_are_empty() {
    let mut reader = BitReader::new(&[0xff]);
    reader.read_bits(3).unwrap();
    assert!(reader.read_bytes(0).unwrap().is_empty());
}

#[test]
fn bytes_running_past_the_end_are_refused_even_when_a_partial_byte_remains() {
    let mut reader = BitReader::new(&[1, 2]);
    reader.read_bits(3).unwrap();
    assert_eq!(
        reader.read_bytes(2).unwrap_err().to_string(),
        "bytes needs 16 bits but only 13 are left"
    );
}

// --- protobuf ---

#[test]
fn protobuf_fields_of_every_wire_type_are_read_in_order() {
    let mut message = field_varint(1, 150);
    message.extend([2 << 3 | 1, 1, 0, 0, 0, 0, 0, 0, 0]);
    message.extend(field_bytes(3, b"abc"));
    message.extend([4 << 3 | 5, 2, 0, 0, 0]);
    let fields: Vec<_> = Fields::new(&message).map(Result::unwrap).collect();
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
}

#[test]
fn protobuf_varint_field_of_ten_bytes_holds_a_full_u64() {
    let message = field_varint(1, u64::MAX);
    assert_eq!(
        Fields::new(&message).next().unwrap().unwrap().value,
        Value::Varint(u64::MAX)
    );
}

#[test]
fn protobuf_varint_field_of_eleven_bytes_overflows() {
    let mut message = vec![1 << 3];
    message.extend([0x80; 10]);
    message.push(0);
    assert_eq!(
        fields_error(&message),
        "varint field varint does not fit in 64 bits"
    );
}

#[test]
fn protobuf_groups_are_skipped_with_their_nested_groups() {
    let mut message = vec![1 << 3 | 3, 2 << 3 | 3];
    message.extend(field_varint(5, 9));
    message.extend([2 << 3 | 4, 1 << 3 | 4]);
    message.extend(field_varint(7, 1));
    let fields: Vec<_> = Fields::new(&message).map(Result::unwrap).collect();
    assert_eq!(
        fields,
        [Field {
            number: 7,
            value: Value::Varint(1)
        }]
    );
}

#[test]
fn protobuf_groups_nested_to_the_limit_are_skipped() {
    let mut message: Vec<u8> = (0..MAX_GROUP_DEPTH).map(|_| 1 << 3 | 3).collect();
    message.extend((0..MAX_GROUP_DEPTH).map(|_| 1 << 3 | 4));
    assert_eq!(Fields::new(&message).count(), 0);
}

#[test]
fn protobuf_groups_nested_past_the_limit_are_refused() {
    let message: Vec<u8> = (0..=MAX_GROUP_DEPTH).map(|_| 1 << 3 | 3).collect();
    assert_eq!(
        fields_error(&message),
        "protobuf groups are nested deeper than 16"
    );
}

#[test]
fn protobuf_group_ended_by_another_field_number_is_refused() {
    assert_eq!(
        fields_error(&[1 << 3 | 3, 2 << 3 | 4]),
        "protobuf group end of field 2 does not match an open group"
    );
}

#[test]
fn protobuf_group_end_without_a_start_is_refused() {
    assert_eq!(
        fields_error(&[1 << 3 | 4]),
        "protobuf group end of field 1 does not match an open group"
    );
}

#[test]
fn protobuf_group_left_open_by_the_end_of_the_message_is_refused() {
    assert_eq!(
        fields_error(&[1 << 3 | 3]),
        "field tag needs 1 bytes but only 0 are left"
    );
}

#[test]
fn protobuf_wire_type_six_is_refused_with_its_field() {
    assert_eq!(
        fields_error(&[9 << 3 | 6]),
        "field 9 has invalid wire type 6"
    );
}

#[test]
fn protobuf_wire_type_seven_inside_a_group_is_refused_with_its_field() {
    assert_eq!(
        fields_error(&[1 << 3 | 3, 4 << 3 | 7]),
        "field 4 has invalid wire type 7"
    );
}

#[test]
fn protobuf_field_number_zero_is_refused() {
    assert_eq!(fields_error(&[0, 1]), "field number 0 is invalid");
}

#[test]
fn protobuf_length_past_the_message_is_refused() {
    assert_eq!(
        fields_error(&[1 << 3 | 2, 5, b'a']),
        "length-delimited field needs 5 bytes but only 1 are left"
    );
}

#[test]
fn protobuf_length_of_four_billion_is_refused_without_allocating() {
    assert_eq!(
        fields_error(&[1 << 3 | 2, 0xff, 0xff, 0xff, 0xff, 0x0f]),
        "length-delimited field needs 4294967295 bytes but only 0 are left"
    );
}

#[test]
fn protobuf_fields_end_after_the_first_error() {
    let mut fields = Fields::new(&[0, 1, 1 << 3, 1]);
    assert!(fields.next().unwrap().is_err());
    assert!(fields.next().is_none());
}

#[test]
fn bytes_field_takes_the_last_of_a_repeated_field_and_skips_the_rest() {
    let mut message = field_bytes(3, b"first");
    message.extend(field_varint(1, 7));
    message.extend(field_bytes(3, b"second"));
    assert_eq!(bytes_field(&message, 3).unwrap(), Some(&b"second"[..]));
    assert_eq!(bytes_field(&message, 4).unwrap(), None);
}

#[test]
fn bytes_field_of_another_wire_type_names_the_field_and_its_offset() {
    let mut message = field_varint(1, 7);
    message.extend(field_varint(3, 7));
    let (offset, fault) = bytes_field(&message, 3).unwrap_err();
    assert_eq!(offset, 2);
    assert_eq!(fault.to_string(), "field 3 has wire type 0, expected 2");
}

// --- net messages ---

#[test]
fn packet_yields_every_message_with_its_type_and_payload() {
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
}

#[test]
fn packet_message_after_a_six_bit_type_is_copied_and_one_after_a_ten_bit_type_may_be_borrowed() {
    let payload = packet_payload(&[(1, b"ab"), (100, b"cd")]);
    let found: Vec<NetMessage<'_>> = packet_messages(&payload).map(Result::unwrap).collect();
    assert!(matches!(found[0].payload, Cow::Owned(_)));
    // 6 + 8 + 16 bits, then 10 + 8 more: the second payload starts on a byte boundary.
    assert!(matches!(found[1].payload, Cow::Borrowed(_)));
    assert_eq!(found[1].payload.as_ref(), b"cd");
}

#[test]
fn packet_with_large_message_payloads_reads_them_whole() {
    let big: Vec<u8> = (0..70_000).map(|i| (i % 251) as u8).collect();
    let payload = packet_payload(&[(7, &big), (8, &big)]);
    assert_eq!(messages(&payload), [(7, big.clone()), (8, big)]);
}

#[test]
fn packet_without_a_data_field_has_no_messages() {
    assert!(messages(&field_varint(1, 5)).is_empty());
    assert!(messages(&[]).is_empty());
}

#[test]
fn packet_skips_unknown_fields_around_the_data() {
    let mut payload = field_varint(1, 42);
    payload.extend(field_bytes(2, b"ignored"));
    payload.extend(packet_payload(&[(4, b"hi")]));
    payload.extend(field_varint(9, 1));
    assert_eq!(messages(&payload), [(4, b"hi".to_vec())]);
}

#[test]
fn packet_ignores_the_padding_bits_after_the_last_message() {
    let mut writer = BitWriter::default();
    writer.message(9, b"x");
    assert_ne!(writer.bit_len() % 8, 0, "the test needs padding");
    assert_eq!(
        messages(&field_bytes(3, &writer.finish())),
        [(9, b"x".to_vec())]
    );
}

#[test]
fn packet_message_cut_off_in_its_payload_names_index_and_bit() {
    let mut writer = BitWriter::default();
    writer
        .message(1, b"ab")
        .ubitvar(2)
        .varint32(50)
        .bytes(b"short");
    assert_eq!(
        packet_error(&field_bytes(3, &writer.finish())),
        "net message 1 at bit 30: bytes needs 400 bits but only 44 are left"
    );
}

#[test]
fn packet_message_cut_off_in_its_size_is_refused() {
    let mut writer = BitWriter::default();
    writer.ubitvar(1).bits(0x80, 8).bits(0, 2);
    assert_eq!(
        packet_error(&field_bytes(3, &writer.finish())),
        "net message 0 at bit 0: bits needs 8 bits but only 2 are left"
    );
}

#[test]
fn packet_ends_after_the_first_error() {
    let mut writer = BitWriter::default();
    writer.message(1, b"ok").ubitvar(2).varint32(99);
    let payload = field_bytes(3, &writer.finish());
    let results: Vec<_> = packet_messages(&payload).collect();
    assert_eq!(results.len(), 2);
    assert!(results[0].is_ok());
    assert!(results[1].is_err());
}

#[test]
fn packet_messages_enforce_payload_count_and_decompressed_limits() {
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
        assert_eq!(results.len(), ok_count + 1);
        assert!(results[..*ok_count].iter().all(Result::is_ok));
        assert_eq!(
            results[*ok_count].as_ref().unwrap_err().to_string(),
            *expected
        );
    }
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
    assert_eq!(parsed.limits(), small);
    assert_eq!(streamed.limits(), small);
    for frame in [
        parsed.frames().next().unwrap().unwrap(),
        streamed.into_iter().next().unwrap().unwrap(),
    ] {
        assert_eq!(frame.limits(), small);
        let DemoMessage::Packet(packet) = frame.decode().unwrap() else {
            panic!("expected packet");
        };
        assert_eq!(packet.limits(), small);
        for results in [
            packet.messages().collect::<Vec<_>>(),
            packet.messages_with_limits(small).collect::<Vec<_>>(),
        ] {
            assert_eq!(results.len(), 3);
            assert!(results[..2].iter().all(Result::is_ok));
            assert_eq!(
                results[2].as_ref().unwrap_err().to_string(),
                "net message 2 at bit 44: more than 2 net messages"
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
        let DemoMessage::Packet(packet) = frames[0].decode().unwrap() else {
            panic!("expected packet");
        };
        let results: Vec<_> = packet.messages().collect();
        assert_eq!(results.len(), 2);
        assert!(results[0].is_ok());
        assert_eq!(
            results[1].as_ref().unwrap_err().to_string(),
            "net message 1 at bit 14: more than 1 net messages"
        );

        let DemoMessage::FullPacket(full) = frames[1].decode().unwrap() else {
            panic!("expected full packet");
        };
        let nested = full.packet().unwrap().unwrap();
        let results: Vec<_> = nested.messages().collect();
        assert_eq!(results.len(), 2);
        assert!(results[0].is_ok());
        assert_eq!(
            results[1].as_ref().unwrap_err().to_string(),
            "net message 1 at bit 14: more than 1 net messages"
        );
    }
}

#[test]
fn packet_with_malformed_protobuf_names_the_offset_of_the_field() {
    let mut payload = field_varint(1, 1);
    payload.extend([3 << 3 | 2, 9, b'a']);
    assert_eq!(
        packet_error(&payload),
        "packet at byte 2: length-delimited field needs 9 bytes but only 1 are left"
    );
}

#[test]
fn packet_whose_data_field_is_a_varint_is_refused() {
    assert_eq!(
        packet_error(&field_varint(3, 5)),
        "packet at byte 0: field 3 has wire type 0, expected 2"
    );
}

#[test]
fn packet_protobuf_error_is_returned_once() {
    let results: Vec<_> = packet_messages(&[0xff]).collect();
    assert_eq!(results.len(), 1);
    assert!(matches!(results[0], Err(Error::Packet { offset: 0, .. })));
}

#[test]
fn full_packet_reads_the_packet_nested_in_its_second_field() {
    let inner = packet_payload(&[(10, b"nested")]);
    let mut full = field_bytes(1, b"string tables");
    full.extend(field_bytes(2, &inner));
    let found: Vec<_> = full_packet_messages(&full).map(Result::unwrap).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].kind, found[0].payload.as_ref()),
        (10, &b"nested"[..])
    );
}

#[test]
fn full_packet_without_a_packet_has_no_messages() {
    assert!(full_packet_messages(&field_bytes(1, b"x")).next().is_none());
}

#[test]
fn bit_stream_enforces_decompressed_size_limit() {
    let stream = net_stream(&[(1, &[0u8; 64])]);
    let limits = Limits {
        max_decompressed_bytes: 32,
        ..Limits::DEFAULT
    };
    let error = PacketMessages::of_bit_stream(&stream, limits)
        .next()
        .unwrap()
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "packet at byte 0: payload is {} bytes, above the 32 limit",
            stream.len()
        )
    );
}
