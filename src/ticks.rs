//! Ticks as a sequential reader numbers them, and where each one ends.
//!
//! A demo stores a tick with most frames, but the numbers are not a gapless count: a frame may
//! repeat the tick before, skip ahead, or store none. A reader that wants to look at the state of
//! the match "at the end of a tick" needs a counting that does not depend on those gaps. The
//! counting here: the file header is tick -1, the frames up to and including the sync tick are
//! tick 0, and after that a frame that stores another tick than the one before starts a new
//! tick, which is the stored one or the previous tick plus one, whichever is higher. The ticks
//! in between that no frame is in are *synthetic*: they exist, and end, with the state of the
//! tick before.
//!
//! [`TickClock::frame`] numbers a frame and says which ticks end before it is read;
//! [`TickClock::finish`] says which tick ends with the last frame.

use std::ops::Range;

use crate::FrameKind;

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
}

impl Default for TickClock {
    fn default() -> Self {
        Self::new()
    }
}

impl TickClock {
    /// A clock before the first frame, which is the file header.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tick: -1,
            sync_seen: false,
            header_done: false,
        }
    }

    /// The tick of the next frame, of `kind`, that the file stores `stored` for (`None` for no
    /// tick), and the ticks that end before it.
    pub fn frame(&mut self, kind: FrameKind, stored: Option<u32>) -> FrameTick {
        if !self.header_done {
            self.header_done = true;
            return FrameTick {
                tick: -1,
                ended: TickEnds::NONE,
            };
        }
        // A stored tick is a signed 32-bit number whose "none" is -1.
        let stored = stored.map_or(-1, |tick| i64::from(tick as i32));
        let before = self.tick;
        if !self.sync_seen {
            self.tick = self.tick.max(0);
            self.sync_seen = kind == FrameKind::SyncTick;
        } else if stored != self.tick {
            self.tick = (self.tick + 1).max(stored);
        }
        let ended = if before >= 0 && self.tick > before {
            TickEnds {
                ticks: before..self.tick,
                first_has_frames: true,
            }
        } else {
            TickEnds::NONE
        };
        FrameTick {
            tick: self.tick,
            ended,
        }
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
