use dotadem::kinds::base_game_events::*;
use dotadem::{Message, resource_id, soundevent_hash};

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
