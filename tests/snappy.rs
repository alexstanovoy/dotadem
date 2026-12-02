//! Snappy raw blocks: every element form, overlapping copies, and every way a block is wrong.

mod common;

use common::*;
use dotadem::snappy::decompress;

const LIMIT: usize = 1 << 20;

fn error(block: &[u8]) -> String {
    decompress(block, LIMIT).unwrap_err().to_string()
}

#[test]
fn literals_of_all_length_encodings_decompress_identically() {
    assert_eq!(decompress(&[0], LIMIT).unwrap(), b"");
    assert_eq!(decompress(&snappy_of(b"hello"), LIMIT).unwrap(), b"hello");

    let sixty: Vec<u8> = (0..60).collect();
    assert_eq!(decompress(&snappy_of(&sixty), LIMIT).unwrap(), sixty);

    let three_hundred: Vec<u8> = (0..300).map(|i| i as u8).collect();
    assert_eq!(
        decompress(&snappy_of(&three_hundred), LIMIT).unwrap(),
        three_hundred
    );

    for extra in 1..=4 {
        let block = Snappy::declaring(5)
            .literal_with_length_bytes(b"hello", extra)
            .build();
        assert_eq!(
            decompress(&block, LIMIT).unwrap(),
            b"hello",
            "{extra} length bytes"
        );
    }
}

#[test]
fn copies_handle_one_two_four_byte_offsets_and_overlaps() {
    assert_eq!(
        decompress(
            &Snappy::declaring(9).literal(b"abcde").copy1(4, 5).build(),
            LIMIT
        )
        .unwrap(),
        b"abcdeabcd"
    );

    // 1-byte copy with 3 high offset bits.
    let data: Vec<u8> = (0..1500u16)
        .map(|index| ((index / 256) as u8).wrapping_mul(37) ^ index as u8)
        .collect();
    let block = Snappy::declaring(1504)
        .literal(&data)
        .copy1(4, 1300)
        .build();
    let mut expected = data.clone();
    expected.extend_from_within(1500 - 1300..1500 - 1300 + 4);
    assert_eq!(decompress(&block, LIMIT).unwrap(), expected);

    // 2-byte little-endian offset.
    let data: Vec<u8> = (0..=255).cycle().take(300).collect();
    let block = Snappy::declaring(310).literal(&data).copy2(10, 258).build();
    let mut expected = data.clone();
    expected.extend_from_within(300 - 258..300 - 258 + 10);
    assert_eq!(decompress(&block, LIMIT).unwrap(), expected);

    // 4-byte offset, overlapping pattern, and single-byte RLE copy.
    assert_eq!(
        decompress(
            &Snappy::declaring(8).literal(b"abcd").copy4(4, 4).build(),
            LIMIT
        )
        .unwrap(),
        b"abcdabcd"
    );
    assert_eq!(
        decompress(
            &Snappy::declaring(11).literal(b"ab").copy1(9, 2).build(),
            LIMIT
        )
        .unwrap(),
        b"abababababa"
    );
    assert_eq!(
        decompress(
            &Snappy::declaring(65).literal(b"z").copy2(64, 1).build(),
            LIMIT
        )
        .unwrap(),
        vec![b'z'; 65]
    );
}

#[test]
fn overlapping_copies_repeat_the_suffix_for_every_offset_and_length() {
    let literal: Vec<u8> = (0..64).collect();
    for len in 2..=64 {
        for offset in 1..len {
            let block = Snappy::declaring((literal.len() + len) as u64)
                .literal(&literal)
                .copy2(len as u8, offset as u16)
                .build();
            let mut expected = literal.clone();
            expected.extend(literal[literal.len() - offset..].iter().cycle().take(len));
            assert_eq!(
                decompress(&block, LIMIT).unwrap(),
                expected,
                "offset {offset}, length {len}"
            );
        }
    }
}

#[test]
fn dense_valid_blocks_and_exact_limits_are_accepted() {
    let mut dense = Snappy::declaring(1 + 64 * 100).literal(b"a");
    for _ in 0..100 {
        dense = dense.copy2(64, 1);
    }
    assert_eq!(decompress(&dense.build(), LIMIT).unwrap(), vec![b'a'; 6401]);

    let exact = Snappy::declaring(64).literal(b"a").copy2(63, 1).build();
    assert_eq!(decompress(&exact, 64).unwrap().len(), 64);
    assert!(decompress(&exact, 63).is_err());
}

#[test]
fn malformed_blocks_report_exact_errors() {
    let cases: &[(Vec<u8>, &str)] = &[
        (
            Snappy::declaring(8).literal(b"abcd").copy2(4, 0).build(),
            "snappy copy at input byte 6 has offset 0",
        ),
        (
            Snappy::declaring(8).literal(b"abcd").copy1(4, 5).build(),
            "snappy copy at input byte 6 reaches 5 bytes back but only 4 are produced",
        ),
        (
            Snappy::declaring(8)
                .literal(b"abcd")
                .copy4(4, u32::MAX)
                .build(),
            "snappy copy at input byte 6 reaches 4294967295 bytes back but only 4 are produced",
        ),
        (
            Snappy::declaring(6).literal(b"abcd").copy1(4, 4).build(),
            "snappy element at input byte 6 writes 4 bytes but only 2 fit in the declared 6",
        ),
        (
            Snappy::declaring(3).literal(b"abcd").build(),
            "snappy element at input byte 1 writes 4 bytes but only 3 fit in the declared 3",
        ),
        (
            Snappy::declaring(4).literal(b"abcd").literal(b"e").build(),
            "snappy element at input byte 6 writes 1 bytes but only 0 fit in the declared 4",
        ),
        (
            Snappy::declaring(10).literal(b"abcd").build(),
            "snappy produced 4 bytes, the preamble declares 10",
        ),
        (vec![], "snappy length needs 1 bytes but only 0 are left"),
        (
            vec![0x80],
            "snappy length needs 1 bytes but only 0 are left",
        ),
        (
            vec![0xff, 0xff, 0xff, 0xff, 0x1f],
            "snappy length varint does not fit in 32 bits",
        ),
        (
            Snappy::declaring(5).raw(&[4 << 2, b'a', b'b']).build(),
            "snappy literal needs 5 bytes but only 2 are left",
        ),
        (
            Snappy::declaring(5).raw(&[61 << 2, 4]).build(),
            "snappy literal length needs 2 bytes but only 1 are left",
        ),
        (
            Snappy::declaring(8)
                .literal(b"abcd")
                .raw(&[0b10 | (3 << 2), 4])
                .build(),
            "snappy copy offset needs 2 bytes but only 1 are left",
        ),
        (
            Snappy::declaring(4_000_000_000).literal(b"a").build(),
            "compressed payload decompresses to 4000000000 bytes, above the 1048576 limit",
        ),
        (
            Snappy::declaring(1_000_000).literal(b"a").build(),
            "snappy declares 1000000 output bytes, more than 2 input bytes can encode",
        ),
    ];
    for (block, expected) in cases {
        assert_eq!(error(block), *expected);
    }
}

#[test]
fn impossible_length_screen_accepts_the_exact_bound_for_further_validation() {
    // After the preamble, two input bytes have a conservative 44-byte bound.
    let at_bound = [44, 0, b'a'];
    assert_eq!(
        decompress(&at_bound, LIMIT),
        Err(dotadem::Fault::SnappyShort {
            produced: 1,
            declared: 44
        })
    );
    assert_eq!(
        decompress(&[45, 0, b'a'], LIMIT),
        Err(dotadem::Fault::SnappyImpossibleLength {
            declared: 45,
            input: 2
        })
    );
}
