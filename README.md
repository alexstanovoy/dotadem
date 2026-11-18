# dotadem

Reads the container of Source 2 demo (replay) files: the file header, the frames, their
Snappy-compressed payloads, and the net messages inside packets. Pure Rust, no dependencies
besides an error-derive macro, no `unsafe`, fuzzed against hostile input.

## What it reads

| Layer | API |
|---|---|
| File header: the `PBDEMS2\0` magic and two offsets | [`Demo::parse`], [`Header`] |
| Frames: command, tick, size, payload; Snappy-compressed payloads are decompressed | [`Demo::frames`], [`Frame`], [`FrameKind`] |
| Net messages in the bit stream of a packet frame: type id and payload | [`packet_messages`], [`full_packet_messages`], [`NetMessage`] |
| Building blocks | [`snappy::decompress`], [`bits::BitReader`], [`protobuf::Fields`] |

A frame's payload and a net message's payload are protobuf messages. Decoding them needs
message definitions, which this crate deliberately does not bundle: it hands out the bytes.

```rust,no_run
use dotadem::{Demo, FrameKind, packet_messages};

let bytes = std::fs::read("match.dem")?;
let demo = Demo::parse(&bytes)?;
for frame in demo.frames() {
    let frame = frame?;
    if matches!(frame.kind, FrameKind::Packet | FrameKind::SignonPacket) {
        for message in packet_messages(&frame.payload) {
            let message = message?;
            println!("tick {:?}: message {} of {} bytes", frame.tick, message.kind, message.payload.len());
        }
    }
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

The caller reads the file (and decompresses it, when it was stored compressed): the crate works
on byte slices and does no I/O. Payloads of uncompressed frames are borrowed from the slice,
decompressed ones are owned. A net message is borrowed when it starts on a byte boundary and
copied otherwise, as the bit stream does not align messages.

## Untrusted input

Every input is treated as hostile: reads are range-checked, every loop and allocation is bounded
by [`Limits`] (file size, payload size, decompressed size, frames per file, net messages per
packet), a Snappy block cannot declare more output than its input can encode, and a malformed
file is an [`Error`] that names the frame, byte or bit it was found at, never a panic. The code has
no `unsafe` (`#![forbid(unsafe_code)]`) and its readers are fuzzed (`fuzz/`, libFuzzer on stable
Rust).

## Minimum Rust version

1.88.

## License

BSD-3-Clause, see the `LICENSE` file.
