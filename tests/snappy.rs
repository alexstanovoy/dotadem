//! Snappy raw blocks: every element form, overlapping copies, and every way a block is wrong.

mod common;

use common::*;
use dotadem::snappy::decompress;

const LIMIT: usize = 1 << 20;

fn error(block: &[u8]) -> String {
    decompress(block, LIMIT).unwrap_err().to_string()
}

#[test]
fn block_declaring_nothing_decompresses_to_nothing() {
    assert_eq!(decompress(&[0], LIMIT).unwrap(), b"");
}

#[test]
fn short_literal_is_copied() {
    assert_eq!(decompress(&snappy_of(b"hello"), LIMIT).unwrap(), b"hello");
}

#[test]
fn literal_of_sixty_bytes_uses_a_one_byte_length() {
    let data: Vec<u8> = (0..60).collect();
    assert_eq!(decompress(&snappy_of(&data), LIMIT).unwrap(), data);
}

#[test]
fn literals_with_one_to_four_length_bytes_read_alike() {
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
fn literal_of_three_hundred_bytes_uses_a_two_byte_length() {
    let data: Vec<u8> = (0..300).map(|i| i as u8).collect();
    assert_eq!(decompress(&snappy_of(&data), LIMIT).unwrap(), data);
}

#[test]
fn copy_with_one_byte_offset_repeats_earlier_output() {
    let block = Snappy::declaring(9).literal(b"abcde").copy1(4, 5).build();
    assert_eq!(decompress(&block, LIMIT).unwrap(), b"abcdeabcd");
}

#[test]
fn copy_with_one_byte_offset_uses_the_three_high_offset_bits() {
    let data: Vec<u8> = (0..=255).cycle().take(1500).collect();
    let block = Snappy::declaring(1504)
        .literal(&data)
        .copy1(4, 1300)
        .build();
    let mut expected = data.clone();
    expected.extend_from_within(1500 - 1300..1500 - 1300 + 4);
    assert_eq!(decompress(&block, LIMIT).unwrap(), expected);
}

#[test]
fn copy_with_two_byte_offset_reads_it_little_endian() {
    let data: Vec<u8> = (0..=255).cycle().take(300).collect();
    let block = Snappy::declaring(310).literal(&data).copy2(10, 258).build();
    let mut expected = data.clone();
    expected.extend_from_within(300 - 258..300 - 258 + 10);
    assert_eq!(decompress(&block, LIMIT).unwrap(), expected);
}

#[test]
fn copy_with_four_byte_offset_reads_it_little_endian() {
    let block = Snappy::declaring(8).literal(b"abcd").copy4(4, 4).build();
    assert_eq!(decompress(&block, LIMIT).unwrap(), b"abcdabcd");
}

#[test]
fn copy_overlapping_its_own_output_repeats_a_pattern() {
    let block = Snappy::declaring(11).literal(b"ab").copy1(9, 2).build();
    assert_eq!(decompress(&block, LIMIT).unwrap(), b"abababababa");
}

#[test]
fn copy_of_offset_one_repeats_a_single_byte() {
    let block = Snappy::declaring(65).literal(b"z").copy2(64, 1).build();
    assert_eq!(decompress(&block, LIMIT).unwrap(), vec![b'z'; 65]);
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
fn densest_valid_block_is_not_mistaken_for_an_impossible_length() {
    let mut block = Snappy::declaring(1 + 64 * 100).literal(b"a");
    for _ in 0..100 {
        block = block.copy2(64, 1);
    }
    assert_eq!(decompress(&block.build(), LIMIT).unwrap(), vec![b'a'; 6401]);
}

#[test]
fn copy_with_offset_zero_is_refused() {
    let block = Snappy::declaring(8).literal(b"abcd").copy2(4, 0).build();
    assert_eq!(error(&block), "snappy copy at input byte 6 has offset 0");
}

#[test]
fn copy_from_before_the_start_is_refused() {
    let block = Snappy::declaring(8).literal(b"abcd").copy1(4, 5).build();
    assert_eq!(
        error(&block),
        "snappy copy at input byte 6 reaches 5 bytes back but only 4 are produced"
    );
}

#[test]
fn copy_with_a_huge_four_byte_offset_is_refused() {
    let block = Snappy::declaring(8)
        .literal(b"abcd")
        .copy4(4, u32::MAX)
        .build();
    assert_eq!(
        error(&block),
        "snappy copy at input byte 6 reaches 4294967295 bytes back but only 4 are produced"
    );
}

#[test]
fn copy_past_the_declared_length_is_refused() {
    let block = Snappy::declaring(6).literal(b"abcd").copy1(4, 4).build();
    assert_eq!(
        error(&block),
        "snappy element at input byte 6 writes 4 bytes but only 2 fit in the declared 6"
    );
}

#[test]
fn literal_past_the_declared_length_is_refused() {
    let block = Snappy::declaring(3).literal(b"abcd").build();
    assert_eq!(
        error(&block),
        "snappy element at input byte 1 writes 4 bytes but only 3 fit in the declared 3"
    );
}

#[test]
fn element_after_the_declared_length_is_complete_is_refused() {
    let block = Snappy::declaring(4).literal(b"abcd").literal(b"e").build();
    assert_eq!(
        error(&block),
        "snappy element at input byte 6 writes 1 bytes but only 0 fit in the declared 4"
    );
}

#[test]
fn input_ending_before_the_declared_length_is_refused() {
    let block = Snappy::declaring(10).literal(b"abcd").build();
    assert_eq!(
        error(&block),
        "snappy produced 4 bytes, the preamble declares 10"
    );
}

#[test]
fn empty_input_has_no_preamble() {
    assert_eq!(
        error(&[]),
        "snappy length needs 1 bytes but only 0 are left"
    );
}

#[test]
fn preamble_cut_off_in_a_varint_is_refused() {
    assert_eq!(
        error(&[0x80]),
        "snappy length needs 1 bytes but only 0 are left"
    );
}

#[test]
fn preamble_above_32_bits_is_refused() {
    assert_eq!(
        error(&[0xff, 0xff, 0xff, 0xff, 0x1f]),
        "snappy length varint does not fit in 32 bits"
    );
}

#[test]
fn literal_cut_off_by_the_end_of_input_is_refused() {
    let block = Snappy::declaring(5).raw(&[4 << 2, b'a', b'b']).build();
    assert_eq!(
        error(&block),
        "snappy literal needs 5 bytes but only 2 are left"
    );
}

#[test]
fn literal_length_cut_off_by_the_end_of_input_is_refused() {
    let block = Snappy::declaring(5).raw(&[61 << 2, 4]).build();
    assert_eq!(
        error(&block),
        "snappy literal length needs 2 bytes but only 1 are left"
    );
}

#[test]
fn copy_offset_cut_off_by_the_end_of_input_is_refused() {
    let block = Snappy::declaring(8)
        .literal(b"abcd")
        .raw(&[0b10 | (3 << 2), 4])
        .build();
    assert_eq!(
        error(&block),
        "snappy copy offset needs 2 bytes but only 1 are left"
    );
}

#[test]
fn preamble_above_the_limit_is_refused_before_anything_is_allocated() {
    let block = Snappy::declaring(4_000_000_000).literal(b"a").build();
    assert_eq!(
        decompress(&block, LIMIT).unwrap_err().to_string(),
        "compressed payload decompresses to 4000000000 bytes, above the 1048576 limit"
    );
}

#[test]
fn preamble_declaring_more_than_the_input_can_encode_is_refused() {
    let block = Snappy::declaring(1_000_000).literal(b"a").build();
    assert_eq!(
        error(&block),
        "snappy declares 1000000 output bytes, more than 2 input bytes can encode"
    );
}

#[test]
fn output_exactly_at_the_limit_is_accepted() {
    let block = Snappy::declaring(64).literal(b"a").copy2(63, 1).build();
    assert_eq!(decompress(&block, 64).unwrap().len(), 64);
    assert!(decompress(&block, 63).is_err());
}
