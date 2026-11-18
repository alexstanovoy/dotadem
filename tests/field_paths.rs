//! The field path ops: their Huffman codes, what each op does to the running path, and the exact
//! errors of malformed lists.

mod common;

use common::*;
use dotadem::bits::BitReader;
use dotadem::field_path::{MAX_DEPTH, MAX_INDEX, MAX_PATHS};
use dotadem::{Fault, FieldOp, FieldPath, read_field_paths};

/// Every op: name, weight and code as the game's tree gives them (bits in reading order).
const CODES: [(&str, u32, &str); 40] = [
    ("PlusOne", 36271, "0"),
    ("PlusTwo", 10334, "1110"),
    ("PlusThree", 1375, "110010"),
    ("PlusFour", 646, "11011111"),
    ("PlusN", 4128, "11010"),
    ("PushOneLeftDeltaZeroRightZero", 35, "110110001101"),
    ("PushOneLeftDeltaZeroRightNonZero", 3, "110110001100101"),
    ("PushOneLeftDeltaOneRightZero", 521, "11011010"),
    ("PushOneLeftDeltaOneRightNonZero", 2942, "11000"),
    ("PushOneLeftDeltaNRightZero", 560, "11011100"),
    ("PushOneLeftDeltaNRightNonZero", 471, "11011001"),
    ("PushOneLeftDeltaNRightNonZeroPack6Bits", 10530, "1111"),
    ("PushOneLeftDeltaNRightNonZeroPack8Bits", 251, "110110110"),
    ("PushTwoLeftDeltaZero", 0, "1101100011001000"),
    ("PushTwoPack5LeftDeltaZero", 0, "11011000110010011"),
    ("PushThreeLeftDeltaZero", 0, "11011000110010010"),
    ("PushThreePack5LeftDeltaZero", 0, "11011000110011101"),
    ("PushTwoLeftDeltaOne", 0, "11011000110011100"),
    ("PushTwoPack5LeftDeltaOne", 0, "11011000110011111"),
    ("PushThreeLeftDeltaOne", 0, "11011000110011110"),
    ("PushThreePack5LeftDeltaOne", 0, "11011000110011001"),
    ("PushTwoLeftDeltaN", 0, "11011000110011000"),
    ("PushTwoPack5LeftDeltaN", 0, "11011000110011011"),
    ("PushThreeLeftDeltaN", 0, "11011000110011010"),
    ("PushThreePack5LeftDeltaN", 0, "1101100011000101"),
    ("PushN", 0, "1101100011000100"),
    ("PushNAndNonTopographical", 310, "110111011"),
    ("PopOnePlusOne", 2, "110110001100001"),
    ("PopOnePlusN", 0, "1101100011000111"),
    ("PopAllButOnePlusOne", 1837, "110011"),
    ("PopAllButOnePlusN", 149, "110110000"),
    ("PopAllButOnePlusNPack3Bits", 300, "110111010"),
    ("PopAllButOnePlusNPack6Bits", 634, "11011110"),
    ("PopNPlusOne", 0, "1101100011000110"),
    ("PopNPlusN", 0, "1101100011000001"),
    ("PopNAndNonTopographical", 1, "1101100011000000"),
    ("NonTopoComplex", 76, "11011000111"),
    ("NonTopoPenultimatePluseOne", 271, "110110111"),
    ("NonTopoComplexPack4Bits", 99, "1101100010"),
    ("FieldPathEncodeFinish", 25474, "10"),
];

/// Writes ops and their operands.
#[derive(Default)]
struct Ops(BitWriter);

impl Ops {
    fn op(&mut self, op: FieldOp) -> &mut Self {
        let (code, length) = op.code();
        for bit in 0..length {
            self.0.bits(((code >> bit) & 1) as u32, 1);
        }
        self
    }

    /// A count of the compact kind: leading zero flags choose 2, 4, 10, 17 or 31 bits.
    fn count(&mut self, value: u32) -> &mut Self {
        let widths = [2, 4, 10, 17, 31];
        let class = widths
            .iter()
            .position(|&width| u64::from(value) < 1 << width)
            .expect("a count fits 31 bits");
        for _ in 0..class {
            self.0.bits(0, 1);
        }
        if class < 4 {
            self.0.bits(1, 1);
        }
        self.0.bits(value, widths[class]);
        self
    }

    fn bits(&mut self, value: u32, count: u32) -> &mut Self {
        self.0.bits(value, count);
        self
    }

    fn ubitvar(&mut self, value: u32) -> &mut Self {
        self.0.ubitvar(value);
        self
    }

    /// A zigzag varint.
    fn signed(&mut self, value: i32) -> &mut Self {
        self.0.varint32(((value << 1) ^ (value >> 31)) as u32);
        self
    }

    /// Reads the list the script wrote, closed by the finish op.
    fn read(&mut self) -> Result<Vec<FieldPath>, Fault> {
        self.op(FieldOp::FieldPathEncodeFinish);
        let bytes = self.0.finish();
        let mut paths = Vec::new();
        read_field_paths(&mut BitReader::new(&bytes), &mut paths)?;
        Ok(paths)
    }
}

fn components(paths: &[FieldPath]) -> Vec<Vec<u16>> {
    paths
        .iter()
        .map(|path| path.components().to_vec())
        .collect()
}

/// The path after the whole script, which must be valid.
fn last_after(script: impl FnOnce(&mut Ops)) -> Vec<u16> {
    let mut ops = Ops::default();
    script(&mut ops);
    let paths = ops.read().expect("the script is a valid list");
    paths
        .last()
        .expect("the script lists a path")
        .components()
        .to_vec()
}

fn error_of(script: impl FnOnce(&mut Ops)) -> Fault {
    let mut ops = Ops::default();
    script(&mut ops);
    ops.read().expect_err("the script is malformed")
}

/// Moves to `[2, 3, 4]`.
fn at_2_3_4(ops: &mut Ops) {
    ops.op(FieldOp::PlusThree)
        .op(FieldOp::PushOneLeftDeltaZeroRightNonZero)
        .count(3)
        .op(FieldOp::PushOneLeftDeltaZeroRightNonZero)
        .count(4);
}

/// Moves to `[2, 3]`.
fn at_2_3(ops: &mut Ops) {
    ops.op(FieldOp::PlusThree)
        .op(FieldOp::PushOneLeftDeltaZeroRightNonZero)
        .count(3);
}

// --- the code ---

#[test]
fn every_op_has_the_name_weight_and_code_of_the_games_tree() {
    let table: Vec<(&str, u32, String)> = FieldOp::ALL
        .iter()
        .map(|op| {
            let (code, length) = op.code();
            let bits = (0..length)
                .map(|bit| if code >> bit & 1 == 1 { '1' } else { '0' })
                .collect();
            (op.name(), op.weight(), bits)
        })
        .collect();
    let expected: Vec<(&str, u32, String)> = CODES
        .iter()
        .map(|&(name, weight, code)| (name, weight, code.to_owned()))
        .collect();
    assert_eq!(table, expected);
}

#[test]
fn the_codes_are_a_complete_prefix_code() {
    // Kraft's sum is exactly 1 for a full binary tree, and no code starts another.
    let codes: Vec<(u64, u32)> = FieldOp::ALL.iter().map(|op| op.code()).collect();
    let kraft: f64 = codes
        .iter()
        .map(|&(_, length)| 0.5f64.powi(length as i32))
        .sum();
    assert_eq!(kraft, 1.0);
    for (index, &(code, length)) in codes.iter().enumerate() {
        for &(other, other_length) in &codes[index + 1..] {
            let shorter = length.min(other_length);
            let mask = (1u64 << shorter) - 1;
            assert_ne!(code & mask, other & mask, "one code starts the other");
        }
    }
}

#[test]
fn an_op_is_read_back_from_its_code_whatever_bit_it_starts_at() {
    for op in FieldOp::ALL {
        for offset in 0..8 {
            let mut writer = BitWriter::default();
            writer.bits(0b1010_1010, offset);
            let (code, length) = op.code();
            writer.bits(code as u32, length.min(32));
            if length > 32 {
                writer.bits((code >> 32) as u32, length - 32);
            }
            let bytes = writer.finish();
            let mut reader = BitReader::new(&bytes);
            reader.read_bits(offset).unwrap();
            assert_eq!(FieldOp::read(&mut reader), Ok(op), "{}", op.name());
            assert_eq!(reader.position(), u64::from(offset + length));
        }
    }
}

#[test]
fn a_stream_that_ends_inside_a_code_names_the_bit_missing() {
    // The first 8 bits of the 12-bit code of PushOneLeftDeltaZeroRightZero (110110001101).
    let bytes = [0b0001_1011];
    assert_eq!(
        FieldOp::read(&mut BitReader::new(&bytes))
            .unwrap_err()
            .to_string(),
        "bits needs 1 bits but only 0 are left"
    );
}

// --- what each op does ---

#[test]
fn plus_ops_move_the_last_component() {
    let paths = Ops::default()
        .op(FieldOp::PlusOne)
        .op(FieldOp::PlusTwo)
        .op(FieldOp::PlusThree)
        .op(FieldOp::PlusFour)
        .read()
        .unwrap();
    assert_eq!(components(&paths), [[0], [2], [5], [9]]);
}

#[test]
fn plus_n_adds_the_count_and_five() {
    assert_eq!(
        last_after(|o| {
            o.op(FieldOp::PlusN).count(3);
        }),
        [7]
    );
}

#[test]
fn counts_of_every_width_are_read() {
    for (value, expected) in [
        (0, 4),
        (3, 7),
        (4, 8),
        (15, 19),
        (16, 20),
        (1023, 1027),
        (1024, 1028),
    ] {
        let last = last_after(|o| {
            o.op(FieldOp::PlusN).count(value);
        });
        assert_eq!(last, [expected], "count {value}");
    }
}

#[test]
fn a_count_of_four_zero_flags_reads_31_bits() {
    // 31 bits are more than a component holds: the largest the stream could say is rejected.
    let fault = error_of(|o| {
        o.op(FieldOp::PlusN).count(1 << 20);
    });
    assert_eq!(
        fault.to_string(),
        "field path component 0 would be 1048580, but the range is 0 to 2046"
    );
}

#[test]
fn push_one_left_delta_zero_right_zero_goes_down() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaZeroRightZero);
    });
    assert_eq!(last, [0, 0]);
}

#[test]
fn push_one_left_delta_zero_right_non_zero_goes_down_and_moves() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaZeroRightNonZero)
            .count(4);
    });
    assert_eq!(last, [0, 4]);
}

#[test]
fn push_one_left_delta_one_right_zero_moves_one_and_goes_down() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaOneRightZero);
    });
    assert_eq!(last, [1, 0]);
}

#[test]
fn push_one_left_delta_one_right_non_zero_moves_one_goes_down_and_moves() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaOneRightNonZero)
            .count(2);
    });
    assert_eq!(last, [1, 2]);
}

#[test]
fn push_one_left_delta_n_right_zero_moves_by_the_count_and_goes_down() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaNRightZero)
            .count(3);
    });
    assert_eq!(last, [3, 0]);
}

#[test]
fn push_one_left_delta_n_right_non_zero_adds_two_and_one() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaNRightNonZero)
            .count(1)
            .count(2);
    });
    assert_eq!(last, [3, 3]);
}

#[test]
fn push_one_left_delta_n_right_non_zero_pack_6_bits_reads_two_3_bit_numbers() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaNRightNonZeroPack6Bits)
            .bits(1, 3)
            .bits(2, 3);
    });
    assert_eq!(last, [3, 3]);
}

#[test]
fn push_one_left_delta_n_right_non_zero_pack_8_bits_reads_two_4_bit_numbers() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushOneLeftDeltaNRightNonZeroPack8Bits)
            .bits(5, 4)
            .bits(6, 4);
    });
    assert_eq!(last, [7, 7]);
}

#[test]
fn push_two_and_three_left_delta_zero_go_down_with_counts() {
    let two = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushTwoLeftDeltaZero)
            .count(1)
            .count(2);
    });
    let three = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushThreeLeftDeltaZero)
            .count(1)
            .count(2)
            .count(3);
    });
    assert_eq!((two, three), (vec![0, 1, 2], vec![0, 1, 2, 3]));
}

#[test]
fn push_two_and_three_pack_5_left_delta_zero_read_5_bit_numbers() {
    let two = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushTwoPack5LeftDeltaZero)
            .bits(3, 5)
            .bits(4, 5);
    });
    let three = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushThreePack5LeftDeltaZero)
            .bits(3, 5)
            .bits(4, 5)
            .bits(5, 5);
    });
    assert_eq!((two, three), (vec![0, 3, 4], vec![0, 3, 4, 5]));
}

#[test]
fn push_two_and_three_left_delta_one_move_one_first() {
    let two = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushTwoLeftDeltaOne)
            .count(1)
            .count(2);
    });
    let three = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushThreeLeftDeltaOne)
            .count(1)
            .count(2)
            .count(3);
    });
    assert_eq!((two, three), (vec![1, 1, 2], vec![1, 1, 2, 3]));
}

#[test]
fn push_two_and_three_pack_5_left_delta_one_move_one_first() {
    let two = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushTwoPack5LeftDeltaOne)
            .bits(3, 5)
            .bits(4, 5);
    });
    let three = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushThreePack5LeftDeltaOne)
            .bits(3, 5)
            .bits(4, 5)
            .bits(5, 5);
    });
    assert_eq!((two, three), (vec![1, 3, 4], vec![1, 3, 4, 5]));
}

#[test]
fn push_two_and_three_left_delta_n_move_by_a_ubitvar_plus_two() {
    let two = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushTwoLeftDeltaN)
            .ubitvar(3)
            .count(1)
            .count(2);
    });
    let three = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushThreeLeftDeltaN)
            .ubitvar(30)
            .count(1)
            .count(2)
            .count(3);
    });
    assert_eq!((two, three), (vec![5, 1, 2], vec![32, 1, 2, 3]));
}

#[test]
fn push_two_and_three_pack_5_left_delta_n_move_by_a_ubitvar_plus_two() {
    let two = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushTwoPack5LeftDeltaN)
            .ubitvar(3)
            .bits(1, 5)
            .bits(2, 5);
    });
    let three = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushThreePack5LeftDeltaN)
            .ubitvar(3)
            .bits(1, 5)
            .bits(2, 5)
            .bits(3, 5);
    });
    assert_eq!((two, three), (vec![5, 1, 2], vec![5, 1, 2, 3]));
}

#[test]
fn push_n_goes_down_as_many_levels_as_it_says() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::PushN)
            .ubitvar(2)
            .ubitvar(4)
            .count(1)
            .count(2);
    });
    assert_eq!(last, [4, 1, 2]);
}

#[test]
fn push_n_and_non_topographical_changes_components_then_goes_down() {
    let last = last_after(|o| {
        at_2_3(o);
        // Component 0 moves by 2 + 1, component 1 stays; then one level down to 5.
        o.op(FieldOp::PushNAndNonTopographical)
            .bits(1, 1)
            .signed(2)
            .bits(0, 1)
            .ubitvar(1)
            .count(5);
    });
    assert_eq!(last, [5, 3, 5]);
}

#[test]
fn pop_one_plus_one_and_plus_n_leave_a_level() {
    let plus_one = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopOnePlusOne);
    });
    let plus_n = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopOnePlusN).count(2);
    });
    assert_eq!((plus_one, plus_n), (vec![2, 4], vec![2, 6]));
}

#[test]
fn pop_all_but_one_ops_return_to_the_first_component() {
    let plus_one = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopAllButOnePlusOne);
    });
    let plus_n = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopAllButOnePlusN).count(4);
    });
    let pack_3 = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopAllButOnePlusNPack3Bits).bits(2, 3);
    });
    let pack_6 = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopAllButOnePlusNPack6Bits).bits(10, 6);
    });
    assert_eq!(
        (plus_one, plus_n, pack_3, pack_6),
        (vec![3], vec![7], vec![5], vec![13])
    );
}

#[test]
fn pop_n_plus_one_leaves_as_many_levels_as_it_says() {
    let last = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopNPlusOne).count(2);
    });
    assert_eq!(last, [3]);
}

#[test]
fn pop_n_plus_n_leaves_levels_then_moves_by_a_signed_number() {
    let last = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopNPlusN).count(1).signed(-3);
    });
    assert_eq!(last, [2, 0]);
}

#[test]
fn pop_n_and_non_topographical_leaves_levels_then_changes_components() {
    let last = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::PopNAndNonTopographical)
            .count(1)
            .bits(1, 1)
            .signed(1)
            .bits(0, 1);
    });
    assert_eq!(last, [3, 3]);
}

#[test]
fn non_topo_complex_changes_the_flagged_components() {
    let last = last_after(|o| {
        at_2_3(o);
        o.op(FieldOp::NonTopoComplex)
            .bits(0, 1)
            .bits(1, 1)
            .signed(-1);
    });
    assert_eq!(last, [2, 2]);
}

#[test]
fn non_topo_penultimate_plus_one_moves_the_second_to_last_component() {
    let last = last_after(|o| {
        at_2_3_4(o);
        o.op(FieldOp::NonTopoPenultimatePlusOne);
    });
    assert_eq!(last, [2, 4, 4]);
}

#[test]
fn non_topo_complex_pack_4_bits_changes_by_the_number_minus_seven() {
    let last = last_after(|o| {
        at_2_3(o);
        o.op(FieldOp::NonTopoComplexPack4Bits)
            .bits(1, 1)
            .bits(9, 4)
            .bits(1, 1)
            .bits(7, 4);
    });
    assert_eq!(last, [4, 3]);
}

#[test]
fn the_list_ends_at_the_finish_op_and_lists_the_paths_before_it() {
    let paths = Ops::default()
        .op(FieldOp::PlusOne)
        .op(FieldOp::PlusOne)
        .op(FieldOp::FieldPathEncodeFinish)
        .op(FieldOp::PlusOne)
        .read()
        .unwrap();
    assert_eq!(components(&paths), [[0], [1]]);
}

#[test]
fn paths_are_appended_to_the_ones_given() {
    let mut ops = Ops::default();
    ops.op(FieldOp::PlusTwo).op(FieldOp::FieldPathEncodeFinish);
    let bytes = ops.0.finish();
    let mut paths = vec![FieldPath::new(&[9]).unwrap()];
    read_field_paths(&mut BitReader::new(&bytes), &mut paths).unwrap();
    assert_eq!(components(&paths), [[9], [1]]);
}

// --- malformed lists ---

#[test]
fn a_component_above_its_depths_range_is_rejected() {
    let fault = error_of(|o| {
        o.op(FieldOp::PlusN)
            .count(2041)
            .op(FieldOp::PlusOne)
            .op(FieldOp::PlusOne);
    });
    assert_eq!(
        fault.to_string(),
        "field path component 0 would be 2047, but the range is 0 to 2046"
    );
}

#[test]
fn a_path_that_was_never_moved_to_a_field_is_rejected() {
    let fault = error_of(|o| {
        o.op(FieldOp::PushOneLeftDeltaZeroRightZero);
    });
    assert_eq!(
        fault.to_string(),
        "field path component 0 would be -1, but the range is 0 to 2046"
    );
}

#[test]
fn going_below_the_deepest_level_is_rejected() {
    let fault = error_of(|o| {
        o.op(FieldOp::PlusOne);
        for _ in 0..MAX_DEPTH {
            o.op(FieldOp::PushOneLeftDeltaZeroRightZero);
        }
    });
    assert_eq!(
        fault.to_string(),
        "field path would get deeper than 7 levels"
    );
}

#[test]
fn the_deepest_level_is_allowed() {
    let last = last_after(|o| {
        o.op(FieldOp::PlusOne);
        for _ in 0..MAX_DEPTH - 1 {
            o.op(FieldOp::PushOneLeftDeltaZeroRightZero);
        }
    });
    assert_eq!(last, [0; MAX_DEPTH]);
}

#[test]
fn leaving_more_levels_than_there_are_is_rejected() {
    let fault = error_of(|o| {
        at_2_3(o);
        o.op(FieldOp::PopNPlusOne).count(2);
    });
    assert_eq!(
        fault.to_string(),
        "field path leaves 2 levels, but its last component is at depth 1"
    );
}

#[test]
fn the_penultimate_component_of_a_path_of_one_does_not_exist() {
    let fault = error_of(|o| {
        o.op(FieldOp::PlusOne)
            .op(FieldOp::NonTopoPenultimatePlusOne);
    });
    assert_eq!(
        fault.to_string(),
        "field path has no second-to-last component"
    );
}

#[test]
fn a_negative_component_is_rejected() {
    let fault = error_of(|o| {
        at_2_3(o);
        o.op(FieldOp::NonTopoComplex)
            .bits(0, 1)
            .bits(1, 1)
            .signed(-4);
    });
    assert_eq!(
        fault.to_string(),
        "field path component 1 would be -1, but the range is 0 to 4095"
    );
}

#[test]
fn a_list_without_a_finish_op_ends_in_a_truncated_stream() {
    let mut ops = Ops::default();
    ops.op(FieldOp::PlusOne);
    let bytes = ops.0.finish();
    // The padding of the last byte is zero bits, which are PlusOne ops: the list runs on to
    // the end of the data and fails there.
    let mut paths = Vec::new();
    let fault = read_field_paths(&mut BitReader::new(&bytes), &mut paths).unwrap_err();
    assert_eq!(
        fault.to_string(),
        "field op needs 1 bits but only 0 are left"
    );
    assert!(!paths.is_empty());
}

#[test]
fn a_truncated_operand_names_the_bits_missing() {
    // The second 4-bit number has only the 2 bits of padding left.
    let mut ops = Ops::default();
    ops.op(FieldOp::PlusOne)
        .op(FieldOp::PushOneLeftDeltaNRightNonZeroPack8Bits)
        .bits(1, 4);
    let bytes = ops.0.finish();
    let fault = read_field_paths(&mut BitReader::new(&bytes), &mut Vec::new()).unwrap_err();
    assert_eq!(fault.to_string(), "bits needs 4 bits but only 2 are left");
}

#[test]
fn more_paths_than_the_limit_are_rejected() {
    // 4096 paths below each of 16 components of the first level.
    let mut ops = Ops::default();
    ops.op(FieldOp::PlusOne);
    for first in 0..16 {
        if first > 0 {
            ops.op(FieldOp::PopAllButOnePlusOne);
        }
        ops.op(FieldOp::PushOneLeftDeltaZeroRightZero);
        for _ in 0..1023 {
            ops.op(FieldOp::PlusFour);
        }
        ops.op(FieldOp::PlusThree);
    }
    let fault = ops.read().unwrap_err();
    assert_eq!(
        fault.to_string(),
        format!("more than {MAX_PATHS} field paths")
    );
}

#[test]
fn the_limits_are_the_games_bit_layout() {
    // The game packs a path in 64 bits: 7 presence bits for the levels below the first and the
    // values' widths 11, 12, 11, 8, 7, 4 and 4.
    let widths = [11, 12, 11, 8, 7, 4, 4];
    for (depth, width) in widths.into_iter().enumerate() {
        let offset = u32::from(depth == 0);
        assert_eq!(u32::from(MAX_INDEX[depth]), (1u32 << width) - 1 - offset);
    }
}

// --- the path itself ---

#[test]
fn paths_display_their_components_joined_by_slashes() {
    assert_eq!(FieldPath::new(&[3, 0, 12]).unwrap().to_string(), "3/0/12");
}

#[test]
fn a_path_sorts_before_the_paths_below_it_and_by_component() {
    let path = |components: &[u16]| FieldPath::new(components).unwrap();
    let mut paths = vec![
        path(&[1]),
        path(&[0, 5]),
        path(&[0]),
        path(&[0, 1, 2]),
        path(&[0, 1]),
    ];
    paths.sort();
    assert_eq!(
        components(&paths),
        [vec![0], vec![0, 1], vec![0, 1, 2], vec![0, 5], vec![1]]
    );
}

#[test]
fn a_path_without_components_is_rejected() {
    assert_eq!(
        FieldPath::new(&[]).unwrap_err().to_string(),
        "field path leaves 0 levels, but its last component is at depth 0"
    );
}

#[test]
fn a_path_deeper_than_the_limit_is_rejected() {
    assert_eq!(
        FieldPath::new(&[0; 8]).unwrap_err().to_string(),
        "field path would get deeper than 7 levels"
    );
}

#[test]
fn a_component_above_the_range_of_its_depth_is_rejected() {
    assert_eq!(
        FieldPath::new(&[0, 0, 0, 0, 0, 16])
            .unwrap_err()
            .to_string(),
        "field path component 5 would be 16, but the range is 0 to 15"
    );
}

#[test]
fn the_parent_of_a_path_drops_its_last_component() {
    let path = FieldPath::new(&[4, 5, 6]).unwrap();
    assert_eq!(path.parent(), Some(FieldPath::new(&[4, 5]).unwrap()));
    assert_eq!(FieldPath::new(&[4]).unwrap().parent(), None);
}
