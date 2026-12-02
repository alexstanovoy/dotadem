//! Deferred `PacketEntities` scheduling and decoded packet bodies.

use std::borrow::Cow;

use super::{Entities, EntityError, EntityFault, MAX_ENTITIES};
use crate::message::net::PacketEntities;
use crate::string_tables::StringTables;

/// A message held back until the update it is a delta from has been read.
#[derive(Debug)]
pub(super) struct Deferred {
    pub(super) tick: u32,
    pub(super) has_server_tick: bool,
    pub(super) body: Body<'static>,
    pub(super) bytes: usize,
}

/// What `apply` reads of a packet entities message.
#[derive(Debug)]
pub(super) struct Body<'a> {
    pub(super) is_delta: bool,
    pub(super) update_baseline: bool,
    pub(super) baseline: usize,
    pub(super) updated_entries: u32,
    pub(super) has_pvs_vis_bits: bool,
    pub(super) entity_data: Cow<'a, [u8]>,
    pub(super) alternate_baselines: Box<[(u32, Option<usize>)]>,
    pub(super) delta_from: Option<u32>,
}

impl<'a> Body<'a> {
    pub(super) fn read(packet: &PacketEntities<'a>) -> Result<Self, EntityError> {
        let negative = |what, value: i32| EntityError::new(EntityFault::Negative { what, value });
        let updated_entries = packet.updated_entries.unwrap_or(0);
        let updated_entries = u32::try_from(updated_entries)
            .map_err(|_| negative("updated_entries", updated_entries))?;
        let baseline = packet.baseline.unwrap_or(0);
        let baseline = usize::try_from(baseline)
            .ok()
            .filter(|&baseline| baseline < 2)
            .ok_or_else(|| EntityError::new(EntityFault::Baseline { baseline }))?;
        let mut alternate_baselines = Vec::new();
        for alternate in packet.alternate_baselines() {
            let alternate = alternate?;
            if alternate_baselines.len() >= MAX_ENTITIES {
                return Err(EntityError::new(EntityFault::TooManyValues {
                    limit: MAX_ENTITIES,
                }));
            }
            let index = alternate.entity_index.unwrap_or(0);
            let index = u32::try_from(index)
                .ok()
                .filter(|&index| (index as usize) < MAX_ENTITIES)
                .ok_or_else(|| {
                    EntityError::new(EntityFault::EntityIndex {
                        index: i64::from(index),
                    })
                })?;
            let entry = usize::try_from(alternate.baseline_index.unwrap_or(0)).ok();
            alternate_baselines.push((index, entry));
        }
        // Keep the last assignment per entity index, sorted and compacted so retained capacity
        // matches the accounted slice length exactly.
        if alternate_baselines.len() > 1 {
            alternate_baselines.reverse();
            alternate_baselines.sort_by_key(|&(index, _)| index);
            alternate_baselines.dedup_by_key(|(index, _)| *index);
        }
        let alternate_baselines = alternate_baselines.into_boxed_slice();
        Ok(Self {
            is_delta: packet.legacy_is_delta.unwrap_or(false),
            update_baseline: packet.update_baseline.unwrap_or(false),
            baseline,
            updated_entries,
            has_pvs_vis_bits: packet.has_pvs_vis_bits_deprecated.unwrap_or(0) != 0,
            entity_data: Cow::Borrowed(packet.entity_data.unwrap_or_default()),
            alternate_baselines,
            delta_from: packet
                .delta_from
                .and_then(|value| u32::try_from(value).ok()),
        })
    }

    pub(super) fn alternate_baseline_for(&self, index: u32) -> Option<Option<usize>> {
        self.alternate_baselines
            .binary_search_by_key(&index, |&(target, _)| target)
            .ok()
            .map(|pos| self.alternate_baselines[pos].1)
    }

    fn into_owned(self) -> Body<'static> {
        Body {
            entity_data: Cow::Owned(self.entity_data.into_owned()),
            is_delta: self.is_delta,
            update_baseline: self.update_baseline,
            baseline: self.baseline,
            updated_entries: self.updated_entries,
            has_pvs_vis_bits: self.has_pvs_vis_bits,
            alternate_baselines: self.alternate_baselines,
            delta_from: self.delta_from,
        }
    }
}

impl Entities {
    pub(super) fn defer(
        &mut self,
        body: Body<'_>,
        tick: u32,
        has_server_tick: bool,
    ) -> Result<(), EntityError> {
        if self.deferred.len() >= self.limits.max_deferred_packets {
            return Err(EntityError::new(EntityFault::TooManyDeferred {
                limit: self.limits.max_deferred_packets,
            }));
        }
        let limit = self.limits.max_deferred_bytes;
        let over_bytes = || EntityError::new(EntityFault::TooManyDeferredBytes { limit });
        let bytes = body
            .alternate_baselines
            .len()
            .checked_mul(std::mem::size_of::<(u32, Option<usize>)>())
            .and_then(|alt| body.entity_data.len().checked_add(alt))
            .ok_or_else(over_bytes)?;
        let next_bytes = self
            .deferred_bytes
            .checked_add(bytes)
            .filter(|&next| next <= limit)
            .ok_or_else(over_bytes)?;
        self.deferred.push_back(Deferred {
            tick,
            has_server_tick,
            body: body.into_owned(),
            bytes,
        });
        self.deferred_bytes = next_bytes;
        Ok(())
    }

    pub(super) fn drain_deferred(
        &mut self,
        tables: &StringTables,
        before_tick: Option<u32>,
        clear_first: bool,
    ) -> Result<bool, EntityError> {
        let mut applied_any = false;
        loop {
            let current = self.entities_tick.unwrap_or(0);
            // Discard stale causal deferred packets whose own tick is already behind `current`.
            // Synthetic tests may defer packets with `tick < delta_from` (arrival tick rather than
            // target tick); those are only stale if they are causal (`tick > delta_from`).
            let mut idx = 0;
            while idx < self.deferred.len() {
                let d = &self.deferred[idx];
                let stale_causal =
                    d.tick < current && d.body.delta_from.is_some_and(|from| d.tick > from);
                if stale_causal {
                    if let Some(dropped) = self.deferred.remove(idx) {
                        self.deferred_bytes -= dropped.bytes;
                    }
                } else {
                    idx += 1;
                }
            }
            // Select the ready deferred packet with the minimum `tick` (FIFO tie-break).
            let mut best: Option<(usize, u32)> = None;
            for (pos, deferred) in self.deferred.iter().enumerate() {
                if deferred.body.delta_from.is_none_or(|from| from <= current)
                    && before_tick.is_none_or(|limit| deferred.tick < limit)
                    && best.is_none_or(|(_, best_tick)| deferred.tick < best_tick)
                {
                    best = Some((pos, deferred.tick));
                }
            }
            let Some((position, _)) = best else {
                return Ok(applied_any);
            };
            if let Some(deferred) = self.deferred.remove(position) {
                self.deferred_bytes -= deferred.bytes;
                let clear_events = clear_first && !applied_any;
                if let Err(error) =
                    self.process(&deferred.body, tables, deferred.tick, clear_events, false)
                {
                    self.deferred_bytes += deferred.bytes;
                    self.deferred.insert(position, deferred);
                    return Err(error);
                }
                applied_any = true;
                if deferred.has_server_tick {
                    self.server_tick = self.server_tick.max(deferred.tick);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::net::PacketEntities;
    use crate::{Classes, Limits, Serializers};

    fn push_varint(out: &mut Vec<u8>, mut value: u64) {
        while value >= 0x80 {
            out.push((value as u8 & 0x7f) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    fn packet_with_alternates(alternates: &[(u64, u64)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (field, val) in [(3u64, 1u64), (6, 10)] {
            push_varint(&mut out, field << 3);
            push_varint(&mut out, val);
        }
        for &(entity, baseline) in alternates {
            let mut sub = Vec::new();
            for (field, val) in [(1u64, entity), (2, baseline)] {
                push_varint(&mut sub, field << 3);
                push_varint(&mut sub, val);
            }
            push_varint(&mut out, 15 << 3 | 2);
            push_varint(&mut out, sub.len() as u64);
            out.extend_from_slice(&sub);
        }
        out
    }

    fn empty_tracker(limits: Limits) -> Entities {
        let serializers = Serializers::from_bytes(&[]).unwrap();
        let classes = Classes::new(
            &serializers,
            &crate::message::demo::ClassInfo::decode(&[]).unwrap(),
            1,
        )
        .unwrap();
        Entities::with_limits(serializers, classes, limits)
    }

    #[test]
    fn deferred_alternate_baselines_compact_retained_capacity_within_budget() {
        let mut entities = empty_tracker(Limits {
            max_deferred_bytes: 64,
            ..Limits::DEFAULT
        });
        // 128 repeated assignments collapse to 1 exact-sized Box slice entry (<= 64 bytes).
        let repeated = packet_with_alternates(&vec![(0, 1); 128]);
        let body = Body::read(&PacketEntities::decode(&repeated).unwrap()).unwrap();
        entities.defer(body, 0, false).unwrap();
        let kept = &entities.deferred[0].body.alternate_baselines;
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0], (0, Some(1)));
        assert_eq!(std::mem::size_of_val(&**kept), entities.deferred_bytes);
        assert!(entities.deferred_bytes <= 64);

        // 5 distinct entries exceed the remaining 64-byte deferred budget and fail.
        let distinct = packet_with_alternates(&[(0, 1), (1, 1), (2, 1), (3, 1), (4, 1)]);
        let body = Body::read(&PacketEntities::decode(&distinct).unwrap()).unwrap();
        let err = entities.defer(body, 0, false).unwrap_err();
        assert!(matches!(
            *err.fault,
            EntityFault::TooManyDeferredBytes { limit: 64 }
        ));
    }

    #[test]
    fn alternate_baselines_validate_index_and_count_before_deduplicating() {
        let max = MAX_ENTITIES as u64;
        let out_of_range = packet_with_alternates(&[(max, 1)]);
        let error = Body::read(&PacketEntities::decode(&out_of_range).unwrap()).unwrap_err();
        assert!(matches!(*error.fault, EntityFault::EntityIndex { index } if index == max as i64));

        let mut entries = vec![(max - 1, 2); MAX_ENTITIES];
        entries.push((0, 1));
        let exact = packet_with_alternates(&entries[..MAX_ENTITIES]);
        let body = Body::read(&PacketEntities::decode(&exact).unwrap()).unwrap();
        assert_eq!(
            body.alternate_baseline_for(MAX_ENTITIES as u32 - 1),
            Some(Some(2))
        );

        let over = packet_with_alternates(&entries);
        let error = Body::read(&PacketEntities::decode(&over).unwrap()).unwrap_err();
        assert!(matches!(
            *error.fault,
            EntityFault::TooManyValues {
                limit: MAX_ENTITIES
            }
        ));
    }

    #[test]
    fn stale_delta_refunds_capacity_and_current_tick_delta_stays_ready() {
        let mut entities = empty_tracker(Limits {
            max_deferred_packets: 1,
            max_deferred_bytes: 4,
            ..Limits::DEFAULT
        });
        let bytes = [0x18, 1, 0x30, 2, 0x3a, 4, 0, 0, 0, 0];
        let packet = PacketEntities::decode(&bytes).unwrap();
        let tables = StringTables::default();
        entities
            .defer(Body::read(&packet).unwrap(), 3, false)
            .unwrap();
        assert!(matches!(
            *entities
                .defer(Body::read(&packet).unwrap(), 4, false)
                .unwrap_err()
                .fault,
            EntityFault::TooManyDeferred { limit: 1 }
        ));
        entities.entities_tick = Some(4);
        assert!(!entities.drain_deferred(&tables, None, false).unwrap());
        assert_eq!(entities.deferred_bytes, 0);

        entities
            .defer(Body::read(&packet).unwrap(), 4, true)
            .unwrap();
        assert!(!entities.drain_deferred(&tables, Some(4), true).unwrap());
        assert_eq!(entities.deferred_bytes, 4);
        assert!(entities.drain_deferred(&tables, Some(5), true).unwrap());
        assert_eq!(entities.deferred_bytes, 0);
        assert_eq!(entities.server_tick, 4);
    }

    #[test]
    fn failed_deferred_packet_reinstates_its_byte_reservation() {
        let mut entities = empty_tracker(Limits {
            max_deferred_bytes: 4,
            ..Limits::DEFAULT
        });
        // A four-byte stream starts with an update of an entity that does not exist.
        let bytes = [0x10, 1, 0x18, 1, 0x30, 1, 0x3a, 4, 0, 0, 0, 0];
        let packet = PacketEntities::decode(&bytes).unwrap();
        entities
            .defer(Body::read(&packet).unwrap(), 2, true)
            .unwrap();
        entities.entities_tick = Some(1);
        let error = entities
            .drain_deferred(&StringTables::default(), None, true)
            .unwrap_err();
        assert!(matches!(*error.fault, EntityFault::MissingEntity));
        assert_eq!(entities.deferred_bytes, 4);
        assert_eq!(entities.server_tick(), 0);
        assert_eq!(entities.deferred.front().unwrap().tick, 2);
    }
}
