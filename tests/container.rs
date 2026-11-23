//! The file header and the frames, on synthetic files.

mod common;

use std::borrow::Cow;
use std::io::{self, Read};

use common::*;
use dotadem::{Demo, DemoReader, Error, Fault, Frame, FrameKind, Limits};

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

// --- Streaming DemoReader<R: Read> ---

/// A reader that yields at most `step` bytes per call and injects `ErrorKind::Interrupted`
/// before every successful chunk, exercising short reads and `EINTR` retry.
struct TrickleReader<'a> {
    data: &'a [u8],
    step: usize,
    interrupt_next: bool,
}

impl<'a> TrickleReader<'a> {
    fn new(data: &'a [u8], step: usize) -> Self {
        Self {
            data,
            step,
            interrupt_next: true,
        }
    }
}

impl Read for TrickleReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.interrupt_next && !self.data.is_empty() {
            self.interrupt_next = false;
            return Err(io::Error::new(io::ErrorKind::Interrupted, "retry"));
        }
        self.interrupt_next = true;
        let n = self.data.len().min(buf.len()).min(self.step);
        buf[..n].copy_from_slice(&self.data[..n]);
        self.data = &self.data[n..];
        Ok(n)
    }
}

#[test]
fn demo_reader_matches_demo_parse_bit_for_bit() {
    let block = Snappy::declaring(10).literal(b"ab").copy1(8, 2).build();
    let f0 = frame(SIGNON_PACKET, NO_TICK, b"signon");
    let f1 = frame(PACKET | COMPRESSED, 1, &snappy_of(b"compressed-payload"));
    let f2 = frame(PACKET | COMPRESSED, 2, &block);
    let f3 = frame(PACKET, 3, b"");
    let f4 = frame(35 | COMPRESSED, 4, &snappy_of(b"unknown-kind"));
    let f5 = frame(u32::MAX, 5, b"err-cmd");
    let f6 = frame(STOP, 6, b"");
    let f7 = frame(FILE_INFO, 6, b"trailing-info");
    let info_offset =
        (16 + f0.len() + f1.len() + f2.len() + f3.len() + f4.len() + f5.len() + f6.len()) as u32;
    let file = demo_with_offsets(info_offset, 16, &[f0, f1, f2, f3, f4, f5, f6, f7]);

    let parsed = Demo::parse(&file).unwrap();
    let expected: Vec<Frame<'_>> = parsed.frames().map(Result::unwrap).collect();

    // Direct slice reader
    let reader = DemoReader::new(&file[..]).unwrap();
    assert_eq!(reader.header(), parsed.header());
    let streamed: Vec<Frame<'static>> = reader.map(Result::unwrap).collect();
    assert_eq!(streamed.len(), expected.len());
    for (got, want) in streamed.iter().zip(&expected) {
        assert_eq!(got.kind, want.kind);
        assert_eq!(got.tick, want.tick);
        assert_eq!(got.payload.as_ref(), want.payload.as_ref());
        assert!(matches!(got.payload, Cow::Owned(_)));
    }

    // 1-byte trickle + EINTR reader produces identical frames
    let trickle = DemoReader::new(TrickleReader::new(&file, 1)).unwrap();
    assert_eq!(trickle.header(), parsed.header());
    let trickle_frames: Vec<Frame<'static>> = trickle.map(Result::unwrap).collect();
    assert_eq!(trickle_frames, streamed);

    // Empty demo (header only)
    let empty = demo(&[]);
    assert_eq!(
        DemoReader::new(&empty[..]).unwrap().count(),
        Demo::parse(&empty).unwrap().frames().count()
    );
}

#[test]
fn demo_reader_header_validation_and_limits() {
    let mut bad_magic = demo(&[]);
    bad_magic[..8].copy_from_slice(b"PBDEMS1\0");
    assert_eq!(
        DemoReader::new(&bad_magic[..]).unwrap_err(),
        Demo::parse(&bad_magic).unwrap_err()
    );

    assert_eq!(
        DemoReader::new(&b"PBD"[..]).unwrap_err(),
        Demo::parse(b"PBD").unwrap_err()
    );
    assert_eq!(
        DemoReader::new(&b"PBDEMS2\0\x10\0"[..]).unwrap_err(),
        Demo::parse(b"PBDEMS2\0\x10\0").unwrap_err()
    );

    // Offset inside header is rejected
    let bad_off = demo_with_offsets(0, 8, &[frame(STOP, 0, b"")]);
    assert!(matches!(
        DemoReader::new(&bad_off[..]).unwrap_err(),
        Error::Header {
            fault: Fault::BadOffset {
                what: "secondary",
                offset: 8,
                first: 16,
                ..
            }
        }
    ));

    // max_file_bytes smaller than header is rejected during header read
    let tiny = Limits {
        max_file_bytes: 10,
        ..Limits::DEFAULT
    };
    let valid = demo(&[]);
    assert!(matches!(
        DemoReader::with_limits(&valid[..], tiny).unwrap_err(),
        Error::Header {
            fault: Fault::FileTooLarge { limit: 10, .. }
        }
    ));
}

#[test]
fn demo_reader_enforces_all_frame_limits() {
    // 1. max_file_bytes exceeded by frame payload
    let big = demo(&[frame(PACKET, 1, &[0; 100])]);
    let limits = Limits {
        max_file_bytes: 50,
        ..Limits::DEFAULT
    };
    let err = DemoReader::with_limits(&big[..], limits)
        .unwrap()
        .next()
        .unwrap()
        .unwrap_err();
    assert_eq!(
        err,
        Error::Frame {
            index: 0,
            offset: 16,
            fault: Fault::FileTooLarge {
                size: big.len() as u64,
                limit: 50,
            },
        }
    );

    // 2. max_payload_bytes
    let file = demo(&[frame(PACKET, 1, &[0; 200])]);
    let limits = Limits {
        max_payload_bytes: 100,
        ..Limits::DEFAULT
    };
    let err = DemoReader::with_limits(&file[..], limits)
        .unwrap()
        .next()
        .unwrap()
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "frame 0 at byte 16: payload is 200 bytes, above the 100 limit"
    );

    // 3. max_decompressed_bytes
    let file = demo(&[frame(PACKET | COMPRESSED, 1, &snappy_of(&[7; 64]))]);
    let limits = Limits {
        max_decompressed_bytes: 63,
        ..Limits::DEFAULT
    };
    let err = DemoReader::with_limits(&file[..], limits)
        .unwrap()
        .next()
        .unwrap()
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "frame 0 at byte 16: compressed payload decompresses to 64 bytes, above the 63 limit"
    );

    // 4. max_frames: exact count succeeds, extra frame fails at exact offset
    let two = demo(&[frame(PACKET, 1, b""), frame(PACKET, 2, b"")]);
    let limits = Limits {
        max_frames: 2,
        ..Limits::DEFAULT
    };
    assert_eq!(
        DemoReader::with_limits(&two[..], limits)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .len(),
        2
    );
    let three = demo(&[
        frame(PACKET, 1, b""),
        frame(PACKET, 2, b""),
        frame(PACKET, 3, b""),
    ]);
    let results: Vec<_> = DemoReader::with_limits(&three[..], limits)
        .unwrap()
        .collect();
    assert_eq!(results.len(), 3);
    assert_eq!(
        results[2].as_ref().unwrap_err().to_string(),
        "frame 2 at byte 22: more than 2 frames"
    );
}

#[test]
fn demo_reader_handles_truncation_overflow_corrupt_snappy_and_io_errors() {
    // Truncated command varint
    let mut cut_cmd = demo(&[frame(PACKET, 1, b"ok")]);
    cut_cmd.push(0x87);
    let results: Vec<_> = DemoReader::new(&cut_cmd[..]).unwrap().collect();
    assert_eq!(results.len(), 2);
    assert_eq!(
        results[1].as_ref().unwrap_err().to_string(),
        "frame 1 at byte 21: frame command needs 1 bytes but only 0 are left"
    );

    // Truncated payload (including huge declared payload within limit)
    let mut cut_payload = demo(&[]);
    cut_payload.extend([7, 1, 100, b'a', b'b', b'c']);
    let mut reader = DemoReader::new(&cut_payload[..]).unwrap();
    assert_eq!(
        reader.next().unwrap().unwrap_err().to_string(),
        "frame 0 at byte 16: frame payload needs 100 bytes but only 3 are left"
    );
    assert!(reader.next().is_none()); // fused after error

    // Oversized varint
    let mut bad_varint = demo(&[]);
    bad_varint.extend([7, 1, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
    assert_eq!(
        DemoReader::new(&bad_varint[..])
            .unwrap()
            .next()
            .unwrap()
            .unwrap_err()
            .to_string(),
        "frame 0 at byte 16: frame size varint does not fit in 32 bits"
    );

    // Corrupt snappy block
    let block = Snappy::declaring(8).literal(b"ab").copy2(6, 9).build();
    let bad_snappy = demo(&[frame(PACKET | COMPRESSED, 1, &block)]);
    assert_eq!(
        DemoReader::new(&bad_snappy[..])
            .unwrap()
            .next()
            .unwrap()
            .unwrap_err()
            .to_string(),
        "frame 0 at byte 16: snappy copy at input byte 4 reaches 9 bytes back but only 2 are produced"
    );

    // Underlying I/O error
    struct FailAfter {
        data: Vec<u8>,
        pos: usize,
    }
    impl Read for FailAfter {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.pos < self.data.len() {
                let n = (self.data.len() - self.pos).min(buf.len());
                buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe closed"))
        }
    }
    let mut failing = DemoReader::new(FailAfter {
        data: demo(&[]),
        pos: 0,
    })
    .unwrap();
    assert_eq!(failing.get_ref().pos, 16);
    assert_eq!(failing.get_mut().pos, 16);
    let err = failing.next().unwrap().unwrap_err();
    assert!(matches!(
        err,
        Error::Frame {
            index: 0,
            offset: 16,
            fault: Fault::Io {
                kind: io::ErrorKind::BrokenPipe,
                ..
            }
        }
    ));
    assert!(failing.next().is_none());
    assert_eq!(failing.into_inner().pos, 16);
}
