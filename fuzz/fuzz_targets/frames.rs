//! A whole file: the header, every frame, and the net messages of every packet frame. No input
//! panics, and the iterators end.
#![no_main]

use libfuzzer_sys::fuzz_target;
use dotadem::{Demo, FrameKind, full_packet_messages, packet_messages};

fuzz_target!(|data: &[u8]| {
    let Ok(demo) = Demo::parse(data) else {
        return;
    };
    for frame in demo.frames() {
        let Ok(frame) = frame else {
            return;
        };
        let messages = match frame.kind {
            FrameKind::Packet | FrameKind::SignonPacket => packet_messages(&frame.payload),
            FrameKind::FullPacket => full_packet_messages(&frame.payload),
            _ => continue,
        };
        for message in messages {
            let _ = message;
        }
    }
});
