//! Stable hashes for Source 2 resource paths and sound-event names.

const MIX_MULTIPLIER: u32 = 0x5bd1_e995;

fn word(bytes: &[u8]) -> u32 {
    let mut word = 0;
    for (index, &byte) in bytes.iter().enumerate() {
        word |= u32::from(byte.to_ascii_lowercase()) << (index * 8);
    }
    word
}

fn mix(word: u32) -> u32 {
    let word = word.wrapping_mul(MIX_MULTIPLIER);
    (word ^ (word >> 24)).wrapping_mul(MIX_MULTIPLIER)
}

/// Hashes a resource path such as `particles/example.vpcf` using MurmurHash64B.
/// ASCII case is folded. The caller supplies the path and extension to hash.
#[must_use]
pub fn resource_id(path: &str) -> u64 {
    let mut first = 0xedab_cdef ^ path.len() as u32;
    let mut second = 0u32;
    let (chunks, tail) = path.as_bytes().as_chunks::<8>();
    for pair in chunks {
        first = first.wrapping_mul(MIX_MULTIPLIER) ^ mix(word(&pair[..4]));
        second = second.wrapping_mul(MIX_MULTIPLIER) ^ mix(word(&pair[4..]));
    }
    let tail = if tail.len() >= 4 {
        first = first.wrapping_mul(MIX_MULTIPLIER) ^ mix(word(&tail[..4]));
        &tail[4..]
    } else {
        tail
    };
    if !tail.is_empty() {
        second = (second ^ word(tail)).wrapping_mul(MIX_MULTIPLIER);
    }
    first = (first ^ (second >> 18)).wrapping_mul(MIX_MULTIPLIER);
    second = (second ^ (first >> 22)).wrapping_mul(MIX_MULTIPLIER);
    first = (first ^ (second >> 17)).wrapping_mul(MIX_MULTIPLIER);
    second = (second ^ (first >> 19)).wrapping_mul(MIX_MULTIPLIER);
    (u64::from(first) << 32) | u64::from(second)
}

fn murmur2(name: &str, seed: u32) -> u32 {
    let mut hash = seed ^ name.len() as u32;
    let (chunks, tail) = name.as_bytes().as_chunks::<4>();
    for chunk in chunks {
        hash = hash.wrapping_mul(MIX_MULTIPLIER) ^ mix(word(chunk));
    }
    if !tail.is_empty() {
        hash = (hash ^ word(tail)).wrapping_mul(MIX_MULTIPLIER);
    }
    hash = (hash ^ (hash >> 13)).wrapping_mul(MIX_MULTIPLIER);
    hash ^ (hash >> 15)
}

/// Hashes a sound-event name with MurmurHash2 and the Source 2 sound seed (`0x5352_4332`).
/// ASCII case is folded.
#[must_use]
pub fn soundevent_hash(name: &str) -> u32 {
    murmur2(name, 0x5352_4332)
}

/// Hashes a Source 2 string token (`CUtlStringToken`, such as sound-event parameter names like
/// `"public.position"`) with MurmurHash2 and the Source 2 string-token seed (`0x3141_5926`).
/// ASCII case is folded.
#[must_use]
pub fn string_token(name: &str) -> u32 {
    murmur2(name, 0x3141_5926)
}
