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
        bytes.extend(field_f32(tag, tag as f32));
    }
    for tag in [18, 19, 20, 21, 29, 31] {
        bytes.extend(text(tag, "name"));
    }
    for (tag, component) in [(16, 1), (17, 3)] {
        bytes.extend(field_bytes(tag, &field_f32(component, 42.0)));
    }
    bytes.extend(field_varint(900, 123));
    bytes.extend(field_bytes(32, &[0xff, b'l', b'u', b'a']));
    bytes
}

#[test]
fn active_modifier_keeps_every_decoded_field() {
    let bytes = full_entry();
    let entry = ModifierEntry::decode(&bytes).unwrap();
    fields!(
        entry,
        entry_type = ModifierEntryType::ACTIVE,
        parent = 2,
        index = 3,
        serial_num = 4,
        modifier_class = 5,
        ability_level = 6,
        stack_count = 7,
        creation_time = 8.,
        duration = 9.,
        caster = 10,
        ability = 11,
        armor = 12,
        fade_time = 13.,
        subtle = true,
        channel_time = 15.,
        portal_loop_appear = "name",
        portal_loop_disappear = "name",
        hero_loop_appear = "name",
        hero_loop_disappear = "name",
        movement_speed = 22,
        aura = true,
        activity = 24,
        damage = 25,
        range = 26,
        dd_modifier_index = 27,
        dd_ability_id = 28,
        illusion_label = "name",
        active = true,
        player_ids = "name",
        attack_speed = 33,
        aura_owner = 34,
        bonus_all_stats = 35,
        bonus_health = 36,
        bonus_mana = 37,
        custom_entity = 38,
        aura_within_range = true,
        move_slow = 40.,
        has_scepter = true,
        has_shard = true,
        effectiveness = 45.,
    );
    assert_eq!(entry.v_start().unwrap().unwrap().x, Some(42.));
    assert_eq!(entry.v_end().unwrap().unwrap().z, Some(42.));
    assert_eq!(entry.lua_name, [0xff, b'l', b'u', b'a']);
    assert_eq!(entry.lua_name.as_ptr(), bytes[bytes.len() - 4..].as_ptr());
}

#[test]
fn effectiveness_distinguishes_absent_zero_and_last_value() {
    let empty = ModifierEntry::decode(&[]).unwrap();
    assert_eq!(empty.effectiveness, None);
    assert_eq!(empty.lua_name, b"");
    let bytes = message(&[field_f32(45, 1.0), field_fixed32(45, 0)]);
    assert_eq!(
        ModifierEntry::decode(&bytes).unwrap().effectiveness,
        Some(0.)
    );
}

#[test]
fn modifier_errors_name_the_wire_failure() {
    let error = ModifierEntry::decode(&field_varint(45, 1)).unwrap_err();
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

    let bad_vec = field_bytes(16, &[0x0d]);
    let entry = ModifierEntry::decode(&bad_vec).unwrap();
    assert_eq!(entry.v_start().unwrap_err().message, "CMsgVector");
}
