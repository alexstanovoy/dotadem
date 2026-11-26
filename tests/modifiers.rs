//! Modifier fields, presence, and bounded errors.

mod common;

use common::*;
use dotadem::modifiers::{ModifierEntry, ModifierEntryType};

fn full_entry() -> Vec<u8> {
    let mut bytes = Vec::new();
    for tag in [
        1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 14, 22, 23, 24, 25, 26, 27, 28, 30, 33, 34, 35, 36, 37,
        38, 39, 41, 42,
    ] {
        bytes.extend(field_varint(tag, u64::from(tag)));
    }
    for tag in [8, 9, 13, 15, 40, 45] {
        bytes.extend(field_fixed32(tag, (tag as f32).to_bits()));
    }
    for tag in [18, 19, 20, 21, 29, 31] {
        bytes.extend(text(tag, "name"));
    }
    for (tag, component) in [(16, 1), (17, 3)] {
        bytes.extend(field_bytes(tag, &field_fixed32(component, 42f32.to_bits())));
    }
    bytes.extend(field_varint(900, 123));
    bytes.extend(field_bytes(32, &[0xff, b'l', b'u', b'a']));
    bytes
}

#[test]
fn active_modifier_keeps_every_decoded_field() {
    let bytes = full_entry();
    let entry = ModifierEntry::decode(&bytes).unwrap();
    assert_eq!(entry.entry_type, Some(ModifierEntryType::ACTIVE));
    assert_eq!(entry.parent, Some(2));
    assert_eq!(entry.index, Some(3));
    assert_eq!(entry.serial_num, Some(4));
    assert_eq!(entry.modifier_class, Some(5));
    assert_eq!(entry.ability_level, Some(6));
    assert_eq!(entry.stack_count, Some(7));
    assert_eq!(entry.creation_time, Some(8.));
    assert_eq!(entry.duration, Some(9.));
    assert_eq!(entry.caster, Some(10));
    assert_eq!(entry.ability, Some(11));
    assert_eq!(entry.armor, Some(12));
    assert_eq!(entry.fade_time, Some(13.));
    assert_eq!(entry.subtle, Some(true));
    assert_eq!(entry.channel_time, Some(15.));
    assert_eq!(entry.v_start().unwrap().unwrap().x, Some(42.));
    assert_eq!(entry.v_end().unwrap().unwrap().z, Some(42.));
    assert_eq!(entry.portal_loop_appear, Some("name"));
    assert_eq!(entry.portal_loop_disappear, Some("name"));
    assert_eq!(entry.hero_loop_appear, Some("name"));
    assert_eq!(entry.hero_loop_disappear, Some("name"));
    assert_eq!(entry.movement_speed, Some(22));
    assert_eq!(entry.aura, Some(true));
    assert_eq!(entry.activity, Some(24));
    assert_eq!(entry.damage, Some(25));
    assert_eq!(entry.range, Some(26));
    assert_eq!(entry.dd_modifier_index, Some(27));
    assert_eq!(entry.dd_ability_id, Some(28));
    assert_eq!(entry.illusion_label, Some("name"));
    assert_eq!(entry.active, Some(true));
    assert_eq!(entry.player_ids, Some("name"));
    assert_eq!(entry.lua_name, [0xff, b'l', b'u', b'a']);
    assert_eq!(entry.lua_name.as_ptr(), bytes[bytes.len() - 4..].as_ptr());
    assert_eq!(entry.attack_speed, Some(33));
    assert_eq!(entry.aura_owner, Some(34));
    assert_eq!(entry.bonus_all_stats, Some(35));
    assert_eq!(entry.bonus_health, Some(36));
    assert_eq!(entry.bonus_mana, Some(37));
    assert_eq!(entry.custom_entity, Some(38));
    assert_eq!(entry.aura_within_range, Some(true));
    assert_eq!(entry.move_slow, Some(40.));
    assert_eq!(entry.has_scepter, Some(true));
    assert_eq!(entry.has_shard, Some(true));
    assert_eq!(entry.effectiveness, Some(45.));
}

#[test]
fn effectiveness_distinguishes_absent_zero_and_last_value() {
    let empty = ModifierEntry::decode(&[]).unwrap();
    assert_eq!(empty.effectiveness, None);
    assert_eq!(empty.lua_name, b"");
    let bytes = message(&[field_fixed32(45, 1f32.to_bits()), field_fixed32(45, 0)]);
    assert_eq!(
        ModifierEntry::decode(&bytes).unwrap().effectiveness,
        Some(0.)
    );
}

#[test]
fn modifier_errors_name_the_wire_failure() {
    let bytes = field_varint(45, 1);
    let error = ModifierEntry::decode(&bytes).unwrap_err();
    assert_eq!(error.message, "CDOTAModifierBuffTableEntry");
    assert!(matches!(
        error.fault,
        dotadem::Fault::ProtobufUnexpectedWireType {
            field: 45,
            found: 0,
            expected: 5
        }
    ));

    let mut bytes = field_fixed32(45, 1);
    bytes.pop();
    assert!(matches!(
        ModifierEntry::decode(&bytes).unwrap_err().fault,
        dotadem::Fault::Truncated {
            what: "fixed32 field",
            ..
        }
    ));

    let bytes = field_bytes(16, &[0x0d]);
    let entry = ModifierEntry::decode(&bytes).unwrap();
    assert_eq!(entry.v_start().unwrap_err().message, "CMsgVector");
}
