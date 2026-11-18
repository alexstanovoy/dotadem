//! Counts the frames of a demo file by kind and the net messages of its packets by type id.
//!
//! ```sh
//! cargo run --release --example frame_census -- match.dem
//! ```

use std::collections::BTreeMap;
use std::time::Instant;

use dotadem::{Demo, FrameKind, full_packet_messages, packet_messages};

#[derive(Default)]
struct Tally {
    count: u64,
    bytes: u64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: frame_census <file.dem>")?;
    let bytes = std::fs::read(&path)?;
    let started = Instant::now();
    let demo = Demo::parse(&bytes)?;
    let mut frames: BTreeMap<u32, (FrameKind, Tally)> = BTreeMap::new();
    let mut messages: BTreeMap<u32, Tally> = BTreeMap::new();
    let (mut packets, mut most_per_packet) = (0u64, 0u64);
    let (mut first_tick, mut last_tick) = (None, None);
    for frame in demo.frames() {
        let frame = frame?;
        let entry = frames
            .entry(frame.kind.code())
            .or_insert((frame.kind, Tally::default()));
        entry.1.count += 1;
        entry.1.bytes += frame.payload.len() as u64;
        if let Some(tick) = frame.tick {
            first_tick = first_tick.or(Some(tick));
            last_tick = Some(tick);
        }
        let in_packet = match frame.kind {
            FrameKind::Packet | FrameKind::SignonPacket => packet_messages(&frame.payload),
            FrameKind::FullPacket => full_packet_messages(&frame.payload),
            _ => continue,
        };
        packets += 1;
        let mut in_this_packet = 0;
        for message in in_packet {
            let message = message?;
            let tally = messages.entry(message.kind).or_default();
            tally.count += 1;
            tally.bytes += message.payload.len() as u64;
            in_this_packet += 1;
        }
        most_per_packet = most_per_packet.max(in_this_packet);
    }
    let elapsed = started.elapsed();
    println!("{path}: {} bytes, header {:?}", bytes.len(), demo.header());
    println!("ticks {first_tick:?}..={last_tick:?}");
    println!("frames by kind:");
    for (kind, tally) in frames.values() {
        println!(
            "  {kind:?}: {} frames, {} payload bytes",
            tally.count, tally.bytes
        );
    }
    println!("{packets} packets, at most {most_per_packet} net messages in one; by type id:");
    for (kind, tally) in &messages {
        println!(
            "  {kind}: {} messages, {} payload bytes",
            tally.count, tally.bytes
        );
    }
    println!("read in {elapsed:.3?}");
    Ok(())
}
