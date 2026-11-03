//! A hash that never changes between runs, machines or Rust releases, for names and ports
//! that must stay the same (`std`'s `DefaultHasher` may change its algorithm).

const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0100_0000_01b3;

/// 64-bit FNV-1a of `parts`, each followed by a zero byte so `("ab", "c")` and `("a", "bc")`
/// hash differently.
pub(crate) fn stable_hash(parts: &[&str]) -> u64 {
    parts.iter().fold(OFFSET_BASIS, |hash, part| {
        fnv1a(fnv1a(hash, part.as_bytes()), &[0])
    })
}

/// Continues a 64-bit FNV-1a hash over `bytes`.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_matches_the_reference_test_vectors() {
        assert_eq!(fnv1a(OFFSET_BASIS, b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(OFFSET_BASIS, b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(OFFSET_BASIS, b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn stable_hash_keeps_parts_apart() {
        assert_ne!(stable_hash(&["ab", "c"]), stable_hash(&["a", "bc"]));
    }
}
