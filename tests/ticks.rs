//! The numbering of ticks of a sequential reader and the ticks that end before each frame.

use dotadem::{FrameKind, TickClock, TickEnd};

fn ended(clock: &mut TickClock, kind: FrameKind, stored: Option<u32>) -> (i64, Vec<(i64, bool)>) {
    let step = clock.frame(kind, stored);
    (
        step.tick,
        step.ended
            .map(|TickEnd { tick, synthetic }| (tick, synthetic))
            .collect(),
    )
}

#[test]
fn the_header_is_tick_minus_one_and_the_frames_up_to_the_sync_tick_are_tick_zero() {
    let mut clock = TickClock::new();
    assert_eq!(ended(&mut clock, FrameKind::FileHeader, None), (-1, vec![]));
    assert_eq!(
        ended(&mut clock, FrameKind::ClassInfo, Some(0)),
        (0, vec![])
    );
    assert_eq!(ended(&mut clock, FrameKind::SyncTick, Some(0)), (0, vec![]));
}

#[test]
fn a_frame_with_another_tick_starts_a_new_one_and_ends_the_one_before() {
    let mut clock = TickClock::new();
    ended(&mut clock, FrameKind::FileHeader, None);
    ended(&mut clock, FrameKind::SyncTick, Some(0));
    assert_eq!(ended(&mut clock, FrameKind::Packet, Some(0)), (0, vec![]));
    assert_eq!(
        ended(&mut clock, FrameKind::Packet, Some(1)),
        (1, vec![(0, false)])
    );
    assert_eq!(ended(&mut clock, FrameKind::Packet, Some(1)), (1, vec![]));
}

#[test]
fn ticks_without_a_frame_are_synthetic_and_end_too() {
    let mut clock = TickClock::new();
    ended(&mut clock, FrameKind::FileHeader, None);
    ended(&mut clock, FrameKind::SyncTick, Some(0));
    ended(&mut clock, FrameKind::Packet, Some(2));
    assert_eq!(
        ended(&mut clock, FrameKind::Packet, Some(5)),
        (5, vec![(2, false), (3, true), (4, true)])
    );
}

#[test]
fn a_frame_that_stores_no_tick_or_an_old_one_starts_the_next_tick() {
    let mut clock = TickClock::new();
    ended(&mut clock, FrameKind::FileHeader, None);
    ended(&mut clock, FrameKind::SyncTick, Some(0));
    ended(&mut clock, FrameKind::Packet, Some(4));
    assert_eq!(
        ended(&mut clock, FrameKind::Packet, None),
        (5, vec![(4, false)])
    );
    assert_eq!(
        ended(&mut clock, FrameKind::Packet, Some(3)),
        (6, vec![(5, false)])
    );
}

#[test]
fn the_last_tick_ends_with_the_last_frame() {
    let mut clock = TickClock::new();
    assert_eq!(clock.finish(), None);
    ended(&mut clock, FrameKind::FileHeader, None);
    assert_eq!(clock.finish(), None);
    ended(&mut clock, FrameKind::SyncTick, Some(0));
    ended(&mut clock, FrameKind::Packet, Some(3));
    assert_eq!(
        clock.finish(),
        Some(TickEnd {
            tick: 3,
            synthetic: false
        })
    );
}
