//! A Snappy block: it decompresses to at most the limit, or is an error.
#![no_main]

use libfuzzer_sys::fuzz_target;

const LIMIT: usize = 1 << 22;

fuzz_target!(|data: &[u8]| {
    if let Ok(output) = dotadem::snappy::decompress(data, LIMIT) {
        assert!(output.len() <= LIMIT);
    }
});
