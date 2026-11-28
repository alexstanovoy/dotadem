//! Deferred `PacketEntities` scheduling and decoded packet bodies.

use std::borrow::Cow;

use super::{Entities, EntityError, EntityFault, MAX_ENTITIES};
use crate::message::net::PacketEntities;
use crate::string_tables::StringTables;

/// A message held back until the update it is a delta from has been read.
#[derive(Debug)]
pub(super) struct Deferred {
    pub(super) tick: u32,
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
    pub(super) alternate_baselines: Vec<(u32, Option<usize>)>,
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
        // Keep the last assignment per entity index, sorted ascending for O(log N) lookups.
        if alternate_baselines.len() > 1 {
            alternate_baselines.reverse();
            alternate_baselines.sort_by_key(|&(index, _)| index);
            alternate_baselines.dedup_by_key(|(index, _)| *index);
        }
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
                .map_or(Some(0), |value| u32::try_from(value).ok()),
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
    pub(super) fn defer(&mut self, body: Body<'_>) -> Result<(), EntityError> {
        if self.deferred.len() >= self.limits.max_deferred_packets {
            return Err(EntityError::new(EntityFault::TooManyDeferred {
                limit: self.limits.max_deferred_packets,
            }));
        }
        let limit = self.limits.max_deferred_bytes;
        let alt_bytes = body
            .alternate_baselines
            .len()
            .checked_mul(std::mem::size_of::<(u32, Option<usize>)>())
            .ok_or_else(|| EntityError::new(EntityFault::TooManyDeferredBytes { limit }))?;
        let bytes = body
            .entity_data
            .len()
            .checked_add(alt_bytes)
            .ok_or_else(|| EntityError::new(EntityFault::TooManyDeferredBytes { limit }))?;
        let next_bytes = self
            .deferred_bytes
            .checked_add(bytes)
            .filter(|&next| next <= limit)
            .ok_or_else(|| EntityError::new(EntityFault::TooManyDeferredBytes { limit }))?;
        self.deferred.push_back(Deferred {
            tick: self.server_tick,
            body: body.into_owned(),
            bytes,
        });
        self.deferred_bytes = next_bytes;
        Ok(())
    }

    pub(super) fn drain_deferred(&mut self, tables: &StringTables) -> Result<(), EntityError> {
        loop {
            let current = self.entities_tick.unwrap_or(0);
            let Some(position) = self
                .deferred
                .iter()
                .position(|deferred| deferred.body.delta_from.is_none_or(|from| from <= current))
            else {
                return Ok(());
            };
            if let Some(deferred) = self.deferred.remove(position) {
                self.deferred_bytes -= deferred.bytes;
                if let Err(error) = self.process(&deferred.body, tables, deferred.tick, false) {
                    self.deferred_bytes += deferred.bytes;
                    self.deferred.insert(position, deferred);
                    return Err(error);
                }
            }
        }
    }
}
