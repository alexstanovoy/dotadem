use dotadem::kinds::base_game_events::*;
use dotadem::message::sound::{
    PARAM_PUBLIC_POSITION, PARAM_PUBLIC_VOLUME_ATTEN, PARAM_TYPE_FLOAT, PARAM_TYPE_VECTOR3,
    PackedParams,
};
use dotadem::{Fault, Message, resource_id, soundevent_hash, string_token};

#[test]
fn hashes_match_source2_vectors_and_ascii_case() {
    assert_eq!(
        resource_id("Dev/Control_Point_Debug.vpcf"),
        0xb860_68d0_3556_e907
    );
    assert_eq!(
        resource_id("dev/control_point_debug.vpcf"),
        0xb860_68d0_3556_e907
    );
    assert_eq!(soundevent_hash("General.GameStart"), 0x0a64_1389);
    assert_eq!(soundevent_hash("general.gamestart"), 0x0a64_1389);
    assert_eq!(string_token("public.position"), PARAM_PUBLIC_POSITION);
    assert_eq!(string_token("Public.Position"), PARAM_PUBLIC_POSITION);
    assert_eq!(
        string_token("public.volume_atten"),
        PARAM_PUBLIC_VOLUME_ATTEN
    );
}

#[test]
fn sound_messages_decode_with_their_wire_types() {
    let start = [
        8, 7, 21, 1, 2, 3, 4, 24, 23, 32, 42, 42, 2, 11, 12, 53, 0, 0, 128, 63,
    ];
    let Message::SoundEventStart(start) = Message::decode(SOS_START_SOUND_EVENT, &start).unwrap()
    else {
        panic!("expected start");
    };
    assert_eq!(start.soundevent_guid, Some(7));
    assert_eq!(start.soundevent_hash, Some(0x0403_0201));
    assert_eq!(start.source_entity_index, Some(23));
    assert_eq!(start.seed, Some(42));
    assert_eq!(start.packed_params, Some(&[11, 12][..]));
    assert_eq!(start.start_time, Some(1.0));
    let Message::SoundEventStop(stop) = Message::decode(SOS_STOP_SOUND_EVENT, &[8, 7]).unwrap()
    else {
        panic!("expected stop");
    };
    assert_eq!(stop.soundevent_guid, Some(7));
    let Message::SoundEventStopHash(stop) =
        Message::decode(SOS_STOP_SOUND_EVENT_HASH, &[13, 1, 2, 3, 4, 16, 23]).unwrap()
    else {
        panic!("expected hash stop");
    };
    assert_eq!(stop.soundevent_hash, Some(0x0403_0201));
    assert_eq!(stop.source_entity_index, Some(23));
    let Message::SoundEventParams(params) =
        Message::decode(SOS_SET_SOUND_EVENT_PARAMS, &[8, 7, 42, 1, 19]).unwrap()
    else {
        panic!("expected params");
    };
    assert_eq!(params.packed_params, Some(&[19][..]));
    let Message::SoundEventStackFields(stack) =
        Message::decode(SOS_SET_LIBRARY_STACK_FIELDS, &[13, 1, 2, 3, 4, 42, 1, 18]).unwrap()
    else {
        panic!("expected stack fields");
    };
    assert_eq!(stack.stack_hash, Some(0x0403_0201));
    assert_eq!(stack.packed_fields, Some(&[18][..]));
    assert!(Message::decode(SOS_START_SOUND_EVENT, &[16, 1]).is_err());
}

#[test]
fn packed_sound_params_decode_position_volume_and_reject_truncation() {
    let mut packed = Vec::new();
    // public.position: vec3 [100.0, -250.5, 128.0]
    packed.extend_from_slice(&PARAM_PUBLIC_POSITION.to_le_bytes());
    packed.push(PARAM_TYPE_VECTOR3);
    packed.extend_from_slice(&12u16.to_le_bytes());
    packed.extend_from_slice(&100.0f32.to_le_bytes());
    packed.extend_from_slice(&(-250.5f32).to_le_bytes());
    packed.extend_from_slice(&128.0f32.to_le_bytes());
    // public.volume_atten: f32 0.75
    packed.extend_from_slice(&PARAM_PUBLIC_VOLUME_ATTEN.to_le_bytes());
    packed.push(PARAM_TYPE_FLOAT);
    packed.extend_from_slice(&4u16.to_le_bytes());
    packed.extend_from_slice(&0.75f32.to_le_bytes());

    let mut msg = vec![42, packed.len() as u8];
    msg.extend_from_slice(&packed);
    let Message::SoundEventStart(start) = Message::decode(SOS_START_SOUND_EVENT, &msg).unwrap()
    else {
        panic!("expected start");
    };
    assert_eq!(start.position(), Some([100.0, -250.5, 128.0]));
    let params: Vec<_> = start.params().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].name_hash, PARAM_PUBLIC_POSITION);
    assert_eq!(params[0].param_type, PARAM_TYPE_VECTOR3);
    assert_eq!(params[0].as_vec3(), Some([100.0, -250.5, 128.0]));
    assert_eq!(params[1].name_hash, PARAM_PUBLIC_VOLUME_ATTEN);
    assert_eq!(params[1].param_type, PARAM_TYPE_FLOAT);
    assert_eq!(params[1].as_f32(), Some(0.75));

    // Truncated value ends iteration after the error and is fused.
    let mut bad = packed.clone();
    bad.truncate(bad.len() - 1);
    let mut iter = PackedParams::new(&bad);
    assert!(iter.next().unwrap().is_ok());
    assert!(matches!(
        iter.next().unwrap().unwrap_err(),
        Fault::Truncated { .. }
    ));
    assert!(iter.next().is_none());
    assert!(iter.next().is_none());
}
