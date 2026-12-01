//! Dota 2 modifier entries and live instances from the `ActiveModifiers` string table.

use crate::entities::Handle;
pub use crate::kinds::modifier_entries::ModifierEntryType;
use crate::message::net::Vector;
use crate::message::{MessageError, StringBytes};
use crate::string_tables::{StringTables, Table};

messages! { DOTA_MODIFIERS in "dota_modifiers.proto";
    /// One write to the `ActiveModifiers` string table.
    ModifierEntry<'a> = "CDOTAModifierBuffTableEntry" {
        optional {
            entry_type: ModifierEntryType = 1,
            parent: u32 = 2,
            index: i32 = 3,
            serial_num: i32 = 4,
            modifier_class: i32 = 5,
            ability_level: i32 = 6,
            stack_count: i32 = 7,
            creation_time: f32 = 8,
            duration: f32 = 9,
            caster: u32 = 10,
            ability: u32 = 11,
            armor: i32 = 12,
            fade_time: f32 = 13,
            subtle: bool = 14,
            channel_time: f32 = 15,
            portal_loop_appear: &'a str = 18,
            portal_loop_disappear: &'a str = 19,
            hero_loop_appear: &'a str = 20,
            hero_loop_disappear: &'a str = 21,
            movement_speed: i32 = 22,
            aura: bool = 23,
            activity: i32 = 24,
            damage: i32 = 25,
            range: i32 = 26,
            dd_modifier_index: i32 = 27,
            dd_ability_id: i32 = 28,
            illusion_label: &'a str = 29,
            active: bool = 30,
            player_ids: &'a str = 31,
            lua_name: &'a [u8] as StringBytes<'a> = 32 => &[],
            attack_speed: i32 = 33,
            aura_owner: u32 = 34,
            bonus_all_stats: i32 = 35,
            bonus_health: i32 = 36,
            bonus_mana: i32 = 37,
            custom_entity: u32 = 38,
            aura_within_range: bool = 39,
            move_slow: f32 = 40,
            has_scepter: bool = 41,
            has_shard: bool = 42,
            effectiveness: f32 = 45,
        }
        repeated {
            custom_int_values: i32 = 43,
            custom_float_values: f32 = 44,
        }
        message { v_start: Vector = 16, v_end: Vector = 17 }
    }
}

/// The identity of a live modifier, including the serial number that distinguishes reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModifierKey {
    /// The full network handle of the parent entity.
    pub parent_handle: u32,
    /// The modifier's index on the parent.
    pub index: i32,
    /// The modifier's serial number.
    pub serial_num: i32,
}

/// A live modifier and its index into `ModifierNames`, when present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModifierInstance {
    /// The identity of the modifier.
    pub key: ModifierKey,
    /// The modifier's class index.
    pub modifier_class: Option<i32>,
}

impl ModifierEntry<'_> {
    /// The identity of this modifier write, if `parent`, `index`, and `serial_num` are all set.
    #[must_use]
    pub fn key(&self) -> Option<ModifierKey> {
        Some(ModifierKey {
            parent_handle: self.parent?,
            index: self.index?,
            serial_num: self.serial_num?,
        })
    }

    /// Resolves `modifier_class` against `"ModifierNames"` in `tables`.
    #[must_use]
    pub fn name<'t>(&self, tables: &'t StringTables) -> Option<&'t [u8]> {
        let index = usize::try_from(self.modifier_class?).ok()?;
        Some(tables.by_name("ModifierNames")?.get(index)?.key)
    }

    /// Resolves `modifier_class` against `"ModifierNames"` in `tables` as UTF-8.
    #[must_use]
    pub fn name_str<'t>(&self, tables: &'t StringTables) -> Option<&'t str> {
        let index = usize::try_from(self.modifier_class?).ok()?;
        tables.modifier_name(index)
    }

    /// The parent entity handle, if present.
    #[must_use]
    pub fn parent_handle(&self) -> Option<Handle> {
        self.parent.map(Handle::from_raw)
    }

    /// The caster entity handle, if present.
    #[must_use]
    pub fn caster_handle(&self) -> Option<Handle> {
        self.caster.map(Handle::from_raw)
    }

    /// The source ability entity handle, if present.
    #[must_use]
    pub fn ability_handle(&self) -> Option<Handle> {
        self.ability.map(Handle::from_raw)
    }
}

impl ModifierInstance {
    /// Resolves the class against the current string tables. A later string-table update may
    /// supply a name that was unavailable when the modifier arrived.
    #[must_use]
    pub fn name(self, tables: &StringTables) -> Option<&[u8]> {
        let index = usize::try_from(self.modifier_class?).ok()?;
        Some(tables.by_name("ModifierNames")?.get(index)?.key)
    }

    /// Resolves the class against `"ModifierNames"` as UTF-8.
    #[must_use]
    pub fn name_str(self, tables: &StringTables) -> Option<&str> {
        let index = usize::try_from(self.modifier_class?).ok()?;
        tables.modifier_name(index)
    }
}

/// An error applying a modifier string-table write.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ActiveModifiersError {
    /// The instance's string-table index is outside the supplied storage.
    #[error("ActiveModifiers slot {index} exceeds capacity {capacity}")]
    Capacity {
        /// The string-table index.
        index: usize,
        /// The number of slots supplied by the caller.
        capacity: usize,
    },
    /// The entry is malformed.
    #[error(transparent)]
    Decode(#[from] MessageError),
}

/// Tracks live modifiers in caller-provided slots indexed by their string-table entry index.
/// Apply each write from the callback of [`StringTables::apply_message`] or
/// [`StringTables::apply_frame`] to observe changes in wire order. Call [`Self::clear`]
/// when the underlying string tables are cleared.
#[derive(Debug)]
pub struct ActiveModifiersTable<'a> {
    slots: &'a mut [Option<ModifierInstance>],
}

impl<'a> ActiveModifiersTable<'a> {
    /// Starts an empty tracker using the supplied storage.
    pub fn new(slots: &'a mut [Option<ModifierInstance>]) -> Self {
        let mut table = Self { slots };
        table.clear();
        table
    }

    /// Discards all tracked instances.
    pub fn clear(&mut self) {
        self.slots.fill(None);
    }

    /// The live modifier at a string-table index.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<ModifierInstance> {
        self.slots.get(index).copied().flatten()
    }

    /// Live modifiers with their string-table indices, in index order.
    pub fn iter(&self) -> impl Iterator<Item = (usize, ModifierInstance)> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| Some((index, (*slot)?)))
    }

    /// Rebuilds live modifier state from the current `"ActiveModifiers"` string table, clearing
    /// any slots no longer present (for example after seeking with
    /// [`StringTables::replace_snapshot`]). Atomic on error: if the table exceeds slot capacity
    /// or any non-empty entry is malformed, existing slots are left unchanged.
    ///
    /// # Errors
    ///
    /// When `"ActiveModifiers"` has more entries than the supplied storage or an entry's payload
    /// is malformed.
    pub fn sync(&mut self, tables: &StringTables) -> Result<(), ActiveModifiersError> {
        let Some(table) = tables.by_name("ActiveModifiers") else {
            self.clear();
            return Ok(());
        };
        let capacity = self.slots.len();
        if table.len() > capacity {
            return Err(ActiveModifiersError::Capacity {
                index: capacity,
                capacity,
            });
        }
        // Validate all non-empty entries before mutating slots so sync is atomic on error without
        // heap allocation.
        for entry in table.entries() {
            if let Some(value) = entry.value.filter(|bytes| !bytes.is_empty()) {
                let _ = ModifierEntry::decode(value)?;
            }
        }
        self.clear();
        for index in 0..table.len() {
            let _ = self.observe(table, index)?;
        }
        Ok(())
    }

    /// Applies a string-table callback and gives the decoded entry when it has a value.
    /// A removal or empty payload clears the slot even if its serial number differs from the last
    /// observed instance. The server can reuse a slot and remove the new modifier between writes,
    /// and [`StringTables::replace_snapshot`] represents absent snapshot data as an empty slice.
    /// Unknown entry types and active writes with incomplete identity leave the slot alone.
    ///
    /// # Errors
    ///
    /// When an `ActiveModifiers` index is out of capacity or its payload is malformed.
    pub fn observe<'table>(
        &mut self,
        table: &'table Table,
        index: usize,
    ) -> Result<Option<ModifierEntry<'table>>, ActiveModifiersError> {
        let Some(write) = table
            .get(index)
            .filter(|_| table.name() == "ActiveModifiers")
        else {
            return Ok(None);
        };
        let capacity = self.slots.len();
        let slot = self
            .slots
            .get_mut(index)
            .ok_or(ActiveModifiersError::Capacity { index, capacity })?;
        let Some(value) = write.value.filter(|bytes| !bytes.is_empty()) else {
            *slot = None;
            return Ok(None);
        };
        let entry = ModifierEntry::decode(value)?;
        match entry.entry_type.unwrap_or(ModifierEntryType::ACTIVE) {
            ModifierEntryType::ACTIVE => {
                if let (Some(parent_handle), Some(index), Some(serial_num)) =
                    (entry.parent, entry.index, entry.serial_num)
                {
                    let key = ModifierKey {
                        parent_handle,
                        index,
                        serial_num,
                    };
                    *slot = Some(ModifierInstance {
                        key,
                        modifier_class: entry.modifier_class,
                    });
                }
            }
            ModifierEntryType::REMOVED => *slot = None,
            _ => {}
        }
        Ok(Some(entry))
    }
}
