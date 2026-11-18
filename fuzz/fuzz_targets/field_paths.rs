//! The ops of an entity update: no input panics, every path lies within the range of its depth
//! and the list is bounded; reading the same bytes twice gives the same paths.
#![no_main]

use dotadem::bits::BitReader;
use dotadem::field_path::{MAX_DEPTH, MAX_INDEX, MAX_PATHS};
use dotadem::{FieldOp, read_field_paths};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut paths = Vec::new();
    let mut reader = BitReader::new(data);
    let result = read_field_paths(&mut reader, &mut paths);
    assert!(paths.len() <= MAX_PATHS);
    assert!(reader.position() <= data.len() as u64 * 8);
    for path in &paths {
        assert!((1..=MAX_DEPTH).contains(&path.depth()));
        for (depth, &component) in path.components().iter().enumerate() {
            assert!(component <= MAX_INDEX[depth]);
        }
        assert_eq!(dotadem::FieldPath::new(path.components()), Ok(*path));
    }
    let mut again = Vec::new();
    let second = read_field_paths(&mut BitReader::new(data), &mut again);
    assert_eq!(result, second);
    assert_eq!(paths, again);
    // Single ops: every prefix of the data starts with an op or ends inside one.
    let mut reader = BitReader::new(data);
    let mut ops = 0usize;
    while let Ok(op) = FieldOp::read(&mut reader) {
        assert!(FieldOp::ALL.contains(&op));
        ops += 1;
        assert!(ops <= data.len() * 8, "every op takes at least one bit");
    }
});
