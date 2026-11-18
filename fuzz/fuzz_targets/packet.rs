//! A packet payload and a full packet payload: the net messages end within the limit, and a
//! message never claims more bytes than the packet has.
#![no_main]

use libfuzzer_sys::fuzz_target;
use dotadem::{full_packet_messages, packet_messages};

fuzz_target!(|data: &[u8]| {
    for message in packet_messages(data).flatten() {
        assert!(message.payload.len() <= data.len());
    }
    for message in full_packet_messages(data).flatten() {
        assert!(message.payload.len() <= data.len());
    }
});
