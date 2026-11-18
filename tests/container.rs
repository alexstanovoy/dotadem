//! The file header and the frames, on synthetic files.

mod common;

use std::borrow::Cow;

use common::*;
use dotadem::{Demo, Frame, FrameKind, Limits};

fn frames_of(file: &[u8]) -> Vec<Result<Frame<'_>, dotadem::Error>> {
    Demo::parse(file).unwrap().frames().collect()
}

fn first_error(file: &[u8]) -> String {
    Demo::parse(file)
        .unwrap()
        .frames()
        .find_map(Result::err)
        .expect("a frame fails")
        .to_string()
}

fn parse_error(file: &[u8]) -> String {
    Demo::parse(file).unwrap_err().to_string()
}

#[test]
fn header_reads_both_offsets() {
    let file = demo_with_offsets(16, 20, &[frame(STOP, 0, b""), frame(FILE_INFO, 0, b"abc")]);
    let header = Demo::parse(&file).unwrap().header();
    assert_eq!(header.file_info_offset, 16);
    assert_eq!(header.secondary_offset, 20);
}

#[test]
fn header_accepts_zero_offsets_of_an_unfinished_recording() {
    let header = Demo::parse(&demo(&[])).unwrap().header();
    assert_eq!((header.file_info_offset, header.secondary_offset), (0, 0));
}

#[test]
fn header_rejects_wrong_magic_naming_the_bytes_found() {
    let mut file = demo(&[]);
    file[..8].copy_from_slice(b"PBDEMS1\0");
    assert_eq!(
        parse_error(&file),
        "header: magic is [50, 42, 44, 45, 4d, 53, 31, 00], expected PBDEMS2\\0 (50 42 44 45 4d 53 32 00)"
    );
}

#[test]
fn header_rejects_file_shorter_than_magic() {
    assert_eq!(
        parse_error(b"PBD"),
        "header: file header needs 8 bytes but only 3 are left"
    );
}

#[test]
fn header_rejects_file_cut_inside_offsets() {
    assert_eq!(
        parse_error(b"PBDEMS2\0\x10\0"),
        "header: file header needs 4 bytes but only 2 are left"
    );
}

#[test]
fn header_rejects_file_info_offset_past_the_end() {
    let file = demo_with_offsets(1000, 0, &[frame(STOP, 0, b"")]);
    assert_eq!(
        parse_error(&file),
        "header: file info offset 1000 is outside the file (16..19) and is not 0"
    );
}

#[test]
fn header_rejects_secondary_offset_inside_the_header() {
    let file = demo_with_offsets(0, 8, &[frame(STOP, 0, b"")]);
    assert_eq!(
        parse_error(&file),
        "header: secondary offset 8 is outside the file (16..19) and is not 0"
    );
}

#[test]
fn header_rejects_offset_at_the_end_of_the_file() {
    let file = demo_with_offsets(19, 0, &[frame(STOP, 0, b"")]);
    assert_eq!(
        parse_error(&file),
        "header: file info offset 19 is outside the file (16..19) and is not 0"
    );
}

#[test]
fn header_rejects_file_above_the_size_limit() {
    let file = demo(&[frame(PACKET, 1, &[0; 100])]);
    let limits = Limits {
        max_file_bytes: 50,
        ..Limits::DEFAULT
    };
    assert_eq!(
        Demo::parse_with_limits(&file, limits)
            .unwrap_err()
            .to_string(),
        format!("header: file is {} bytes, above the 50 limit", file.len())
    );
}

#[test]
fn frames_of_a_file_without_frames_are_none() {
    assert!(frames_of(&demo(&[])).is_empty());
}

#[test]
fn frames_iterate_in_order_with_ticks_and_borrowed_payloads() {
    let file = demo(&[
        frame(SIGNON_PACKET, NO_TICK, b"one"),
        frame(PACKET, 5, b"two"),
        frame(PACKET, 6, b""),
    ]);
    let frames: Vec<_> = frames_of(&file).into_iter().map(Result::unwrap).collect();
    assert_eq!(
        frames.iter().map(|f| (f.kind, f.tick)).collect::<Vec<_>>(),
        [
            (FrameKind::SignonPacket, None),
            (FrameKind::Packet, Some(5)),
            (FrameKind::Packet, Some(6)),
        ]
    );
    assert_eq!(frames[0].payload.as_ref(), b"one");
    assert!(frames.iter().all(|f| matches!(f.payload, Cow::Borrowed(_))));
}

#[test]
fn frame_tick_of_all_ones_is_no_tick_but_one_below_is_a_tick() {
    let file = demo(&[frame(PACKET, NO_TICK, b""), frame(PACKET, NO_TICK - 1, b"")]);
    let ticks: Vec<_> = frames_of(&file)
        .into_iter()
        .map(|f| f.unwrap().tick)
        .collect();
    assert_eq!(ticks, [None, Some(NO_TICK - 1)]);
}

#[test]
fn frame_kinds_map_every_known_command() {
    let known = [
        (0, FrameKind::Stop),
        (1, FrameKind::FileHeader),
        (2, FrameKind::FileInfo),
        (3, FrameKind::SyncTick),
        (4, FrameKind::SendTables),
        (5, FrameKind::ClassInfo),
        (6, FrameKind::StringTables),
        (7, FrameKind::Packet),
        (8, FrameKind::SignonPacket),
        (9, FrameKind::ConsoleCmd),
        (10, FrameKind::CustomData),
        (11, FrameKind::CustomDataCallbacks),
        (12, FrameKind::UserCmd),
        (13, FrameKind::FullPacket),
        (14, FrameKind::SaveGame),
        (15, FrameKind::SpawnGroups),
        (16, FrameKind::AnimationData),
        (17, FrameKind::AnimationHeader),
        (18, FrameKind::Recovery),
    ];
    for (code, kind) in known {
        assert_eq!(
            FrameKind::from_command(code),
            (kind, false),
            "command {code}"
        );
        assert_eq!(kind.code(), code);
    }
}

#[test]
fn frame_kind_error_is_the_command_of_all_ones_and_is_not_compressed() {
    assert_eq!(FrameKind::from_command(u32::MAX), (FrameKind::Error, false));
    let file = demo(&[frame(u32::MAX, 0, b"x")]);
    assert_eq!(frames_of(&file)[0].as_ref().unwrap().kind, FrameKind::Error);
}

#[test]
fn frame_kind_new_to_this_crate_is_unknown_with_its_code() {
    assert_eq!(FrameKind::from_command(35), (FrameKind::Unknown(35), false));
    assert_eq!(
        FrameKind::from_command(35 | COMPRESSED),
        (FrameKind::Unknown(35), true)
    );
    assert_eq!(FrameKind::Unknown(35).code(), 35);
}

#[test]
fn compressed_frame_is_decompressed_into_an_owned_payload() {
    let file = demo(&[frame(PACKET | COMPRESSED, 3, &snappy_of(b"hello"))]);
    let frames = frames_of(&file);
    let frame = frames[0].as_ref().unwrap();
    assert_eq!(frame.kind, FrameKind::Packet);
    assert_eq!(frame.payload.as_ref(), b"hello");
    assert!(matches!(frame.payload, Cow::Owned(_)));
}

#[test]
fn compressed_and_plain_frames_mix() {
    let block = Snappy::declaring(10).literal(b"ab").copy1(8, 2).build();
    let file = demo(&[
        frame(PACKET | COMPRESSED, 1, &block),
        frame(PACKET, 2, b"plain"),
    ]);
    let frames = frames_of(&file);
    assert_eq!(frames[0].as_ref().unwrap().payload.as_ref(), b"ababababab");
    assert_eq!(frames[1].as_ref().unwrap().payload.as_ref(), b"plain");
}

#[test]
fn frames_after_a_stop_frame_are_still_yielded() {
    let file = demo(&[frame(STOP, 9, b""), frame(FILE_INFO, 9, b"info")]);
    let kinds: Vec<_> = frames_of(&file)
        .into_iter()
        .map(|f| f.unwrap().kind)
        .collect();
    assert_eq!(kinds, [FrameKind::Stop, FrameKind::FileInfo]);
}

#[test]
fn frame_with_cut_off_command_fails_at_its_offset() {
    let mut file = demo(&[frame(PACKET, 1, b"ok")]);
    file.push(0x87);
    assert_eq!(
        first_error(&file),
        "frame 1 at byte 21: frame command needs 1 bytes but only 0 are left"
    );
}

#[test]
fn frame_with_payload_past_the_end_names_the_missing_bytes() {
    let mut file = demo(&[]);
    file.extend([7, 1, 100, b'a', b'b', b'c']);
    assert_eq!(
        first_error(&file),
        "frame 0 at byte 16: frame payload needs 100 bytes but only 3 are left"
    );
}

#[test]
fn frame_with_six_byte_size_varint_overflows() {
    let mut file = demo(&[]);
    file.extend([7, 1, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
    assert_eq!(
        first_error(&file),
        "frame 0 at byte 16: frame size varint does not fit in 32 bits"
    );
}

#[test]
fn frame_with_size_varint_above_u32_overflows() {
    let mut file = demo(&[]);
    file.extend([7, 1, 0xff, 0xff, 0xff, 0xff, 0x1f]);
    assert_eq!(
        first_error(&file),
        "frame 0 at byte 16: frame size varint does not fit in 32 bits"
    );
}

#[test]
fn frame_payload_above_the_limit_is_refused_before_it_is_read() {
    let file = demo(&[frame(PACKET, 1, &[0; 200])]);
    let limits = Limits {
        max_payload_bytes: 100,
        ..Limits::DEFAULT
    };
    let error = Demo::parse_with_limits(&file, limits)
        .unwrap()
        .frames()
        .find_map(Result::err)
        .unwrap();
    assert_eq!(
        error.to_string(),
        "frame 0 at byte 16: payload is 200 bytes, above the 100 limit"
    );
}

#[test]
fn frame_decompressing_above_the_limit_names_frame_offset_and_sizes() {
    let first = frame(PACKET, 1, b"x");
    let second = frame(PACKET, 2, b"y");
    let hostile = frame(
        PACKET | COMPRESSED,
        3,
        &Snappy::declaring(70_000_000).literal(b"z").build(),
    );
    let file = demo(&[first.clone(), second.clone(), hostile]);
    let offset = 16 + first.len() + second.len();
    assert_eq!(
        first_error(&file),
        format!(
            "frame 2 at byte {offset}: compressed payload decompresses to 70000000 bytes, above the 67108864 limit"
        )
    );
}

#[test]
fn frame_decompressing_above_a_lowered_limit_is_refused() {
    let file = demo(&[frame(PACKET | COMPRESSED, 1, &snappy_of(&[7; 64]))]);
    let limits = Limits {
        max_decompressed_bytes: 63,
        ..Limits::DEFAULT
    };
    let error = Demo::parse_with_limits(&file, limits)
        .unwrap()
        .frames()
        .next()
        .unwrap()
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "frame 0 at byte 16: compressed payload decompresses to 64 bytes, above the 63 limit"
    );
}

#[test]
fn frame_with_a_corrupt_snappy_block_reports_the_snappy_fault() {
    let block = Snappy::declaring(8).literal(b"ab").copy2(6, 9).build();
    let file = demo(&[frame(PACKET | COMPRESSED, 1, &block)]);
    assert_eq!(
        first_error(&file),
        "frame 0 at byte 16: snappy copy at input byte 4 reaches 9 bytes back but only 2 are produced"
    );
}

#[test]
fn file_with_more_frames_than_the_limit_fails_at_the_first_extra_frame() {
    let file = demo(&[
        frame(PACKET, 1, b""),
        frame(PACKET, 2, b""),
        frame(PACKET, 3, b""),
    ]);
    let limits = Limits {
        max_frames: 2,
        ..Limits::DEFAULT
    };
    let results: Vec<_> = Demo::parse_with_limits(&file, limits)
        .unwrap()
        .frames()
        .collect();
    assert_eq!(results.len(), 3);
    assert_eq!(
        results[2].as_ref().unwrap_err().to_string(),
        "frame 2 at byte 22: more than 2 frames"
    );
}

#[test]
fn frame_iteration_ends_after_the_first_error() {
    let mut file = demo(&[frame(PACKET, 1, b"ok")]);
    file.extend([7, 1, 50]);
    file.extend(frame(PACKET, 2, b"later"));
    let results = frames_of(&file);
    assert_eq!(results.len(), 2);
    assert!(results[0].is_ok());
    assert!(results[1].is_err());
}
