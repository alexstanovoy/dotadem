mod common;

use common::*;
use dotadem::kinds::base_game_events::*;
use dotadem::message::sound::{
    PARAM_PUBLIC_POSITION, PARAM_PUBLIC_VOLUME_ATTEN, PARAM_TYPE_FLOAT, PARAM_TYPE_VECTOR3,
    PackedParams,
};
use dotadem::{Fault, Message, resource_id, soundevent_hash, string_token};

#[test]
fn hashes_match_source2_vectors_and_ascii_case() {
    for name in [
        "Dev/Control_Point_Debug.vpcf",
        "dev/control_point_debug.vpcf",
    ] {
        assert_eq!(resource_id(name), 0xb860_68d0_3556_e907);
    }
    for name in ["General.GameStart", "general.gamestart"] {
        assert_eq!(soundevent_hash(name), 0x0a64_1389);
    }
    for name in ["public.position", "Public.Position"] {
        assert_eq!(string_token(name), PARAM_PUBLIC_POSITION);
    }
    assert_eq!(
        string_token("public.volume_atten"),
        PARAM_PUBLIC_VOLUME_ATTEN
    );
}

#[test]
fn sound_messages_decode_with_their_wire_types() {
    let start_raw = [
        8, 7, 21, 1, 2, 3, 4, 24, 23, 32, 42, 42, 2, 11, 12, 53, 0, 0, 128, 63,
    ];
    let start = unwrap_pat!(
        Message::decode(SOS_START_SOUND_EVENT, &start_raw).unwrap(),
        Message::SoundEventStart(m) => m
    );
    fields!(
        start,
        soundevent_guid = 7,
        soundevent_hash = 0x0403_0201,
        source_entity_index = 23,
        seed = 42,
        packed_params = &[11, 12][..],
        start_time = 1.0,
    );

    let stop = unwrap_pat!(
        Message::decode(SOS_STOP_SOUND_EVENT, &[8, 7]).unwrap(),
        Message::SoundEventStop(m) => m
    );
    assert_eq!(stop.soundevent_guid, Some(7));

    let stop_hash = unwrap_pat!(
        Message::decode(SOS_STOP_SOUND_EVENT_HASH, &[13, 1, 2, 3, 4, 16, 23]).unwrap(),
        Message::SoundEventStopHash(m) => m
    );
    fields!(
        stop_hash,
        soundevent_hash = 0x0403_0201,
        source_entity_index = 23
    );

    let params = unwrap_pat!(
        Message::decode(SOS_SET_SOUND_EVENT_PARAMS, &[8, 7, 42, 1, 19]).unwrap(),
        Message::SoundEventParams(m) => m
    );
    assert_eq!(params.packed_params, Some(&[19][..]));

    let stack = unwrap_pat!(
        Message::decode(SOS_SET_LIBRARY_STACK_FIELDS, &[13, 1, 2, 3, 4, 42, 1, 18]).unwrap(),
        Message::SoundEventStackFields(m) => m
    );
    fields!(stack, stack_hash = 0x0403_0201, packed_fields = &[18][..]);
    assert!(Message::decode(SOS_START_SOUND_EVENT, &[16, 1]).is_err());
}

#[test]
fn packed_sound_params_decode_position_volume_and_reject_truncation() {
    let mut packed = Vec::new();
    let push_param = |out: &mut Vec<u8>, hash: u32, kind: u8, payload: &[u8]| {
        out.extend_from_slice(&hash.to_le_bytes());
        out.push(kind);
        out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        out.extend_from_slice(payload);
    };
    let pos: Vec<u8> = [100.0f32, -250.5, 128.0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    push_param(&mut packed, PARAM_PUBLIC_POSITION, PARAM_TYPE_VECTOR3, &pos);
    push_param(
        &mut packed,
        PARAM_PUBLIC_VOLUME_ATTEN,
        PARAM_TYPE_FLOAT,
        &0.75f32.to_le_bytes(),
    );

    let msg = field_bytes(5, &packed);
    let start = unwrap_pat!(
        Message::decode(SOS_START_SOUND_EVENT, &msg).unwrap(),
        Message::SoundEventStart(m) => m
    );
    assert_eq!(start.position(), Some([100.0, -250.5, 128.0]));
    let params: Vec<_> = start.params().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(
        (
            params[0].name_hash,
            params[0].param_type,
            params[0].as_vec3()
        ),
        (
            PARAM_PUBLIC_POSITION,
            PARAM_TYPE_VECTOR3,
            Some([100.0, -250.5, 128.0])
        )
    );
    assert_eq!(
        (
            params[1].name_hash,
            params[1].param_type,
            params[1].as_f32()
        ),
        (PARAM_PUBLIC_VOLUME_ATTEN, PARAM_TYPE_FLOAT, Some(0.75))
    );

    // Truncated value ends iteration after the error and is fused.
    let mut iter = PackedParams::new(&packed[..packed.len() - 1]);
    assert!(iter.next().unwrap().is_ok());
    assert!(matches!(
        iter.next().unwrap().unwrap_err(),
        Fault::Truncated { .. }
    ));
    assert!(iter.next().is_none());
    assert!(iter.next().is_none());
}

#[test]
fn resource_hash_handles_partial_words_and_complete_pairs() {
    for (path, expected) in [
        ("", 0xe6ef_48f9_d052_b463),
        ("a", 0xce7a_8b50_ce07_7ce0),
        ("able", 0x43e8_55a1_b8df_2648),
        ("A.vpcf", 0x3753_8078_aa69_169e),
        ("a/b.vpcf", 0x8cc9_bf85_c6a0_1c60),
        ("a/bc.vpcf", 0xbf8c_4445_b941_b0ac),
        ("a/bcd.vpcf", 0x85c4_550d_ee14_58db),
        ("a/bcde.vpcf", 0x262f_5374_2726_48e5),
    ] {
        assert_eq!(resource_id(path), expected, "{path:?}");
    }
}
