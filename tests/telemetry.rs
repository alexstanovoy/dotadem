//! Field-presence and wire-error checks for Dota user messages.

mod common;

use common::*;
use dotadem::Message;
use dotadem::kinds::{base_user_messages as base, dota_user_messages as dota, unit_orders};
use dotadem::message::demo::FileHeader;
use dotadem::message::dota::{
    AbilityPingType, ChatEventType, LinearProjectile, OverheadAlert, PingSource,
    TrackingProjectile, UnitAnimation, UnitOrder,
};
use dotadem::message::particles::{ParticleManager, ParticleMessageType};

fn float(tag: u32) -> Vec<u8> {
    field_fixed32(tag, 1.25f32.to_bits())
}

fn fixed64(tag: u32, value: u64) -> Vec<u8> {
    let mut bytes = varint(u64::from(tag) << 3 | 1);
    bytes.extend(value.to_le_bytes());
    bytes
}

fn vector(tag: u32) -> Vec<u8> {
    field_bytes(tag, &float(1))
}

fn varints(fields: &[(u32, u64)]) -> Vec<Vec<u8>> {
    fields
        .iter()
        .map(|&(tag, value)| field_varint(tag, value))
        .collect()
}

fn with_unknown(mut fields: Vec<Vec<u8>>) -> Vec<u8> {
    fields.push(field_bytes(900, &[0xff]));
    message(&fields)
}

fn checked_message(kind: u32, bytes: &[u8]) -> Message<'_> {
    let error = Message::decode(kind, &[0x08]).unwrap_err();
    assert_eq!(error.offset, 0);
    assert!(error.to_string().contains("varint field needs 1 bytes"));
    Message::decode(kind, bytes).unwrap()
}

macro_rules! fields {
    ($record:ident, $($field:ident = $value:expr),+ $(,)?) => {
        $(assert_eq!($record.$field, Some($value), stringify!($field));)+
    };
}

#[test]
fn location_ping_reads_coordinates_source_and_waypoint_path() {
    let path = with_unknown(vec![
        field_varint(1, 123),
        field_varint(2, u64::MAX),
        field_bytes(3, &[0, 0xff, 2]),
    ]);
    let mut ping = varints(&[
        (1, u64::MAX - 19),
        (2, 320),
        (3, 500),
        (4, 1),
        (5, u64::from(u32::MAX)),
        (6, 2),
    ]);
    ping.push(field_bytes(7, &path));
    let bytes = with_unknown(vec![
        field_varint(1, 4),
        field_bytes(2, &with_unknown(ping)),
    ]);
    let Message::LocationPing(message) = checked_message(dota::LOCATION_PING, &bytes) else {
        panic!("expected a location ping");
    };
    fields!(message, player_id = 4);
    let ping = message.location_ping().unwrap().unwrap();
    fields!(
        ping,
        x = -20,
        y = 320,
        target = 500,
        direct_ping = true,
        ping_type = u32::MAX,
        ping_source = PingSource::WHEEL
    );
    let path = ping.waypoint_path().unwrap().unwrap();
    fields!(
        path,
        x = 123,
        y = -1,
        grid_nav_directions = &[0, 0xff, 2][..]
    );
}

#[test]
fn map_line_reads_coordinates_and_initial_flag() {
    let line = with_unknown(varints(&[(1, 100), (2, u64::MAX - 1), (3, 0)]));
    let bytes = with_unknown(vec![field_varint(1, 5), field_bytes(2, &line)]);
    let Message::MapLine(message) = checked_message(dota::MAP_LINE, &bytes) else {
        panic!("expected a map line");
    };
    fields!(message, player_id = 5);
    let line = message.mapline().unwrap().unwrap();
    fields!(line, x = 100, y = -2, initial = false);
}

#[test]
fn spectator_player_click_reads_entity_order_and_target() {
    let bytes = with_unknown(varints(&[(1, u64::MAX), (2, 4), (3, 32)]));
    let Message::SpectatorPlayerClick(click) =
        checked_message(dota::SPECTATOR_PLAYER_CLICK, &bytes)
    else {
        panic!("expected a spectator player click");
    };
    fields!(click, entindex = -1, order_type = 4, target_index = 32);
}

#[test]
fn item_alert_reads_coordinates_and_item() {
    let alert = with_unknown(varints(&[(1, 31), (2, 40), (3, 1289)]));
    let bytes = with_unknown(vec![field_varint(1, u64::MAX), field_bytes(2, &alert)]);
    let Message::ItemAlert(message) = checked_message(dota::ITEM_ALERT, &bytes) else {
        panic!("expected an item alert");
    };
    fields!(message, player_id = -1);
    let alert = message.item_alert().unwrap().unwrap();
    fields!(alert, x = 31, y = 40, item_ability_id = 1289);
}

#[test]
fn chat_wheel_reads_message_player_account_hero_and_emoticon() {
    let bytes = with_unknown(varints(&[(1, 400), (2, 8), (3, 678_901), (4, 89), (5, 9)]));
    let Message::ChatWheel(chat) = checked_message(dota::CHAT_WHEEL, &bytes) else {
        panic!("expected a chat wheel message");
    };
    fields!(
        chat,
        chat_message_id = 400,
        player_id = 8,
        account_id = 678_901,
        param_hero_id = 89,
        emoticon_id = 9
    );
}

#[test]
fn ability_ping_reads_cooldown_charges_and_owner() {
    let mut ping = varints(&[
        (1, 3),
        (2, 5123),
        (3, 3),
        (4, 17),
        (5, 2),
        (6, 0),
        (7, 165),
        (8, 6144),
        (9, u64::MAX),
        (10, 4),
        (11, 7),
        (12, 1),
        (14, 136),
    ]);
    ping.push(float(13));
    let bytes = with_unknown(ping);
    let Message::AbilityPing(ping) = checked_message(dota::ABILITY_PING, &bytes) else {
        panic!("expected an ability ping");
    };
    fields!(
        ping,
        player_id = 3,
        ability_id = 5123,
        ping_type = AbilityPingType::COOLDOWN,
        cooldown_seconds = 17,
        level = 2,
        passive = false,
        mana_needed = 165,
        entity_id = 6144,
        primary_charges = -1,
        secondary_charges = 4,
        ctrl_held = true,
        reclaim_time = 1.25,
        owner_entity = 136
    );
}

#[test]
fn purchase_alert_reads_item_player_gold_and_suggestion() {
    let bytes = with_unknown(varints(&[(1, 164), (2, 2), (3, 450), (4, 1)]));
    let Message::WillPurchaseAlert(alert) = checked_message(dota::WILL_PURCHASE_ALERT, &bytes)
    else {
        panic!("expected a purchase alert");
    };
    fields!(
        alert,
        item_ability_id = 164,
        player_id = 2,
        gold_remaining = 450,
        suggestion_player_id = 1
    );
}

#[test]
fn buyback_alert_reads_player() {
    let bytes = with_unknown(vec![field_varint(1, 3)]);
    let Message::BuyBackStateAlert(alert) = checked_message(dota::BUY_BACK_STATE_ALERT, &bytes)
    else {
        panic!("expected a buyback alert");
    };
    fields!(alert, player_id = 3);
}

#[test]
fn glyph_alert_reads_player_and_negative_flag() {
    let bytes = with_unknown(varints(&[(1, 4), (2, 0)]));
    let Message::GlyphAlert(alert) = checked_message(dota::GLYPH_ALERT, &bytes) else {
        panic!("expected a glyph alert");
    };
    fields!(alert, player_id = 4, negative = false);
}

#[test]
fn item_sold_reads_item() {
    let bytes = with_unknown(vec![field_varint(1, 84)]);
    let Message::ItemSold(sale) = checked_message(dota::ITEM_SOLD, &bytes) else {
        panic!("expected an item sale");
    };
    fields!(sale, item_ability_id = 84);
}

#[test]
fn radar_alert_reads_player_and_negative_flag() {
    let bytes = with_unknown(varints(&[(1, 5), (2, 1)]));
    let Message::RadarAlert(alert) = checked_message(dota::RADAR_ALERT, &bytes) else {
        panic!("expected a radar alert");
    };
    fields!(alert, player_id = 5, negative = true);
}

#[test]
fn found_neutral_item_reads_tier_count_and_enhancement() {
    let bytes = with_unknown(varints(&[
        (1, 6),
        (2, 1134),
        (3, 4),
        (4, 3),
        (5, 1151),
        (6, 2),
        (7, 1),
    ]));
    let Message::FoundNeutralItem(item) = checked_message(dota::FOUND_NEUTRAL_ITEM, &bytes) else {
        panic!("expected a found neutral item");
    };
    fields!(
        item,
        player_id = 6,
        item_ability_id = 1134,
        item_tier = 4,
        tier_item_count = 3,
        enhancement_ability_id = 1151,
        enhancement_level = 2,
        trinket_level = 1
    );
}

#[test]
fn chat_message_borrows_utf8_text_and_reads_sender_and_channel() {
    let text_value = "Добрая игра";
    let bytes = with_unknown(vec![
        field_varint(1, 7),
        field_varint(2, 2),
        text(3, text_value),
    ]);
    let Message::ChatMessage(chat) = checked_message(dota::CHAT_MESSAGE, &bytes) else {
        panic!("expected a chat message");
    };
    fields!(
        chat,
        source_player_id = 7,
        channel_type = 2,
        message_text = text_value
    );
    assert_eq!(chat.message_text.unwrap().as_ptr(), bytes[6..].as_ptr());
}

#[test]
fn pings_preserve_absent_fields_and_unrecognized_enum_values() {
    use dotadem::message::dota::{AbilityPing, LocationPing};

    let ping = LocationPing::decode(&[]).unwrap();
    assert_eq!(ping.player_id, None);
    assert_eq!(ping.location_ping().unwrap(), None);

    let bytes = field_bytes(2, &field_varint(6, 128));
    let ping = LocationPing::decode(&bytes)
        .unwrap()
        .location_ping()
        .unwrap()
        .unwrap();
    fields!(ping, ping_source = PingSource(128));
    assert_eq!(ping.ping_type, None);
    assert_eq!(ping.waypoint_path().unwrap(), None);

    let ping = AbilityPing::decode(&field_varint(3, 128)).unwrap();
    fields!(ping, ping_type = AbilityPingType(128));
    assert_eq!(AbilityPing::decode(&[]).unwrap().ping_type, None);
}

#[test]
fn malformed_nested_ping_is_rejected_when_read() {
    let bytes = field_bytes(2, &field_bytes(7, &[0x08]));
    let Message::LocationPing(message) = Message::decode(dota::LOCATION_PING, &bytes).unwrap()
    else {
        panic!("expected a location ping");
    };
    let ping = message.location_ping().unwrap().unwrap();
    assert_eq!(
        ping.waypoint_path().unwrap_err().to_string(),
        "CDOTAMsg_PingWaypointPath at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert_eq!(
        Message::decode(dota::LOCATION_PING, &[0x12, 0x02, 0x08])
            .unwrap_err()
            .to_string(),
        "CDOTAUserMsg_LocationPing at byte 0: length-delimited field needs 2 bytes but only 1 are left"
    );
}

#[test]
fn malformed_chat_text_and_truncated_unknown_fields_are_rejected() {
    assert_eq!(
        Message::decode(dota::CHAT_MESSAGE, &field_bytes(3, &[0xff]))
            .unwrap_err()
            .to_string(),
        "CDOTAUserMsg_ChatMessage at byte 0: field 3 is not valid UTF-8: valid up to byte 0"
    );
    let mut bytes = field_varint(1, 7);
    bytes.extend(varint(900 << 3 | 2));
    bytes.extend([3, 0xff]);
    assert_eq!(
        Message::decode(dota::CHAT_MESSAGE, &bytes)
            .unwrap_err()
            .to_string(),
        "CDOTAUserMsg_ChatMessage at byte 2: length-delimited field needs 3 bytes but only 1 are left"
    );
    assert_eq!(
        Message::decode(dota::ABILITY_PING, &field_varint(13, 17))
            .unwrap_err()
            .to_string(),
        "CDOTAUserMsg_AbilityPing at byte 0: field 13 has wire type 0, expected 5"
    );
}

#[test]
fn spectator_orders_keep_fields_and_mixed_packed_units_in_wire_order() {
    let mut payload = varints(&[
        (1, 12),
        (2, 6),
        (3, 9),
        (4, 15),
        (5, 22),
        (7, 1),
        (8, 321),
        (9, 45),
        (10, 31),
        (11, 35),
    ]);
    payload.extend([
        field_bytes(3, &[]),
        vector(6),
        field_bytes(3, &message(&[varint(257), varint(u64::MAX)])),
        field_varint(3, 5),
    ]);
    let bytes = with_unknown(payload);
    let Message::SpectatorUnitOrders(order) =
        checked_message(dota::SPECTATOR_PLAYER_UNIT_ORDERS, &bytes)
    else {
        panic!("expected spectator unit orders");
    };
    fields!(
        order,
        entindex = 12,
        order_type = unit_orders::CAST_TARGET,
        target_index = 15,
        ability_id = 22,
        queue = true,
        sequence_number = 321,
        flags = 45,
        last_order_latency = 31,
        ping = 35
    );
    assert_eq!(order.position().unwrap().unwrap().x, Some(1.25));
    assert_eq!(order.order(), Some(UnitOrder::CAST_TARGET));
    assert_eq!(
        order.units().collect::<Result<Vec<_>, _>>().unwrap(),
        [9, 257, -1, 5]
    );
}

#[test]
fn unit_orders_recognize_interact_43_and_preserve_unknown_opcodes() {
    assert_eq!(unit_orders::INTERACT, 43);
    assert_eq!(UnitOrder::INTERACT, UnitOrder(43));

    for (raw, expected) in [
        (43, UnitOrder::INTERACT),
        (44, UnitOrder(44)),
        (999, UnitOrder(999)),
    ] {
        let bytes = with_unknown(varints(&[(1, 7), (2, raw as u64), (4, 128)]));
        let Message::SpectatorUnitOrders(order) =
            checked_message(dota::SPECTATOR_PLAYER_UNIT_ORDERS, &bytes)
        else {
            panic!("expected spectator unit orders");
        };
        assert_eq!(order.order_type, Some(raw));
        assert_eq!(order.order(), Some(expected));
        assert_eq!(order.target_index, Some(128));
    }
}

#[test]
fn malformed_packed_units_stop_at_the_error() {
    for malformed in [
        field_bytes(3, &[0x80]),
        field_bytes(3, &[0xff; 10]),
        field_fixed32(3, 0),
    ] {
        let bytes = message(&[field_varint(3, 10), malformed, field_varint(3, 20)]);
        let Message::SpectatorUnitOrders(order) =
            checked_message(dota::SPECTATOR_PLAYER_UNIT_ORDERS, &bytes)
        else {
            panic!("expected spectator unit orders");
        };
        let mut units = order.units();
        assert_eq!(units.next(), Some(Ok(10)));
        let error = units.next().unwrap().unwrap_err();
        assert_eq!(error.message, "CDOTAUserMsg_SpectatorPlayerUnitOrders");
        assert_eq!(error.offset, 2);
        assert!(units.next().is_none());
    }
}

#[test]
fn overhead_alerts_keep_their_type_and_participants() {
    let bytes = with_unknown(varints(&[(1, 27), (2, 10), (3, 3), (4, 4), (5, 5)]));
    let Message::OverheadEvent(event) = checked_message(dota::OVERHEAD_EVENT, &bytes) else {
        panic!("expected overhead");
    };
    fields!(
        event,
        message_type = OverheadAlert::DISPEL,
        value = 10,
        target_player_entindex = 3,
        target_entindex = 4,
        source_player_entindex = 5
    );
    let bytes = field_varint(1, 333);
    let Message::OverheadEvent(future) = Message::decode(dota::OVERHEAD_EVENT, &bytes).unwrap()
    else {
        panic!("expected overhead");
    };
    assert_eq!(future.message_type, Some(OverheadAlert(333)));
}

fn projectile_points(tag: u32) -> Vec<u8> {
    field_bytes(tag, &with_unknown(vec![field_varint(1, 5), vector(2)]))
}

#[test]
fn entity_tracking_projectiles_keep_fields_and_control_points() {
    let mut payload = varints(&[
        (1, 7),
        (2, 8),
        (3, 275),
        (4, 1),
        (5, 2048),
        (6, 1),
        (7, 0),
        (12, 367),
        (13, 64),
        (16, 1234),
        (17, 300),
        (18, 19),
        (19, 65),
    ]);
    payload.extend([
        float(9),
        float(10),
        field_fixed32(11, 0x12345678),
        vector(14),
        projectile_points(15),
    ]);
    let bytes = with_unknown(payload);
    let Message::TrackingProjectile(TrackingProjectile::Entity(entity)) =
        checked_message(dota::TE_PROJECTILE, &bytes)
    else {
        panic!("expected an entity projectile");
    };
    fields!(
        entity,
        source = 7,
        target = 8,
        move_speed = 275,
        source_attachment = 1,
        particle_system_handle = 2048,
        dodgeable = true,
        is_attack = false,
        expire_time = 1.25,
        maximpacttime = 1.25,
        colorgemcolor = 0x12345678,
        launch_tick = 367,
        handle = 64,
        additional_particle_system_handle = 1234,
        original_move_speed = 300,
        ability = 19,
        target_projectile_handle = 65
    );
    assert_eq!(entity.target_loc().unwrap().unwrap().x, Some(1.25));
    check_points(entity.particle_cp_data());
}

#[test]
fn location_tracking_projectiles_keep_fields_and_control_points() {
    let mut payload = varints(&[
        (2, 8),
        (3, 275),
        (4, 2048),
        (5, 1),
        (6, 0),
        (12, 367),
        (13, 64),
        (14, 7),
        (15, 1),
        (17, 1234),
        (18, 300),
    ]);
    payload.extend([
        vector(1),
        float(9),
        vector(10),
        field_fixed32(11, 0x12345678),
        projectile_points(16),
    ]);
    let bytes = with_unknown(payload);
    let Message::TrackingProjectile(TrackingProjectile::Location(location)) =
        checked_message(dota::TE_PROJECTILE_LOC, &bytes)
    else {
        panic!("expected a location projectile");
    };
    fields!(
        location,
        source = 7,
        target = 8,
        move_speed = 275,
        source_attachment = 1,
        particle_system_handle = 2048,
        dodgeable = true,
        is_attack = false,
        expire_time = 1.25,
        colorgemcolor = 0x12345678,
        launch_tick = 367,
        handle = 64,
        additional_particle_system_handle = 1234,
        original_move_speed = 300
    );
    assert_eq!(location.source_loc().unwrap().unwrap().x, Some(1.25));
    assert_eq!(location.target_loc().unwrap().unwrap().x, Some(1.25));
    check_points(location.particle_cp_data());
}

fn check_points<'a>(
    mut points: impl Iterator<
        Item = Result<dotadem::message::dota::ProjectileParticleCpData<'a>, dotadem::MessageError>,
    >,
) {
    let point = points.next().unwrap().unwrap();
    assert_eq!(point.control_point, Some(5));
    assert_eq!(point.vector().unwrap().unwrap().x, Some(1.25));
    assert!(points.next().is_none());
}

#[test]
fn tracking_projectiles_decode_destroy_and_dodge() {
    let bytes = with_unknown(varints(&[(1, 24)]));
    assert_eq!(
        checked_message(dota::TE_DESTROY_PROJECTILE, &bytes),
        Message::DestroyTrackingProjectile { handle: 24 }
    );
    let bytes = with_unknown(varints(&[(1, 42), (2, 1)]));
    assert_eq!(
        checked_message(dota::DODGE_TRACKING_PROJECTILES, &bytes),
        Message::DodgeTrackingProjectiles {
            entindex: 42,
            attacks_only: true
        }
    );
    assert_eq!(
        Message::decode(dota::DODGE_TRACKING_PROJECTILES, &[]).unwrap(),
        Message::DodgeTrackingProjectiles {
            entindex: -1,
            attacks_only: false
        }
    );
}

#[test]
fn linear_projectiles_decode_create_destroy_and_control_point_updates() {
    let mut payload = varints(&[(4, 25), (5, u64::MAX), (6, 123), (10, 1)]);
    payload.extend([
        vector(1),
        vector(2),
        vector(7),
        float(8),
        float(9),
        float(11),
        field_fixed32(12, 0x4321),
        projectile_points(13),
    ]);
    let bytes = with_unknown(payload);
    let Message::LinearProjectile(LinearProjectile::Create(create)) =
        checked_message(dota::CREATE_LINEAR_PROJECTILE, &bytes)
    else {
        panic!("expected linear projectile create");
    };
    fields!(
        create,
        entindex = 25,
        particle_index = u64::MAX,
        handle = 123,
        max_speed = 1.25,
        fow_radius = 1.25,
        sticky_fow_reveal = true,
        distance = 1.25,
        colorgemcolor = 0x4321
    );
    assert_eq!(create.origin().unwrap().unwrap().x, Some(1.25));
    assert_eq!(create.velocity().unwrap().unwrap().x, Some(1.25));
    assert_eq!(create.acceleration().unwrap().unwrap().x, Some(1.25));
    check_points(create.particle_cp_data());

    let bytes = with_unknown(varints(&[(1, 123)]));
    let Message::LinearProjectile(LinearProjectile::Destroy(destroy)) =
        checked_message(dota::DESTROY_LINEAR_PROJECTILE, &bytes)
    else {
        panic!("expected linear projectile destroy");
    };
    assert_eq!(destroy.handle, Some(123));

    let bytes = with_unknown(vec![field_varint(1, 123), field_varint(2, 5), vector(3)]);
    let Message::LinearProjectile(LinearProjectile::UpdateCpData(update)) =
        checked_message(dota::UPDATE_LINEAR_PROJECTILE_CP_DATA, &bytes)
    else {
        panic!("expected linear projectile update");
    };
    fields!(update, handle = 123, control_point = 5);
    assert_eq!(update.vector().unwrap().unwrap().x, Some(1.25));
}

#[test]
fn malformed_projectile_control_points_and_vectors_error_on_access() {
    let bytes = field_bytes(15, &[0x08]);
    let Message::TrackingProjectile(TrackingProjectile::Entity(projectile)) =
        checked_message(dota::TE_PROJECTILE, &bytes)
    else {
        panic!("expected entity projectile");
    };
    let error = projectile.particle_cp_data().next().unwrap().unwrap_err();
    assert_eq!(error.message, "CDOTAUserMsg_ProjectileParticleCPData");

    let bytes = field_bytes(14, &[0x0d, 0x12]);
    let Message::TrackingProjectile(TrackingProjectile::Entity(projectile)) =
        checked_message(dota::TE_PROJECTILE, &bytes)
    else {
        panic!("expected entity projectile");
    };
    assert_eq!(projectile.target_loc().unwrap_err().message, "CMsgVector");
}

#[test]
fn animation_start_end_and_blood_impact_have_typed_fields() {
    let mut payload = varints(&[(1, 17), (2, 12), (5, 3), (6, 5)]);
    payload.extend([float(3), float(4), float(7)]);
    let bytes = with_unknown(payload);
    let Message::UnitAnimation(UnitAnimation::Start(start)) =
        checked_message(dota::TE_UNIT_ANIMATION, &bytes)
    else {
        panic!("expected animation start");
    };
    fields!(
        start,
        entity = 17,
        sequence_variant = 12,
        playbackrate = 1.25,
        castpoint = 1.25,
        animation_type = 3,
        activity = 5,
        lag_compensation_time = 1.25
    );

    let bytes = with_unknown(varints(&[(1, 23), (2, 1)]));
    let Message::UnitAnimation(UnitAnimation::End(end)) =
        checked_message(dota::TE_UNIT_ANIMATION_END, &bytes)
    else {
        panic!("expected animation end");
    };
    fields!(end, entity = 23, snap = true);

    let bytes = with_unknown(vec![field_varint(1, 27), float(2), float(3), float(4)]);
    let Message::BloodImpact(impact) = checked_message(dota::TE_DOTA_BLOOD_IMPACT, &bytes) else {
        panic!("expected blood impact");
    };
    fields!(
        impact,
        entity = 27,
        scale = 1.25,
        xnormal = 1.25,
        ynormal = 1.25
    );
}

#[test]
fn chat_player_ids_are_zigzag_and_shared_cooldowns_borrow_the_name() {
    let mut payload = varints(&[
        (1, u64::MAX),
        (2, 12),
        (3, 0),
        (4, 1),
        (5, 2),
        (6, 3),
        (7, u64::from(u32::MAX)),
        (8, u64::from(u32::MAX - 1)),
        (9, 20),
        (10, 30),
    ]);
    payload.push(float(11));
    let bytes = with_unknown(payload);
    let Message::ChatEvent(chat) = checked_message(dota::CHAT_EVENT, &bytes) else {
        panic!("expected chat event");
    };
    fields!(
        chat,
        event_type = ChatEventType::INVALID,
        value = 12,
        playerid_1 = 0,
        playerid_2 = -1,
        playerid_3 = 1,
        playerid_4 = -2,
        playerid_5 = i32::MIN,
        playerid_6 = i32::MAX,
        value2 = 20,
        value3 = 30,
        time = 1.25
    );

    let bytes = with_unknown(vec![
        field_varint(1, 11),
        text(2, "teleport"),
        float(3),
        field_varint(4, 19),
    ]);
    let Message::SharedCooldown(cooldown) = checked_message(dota::SHARED_COOLDOWN, &bytes) else {
        panic!("expected shared cooldown");
    };
    fields!(
        cooldown,
        entindex = 11,
        name = "teleport",
        cooldown = 1.25,
        name_index = 19
    );
    assert_eq!(cooldown.name.unwrap().as_ptr(), bytes[4..].as_ptr());
}

fn particle(tag: u32, fields: Vec<Vec<u8>>) -> Vec<u8> {
    with_unknown(vec![
        field_varint(1, 0),
        field_varint(2, 37),
        field_bytes(tag, &with_unknown(fields)),
    ])
}

fn particle_message(bytes: &[u8]) -> ParticleManager<'_> {
    let Message::ParticleManager(particle) = checked_message(base::PARTICLE_MANAGER, bytes) else {
        panic!("expected particle manager");
    };
    fields!(
        particle,
        event_type = ParticleMessageType::CREATE,
        index = 37
    );
    particle
}

macro_rules! particle_case {
    ($tag:literal, $accessor:ident, [$($wire:expr),*] $(, $field:ident = $value:expr)*) => {{
        let bytes = particle($tag, vec![$($wire),*]);
        let decoded = particle_message(&bytes).$accessor().unwrap().unwrap();
        fields!(decoded, $($field = $value,)*);
        let bytes = message(&[field_bytes($tag, &[0x08])]);
        let malformed = ParticleManager::decode(&bytes).unwrap();
        assert!(malformed.$accessor().is_err(), stringify!($accessor));
    }};
}

#[test]
fn particle_create_borrows_configuration_and_decodes_fixed64_resource_and_attachment() {
    let resource = 0x9876_5432_1234_5678u64;
    let mut payload = varints(&[(2, 1), (3, 17), (4, 19), (5, 1), (6, 1), (8, 1)]);
    payload.extend([fixed64(1, resource), text(7, "cp"), float(9), vector(10)]);
    let bytes = particle(4, payload);
    let manager = particle_message(&bytes);
    let created = manager.create_particle().unwrap().unwrap();
    fields!(
        created,
        particle_name_index = resource,
        attach_type = 1,
        entity_handle = 17,
        entity_handle_for_modifiers = 19,
        apply_voice_ban_rules = true,
        team_behavior = 1,
        control_point_configuration = "cp",
        cluster = true,
        endcap_time = 1.25
    );
    assert_eq!(
        created.aggregation_position().unwrap().unwrap().x,
        Some(1.25)
    );
    assert!(manager.destroy_particle().unwrap().is_none());

    for bytes in [field_bytes(4, &[0x08]), field_varint(4, 2)] {
        let manager = ParticleManager::decode(&bytes).unwrap();
        assert!(manager.create_particle().is_err());
    }
}

#[test]
fn particle_transform_reads_position_quaternion_and_interpolation_lazily() {
    let bytes = particle(
        30,
        vec![
            field_varint(1, 3),
            vector(2),
            field_bytes(3, &float(4)),
            float(4),
        ],
    );
    let transformed = particle_message(&bytes)
        .update_particle_transform()
        .unwrap()
        .unwrap();
    fields!(
        transformed,
        control_point = 3,
        interpolation_interval = 1.25
    );
    assert_eq!(transformed.position().unwrap().unwrap().x, Some(1.25));
    assert_eq!(transformed.orientation().unwrap().unwrap().w, Some(1.25));

    let bytes = particle(30, vec![field_bytes(3, &[0x25])]);
    let transformed = particle_message(&bytes)
        .update_particle_transform()
        .unwrap()
        .unwrap();
    assert_eq!(
        transformed.orientation().unwrap_err().message,
        "CMsgQuaternion"
    );
}

#[test]
fn particle_attachment_and_fow_submessages_are_typed() {
    particle_case!(7, update_particle, [field_varint(1, 3)], control_point = 3);
    particle_case!(
        8,
        update_particle_fwd,
        [field_varint(1, 3)],
        control_point = 3
    );
    particle_case!(
        9,
        update_particle_orient,
        [field_varint(1, 3)],
        control_point = 3
    );
    particle_case!(
        10,
        update_particle_fallback,
        [field_varint(1, 3)],
        control_point = 3
    );
    particle_case!(
        11,
        update_particle_offset,
        [field_varint(1, 3)],
        control_point = 3
    );
    particle_case!(
        12,
        update_particle_ent,
        [
            field_varint(1, 3),
            field_varint(2, 8),
            field_varint(3, 2),
            field_varint(4, 7)
        ],
        control_point = 3,
        entity_handle = 8,
        attach_type = 2,
        attachment = 7
    );
    particle_case!(
        16,
        change_control_point_attachment,
        [field_varint(1, 7), field_varint(2, 8), field_varint(3, 19)],
        attachment_old = 7,
        attachment_new = 8,
        entity_handle = 19
    );
    particle_case!(
        17,
        update_entity_position,
        [field_varint(1, 15)],
        entity_handle = 15
    );
    particle_case!(
        18,
        set_particle_fow_properties,
        [field_varint(1, 3), field_varint(2, 5), float(3)],
        fow_control_point = 3,
        fow_control_point2 = 5,
        fow_radius = 1.25
    );
    particle_case!(
        20,
        set_particle_should_check_fow,
        [field_varint(1, 1)],
        check_fow = true
    );
}

#[test]
fn particle_offsets_decode_vector_and_angle_components() {
    let bytes = particle(
        11,
        vec![
            vector(2),
            field_bytes(3, &message(&[float(1), float(2), float(3)])),
        ],
    );
    let update = particle_message(&bytes)
        .update_particle_offset()
        .unwrap()
        .unwrap();
    assert_eq!(update.origin_offset().unwrap().unwrap().x, Some(1.25));
    let angles = update.angle_offset().unwrap().unwrap();
    fields!(angles, x = 1.25, y = 1.25, z = 1.25);

    let bytes = particle(11, vec![field_bytes(3, &[0x0d])]);
    let update = particle_message(&bytes)
        .update_particle_offset()
        .unwrap()
        .unwrap();
    assert_eq!(update.angle_offset().unwrap_err().message, "CMsgQAngle");
}

#[test]
fn particle_resource_release_and_destroy_submessages_are_typed() {
    let bytes = particle(3, vec![]);
    assert!(
        particle_message(&bytes)
            .release_particle_index()
            .unwrap()
            .is_some()
    );
    let bytes = field_bytes(3, &[0x08]);
    let release = ParticleManager::decode(&bytes).unwrap();
    assert!(release.release_particle_index().is_err());
    particle_case!(
        5,
        destroy_particle,
        [field_varint(1, 1)],
        destroy_immediately = true
    );
    particle_case!(
        6,
        destroy_particle_involving,
        [field_varint(1, 1), field_varint(3, 7)],
        destroy_immediately = true,
        entity_handle = 7
    );
    particle_case!(
        21,
        set_control_point_model,
        [field_varint(1, 4), text(2, "model")],
        control_point = 4,
        model_name = "model"
    );
    particle_case!(
        22,
        set_control_point_snapshot,
        [field_varint(1, 4), text(2, "snapshot")],
        control_point = 4,
        snapshot_name = "snapshot"
    );
    particle_case!(
        23,
        set_texture_attribute,
        [text(1, "attr"), text(2, "texture")],
        attribute_name = "attr",
        texture_name = "texture"
    );
    particle_case!(
        26,
        destroy_particle_named,
        [
            fixed64(1, 42),
            field_varint(2, 7),
            field_varint(3, 1),
            field_varint(4, 1)
        ],
        particle_name_index = 42,
        entity_handle = 7,
        destroy_immediately = true,
        play_endcap = true
    );
    particle_case!(
        44,
        set_override_texture,
        [text(1, "texture")],
        texture_name = "texture"
    );
}

#[test]
fn build_version_requires_one_complete_ascii_path_component() {
    assert_eq!(FileHeader::decode(&[]).unwrap().dota_build_version(), None);
    for (path, expected) in [
        ("dota_v6996", Some(6996)),
        ("/opt/dota/dota_v6997/dota/", Some(6997)),
        (r"C:\dota_v6996\dota", Some(6996)),
        ("dota_v4294967295", Some(u32::MAX)),
        ("dota", None),
        ("prefixdota_v6996", None),
        ("dota_v6996s", None),
        ("dota_v", None),
        ("dota_v+6996", None),
        ("dota_v-6996", None),
        ("dota_v６９９６", None),
        ("dota_v4294967296", None),
        ("dota_v6996/dota_v6997", None),
        ("dota_v6996/dota_v6996", None),
        ("dota_vbad/dota_v6996", None),
    ] {
        let bytes = text(6, path);
        assert_eq!(
            FileHeader::decode(&bytes).unwrap().dota_build_version(),
            expected,
            "{path}"
        );
    }
}
