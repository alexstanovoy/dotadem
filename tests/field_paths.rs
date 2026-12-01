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

#[derive(Default)]
struct Ops(BitWriter);

impl Ops {
    fn op(&mut self, op: FieldOp) -> &mut Self {
        self.0.field_op(op);
        self
    }
    fn count(&mut self, value: u32) -> &mut Self {
        self.0.path_count(value);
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
    fn signed(&mut self, value: i32) -> &mut Self {
        self.0.signed_varint32(value);
        self
    }
    fn read(&mut self) -> Result<Vec<FieldPath>, Fault> {
        self.op(FieldOp::FieldPathEncodeFinish);
        let bytes = self.0.finish();
        let mut paths = Vec::new();
        read_field_paths(&mut BitReader::new(&bytes), &mut paths)?;
        Ok(paths)
    }
}

fn components(paths: &[FieldPath]) -> Vec<Vec<u16>> {
    paths.iter().map(|p| p.components().to_vec()).collect()
}

fn last_after(script: impl FnOnce(&mut Ops)) -> Vec<u16> {
    let mut ops = Ops::default();
    script(&mut ops);
    ops.read()
        .expect("valid list")
        .last()
        .unwrap()
        .components()
        .to_vec()
}

fn error_of(script: impl FnOnce(&mut Ops)) -> String {
    let mut ops = Ops::default();
    script(&mut ops);
    ops.read().expect_err("malformed list").to_string()
}

fn at_2_3(ops: &mut Ops) {
    ops.op(FieldOp::PlusThree)
        .op(FieldOp::PushOneLeftDeltaZeroRightNonZero)
        .count(3);
}

fn at_2_3_4(ops: &mut Ops) {
    at_2_3(ops);
    ops.op(FieldOp::PushOneLeftDeltaZeroRightNonZero).count(4);
}

// --- Huffman codes ---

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
fn codes_form_a_complete_prefix_code_and_decode_at_every_bit_offset() {
    let codes: Vec<(u64, u32)> = FieldOp::ALL.iter().map(|op| op.code()).collect();
    let kraft: f64 = codes.iter().map(|&(_, len)| 0.5f64.powi(len as i32)).sum();
    assert_eq!(kraft, 1.0);
    for (i, &(code, len)) in codes.iter().enumerate() {
        for &(other, other_len) in &codes[i + 1..] {
            let mask = (1u64 << len.min(other_len)) - 1;
            assert_ne!(code & mask, other & mask, "one code starts the other");
        }
    }

    for op in FieldOp::ALL {
        let (code, length) = op.code();
        for offset in 0..8 {
            let mut writer = BitWriter::default();
            writer
                .bits(0b1010_1010, offset)
                .bits(code as u32, length.min(32));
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

    // First 8 bits of 12-bit PushOneLeftDeltaZeroRightZero (110110001101).
    assert_eq!(
        FieldOp::read(&mut BitReader::new(&[0b0001_1011]))
            .unwrap_err()
            .to_string(),
        "bits needs 1 bits but only 0 are left"
    );
}

// --- every op's path transformation ---

#[test]
fn plus_and_count_ops_move_components_and_support_all_count_widths() {
    use FieldOp::*;
    let paths = Ops::default()
        .op(PlusOne)
        .op(PlusTwo)
        .op(PlusThree)
        .op(PlusFour)
        .read()
        .unwrap();
    assert_eq!(components(&paths), [[0], [2], [5], [9]]);

    for (value, expected) in [
        (0, 4),
        (3, 7),
        (4, 8),
        (15, 19),
        (16, 20),
        (1023, 1027),
        (1024, 1028),
    ] {
        assert_eq!(
            last_after(|o| {
                o.op(PlusN).count(value);
            }),
            [expected],
            "count {value}"
        );
    }

    // Finish op terminates the list; existing paths are preserved when appending.
    let stopped = Ops::default()
        .op(PlusOne)
        .op(PlusOne)
        .op(FieldPathEncodeFinish)
        .op(PlusOne)
        .read()
        .unwrap();
    assert_eq!(components(&stopped), [[0], [1]]);

    let mut ops = Ops::default();
    ops.op(PlusTwo).op(FieldPathEncodeFinish);
    let mut paths = vec![fp(&[9])];
    read_field_paths(&mut BitReader::new(&ops.0.finish()), &mut paths).unwrap();
    assert_eq!(components(&paths), [[9], [1]]);
}

#[test]
fn push_ops_descend_and_apply_deltas() {
    use FieldOp::*;
    type Case<'a> = (&'static str, fn(&mut Ops), &'a [u16]);
    let cases: &[Case<'_>] = &[
        (
            "PushOneLeftDeltaZeroRightZero",
            |o| {
                o.op(PlusOne).op(PushOneLeftDeltaZeroRightZero);
            },
            &[0, 0],
        ),
        (
            "PushOneLeftDeltaZeroRightNonZero",
            |o| {
                o.op(PlusOne).op(PushOneLeftDeltaZeroRightNonZero).count(4);
            },
            &[0, 4],
        ),
        (
            "PushOneLeftDeltaOneRightZero",
            |o| {
                o.op(PlusOne).op(PushOneLeftDeltaOneRightZero);
            },
            &[1, 0],
        ),
        (
            "PushOneLeftDeltaOneRightNonZero",
            |o| {
                o.op(PlusOne).op(PushOneLeftDeltaOneRightNonZero).count(2);
            },
            &[1, 2],
        ),
        (
            "PushOneLeftDeltaNRightZero",
            |o| {
                o.op(PlusOne).op(PushOneLeftDeltaNRightZero).count(3);
            },
            &[3, 0],
        ),
        (
            "PushOneLeftDeltaNRightNonZero",
            |o| {
                o.op(PlusOne)
                    .op(PushOneLeftDeltaNRightNonZero)
                    .count(1)
                    .count(2);
            },
            &[3, 3],
        ),
        (
            "PushOnePack6",
            |o| {
                o.op(PlusOne)
                    .op(PushOneLeftDeltaNRightNonZeroPack6Bits)
                    .bits(1, 3)
                    .bits(2, 3);
            },
            &[3, 3],
        ),
        (
            "PushOnePack8",
            |o| {
                o.op(PlusOne)
                    .op(PushOneLeftDeltaNRightNonZeroPack8Bits)
                    .bits(5, 4)
                    .bits(6, 4);
            },
            &[7, 7],
        ),
        (
            "PushTwoDeltaZero",
            |o| {
                o.op(PlusOne).op(PushTwoLeftDeltaZero).count(1).count(2);
            },
            &[0, 1, 2],
        ),
        (
            "PushThreeDeltaZero",
            |o| {
                o.op(PlusOne)
                    .op(PushThreeLeftDeltaZero)
                    .count(1)
                    .count(2)
                    .count(3);
            },
            &[0, 1, 2, 3],
        ),
        (
            "PushTwoPack5Zero",
            |o| {
                o.op(PlusOne)
                    .op(PushTwoPack5LeftDeltaZero)
                    .bits(3, 5)
                    .bits(4, 5);
            },
            &[0, 3, 4],
        ),
        (
            "PushThreePack5Zero",
            |o| {
                o.op(PlusOne)
                    .op(PushThreePack5LeftDeltaZero)
                    .bits(3, 5)
                    .bits(4, 5)
                    .bits(5, 5);
            },
            &[0, 3, 4, 5],
        ),
        (
            "PushTwoDeltaOne",
            |o| {
                o.op(PlusOne).op(PushTwoLeftDeltaOne).count(1).count(2);
            },
            &[1, 1, 2],
        ),
        (
            "PushThreeDeltaOne",
            |o| {
                o.op(PlusOne)
                    .op(PushThreeLeftDeltaOne)
                    .count(1)
                    .count(2)
                    .count(3);
            },
            &[1, 1, 2, 3],
        ),
        (
            "PushTwoPack5One",
            |o| {
                o.op(PlusOne)
                    .op(PushTwoPack5LeftDeltaOne)
                    .bits(3, 5)
                    .bits(4, 5);
            },
            &[1, 3, 4],
        ),
        (
            "PushThreePack5One",
            |o| {
                o.op(PlusOne)
                    .op(PushThreePack5LeftDeltaOne)
                    .bits(3, 5)
                    .bits(4, 5)
                    .bits(5, 5);
            },
            &[1, 3, 4, 5],
        ),
        (
            "PushTwoDeltaN",
            |o| {
                o.op(PlusOne)
                    .op(PushTwoLeftDeltaN)
                    .ubitvar(3)
                    .count(1)
                    .count(2);
            },
            &[5, 1, 2],
        ),
        (
            "PushThreeDeltaN",
            |o| {
                o.op(PlusOne)
                    .op(PushThreeLeftDeltaN)
                    .ubitvar(30)
                    .count(1)
                    .count(2)
                    .count(3);
            },
            &[32, 1, 2, 3],
        ),
        (
            "PushTwoPack5DeltaN",
            |o| {
                o.op(PlusOne)
                    .op(PushTwoPack5LeftDeltaN)
                    .ubitvar(3)
                    .bits(1, 5)
                    .bits(2, 5);
            },
            &[5, 1, 2],
        ),
        (
            "PushThreePack5DeltaN",
            |o| {
                o.op(PlusOne)
                    .op(PushThreePack5LeftDeltaN)
                    .ubitvar(3)
                    .bits(1, 5)
                    .bits(2, 5)
                    .bits(3, 5);
            },
            &[5, 1, 2, 3],
        ),
        (
            "PushN",
            |o| {
                o.op(PlusOne)
                    .op(PushN)
                    .ubitvar(2)
                    .ubitvar(4)
                    .count(1)
                    .count(2);
            },
            &[4, 1, 2],
        ),
        (
            "PushNAndNonTopographical",
            |o| {
                at_2_3(o);
                o.op(PushNAndNonTopographical)
                    .bits(1, 1)
                    .signed(2)
                    .bits(0, 1)
                    .ubitvar(1)
                    .count(5);
            },
            &[5, 3, 5],
        ),
    ];
    for &(name, script, expected) in cases {
        assert_eq!(last_after(script), expected, "{name}");
    }

    // Deepest allowed level (MAX_DEPTH = 7).
    assert_eq!(
        last_after(|o| {
            o.op(PlusOne);
            for _ in 0..MAX_DEPTH - 1 {
                o.op(PushOneLeftDeltaZeroRightZero);
            }
        }),
        [0; MAX_DEPTH]
    );
}

#[test]
fn pop_and_non_topographical_ops_move_path() {
    use FieldOp::*;
    type Case<'a> = (&'static str, fn(&mut Ops), &'a [u16]);
    let cases: &[Case<'_>] = &[
        (
            "PopOnePlusOne",
            |o| {
                at_2_3_4(o);
                o.op(PopOnePlusOne);
            },
            &[2, 4],
        ),
        (
            "PopOnePlusN",
            |o| {
                at_2_3_4(o);
                o.op(PopOnePlusN).count(2);
            },
            &[2, 6],
        ),
        (
            "PopAllButOnePlusOne",
            |o| {
                at_2_3_4(o);
                o.op(PopAllButOnePlusOne);
            },
            &[3],
        ),
        (
            "PopAllButOnePlusN",
            |o| {
                at_2_3_4(o);
                o.op(PopAllButOnePlusN).count(4);
            },
            &[7],
        ),
        (
            "PopAllButOnePack3",
            |o| {
                at_2_3_4(o);
                o.op(PopAllButOnePlusNPack3Bits).bits(2, 3);
            },
            &[5],
        ),
        (
            "PopAllButOnePack6",
            |o| {
                at_2_3_4(o);
                o.op(PopAllButOnePlusNPack6Bits).bits(10, 6);
            },
            &[13],
        ),
        (
            "PopNPlusOne",
            |o| {
                at_2_3_4(o);
                o.op(PopNPlusOne).count(2);
            },
            &[3],
        ),
        (
            "PopNPlusN",
            |o| {
                at_2_3_4(o);
                o.op(PopNPlusN).count(1).signed(-3);
            },
            &[2, 0],
        ),
        (
            "PopNAndNonTopo",
            |o| {
                at_2_3_4(o);
                o.op(PopNAndNonTopographical)
                    .count(1)
                    .bits(1, 1)
                    .signed(1)
                    .bits(0, 1);
            },
            &[3, 3],
        ),
        (
            "NonTopoComplex",
            |o| {
                at_2_3(o);
                o.op(NonTopoComplex).bits(0, 1).bits(1, 1).signed(-1);
            },
            &[2, 2],
        ),
        (
            "NonTopoPenultimatePlusOne",
            |o| {
                at_2_3_4(o);
                o.op(NonTopoPenultimatePlusOne);
            },
            &[2, 4, 4],
        ),
        (
            "NonTopoComplexPack4",
            |o| {
                at_2_3(o);
                o.op(NonTopoComplexPack4Bits)
                    .bits(1, 1)
                    .bits(9, 4)
                    .bits(1, 1)
                    .bits(7, 4);
            },
            &[4, 3],
        ),
    ];
    for &(name, script, expected) in cases {
        assert_eq!(last_after(script), expected, "{name}");
    }
}

// --- malformed lists & FieldPath invariants ---

#[test]
fn malformed_op_lists_report_exact_errors() {
    use FieldOp::*;
    type ErrCase = (&'static str, fn(&mut Ops), &'static str);
    let cases: &[ErrCase] = &[
        (
            "31-bit count overflow",
            |o| {
                o.op(PlusN).count(1 << 20);
            },
            "field path component 0 would be 1048580, but the range is 0 to 2046",
        ),
        (
            "component above range",
            |o| {
                o.op(PlusN).count(2041).op(PlusOne).op(PlusOne);
            },
            "field path component 0 would be 2047, but the range is 0 to 2046",
        ),
        (
            "never moved from -1",
            |o| {
                o.op(PushOneLeftDeltaZeroRightZero);
            },
            "field path component 0 would be -1, but the range is 0 to 2046",
        ),
        (
            "deeper than MAX_DEPTH",
            |o| {
                o.op(PlusOne);
                for _ in 0..MAX_DEPTH {
                    o.op(PushOneLeftDeltaZeroRightZero);
                }
            },
            "field path would get deeper than 7 levels",
        ),
        (
            "pop past root",
            |o| {
                at_2_3(o);
                o.op(PopNPlusOne).count(2);
            },
            "field path leaves 2 levels, but its last component is at depth 1",
        ),
        (
            "no penultimate",
            |o| {
                o.op(PlusOne).op(NonTopoPenultimatePlusOne);
            },
            "field path has no second-to-last component",
        ),
        (
            "negative component",
            |o| {
                at_2_3(o);
                o.op(NonTopoComplex).bits(0, 1).bits(1, 1).signed(-4);
            },
            "field path component 1 would be -1, but the range is 0 to 4095",
        ),
    ];
    for &(name, script, expected) in cases {
        assert_eq!(error_of(script), expected, "{name}");
    }

    // Missing finish op runs into EOF (zero padding acts as PlusOne ops).
    let mut no_finish = Ops::default();
    no_finish.op(PlusOne);
    let mut paths = Vec::new();
    assert_eq!(
        read_field_paths(&mut BitReader::new(&no_finish.0.finish()), &mut paths)
            .unwrap_err()
            .to_string(),
        "field op needs 1 bits but only 0 are left"
    );
    assert!(!paths.is_empty());

    // Truncated operand (second 4-bit number only has 2 padding bits left).
    let mut cut_op = Ops::default();
    cut_op
        .op(PlusOne)
        .op(PushOneLeftDeltaNRightNonZeroPack8Bits)
        .bits(1, 4);
    assert_eq!(
        read_field_paths(&mut BitReader::new(&cut_op.0.finish()), &mut Vec::new())
            .unwrap_err()
            .to_string(),
        "bits needs 4 bits but only 2 are left"
    );

    // More than MAX_PATHS paths (16 * 4096).
    let mut too_many = Ops::default();
    too_many.op(PlusOne);
    for first in 0..16 {
        if first > 0 {
            too_many.op(PopAllButOnePlusOne);
        }
        too_many.op(PushOneLeftDeltaZeroRightZero);
        for _ in 0..1023 {
            too_many.op(PlusFour);
        }
        too_many.op(PlusThree);
    }
    assert_eq!(
        too_many.read().unwrap_err().to_string(),
        format!("more than {MAX_PATHS} field paths")
    );
}

#[test]
fn field_path_limits_ordering_display_parent_and_validation() {
    for (depth, width) in [11, 12, 11, 8, 7, 4, 4].into_iter().enumerate() {
        assert_eq!(
            u32::from(MAX_INDEX[depth]),
            (1u32 << width) - 1 - u32::from(depth == 0)
        );
    }

    assert_eq!(fp(&[3, 0, 12]).to_string(), "3/0/12");
    assert_eq!(fp(&[4, 5, 6]).parent(), Some(fp(&[4, 5])));
    assert_eq!(fp(&[4]).parent(), None);

    let mut paths = vec![fp(&[1]), fp(&[0, 5]), fp(&[0]), fp(&[0, 1, 2]), fp(&[0, 1])];
    paths.sort();
    assert_eq!(
        components(&paths),
        [vec![0], vec![0, 1], vec![0, 1, 2], vec![0, 5], vec![1]]
    );

    for (input, expected) in [
        (
            &[][..],
            "field path leaves 0 levels, but its last component is at depth 0",
        ),
        (&[0; 8][..], "field path would get deeper than 7 levels"),
        (
            &[0, 0, 0, 0, 0, 16][..],
            "field path component 5 would be 16, but the range is 0 to 15",
        ),
    ] {
        assert_eq!(FieldPath::new(input).unwrap_err().to_string(), expected);
    }
}
