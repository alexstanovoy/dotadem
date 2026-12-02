//! The numbering of ticks of a sequential reader and the ticks that end before each frame.

use dotadem::{FrameKind, Limits, TickClock, TickEnd, TickError};

fn ended(clock: &mut TickClock, kind: FrameKind, stored: Option<u32>) -> (i64, Vec<(i64, bool)>) {
    let step = clock.frame(kind, stored).unwrap();
    (
        step.tick,
        step.ended
            .map(|TickEnd { tick, synthetic }| (tick, synthetic))
            .collect(),
    )
}

fn synced_clock(limits: Option<Limits>) -> TickClock {
    let mut clock = limits.map_or_else(TickClock::new, TickClock::with_limits);
    ended(&mut clock, FrameKind::FileHeader, None);
    ended(&mut clock, FrameKind::SyncTick, Some(0));
    clock
}

#[test]
fn header_is_minus_one_and_frames_through_sync_tick_are_zero() {
    let mut clock = TickClock::new();
    assert_eq!(clock.finish(), None);
    assert_eq!(ended(&mut clock, FrameKind::FileHeader, None), (-1, vec![]));
    assert_eq!(clock.finish(), None);
    assert_eq!(
        ended(&mut clock, FrameKind::ClassInfo, Some(0)),
        (0, vec![])
    );
    assert_eq!(ended(&mut clock, FrameKind::SyncTick, Some(0)), (0, vec![]));
    assert_eq!(ended(&mut clock, FrameKind::Packet, Some(0)), (0, vec![]));
    assert_eq!(
        ended(&mut clock, FrameKind::Packet, Some(1)),
        (1, vec![(0, false)])
    );
    assert_eq!(ended(&mut clock, FrameKind::Packet, Some(1)), (1, vec![]));
    ended(&mut clock, FrameKind::Packet, Some(3));
    assert_eq!(
        clock.finish(),
        Some(TickEnd {
            tick: 3,
            synthetic: false
        })
    );
}

#[test]
fn ticks_without_a_frame_are_synthetic_and_end_too() {
    let mut clock = synced_clock(None);
    ended(&mut clock, FrameKind::Packet, Some(2));
    let step = clock.frame(FrameKind::Packet, Some(5)).unwrap();
    assert_eq!(step.ended.range(), 2..5);
    assert_eq!(step.ended.len(), 3);
    assert_eq!(
        step.ended
            .map(|TickEnd { tick, synthetic }| (tick, synthetic))
            .collect::<Vec<_>>(),
        vec![(2, false), (3, true), (4, true)]
    );
}

#[test]
fn missing_tick_holds_clock_and_regressed_tick_errors_without_advancing() {
    let mut clock = synced_clock(None);
    ended(&mut clock, FrameKind::Packet, Some(4));
    assert_eq!(ended(&mut clock, FrameKind::Packet, None), (4, vec![]));
    assert_eq!(ended(&mut clock, FrameKind::Stop, None), (4, vec![]));

    let err = clock.frame(FrameKind::Packet, Some(3)).unwrap_err();
    assert_eq!(
        err,
        TickError::Regression {
            current: 4,
            stored: 3
        }
    );
    assert_eq!(
        err.to_string(),
        "frame tick 3 regressed before current tick 4"
    );

    assert_eq!(
        clock
            .frame(FrameKind::Packet, Some(u32::MAX - 1))
            .unwrap_err(),
        TickError::Regression {
            current: 4,
            stored: -2
        }
    );
    // Clock remained at tick 4 after both errors.
    assert_eq!(
        ended(&mut clock, FrameKind::Packet, Some(6)),
        (6, vec![(4, false), (5, true)])
    );
}

#[test]
fn forward_jump_above_limit_errors_without_fabricating_synthetic_ticks() {
    let mut default_clock = synced_clock(None);
    assert_eq!(
        default_clock
            .frame(FrameKind::Packet, Some(i32::MAX as u32))
            .unwrap_err(),
        TickError::JumpTooLarge {
            from: 0,
            to: i64::from(i32::MAX),
            limit: Limits::DEFAULT.max_tick_jump,
        }
    );
    assert_eq!(
        ended(&mut default_clock, FrameKind::Packet, Some(2)),
        (2, vec![(0, false), (1, true)])
    );

    let mut bounded = synced_clock(Some(Limits {
        max_tick_jump: 10,
        ..Limits::DEFAULT
    }));
    assert_eq!(bounded.frame(FrameKind::Packet, Some(10)).unwrap().tick, 10);
    let err = bounded.frame(FrameKind::Packet, Some(21)).unwrap_err();
    assert_eq!(
        err.to_string(),
        "frame tick jumped from 10 to 21 (11 ticks), above the 10 limit"
    );
    assert_eq!(bounded.frame(FrameKind::Packet, Some(20)).unwrap().tick, 20);
}

#[test]
fn default_clock_and_empty_end_ranges_follow_header_and_sync_boundaries() {
    let mut clock = TickClock::default();
    let header = clock.frame(FrameKind::FileHeader, Some(900)).unwrap();
    assert_eq!(header.tick, -1);
    assert!(header.ended.is_empty());

    let presync = clock.frame(FrameKind::Packet, Some(800)).unwrap();
    assert_eq!(presync.tick, 0);
    assert!(presync.ended.is_empty());
    assert_eq!(
        clock.finish(),
        Some(TickEnd {
            tick: 0,
            synthetic: false
        })
    );

    let sync = clock.frame(FrameKind::SyncTick, Some(700)).unwrap();
    assert_eq!(sync.tick, 0);
    assert!(sync.ended.is_empty());
    let mut after = clock.frame(FrameKind::Packet, Some(2)).unwrap().ended;
    assert!(!after.is_empty());
    assert_eq!(
        after.next(),
        Some(TickEnd {
            tick: 0,
            synthetic: false
        })
    );
    assert_eq!(after.range(), 1..2);
    assert_eq!(
        after.next(),
        Some(TickEnd {
            tick: 1,
            synthetic: true
        })
    );
    assert!(after.is_empty());
    let repeated = clock.frame(FrameKind::Packet, Some(2)).unwrap();
    assert_eq!(repeated.ended.range(), 0..0);
}
