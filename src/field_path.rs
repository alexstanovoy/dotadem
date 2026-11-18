//! Field paths: the address of a value inside an entity.
//!
//! A path is a list of indices, one per level of the entity's field tree: the index of a field in
//! its serializer, of an element in an array or vector, or of a field of the serializer a pointer
//! points to. A path is at most [`MAX_DEPTH`] levels deep and each level has a greatest index,
//! [`MAX_INDEX`].
//!
//! An entity update does not store paths but the ops that move a running path from the previous
//! one to the next (see [`FieldOp`]); [`read_field_paths`] runs them until the finish op. The
//! path starts as a single component, -1, so that the first "plus one" selects field 0.

use crate::bits::BitReader;
use crate::error::Fault;
use crate::field_ops::FieldOp;

/// The deepest a path goes.
pub const MAX_DEPTH: usize = 7;
/// The greatest index at each depth. The game packs a path in 64 bits, with just so many bits for
/// each level; the first level loses one value to the starting -1.
pub const MAX_INDEX: [u16; MAX_DEPTH] = [2046, 4095, 2047, 255, 127, 15, 15];
/// Most paths one update lists.
pub const MAX_PATHS: usize = 0x3FFF;

/// How many bits the length of the counts in a path op take, by the number of leading zero
/// flags: 2, 4, 10, 17, or 31.
const COUNT_BITS: [u32; 5] = [2, 4, 10, 17, 31];

/// A path: 1 to [`MAX_DEPTH`] indices. Paths are ordered like the lists of their indices, so
/// that a path comes before the paths below it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldPath {
    components: [u16; MAX_DEPTH],
    length: u8,
}

impl FieldPath {
    /// The path of `components`.
    ///
    /// # Errors
    ///
    /// When there are none or more than [`MAX_DEPTH`], or one is above [`MAX_INDEX`] for its depth.
    pub fn new(components: &[u16]) -> Result<Self, Fault> {
        if components.is_empty() {
            return Err(Fault::FieldPathPop { count: 0, depth: 0 });
        }
        if components.len() > MAX_DEPTH {
            return Err(Fault::FieldPathDepth { limit: MAX_DEPTH });
        }
        let mut path = Self {
            components: [0; MAX_DEPTH],
            length: components.len() as u8,
        };
        for (depth, &component) in components.iter().enumerate() {
            if component > MAX_INDEX[depth] {
                return Err(Fault::FieldPathComponent {
                    depth,
                    value: i64::from(component),
                    max: MAX_INDEX[depth],
                });
            }
            path.components[depth] = component;
        }
        Ok(path)
    }

    /// The indices, from the entity's own fields down.
    #[must_use]
    pub fn components(&self) -> &[u16] {
        &self.components[..usize::from(self.length)]
    }

    /// How many indices the path has.
    #[must_use]
    pub fn depth(&self) -> usize {
        usize::from(self.length)
    }

    /// The path without its last index, or `None` for a path of one.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let length = self.length.checked_sub(1).filter(|&length| length > 0)?;
        let mut parent = *self;
        parent.length = length;
        parent.components[usize::from(length)] = 0;
        Some(parent)
    }
}

impl PartialOrd for FieldPath {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FieldPath {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.components().cmp(other.components())
    }
}

impl std::fmt::Display for FieldPath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (depth, component) in self.components().iter().enumerate() {
            if depth > 0 {
                formatter.write_str("/")?;
            }
            write!(formatter, "{component}")?;
        }
        Ok(())
    }
}

impl std::fmt::Debug for FieldPath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "FieldPath({self})")
    }
}

/// The path being moved by ops: components may be -1 at the start only until the first op.
#[derive(Clone, Copy)]
struct Running {
    components: [i64; MAX_DEPTH],
    /// The depth of the last component (the path has `last + 1` components).
    last: usize,
}

impl Running {
    fn new() -> Self {
        let mut components = [0; MAX_DEPTH];
        components[0] = -1;
        Self {
            components,
            last: 0,
        }
    }

    fn set(&mut self, depth: usize, value: i64) -> Result<(), Fault> {
        if !(0..=i64::from(MAX_INDEX[depth])).contains(&value) {
            return Err(Fault::FieldPathComponent {
                depth,
                value,
                max: MAX_INDEX[depth],
            });
        }
        self.components[depth] = value;
        Ok(())
    }

    fn add_at(&mut self, depth: usize, delta: i64) -> Result<(), Fault> {
        self.set(depth, self.components[depth] + delta)
    }

    /// Adds to the last component.
    fn add(&mut self, delta: u32) -> Result<(), Fault> {
        self.add_at(self.last, i64::from(delta))
    }

    fn down(&mut self) -> Result<(), Fault> {
        if self.last + 1 >= MAX_DEPTH {
            return Err(Fault::FieldPathDepth { limit: MAX_DEPTH });
        }
        self.last += 1;
        self.components[self.last] = 0;
        Ok(())
    }

    fn up(&mut self, count: u32) -> Result<(), Fault> {
        let count = count as usize;
        if count > self.last {
            return Err(Fault::FieldPathPop {
                count,
                depth: self.last,
            });
        }
        self.last -= count;
        Ok(())
    }

    fn snapshot(&self) -> Result<FieldPath, Fault> {
        // The components are in range except the starting -1 of a path nothing has moved yet.
        let mut components = [0u16; MAX_DEPTH];
        for depth in 0..=self.last {
            components[depth] =
                u16::try_from(self.components[depth]).map_err(|_| Fault::FieldPathComponent {
                    depth,
                    value: self.components[depth],
                    max: MAX_INDEX[depth],
                })?;
        }
        Ok(FieldPath {
            components,
            length: self.last as u8 + 1,
        })
    }
}

/// A count of the compact kind paths use: leading zero flags choose how many bits follow.
fn read_count(reader: &mut BitReader<'_>) -> Result<u32, Fault> {
    let mut flags = 0;
    while flags < 4 && !reader.read_bit()? {
        flags += 1;
    }
    reader.read_bits(COUNT_BITS[flags])
}

/// Flags choose which of the path's components change; each that does moves by a signed varint.
fn read_changes(
    reader: &mut BitReader<'_>,
    path: &mut Running,
    mut delta: impl FnMut(&mut BitReader<'_>) -> Result<i64, Fault>,
) -> Result<(), Fault> {
    for depth in 0..=path.last {
        if reader.read_bit()? {
            let change = delta(reader)?;
            path.add_at(depth, change)?;
        }
    }
    Ok(())
}

fn read_five_bits(reader: &mut BitReader<'_>) -> Result<u32, Fault> {
    reader.read_bits(5)
}

fn read_signed(reader: &mut BitReader<'_>) -> Result<i64, Fault> {
    let value = reader.read_varint32()?;
    Ok(i64::from((value >> 1) as i32 ^ -((value & 1) as i32)))
}

/// Pushes `count` levels, each with an index read by `index`.
fn push_levels(
    reader: &mut BitReader<'_>,
    path: &mut Running,
    count: u32,
    mut index: impl FnMut(&mut BitReader<'_>) -> Result<u32, Fault>,
) -> Result<(), Fault> {
    for _ in 0..count {
        path.down()?;
        let value = index(reader)?;
        path.add(value)?;
    }
    Ok(())
}

impl FieldOp {
    /// Moves `path` by the op, reading the op's operands from `reader`.
    fn run(self, reader: &mut BitReader<'_>, path: &mut Running) -> Result<(), Fault> {
        use FieldOp::*;
        let count = read_count;
        match self {
            PlusOne => path.add(1),
            PlusTwo => path.add(2),
            PlusThree => path.add(3),
            PlusFour => path.add(4),
            PlusN => path.add(count(reader)? + 5),
            PushOneLeftDeltaZeroRightZero => path.down(),
            PushOneLeftDeltaZeroRightNonZero => {
                path.down()?;
                path.add(count(reader)?)
            }
            PushOneLeftDeltaOneRightZero => {
                path.add(1)?;
                path.down()
            }
            PushOneLeftDeltaOneRightNonZero => {
                path.add(1)?;
                path.down()?;
                path.add(count(reader)?)
            }
            PushOneLeftDeltaNRightZero => {
                path.add(count(reader)?)?;
                path.down()
            }
            PushOneLeftDeltaNRightNonZero => {
                path.add(count(reader)? + 2)?;
                path.down()?;
                path.add(count(reader)? + 1)
            }
            PushOneLeftDeltaNRightNonZeroPack6Bits => {
                path.add(reader.read_bits(3)? + 2)?;
                path.down()?;
                path.add(reader.read_bits(3)? + 1)
            }
            PushOneLeftDeltaNRightNonZeroPack8Bits => {
                path.add(reader.read_bits(4)? + 2)?;
                path.down()?;
                path.add(reader.read_bits(4)? + 1)
            }
            PushTwoLeftDeltaZero => push_levels(reader, path, 2, read_count),
            PushTwoPack5LeftDeltaZero => push_levels(reader, path, 2, read_five_bits),
            PushThreeLeftDeltaZero => push_levels(reader, path, 3, read_count),
            PushThreePack5LeftDeltaZero => push_levels(reader, path, 3, read_five_bits),
            PushTwoLeftDeltaOne => {
                path.add(1)?;
                push_levels(reader, path, 2, read_count)
            }
            PushTwoPack5LeftDeltaOne => {
                path.add(1)?;
                push_levels(reader, path, 2, read_five_bits)
            }
            PushThreeLeftDeltaOne => {
                path.add(1)?;
                push_levels(reader, path, 3, read_count)
            }
            PushThreePack5LeftDeltaOne => {
                path.add(1)?;
                push_levels(reader, path, 3, read_five_bits)
            }
            PushTwoLeftDeltaN => {
                path.add(reader.read_ubitvar()?.saturating_add(2))?;
                push_levels(reader, path, 2, read_count)
            }
            PushTwoPack5LeftDeltaN => {
                path.add(reader.read_ubitvar()?.saturating_add(2))?;
                push_levels(reader, path, 2, read_five_bits)
            }
            PushThreeLeftDeltaN => {
                path.add(reader.read_ubitvar()?.saturating_add(2))?;
                push_levels(reader, path, 3, read_count)
            }
            PushThreePack5LeftDeltaN => {
                path.add(reader.read_ubitvar()?.saturating_add(2))?;
                push_levels(reader, path, 3, read_five_bits)
            }
            PushN => {
                let levels = reader.read_ubitvar()?;
                path.add(reader.read_ubitvar()?)?;
                push_levels(reader, path, levels, read_count)
            }
            PushNAndNonTopographical => {
                read_changes(reader, path, |reader| Ok(read_signed(reader)? + 1))?;
                let levels = reader.read_ubitvar()?;
                push_levels(reader, path, levels, read_count)
            }
            PopOnePlusOne => {
                path.up(1)?;
                path.add(1)
            }
            PopOnePlusN => {
                path.up(1)?;
                path.add(count(reader)? + 1)
            }
            PopAllButOnePlusOne => {
                path.up(path.last as u32)?;
                path.add(1)
            }
            PopAllButOnePlusN => {
                path.up(path.last as u32)?;
                path.add(count(reader)? + 1)
            }
            PopAllButOnePlusNPack3Bits => {
                path.up(path.last as u32)?;
                path.add(reader.read_bits(3)? + 1)
            }
            PopAllButOnePlusNPack6Bits => {
                path.up(path.last as u32)?;
                path.add(reader.read_bits(6)? + 1)
            }
            PopNPlusOne => {
                path.up(count(reader)?)?;
                path.add(1)
            }
            PopNPlusN => {
                path.up(count(reader)?)?;
                path.add_at(path.last, read_signed(reader)?)
            }
            PopNAndNonTopographical => {
                path.up(count(reader)?)?;
                read_changes(reader, path, read_signed)
            }
            NonTopoComplex => read_changes(reader, path, read_signed),
            NonTopoPenultimatePlusOne => {
                let penultimate = path.last.checked_sub(1).ok_or(Fault::FieldPathNoParent)?;
                path.add_at(penultimate, 1)
            }
            NonTopoComplexPack4Bits => read_changes(reader, path, |reader| {
                Ok(i64::from(reader.read_bits(4)?) - 7)
            }),
            FieldPathEncodeFinish => Ok(()),
        }
    }
}

/// Reads the ops of one entity update up to the finish op, appending the path each op arrives
/// at to `paths`.
///
/// # Errors
///
/// When the stream ends, an op takes a path out of its range, or the update lists more than
/// [`MAX_PATHS`] paths.
pub fn read_field_paths(
    reader: &mut BitReader<'_>,
    paths: &mut Vec<FieldPath>,
) -> Result<(), Fault> {
    let first = paths.len();
    let mut running = Running::new();
    loop {
        let op = FieldOp::read(reader)?;
        if op == FieldOp::FieldPathEncodeFinish {
            return Ok(());
        }
        op.run(reader, &mut running)?;
        if paths.len() - first >= MAX_PATHS {
            return Err(Fault::TooManyFieldPaths { limit: MAX_PATHS });
        }
        paths.push(running.snapshot()?);
    }
}
