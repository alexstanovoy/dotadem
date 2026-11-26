//! Field-presence and wire-error checks for Dota user messages.

mod common;

use common::*;
use dotadem::Message;
use dotadem::kinds::{base_user_messages as base, dota_user_messages as dota, unit_orders};
use dotadem::message::demo::FileHeader;
use dotadem::message::dota::{
    ChatEventType, LinearProjectile, OverheadAlert, TrackingProjectile, UnitAnimation,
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
    assert_eq!(
        order.units().collect::<Result<Vec<_>, _>>().unwrap(),
        [9, 257, -1, 5]
    );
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
