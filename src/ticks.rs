//! Ticks as a sequential reader numbers them, and where each one ends.
//!
//! A demo stores a tick with most frames, but the numbers are not a gapless count: a frame may
//! repeat the tick before, skip ahead, or store none. A reader that wants to look at the state of
//! the match "at the end of a tick" needs a counting that does not depend on those gaps. The
//! counting here: the file header is tick -1, the frames up to and including the sync tick are
//! tick 0, and after that a frame storing a higher tick advances the clock up to
//! [`Limits::max_tick_jump`]. The ticks in between that no frame is in are *synthetic*: they
//! exist, and end, with the state of the tick before. Frames without a stored tick stay on the
//! current tick; regressed stored ticks and jumps above the limit return a [`TickError`] without
//! advancing the clock.
//!
//! [`TickClock::frame`] numbers a frame and says which ticks end before it is read;
//! [`TickClock::finish`] says which tick ends with the last frame.

use std::ops::Range;

use crate::{FrameKind, Limits};

/// Why a frame's tick could not be accepted by [`TickClock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TickError {
    /// A frame stored a tick earlier than the clock's current tick.
    #[error("frame tick {stored} regressed before current tick {current}")]
    Regression {
        /// The clock's current tick.
        current: i64,
        /// The regressed stored tick.
        stored: i64,
    },
    /// A frame jumped forward by more ticks than the configured limit allows.
    #[error(
        "frame tick jumped from {from} to {to} ({delta} ticks), above the {limit} limit",
        delta = to - from
    )]
    JumpTooLarge {
        /// The clock's current tick.
        from: i64,
        /// The stored tick.
        to: i64,
        /// The configured maximum single jump.
        limit: u32,
    },
}

/// A tick that ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickEnd {
    /// The tick.
    pub tick: i64,
    /// Whether no frame is in it.
    pub synthetic: bool,
}

/// The ticks that end before a frame is read, in ascending order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickEnds {
    ticks: Range<i64>,
    /// The first tick has frames; the others are synthetic.
    first_has_frames: bool,
}

impl TickEnds {
    const NONE: Self = Self {
        ticks: 0..0,
        first_has_frames: false,
    };

    /// The half-open range of ended ticks, so callers can inspect gaps without enumerating them.
    #[must_use]
    pub fn range(&self) -> Range<i64> {
        self.ticks.clone()
    }

    /// Whether no ticks ended before this frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ticks.is_empty()
    }
}

impl Iterator for TickEnds {
    type Item = TickEnd;

    fn next(&mut self) -> Option<TickEnd> {
        let tick = self.ticks.next()?;
        let synthetic = !std::mem::take(&mut self.first_has_frames);
        Some(TickEnd { tick, synthetic })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.ticks.size_hint()
    }
}

impl ExactSizeIterator for TickEnds {}
impl std::iter::FusedIterator for TickEnds {}

/// A frame's place in the counting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameTick {
    /// The frame's tick.
    pub tick: i64,
    /// The ticks that end before the frame is read: the ticks before it, if it starts a new one.
    pub ended: TickEnds,
}

/// Numbers the frames of a file in order.
#[derive(Clone, Debug)]
pub struct TickClock {
    tick: i64,
    sync_seen: bool,
    header_done: bool,
    max_jump: u32,
}

impl Default for TickClock {
    fn default() -> Self {
        Self::new()
    }
}

impl TickClock {
    /// A clock before the first frame, which is the file header, under [`Limits::DEFAULT`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(Limits::DEFAULT)
    }

    /// A clock before the first frame, bounding single-step jumps by `limits.max_tick_jump`.
    #[must_use]
    pub fn with_limits(limits: Limits) -> Self {
        Self {
            tick: -1,
            sync_seen: false,
            header_done: false,
            max_jump: limits.max_tick_jump,
        }
    }

    /// The tick of the next frame, of `kind`, that the file stores `stored` for (`None` for no
    /// tick), and the ticks that end before it.
    ///
    /// # Errors
    ///
    /// Returns [`TickError::Regression`] when a frame after `SyncTick` stores a tick lower than
    /// the current tick, or [`TickError::JumpTooLarge`] when a forward jump exceeds
    /// [`Limits::max_tick_jump`]. On error, the clock is unchanged.
    pub fn frame(&mut self, kind: FrameKind, stored: Option<u32>) -> Result<FrameTick, TickError> {
        if !self.header_done {
            self.header_done = true;
            return Ok(FrameTick {
                tick: -1,
                ended: TickEnds::NONE,
            });
        }
        let before = self.tick;
        if !self.sync_seen {
            self.tick = self.tick.max(0);
            self.sync_seen = kind == FrameKind::SyncTick;
        } else if let Some(raw) = stored {
            // A stored tick is a signed 32-bit number.
            let stored = i64::from(raw as i32);
            if stored < self.tick {
                return Err(TickError::Regression {
                    current: self.tick,
                    stored,
                });
            }
            if stored - self.tick > i64::from(self.max_jump) {
                return Err(TickError::JumpTooLarge {
                    from: self.tick,
                    to: stored,
                    limit: self.max_jump,
                });
            }
            self.tick = stored;
        }
        let ended = if before >= 0 && self.tick > before {
            TickEnds {
                ticks: before..self.tick,
                first_has_frames: true,
            }
        } else {
            TickEnds::NONE
        };
        Ok(FrameTick {
            tick: self.tick,
            ended,
        })
    }

    /// The tick that ends with the last frame, if the file had any past the header.
    #[must_use]
    pub fn finish(&self) -> Option<TickEnd> {
        (self.tick >= 0).then_some(TickEnd {
            tick: self.tick,
            synthetic: false,
        })
    }
}
