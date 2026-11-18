//! The 40 ops an entity update writes its field paths with, and the Huffman code that stores
//! them.
//!
//! An update lists the fields it changes as a sequence of ops, each of which moves a running
//! [`FieldPath`](crate::FieldPath) (see [`field_path`](crate::field_path)); the ops themselves
//! are coded with a Huffman tree built from the ops' fixed frequencies. The game builds that
//! tree at startup; here it is built at compile time, with the same tie-breaking, so that the
//! codes are the ones the game writes: of two nodes of the same weight the one created later
//! comes first, the first node taken becomes the left (bit 0) child.

use crate::bits::BitReader;
use crate::error::Fault;

macro_rules! field_ops {
    ($($variant:ident = $name:literal, $weight:literal;)+) => {
        /// One op of a field path list.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        #[non_exhaustive]
        pub enum FieldOp {
            $(
                #[doc = concat!("`", $name, "`.")]
                $variant,
            )+
        }

        impl FieldOp {
            /// Every op, in the order of their numbers.
            pub const ALL: [FieldOp; field_ops!(@count $($variant)+)] = [$(FieldOp::$variant),+];

            /// The op's name.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self {
                    $(FieldOp::$variant => $name,)+
                }
            }

            /// How often the op is used, as far as the Huffman tree is concerned (ops the game
            /// never uses count as 1).
            #[must_use]
            pub fn weight(self) -> u32 {
                match self {
                    $(FieldOp::$variant => $weight,)+
                }
            }
        }

        const WEIGHTS: [u32; FieldOp::ALL.len()] = [$($weight,)+];
    };
    (@count) => { 0 };
    (@count $head:ident $($tail:ident)*) => { 1 + field_ops!(@count $($tail)*) };
}

field_ops! {
    PlusOne = "PlusOne", 36271;
    PlusTwo = "PlusTwo", 10334;
    PlusThree = "PlusThree", 1375;
    PlusFour = "PlusFour", 646;
    PlusN = "PlusN", 4128;
    PushOneLeftDeltaZeroRightZero = "PushOneLeftDeltaZeroRightZero", 35;
    PushOneLeftDeltaZeroRightNonZero = "PushOneLeftDeltaZeroRightNonZero", 3;
    PushOneLeftDeltaOneRightZero = "PushOneLeftDeltaOneRightZero", 521;
    PushOneLeftDeltaOneRightNonZero = "PushOneLeftDeltaOneRightNonZero", 2942;
    PushOneLeftDeltaNRightZero = "PushOneLeftDeltaNRightZero", 560;
    PushOneLeftDeltaNRightNonZero = "PushOneLeftDeltaNRightNonZero", 471;
    PushOneLeftDeltaNRightNonZeroPack6Bits = "PushOneLeftDeltaNRightNonZeroPack6Bits", 10530;
    PushOneLeftDeltaNRightNonZeroPack8Bits = "PushOneLeftDeltaNRightNonZeroPack8Bits", 251;
    PushTwoLeftDeltaZero = "PushTwoLeftDeltaZero", 0;
    PushTwoPack5LeftDeltaZero = "PushTwoPack5LeftDeltaZero", 0;
    PushThreeLeftDeltaZero = "PushThreeLeftDeltaZero", 0;
    PushThreePack5LeftDeltaZero = "PushThreePack5LeftDeltaZero", 0;
    PushTwoLeftDeltaOne = "PushTwoLeftDeltaOne", 0;
    PushTwoPack5LeftDeltaOne = "PushTwoPack5LeftDeltaOne", 0;
    PushThreeLeftDeltaOne = "PushThreeLeftDeltaOne", 0;
    PushThreePack5LeftDeltaOne = "PushThreePack5LeftDeltaOne", 0;
    PushTwoLeftDeltaN = "PushTwoLeftDeltaN", 0;
    PushTwoPack5LeftDeltaN = "PushTwoPack5LeftDeltaN", 0;
    PushThreeLeftDeltaN = "PushThreeLeftDeltaN", 0;
    PushThreePack5LeftDeltaN = "PushThreePack5LeftDeltaN", 0;
    PushN = "PushN", 0;
    PushNAndNonTopographical = "PushNAndNonTopographical", 310;
    PopOnePlusOne = "PopOnePlusOne", 2;
    PopOnePlusN = "PopOnePlusN", 0;
    PopAllButOnePlusOne = "PopAllButOnePlusOne", 1837;
    PopAllButOnePlusN = "PopAllButOnePlusN", 149;
    PopAllButOnePlusNPack3Bits = "PopAllButOnePlusNPack3Bits", 300;
    PopAllButOnePlusNPack6Bits = "PopAllButOnePlusNPack6Bits", 634;
    PopNPlusOne = "PopNPlusOne", 0;
    PopNPlusN = "PopNPlusN", 0;
    PopNAndNonTopographical = "PopNAndNonTopographical", 1;
    NonTopoComplex = "NonTopoComplex", 76;
    NonTopoPenultimatePlusOne = "NonTopoPenultimatePluseOne", 271;
    NonTopoComplexPack4Bits = "NonTopoComplexPack4Bits", 99;
    FieldPathEncodeFinish = "FieldPathEncodeFinish", 25474;
}

const OPS: usize = FieldOp::ALL.len();
/// Internal nodes of a binary tree with `OPS` leaves.
const INTERNAL: usize = OPS - 1;
/// The node a code starts at: the root is the last internal node made.
const ROOT: usize = INTERNAL - 1;
/// The bits of the table that decides most codes with one look.
const LOOKUP_BITS: u32 = 8;

/// A child in `Tree::children`: an op when negative (`-op - 1`), else an internal node.
type Child = i16;

struct Tree {
    /// Per internal node, its child for bit 0 and for bit 1.
    children: [[Child; 2]; INTERNAL],
    /// For each value of the next 8 bits: the bits a code of at most that length takes in the low
    /// byte and its op above it, or 0 in the low byte and the node the walk goes on from above.
    lookup: [u16; 1 << LOOKUP_BITS],
    /// The longest code, in bits.
    longest: u32,
}

const fn before(weights: &[u32], a: usize, b: usize) -> bool {
    weights[a] < weights[b] || (weights[a] == weights[b] && a > b)
}

const fn build() -> Tree {
    // Node numbers: the ops first, then the internal nodes in the order they are made.
    let mut weight = [0u32; OPS + INTERNAL];
    let mut left = [usize::MAX; OPS + INTERNAL];
    let mut right = [usize::MAX; OPS + INTERNAL];
    let mut waiting = [false; OPS + INTERNAL];
    let mut op = 0;
    while op < OPS {
        weight[op] = if WEIGHTS[op] > 1 { WEIGHTS[op] } else { 1 };
        waiting[op] = true;
        op += 1;
    }
    let mut made = OPS;
    while made < OPS + INTERNAL {
        let mut taken = [usize::MAX; 2];
        let mut round = 0;
        while round < 2 {
            let mut best = usize::MAX;
            let mut node = 0;
            while node < made {
                if waiting[node] && (best == usize::MAX || before(&weight, node, best)) {
                    best = node;
                }
                node += 1;
            }
            waiting[best] = false;
            taken[round] = best;
            round += 1;
        }
        left[made] = taken[0];
        right[made] = taken[1];
        weight[made] = weight[taken[0]] + weight[taken[1]];
        waiting[made] = true;
        made += 1;
    }

    let mut children = [[0 as Child; 2]; INTERNAL];
    let mut node = 0;
    while node < INTERNAL {
        let sides = [left[OPS + node], right[OPS + node]];
        let mut side = 0;
        while side < 2 {
            children[node][side] = if sides[side] < OPS {
                -(sides[side] as Child) - 1
            } else {
                (sides[side] - OPS) as Child
            };
            side += 1;
        }
        node += 1;
    }

    let mut lookup = [0u16; 1 << LOOKUP_BITS];
    let mut longest = 0;
    let mut value = 0;
    while value < lookup.len() {
        let mut at = ROOT;
        let mut bit = 0;
        let mut resolved = false;
        while bit < LOOKUP_BITS {
            let child = children[at][(value >> bit) & 1];
            if child < 0 {
                lookup[value] = (bit + 1) as u16 | (((-child - 1) as u16) << 8);
                resolved = true;
                break;
            }
            at = child as usize;
            bit += 1;
        }
        if !resolved {
            lookup[value] = (at as u16) << 8;
        }
        value += 1;
    }
    // The depth of every leaf, by walking down from the root with a stack of (node, depth).
    let mut stack = [(0usize, 0u32); INTERNAL + 1];
    let mut top = 1;
    stack[0] = (ROOT, 0);
    while top > 0 {
        top -= 1;
        let (at, depth) = stack[top];
        let mut side = 0;
        while side < 2 {
            let child = children[at][side];
            if child < 0 {
                if depth + 1 > longest {
                    longest = depth + 1;
                }
            } else {
                stack[top] = (child as usize, depth + 1);
                top += 1;
            }
            side += 1;
        }
    }
    Tree {
        children,
        lookup,
        longest,
    }
}

const BUILT: Tree = build();
static TREE: Tree = BUILT;

/// The longest code of an op, in bits.
pub const LONGEST_CODE_BITS: u32 = BUILT.longest;

const _: () = assert!(OPS == 40, "the game has 40 field path ops");
const _: () = assert!(
    LONGEST_CODE_BITS < 64,
    "a code is shorter than the bits a u64 holds"
);

impl FieldOp {
    /// The code of the op: its bits in the order the stream holds them (the first bit read
    /// first), and how many there are.
    #[must_use]
    pub fn code(self) -> (u64, u32) {
        // Walk down from the root, remembering the path to each op, until this op is found.
        let mut stack = [(ROOT, 0u64, 0u32); INTERNAL + 1];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let (at, code, length) = stack[top];
            for side in 0..2 {
                let child = TREE.children[at][side];
                let next = code | (side as u64) << length;
                if child < 0 {
                    if (-child - 1) as usize == self as usize {
                        return (next, length + 1);
                    }
                } else {
                    stack[top] = (child as usize, next, length + 1);
                    top += 1;
                }
            }
        }
        unreachable!("every op is a leaf of the tree")
    }

    /// Reads the next op from the stream.
    ///
    /// # Errors
    ///
    /// When the stream ends inside the code.
    pub fn read(reader: &mut BitReader<'_>) -> Result<Self, Fault> {
        let entry = TREE.lookup[reader.peek_bits(LOOKUP_BITS) as usize];
        let (length, value) = (u64::from(entry & 0xff), usize::from(entry >> 8));
        if length != 0 {
            reader.skip_bits("field op", length)?;
            return Ok(Self::ALL[value]);
        }
        reader.skip_bits("field op", u64::from(LOOKUP_BITS))?;
        let mut at = value;
        // The tree is finite and acyclic, so a walk ends within its longest code.
        for _ in 0..TREE.longest {
            let child = TREE.children[at][usize::from(reader.read_bit()?)];
            if child < 0 {
                return Ok(Self::ALL[(-child - 1) as usize]);
            }
            at = child as usize;
        }
        unreachable!("a walk down the tree ends at a leaf within its depth")
    }
}
