//! A cheap hasher for the maps a request goes through: request ids, object
//! ids and POA names. The default hasher (SipHash, keyed per map) showed up
//! as a tenth of the server's work per request.
//!
//! The keys of these maps are put there by this ORB or by the application
//! (request ids it chose, servants it activated, POAs it created), or are
//! bounded per connection (the ids of a client's requests in progress). A
//! map whose keys a peer can add without bound keeps the default hasher.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Multiply-rotate hashing, a word at a time.
#[derive(Default, Clone, Copy)]
pub(crate) struct FastHasher(u64);

const K: u64 = 0xf135_7aea_2e62_a9c5;

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(K).rotate_left(26);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        // The table takes its control bits from the top: mix the low bits
        // up.
        self.0.wrapping_mul(K).rotate_left(26)
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.add(u64::from_le_bytes(chunk.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut word = [0u8; 8];
            word[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(word));
        }
    }

    #[inline]
    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }

    #[inline]
    fn write_u16(&mut self, n: u16) {
        self.add(u64::from(n));
    }

    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
}

pub(crate) type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;
pub(crate) type FastSet<K> = HashSet<K, BuildHasherDefault<FastHasher>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreads_sequential_ids() {
        let mut set = FastSet::default();
        for id in 0..100_000u32 {
            assert!(set.insert(id));
        }
        for id in 0..100_000u32 {
            assert!(set.contains(&id));
        }
        assert!(!set.contains(&100_000));
    }

    #[test]
    fn tells_byte_keys_apart() {
        let mut map: FastMap<Vec<u8>, usize> = FastMap::default();
        // Keys that differ only in length or trailing zeros.
        let keys: Vec<Vec<u8>> = (0..20).map(|n| vec![0u8; n]).collect();
        for (i, k) in keys.iter().enumerate() {
            map.insert(k.clone(), i);
        }
        for (i, k) in keys.iter().enumerate() {
            assert_eq!(map[k], i);
        }
    }
}
