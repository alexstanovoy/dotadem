//! The file header and the frames, on synthetic files.

mod common;

use std::borrow::Cow;
use std::io::{self, Read};

use common::*;
use dotadem::{Demo, DemoReader, Error, Fault, Frame, FrameKind, Limits};

fn frames_of(file: &[u8]) -> Vec<Result<Frame<'_>, dotadem::Error>> {
    Demo::parse(file).unwrap().frames().collect()
}

fn assert_frame_error_sequence(file: &[u8], limits: Limits, ok_count: usize, expected_err: &str) {
    let slice_results: Vec<_> = Demo::parse_with_limits(file, limits)
        .unwrap()
        .frames()
        .collect();
    let stream_results: Vec<_> = DemoReader::with_limits(file, limits).unwrap().collect();
    for results in [slice_results.len(), stream_results.len()] {
        assert_eq!(results, ok_count + 1);
    }
    assert!(slice_results[..ok_count].iter().all(Result::is_ok));
    assert!(stream_results[..ok_count].iter().all(Result::is_ok));
    assert_eq!(
        slice_results[ok_count].as_ref().unwrap_err().to_string(),
        expected_err
    );
    assert_eq!(
        stream_results[ok_count].as_ref().unwrap_err().to_string(),
        expected_err
    );
}

#[test]
fn header_reads_offsets_and_accepts_zeroes() {
    let file = demo_with_offsets(16, 20, &[frame(STOP, 0, b""), frame(FILE_INFO, 0, b"abc")]);
    let header = Demo::parse(&file).unwrap().header();
    assert_eq!((header.file_info_offset, header.secondary_offset), (16, 20));
    assert_eq!(DemoReader::new(&file[..]).unwrap().header(), header);
    let unfinished = Demo::parse(&demo(&[])).unwrap().header();
    assert_eq!(
        (unfinished.file_info_offset, unfinished.secondary_offset),
        (0, 0)
    );
}

#[test]
fn header_validation_rejects_bad_magic_truncation_and_offsets() {
    let mut bad_magic = demo(&[]);
    bad_magic[..8].copy_from_slice(b"PBDEMS1\0");
    for (input, expected) in [
        (
            bad_magic.as_slice(),
            "header: magic is [50, 42, 44, 45, 4d, 53, 31, 00], expected PBDEMS2\\0 (50 42 44 45 4d 53 32 00)",
        ),
        (
            b"PBD".as_slice(),
            "header: file header needs 8 bytes but only 3 are left",
        ),
        (
            b"PBDEMS2\0\x10\0".as_slice(),
            "header: file header needs 4 bytes but only 2 are left",
        ),
    ] {
        let slice_err = Demo::parse(input).unwrap_err();
        assert_eq!(slice_err, DemoReader::new(input).unwrap_err());
        assert_eq!(slice_err.to_string(), expected);
    }

    for (first, second, expected) in [
        (
            1000,
            0,
            "header: file info offset 1000 is outside the file (16..19) and is not 0",
        ),
        (
            0,
            8,
            "header: secondary offset 8 is outside the file (16..19) and is not 0",
        ),
        (
            19,
            0,
            "header: file info offset 19 is outside the file (16..19) and is not 0",
        ),
    ] {
        let file = demo_with_offsets(first, second, &[frame(STOP, 0, b"")]);
        assert_eq!(Demo::parse(&file).unwrap_err().to_string(), expected);
    }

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
}

#[test]
fn slice_and_stream_readers_enforce_max_file_bytes() {
    let tiny = Limits {
        max_file_bytes: 10,
        ..Limits::DEFAULT
    };
    assert!(matches!(
        DemoReader::with_limits(&demo(&[])[..], tiny).unwrap_err(),
        Error::Header {
            fault: Fault::FileTooLarge { limit: 10, .. }
        }
    ));

    let big = demo(&[frame(PACKET, 1, &[0; 100])]);
    let limits = Limits {
        max_file_bytes: 50,
        ..Limits::DEFAULT
    };
    assert_eq!(
        Demo::parse_with_limits(&big, limits)
            .unwrap_err()
            .to_string(),
        format!("header: file is {} bytes, above the 50 limit", big.len())
    );
    assert_eq!(
        DemoReader::with_limits(&big[..], limits)
            .unwrap()
            .next()
            .unwrap()
            .unwrap_err(),
        Error::Frame {
            index: 0,
            offset: 16,
            fault: Fault::FileTooLarge {
                size: big.len() as u64,
                limit: 50
            },
        }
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
fn slice_and_stream_readers_report_identical_frame_corruption_errors() {
    let mut cut_cmd = demo(&[frame(PACKET, 1, b"ok")]);
    cut_cmd.push(0x87);
    let mut cut_payload = demo(&[]);
    cut_payload.extend([7, 1, 100, b'a', b'b', b'c']);
    let mut six_byte_size = demo(&[]);
    six_byte_size.extend([7, 1, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
    let mut over_u32_size = demo(&[]);
    over_u32_size.extend([7, 1, 0xff, 0xff, 0xff, 0xff, 0x1f]);
    let bad_snappy = demo(&[frame(
        PACKET | COMPRESSED,
        1,
        &Snappy::declaring(8).literal(b"ab").copy2(6, 9).build(),
    )]);

    for (file, ok_count, expected) in [
        (
            cut_cmd.as_slice(),
            1,
            "frame 1 at byte 21: frame command needs 1 bytes but only 0 are left",
        ),
        (
            cut_payload.as_slice(),
            0,
            "frame 0 at byte 16: frame payload needs 100 bytes but only 3 are left",
        ),
        (
            six_byte_size.as_slice(),
            0,
            "frame 0 at byte 16: frame size varint does not fit in 32 bits",
        ),
        (
            over_u32_size.as_slice(),
            0,
            "frame 0 at byte 16: frame size varint does not fit in 32 bits",
        ),
        (
            bad_snappy.as_slice(),
            0,
            "frame 0 at byte 16: snappy copy at input byte 4 reaches 9 bytes back but only 2 are produced",
        ),
    ] {
        assert_frame_error_sequence(file, Limits::DEFAULT, ok_count, expected);
    }

    let mut stop_after_err = demo(&[frame(PACKET, 1, b"ok")]);
    stop_after_err.extend([7, 1, 50]);
    stop_after_err.extend(frame(PACKET, 2, b"later"));
    assert_frame_error_sequence(
        &stop_after_err,
        Limits::DEFAULT,
        1,
        "frame 1 at byte 21: frame payload needs 50 bytes but only 8 are left",
    );
}

#[test]
fn slice_and_stream_readers_enforce_identical_frame_limits() {
    let (first, second) = (frame(PACKET, 1, b"x"), frame(PACKET, 2, b"y"));
    let offset = 16 + first.len() + second.len();
    let hostile = frame(
        PACKET | COMPRESSED,
        3,
        &Snappy::declaring(70_000_000).literal(b"z").build(),
    );
    let default_msg = format!(
        "frame 2 at byte {offset}: compressed payload decompresses to 70000000 bytes, above the 67108864 limit"
    );
    assert_frame_error_sequence(
        &demo(&[first, second, hostile]),
        Limits::DEFAULT,
        2,
        &default_msg,
    );
    assert_frame_error_sequence(
        &demo(&[frame(PACKET, 1, &[0; 200])]),
        Limits {
            max_payload_bytes: 100,
            ..Limits::DEFAULT
        },
        0,
        "frame 0 at byte 16: payload is 200 bytes, above the 100 limit",
    );
    assert_frame_error_sequence(
        &demo(&[frame(PACKET | COMPRESSED, 1, &snappy_of(&[7; 64]))]),
        Limits {
            max_decompressed_bytes: 63,
            ..Limits::DEFAULT
        },
        0,
        "frame 0 at byte 16: compressed payload decompresses to 64 bytes, above the 63 limit",
    );
    let l_frames = Limits {
        max_frames: 2,
        ..Limits::DEFAULT
    };
    let three = demo(&[
        frame(PACKET, 1, b""),
        frame(PACKET, 2, b""),
        frame(PACKET, 3, b""),
    ]);
    assert_frame_error_sequence(
        &three,
        l_frames,
        2,
        "frame 2 at byte 22: more than 2 frames",
    );

    let two = demo(&[frame(PACKET, 1, b""), frame(PACKET, 2, b"")]);
    let slice_ok: Vec<_> = Demo::parse_with_limits(&two, l_frames)
        .unwrap()
        .frames()
        .collect::<Result<_, _>>()
        .unwrap();
    let stream_ok: Vec<_> = DemoReader::with_limits(&two[..], l_frames)
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!((slice_ok.len(), stream_ok.len()), (2, 2));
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
fn demo_reader_propagates_io_errors_and_exposes_inner_reader() {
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
    assert!(matches!(
        failing.next().unwrap().unwrap_err(),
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

#[test]
fn random_access_frame_at_file_info_and_reader_seek() {
    use dotadem::HEADER_BYTES;
    use dotadem::kinds::demo_commands;

    let f0 = frame(demo_commands::FILE_HEADER as u32, NO_TICK, b"hdr");
    let f1_offset = (HEADER_BYTES + f0.len()) as u32;
    let f1 = frame(
        (demo_commands::SPAWN_GROUPS | demo_commands::IS_COMPRESSED) as u32,
        10,
        &snappy_of(b"spawngroups"),
    );
    let f2_offset = f1_offset + f1.len() as u32;
    let f2 = frame(
        (demo_commands::FILE_INFO | demo_commands::IS_COMPRESSED) as u32,
        20,
        &snappy_of(b"fileinfo"),
    );
    let bytes = demo_with_offsets(f2_offset, f1_offset, &[f0, f1, f2]);

    let parsed = Demo::parse(&bytes).unwrap();
    let info_frame = parsed.file_info_frame().unwrap().unwrap();
    assert_eq!(info_frame.kind, FrameKind::FileInfo);
    assert_eq!(info_frame.tick, Some(20));
    assert_eq!(info_frame.payload.as_ref(), b"fileinfo");

    let sec_frame = parsed.secondary_frame().unwrap().unwrap();
    assert_eq!(sec_frame.kind, FrameKind::SpawnGroups);
    assert_eq!(sec_frame.payload.as_ref(), b"spawngroups");

    // Out-of-range offset is rejected cleanly.
    assert!(parsed.frame_at(0).is_err());
    assert!(parsed.frame_at(bytes.len()).is_err());

    // DemoReader tracks position/frame_index, reuses compressed scratch, and seeks safely.
    let mut reader = DemoReader::new(io::Cursor::new(&bytes)).unwrap();
    assert_eq!(reader.position(), HEADER_BYTES as u64);
    assert_eq!(reader.frame_index(), 0);
    let first = reader.next().unwrap().unwrap();
    assert_eq!(first.kind, FrameKind::FileHeader);
    assert_eq!(reader.position(), u64::from(f1_offset));
    assert_eq!(reader.frame_index(), 1);

    // Jump straight to file_info_offset, read it, then jump back to secondary_offset.
    reader.seek_to_offset(u64::from(f2_offset)).unwrap();
    assert_eq!(reader.position(), u64::from(f2_offset));
    let jumped = reader.next().unwrap().unwrap();
    assert_eq!(jumped.kind, FrameKind::FileInfo);
    assert_eq!(jumped.payload.as_ref(), b"fileinfo");
    assert!(reader.next().is_none());

    // Seeking backwards resets EOF while keeping frame_index monotonic (cannot bypass max_frames).
    reader.seek_to_offset(u64::from(f1_offset)).unwrap();
    let back = reader.next().unwrap().unwrap();
    assert_eq!(back.kind, FrameKind::SpawnGroups);
    assert_eq!(back.payload.as_ref(), b"spawngroups");
    assert_eq!(reader.frame_index(), 3);

    // Invalid seek offset inside header is rejected.
    assert!(reader.seek_to_offset(4).is_err());
}
